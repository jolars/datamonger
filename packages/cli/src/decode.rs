use std::collections::{BTreeMap, HashSet};
use std::fs::File;
use std::io::BufRead;
use std::ops::Range;

use datamonger_core::{
    Column, Component, Compression, DataType, DelimitedLayout, DelimitedOptions, DenseTextOptions,
    ErrorKind, GeoTableOptions, Hdf5Options, HifColumns, HifOptions, LabelType,
    LibsvmMultilabelOptions, LibsvmOptions, NpyOptions, ParquetOptions, Shape, SparseArffOptions,
    Values, XlsxOptions, artifact_reader, assemble_graph, canonical_sha256_version,
    decode_ahorn_v1, decode_delimited_with_layout, decode_dense_text_splits, decode_geo_table_v1,
    decode_hdf5_v1, decode_hif, decode_libsvm_multilabel_with_control,
    decode_libsvm_version_with_control, decode_literal_tsv_with_control, decode_npy_v1,
    decode_parquet_v1, decode_sector, decode_sparse_arff_v1, decode_sparse_label_join,
    decode_svmlight_ranking_with_control, decode_xlsx_v1, tar_member_reader, zip_member_reader,
};
use serde_json::Value;

use crate::cache::ObjectFile;
use crate::error::{Error, Result};
use crate::registry::Index;
use crate::retrieval::{ArtifactRequest, Retrieval};

pub(crate) fn unsupported(message: impl std::fmt::Display) -> Error {
    Error::new(
        "unsupported-decoder",
        format!("{message}. Use fetch-artifacts for raw files"),
    )
}

fn core_error(error: datamonger_core::Error) -> Error {
    match error.kind {
        ErrorKind::UnsupportedDecoder => unsupported(error),
        ErrorKind::DecodedIntegrity => Error::new("decoded-integrity", error.to_string()),
        _ => Error::new("decode", error.to_string()),
    }
}

struct Input<'a> {
    artifact: &'a Value,
    object: ObjectFile,
}

impl Input<'_> {
    fn file(&self) -> Result<File> {
        File::open(&self.object.path).map_err(|error| {
            Error::new("cache", format!("{}: {error}", self.object.path.display()))
        })
    }

    fn reader(&self, formats: &[&str]) -> Result<Box<dyn BufRead>> {
        let format = self.artifact["format"]
            .as_str()
            .expect("validated artifact format");
        if !formats.contains(&format) {
            return Err(unsupported(format!(
                "unexpected {format:?} input, expected {}",
                formats.join(" or ")
            )));
        }
        let file = self.file()?;
        let compression = self.artifact["compression"]
            .as_str()
            .expect("validated compression");
        let member = self.artifact["member"].as_str();
        match (compression, member) {
            ("zip", Some(name)) => zip_member_reader(file, name).map_err(core_error),
            ("tar.xz" | "tar.bz2", Some(name)) => {
                let compression = if compression == "tar.xz" {
                    Compression::Xz
                } else {
                    Compression::Bzip2
                };
                tar_member_reader(artifact_reader(file, compression), name, &mut || Ok(()))
                    .map_err(core_error)
            }
            ("none", None) => Ok(artifact_reader(file, Compression::None)),
            ("gzip", None) => Ok(artifact_reader(file, Compression::Gzip)),
            ("bzip2", None) => Ok(artifact_reader(file, Compression::Bzip2)),
            ("xz", None) => Ok(artifact_reader(file, Compression::Xz)),
            _ => Err(unsupported("invalid input compression or archive member")),
        }
    }

    fn check_standalone(&self, format: &str) -> Result<()> {
        if self.artifact["format"] != format || self.artifact["compression"] != "none" {
            return Err(unsupported(format!("expected a standalone {format} input")));
        }
        Ok(())
    }

    fn standalone(&self, format: &str) -> Result<File> {
        self.check_standalone(format)?;
        self.file()
    }
}

type Inputs<'a> = BTreeMap<&'a str, Input<'a>>;

fn retrieve<'a>(dataset: &'a Value, retrieval: &Retrieval<'_>) -> Result<Inputs<'a>> {
    let artifacts = dataset["artifacts"]
        .as_array()
        .expect("validated artifacts");
    let requests = dataset["representation"]["inputs"]
        .as_object()
        .expect("validated inputs")
        .iter()
        .map(|(role, name)| {
            let artifact = artifacts
                .iter()
                .find(|artifact| artifact["name"] == *name)
                .ok_or_else(|| {
                    Error::new("unsupported-registry", format!("unknown artifact {name}"))
                })?;
            Ok((role.as_str(), artifact, ArtifactRequest::new(artifact)?))
        })
        .collect::<Result<Vec<_>>>()?;
    let mut objects = BTreeMap::new();
    for (role, artifact, request) in requests {
        objects.insert(
            role,
            Input {
                artifact,
                object: retrieval.artifact(&request)?,
            },
        );
    }
    Ok(objects)
}

fn input<'a, 'b>(inputs: &'a Inputs<'b>, role: &str) -> Result<&'a Input<'b>> {
    inputs
        .get(role)
        .ok_or_else(|| unsupported(format!("missing input role {role:?}")))
}

#[derive(Clone, Copy)]
enum Names {
    Plain,
    Split,
    LibsvmSplit,
}

pub(crate) struct Part {
    pub(crate) split: Option<String>,
    pub(crate) components: Range<usize>,
    pub(crate) label_index_base: Option<u64>,
    pub(crate) label_codes: bool,
    names: Names,
}

impl Part {
    pub(crate) fn local_name<'a>(&self, name: &'a str) -> std::borrow::Cow<'a, str> {
        match self.names {
            Names::Plain => name.into(),
            Names::Split => name
                .split_once('/')
                .expect("qualified name")
                .1
                .replace("~1", "/")
                .replace("~0", "~")
                .into(),
            Names::LibsvmSplit => name.split_once('_').expect("qualified name").1.into(),
        }
    }
}

pub(crate) struct Decoded {
    pub(crate) components: Vec<Component>,
    pub(crate) parts: Vec<Part>,
    pub(crate) digest: String,
    pub(crate) canonical_form: u16,
}

fn escape(name: &str) -> String {
    name.replace('~', "~0").replace('/', "~1")
}

impl Decoded {
    fn add(
        &mut self,
        split: Option<&str>,
        names: Names,
        mut components: Vec<Component>,
        label_index_base: Option<u64>,
        label_codes: bool,
    ) {
        let start = self.components.len();
        if let Some(split) = split {
            for component in &mut components {
                component.name = match names {
                    Names::Split => format!("{}/{}", escape(split), escape(&component.name)),
                    Names::LibsvmSplit => format!("{split}_{}", component.name),
                    Names::Plain => unreachable!(),
                };
            }
        }
        self.components.append(&mut components);
        self.parts.push(Part {
            split: split.map(str::to_owned),
            components: start..self.components.len(),
            label_index_base,
            label_codes,
            names,
        });
    }
}

fn identity(recipe: &Value) -> (&str, u64) {
    (
        recipe["decoder"].as_str().unwrap_or_default(),
        recipe["decoder_version"].as_u64().unwrap_or_default(),
    )
}

fn check_leaf(decoder: &str, version: u64) -> Result<()> {
    match (decoder, version) {
        ("delimited-text", 1..=4)
        | ("libsvm", 1..=3)
        | (
            "geo-table" | "parquet" | "xlsx" | "libsvm-multilabel" | "svmlight-ranking"
            | "sparse-arff",
            1,
        ) => Ok(()),
        _ => Err(unsupported(format!(
            "decoder {decoder:?} version {version}"
        ))),
    }
}

pub(crate) fn check_recipe(representation: &Value) -> Result<()> {
    let (decoder, version) = identity(representation);
    let options = &representation["options"];
    match (decoder, version) {
        ("libsvm-split", 1..=3)
        | (
            "sparse-label-join" | "dense-text-splits" | "npy" | "hdf5" | "graph-tables" | "hif"
            | "ahorn",
            1,
        ) => Ok(()),
        ("named-splits", 1) => {
            for split in options["splits"].as_array().expect("validated splits") {
                let (decoder, version) = identity(split);
                check_leaf(decoder, version)?;
            }
            Ok(())
        }
        ("named-splits", 2) => {
            let (decoder, version) = identity(&options["table"]);
            check_leaf(decoder, version)
        }
        ("named-splits", 3) => {
            let mut names = HashSet::new();
            for split in options["splits"].as_array().expect("validated splits") {
                if !names.insert(string(split, "name")?) {
                    return Err(unsupported("duplicate split name"));
                }
                let range = row_range(split)?;
                if range.start > range.end {
                    return Err(unsupported("reversed row range"));
                }
            }
            let (decoder, version) = identity(&options["sparse"]);
            check_leaf(decoder, version)
        }
        _ => check_leaf(decoder, version),
    }
}

fn string<'a>(options: &'a Value, name: &str) -> Result<&'a str> {
    options[name]
        .as_str()
        .ok_or_else(|| unsupported(format!("invalid {name} option")))
}

fn integer(options: &Value, name: &str) -> Result<u64> {
    options[name]
        .as_u64()
        .ok_or_else(|| unsupported(format!("invalid {name} option")))
}

fn libsvm_options(options: &Value) -> Result<LibsvmOptions> {
    let label_type = match string(options, "label_type")? {
        "int64" => LabelType::Int64,
        "float64" => LabelType::Float64,
        _ => return Err(unsupported("invalid label type")),
    };
    Ok(LibsvmOptions {
        feature_count: integer(options, "feature_count")?,
        target_name: string(options, "target_name")?.to_owned(),
        label_type,
    })
}

fn scalar_type(name: &str) -> Result<DataType> {
    match name {
        "int64" => Ok(DataType::Int64),
        "float64" => Ok(DataType::Float64),
        "string" => Ok(DataType::String),
        "bool" => Ok(DataType::Bool),
        _ => Err(unsupported("invalid column type")),
    }
}

fn delimited(input: &Input<'_>, options: &Value, version: u64) -> Result<Vec<Component>> {
    let delimiter = match (
        input.artifact["format"].as_str(),
        string(options, "delimiter")?,
    ) {
        (Some("csv"), ",") => b',',
        (Some("csv"), ";") if version >= 2 => b';',
        (Some("tsv"), "\t") => b'\t',
        _ => return Err(unsupported("delimiter and artifact format disagree")),
    };
    let columns = options["columns"]
        .as_array()
        .ok_or_else(|| unsupported("invalid columns"))?
        .iter()
        .map(|column| {
            Ok(Column {
                name: string(column, "name")?.to_owned(),
                data_type: scalar_type(string(column, "type")?)?,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let missing_values: Option<Vec<String>> =
        serde_json::from_value(options["missing_values"].clone())
            .map_err(|_| unsupported("invalid missing-value tokens"))?;
    let table = DelimitedOptions {
        delimiter,
        columns,
        missing_values: missing_values.unwrap_or_default(),
    };
    let layout = DelimitedLayout {
        skip_lines: u32::try_from(options["skip_lines"].as_u64().unwrap_or(0))
            .map_err(|_| unsupported("invalid skip_lines option"))?,
        header: options["header"]
            .as_bool()
            .ok_or_else(|| unsupported("invalid header option"))?,
    };
    let reader = input.reader(&["csv", "tsv"])?;
    if version == 4 {
        decode_literal_tsv_with_control(reader, &table, layout, Default::default(), &mut || Ok(()))
    } else {
        decode_delimited_with_layout(reader, &table, layout, Default::default())
    }
    .map_err(core_error)
}

fn hypergraph_columns(options: &Value, reserved: &[&str]) -> Result<HifColumns> {
    let weight = options["weight"]
        .as_bool()
        .expect("validated weight option");
    let mut names: std::collections::HashSet<_> = reserved.iter().copied().collect();
    if weight {
        names.insert("weight");
    }
    let attributes = options["attributes"]
        .as_array()
        .expect("validated attributes")
        .iter()
        .map(|column| {
            let name = string(column, "name")?;
            if !names.insert(name) {
                return Err(unsupported(format!(
                    "invalid or duplicate hypergraph attribute {name:?}"
                )));
            }
            Ok((name.to_owned(), scalar_type(string(column, "type")?)?))
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(HifColumns { attributes, weight })
}

fn graph(decoder: &str, options: &Value, inputs: &Inputs<'_>) -> Result<Vec<Component>> {
    let directed = || {
        options["directed"]
            .as_bool()
            .expect("validated directed option")
    };
    if decoder == "graph-tables" {
        let nodes = delimited(input(inputs, "nodes")?, &options["nodes"], 1)?;
        let edges = delimited(input(inputs, "edges")?, &options["edges"], 1)?;
        return assemble_graph(directed(), nodes, edges).map_err(core_error);
    }
    let node_id = scalar_type(string(options, "node_id")?)?;
    let nodes = hypergraph_columns(&options["nodes"], &["id"])?;
    let hyperedges = hypergraph_columns(&options["hyperedges"], &["id"])?;
    let reader = input(inputs, "data")?.reader(&[decoder])?;
    if decoder == "ahorn" {
        decode_ahorn_v1(reader, node_id, &nodes, &hyperedges, &mut || Ok(()))
    } else {
        let recipe = HifOptions {
            directed: directed(),
            node_id,
            edge_id: scalar_type(string(options, "edge_id")?)?,
            nodes,
            hyperedges,
            incidences: hypergraph_columns(&options["incidences"], &["node", "edge", "direction"])?,
        };
        decode_hif(reader, &recipe)
    }
    .map_err(core_error)
}

fn leaf(decoder: &str, version: u64, options: &Value, input: &Input<'_>) -> Result<Vec<Component>> {
    let mut control = || Ok(());
    let json = || options.to_string();
    match decoder {
        "delimited-text" => return delimited(input, options, version),
        "libsvm" => {
            let options_parsed = libsvm_options(options)?;
            let reader = input.reader(&["libsvm", "svmlight"])?;
            if options["layout"] == "sector" {
                decode_sector(reader, &options_parsed, Default::default(), &mut control)
            } else {
                decode_libsvm_version_with_control(
                    reader,
                    &options_parsed,
                    version as u32,
                    &mut control,
                )
            }
        }
        "geo-table" => {
            let recipe = GeoTableOptions::from_json_str(&json()).map_err(core_error)?;
            decode_geo_table_v1(input.reader(&["geo-table"])?, &recipe, &mut control)
        }
        "parquet" => {
            let recipe = ParquetOptions::from_json_str(&json()).map_err(core_error)?;
            decode_parquet_v1(input.standalone("parquet")?, &recipe, &mut control)
        }
        "xlsx" => {
            let recipe = XlsxOptions::from_json_str(&json()).map_err(core_error)?;
            decode_xlsx_v1(input.standalone("xlsx")?, &recipe, &mut control)
        }
        "sparse-arff" => {
            let recipe = SparseArffOptions::from_json(&json()).map_err(core_error)?;
            decode_sparse_arff_v1(input.reader(&["sparse-arff"])?, &recipe, &mut control)
        }
        "svmlight-ranking" => decode_svmlight_ranking_with_control(
            input.reader(&["libsvm", "svmlight"])?,
            &libsvm_options(options)?,
            integer(options, "index_base")?,
            &mut control,
        ),
        "libsvm-multilabel" => {
            let recipe = LibsvmMultilabelOptions {
                feature_count: integer(options, "feature_count")?,
                label_count: integer(options, "label_count")?,
                label_index_base: integer(options, "label_index_base")?,
                target_name: string(options, "target_name")?.to_owned(),
            };
            decode_libsvm_multilabel_with_control(
                input.reader(&["libsvm", "svmlight"])?,
                &recipe,
                &mut control,
            )
        }
        _ => {
            return Err(unsupported(format!(
                "decoder {decoder:?} version {version}"
            )));
        }
    }
    .map_err(core_error)
}

fn row_range(split: &Value) -> Result<Range<usize>> {
    let position = |name| {
        // The schema bounds these exact integers to the safe binary64 range.
        let bound = split[name].as_f64().expect("validated row bound") as u64;
        usize::try_from(bound)
            .map_err(|_| Error::new("decode", "split row exceeds platform limits"))
    };
    Ok(position("start")?..position("stop")?)
}

fn slice_rows(components: &[Component], range: Range<usize>) -> Result<Vec<Component>> {
    components
        .iter()
        .map(|component| {
            let exceeds_rows = || Error::new("decode", "split range exceeds source rows");
            let (shape, values, valid) = match &component.shape {
                Shape::Vector => {
                    let valid = component
                        .valid
                        .get(range.clone())
                        .ok_or_else(exceeds_rows)?;
                    (Shape::Vector, range.clone(), valid.to_vec())
                }
                Shape::Sparse {
                    columns,
                    row_offsets,
                    column_indices,
                    ..
                } => {
                    let offsets = row_offsets
                        .get(range.start..=range.end)
                        .filter(|offsets| !offsets.is_empty())
                        .ok_or_else(exceeds_rows)?;
                    let first = offsets[0];
                    let last = offsets[offsets.len() - 1];
                    let values = first as usize..last as usize;
                    let shape = Shape::Sparse {
                        rows: range.len() as u64,
                        columns: *columns,
                        row_offsets: offsets.iter().map(|offset| offset - first).collect(),
                        column_indices: column_indices[values.clone()].to_vec(),
                    };
                    (shape, values, Vec::new())
                }
                _ => {
                    return Err(unsupported(
                        "row splits require vector or sparse matrix components",
                    ));
                }
            };
            let values = match &component.values {
                Values::Float64(v) => Values::Float64(v[values].to_vec()),
                Values::Int64(v) => Values::Int64(v[values].to_vec()),
                Values::String(v) => Values::String(v[values].to_vec()),
                Values::Bool(v) => Values::Bool(v[values].to_vec()),
                Values::UInt8(v) => Values::UInt8(v[values].to_vec()),
            };
            Ok(Component {
                name: component.name.clone(),
                values,
                shape,
                valid,
            })
        })
        .collect()
}

fn label_join(options: &Value, inputs: &Inputs<'_>, decoded: &mut Decoded) -> Result<()> {
    let train = options["train"].as_array().expect("validated train roles");
    let test = options["test"].as_array().expect("validated test roles");
    let mut readers = vec![input(inputs, "labels")?.reader(&["label-assignments"])?];
    for role in train.iter().chain(test) {
        readers
            .push(input(inputs, role.as_str().expect("validated role"))?.reader(&["id-sparse"])?);
    }
    let mut components = decode_sparse_label_join(
        readers,
        train.len(),
        integer(options, "feature_count")?,
        integer(options, "label_count")?,
        &mut || Ok(()),
    )
    .map_err(core_error)?;
    let codes = components.split_off(6);
    let test = components.split_off(3);
    for (name, mut split) in [("train", components), ("test", test)] {
        for component in &mut split {
            component.name = component
                .name
                .split_once('/')
                .expect("qualified join name")
                .1
                .to_owned();
        }
        decoded.add(Some(name), Names::Split, split, Some(0), false);
    }
    decoded.add(None, Names::Plain, codes, None, true);
    Ok(())
}

fn dense_text_splits(options: &Value, inputs: &Inputs<'_>, decoded: &mut Decoded) -> Result<()> {
    let recipe = DenseTextOptions::from_json(&options.to_string()).map_err(core_error)?;
    let mut readers = Vec::new();
    let mut start = 0;
    for split in options["splits"]
        .as_array()
        .expect("validated dense splits")
    {
        let name = string(split, "name")?;
        let prefix = escape(name);
        readers
            .push(input(inputs, &format!("{prefix}/features"))?.reader(&["whitespace-integers"])?);
        if split["labeled"] == true {
            readers.push(
                input(inputs, &format!("{prefix}/response"))?.reader(&["whitespace-integers"])?,
            );
        }
        let end = readers.len();
        decoded.parts.push(Part {
            split: Some(name.to_owned()),
            components: start..end,
            label_index_base: None,
            label_codes: false,
            names: Names::Split,
        });
        start = end;
    }
    decoded.components =
        decode_dense_text_splits(readers, &recipe, &mut || Ok(())).map_err(core_error)?;
    Ok(())
}

pub(crate) fn uses_numpy(representation: &Value) -> bool {
    matches!(
        representation["decoder"].as_str(),
        Some("npy" | "hdf5" | "dense-text-splits")
    )
}

pub(crate) fn data_type(data_type: DataType) -> &'static str {
    match data_type {
        DataType::Float64 => "float64",
        DataType::Int64 => "int64",
        DataType::String => "string",
        DataType::Bool => "bool",
        DataType::UInt8 => "uint8",
    }
}

fn verify(decoded: &Decoded, expected: &[Value]) -> Result<()> {
    let components = &decoded.components;
    if components.len() != expected.len() {
        return Err(Error::new(
            "decoded-integrity",
            format!(
                "expected {} components, decoded {}",
                expected.len(),
                components.len()
            ),
        ));
    }
    for (component, expected) in components.iter().zip(expected) {
        let data_type = data_type(component.values.data_type());
        let matches = match &component.shape {
            Shape::Vector => {
                expected["kind"] == "vector"
                    && expected["length"] == component.values.len()
                    && expected["type"] == data_type
            }
            Shape::Sparse { rows, columns, .. } => {
                expected["kind"] == "sparse_matrix"
                    && expected["rows"] == *rows
                    && expected["columns"] == *columns
                    && expected.get("type").is_none_or(|value| value == data_type)
            }
            Shape::Dense { rows, columns } => {
                expected["kind"] == "dense_matrix"
                    && expected["rows"] == *rows
                    && expected["columns"] == *columns
                    && expected["type"] == data_type
            }
            Shape::Array(shape) => {
                expected["kind"] == "dense_array"
                    && expected["shape"].as_array().is_some_and(|axes| {
                        axes.len() == shape.len()
                            && axes
                                .iter()
                                .zip(shape)
                                .all(|(axis, size)| axis.as_u64() == Some(*size))
                    })
                    && expected["type"] == data_type
            }
        };
        if !matches || expected["name"] != component.name {
            return Err(Error::new(
                "decoded-integrity",
                format!(
                    "component {:?} does not match its registry expectation",
                    component.name
                ),
            ));
        }
    }
    let actual = hex::encode(
        canonical_sha256_version(components, decoded.canonical_form, &mut || Ok(()))
            .map_err(core_error)?,
    );
    let digest = &decoded.digest;
    if actual != *digest {
        return Err(Error::new(
            "decoded-integrity",
            format!("decoded SHA-256 mismatch: expected {digest}, received {actual}"),
        ));
    }
    Ok(())
}

fn verification_record<'a>(
    index: &Index,
    dataset: &'a Value,
    expect: &'a Value,
    canonical_form: u16,
) -> Result<&'a str> {
    expect["verification"]
        .as_array()
        .expect("validated verification records")
        .iter()
        .rev()
        .find(|record| {
            record["canonical_form"] == canonical_form
                && record["algorithm"] == "sha256"
                && !index.document["errata"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|erratum| {
                        let identity = &erratum["dataset"];
                        identity["source"] == dataset["source"]
                            && identity["name"] == dataset["name"]
                            && identity["version"] == dataset["version"]
                            && erratum["target"]["kind"] == "verification"
                            && erratum["original"] == **record
                    })
        })
        .and_then(|record| record["digest"].as_str())
        .ok_or_else(|| unsupported("no supported decoded-verification record"))
}

pub(crate) fn dataset(
    index: &Index,
    dataset: &Value,
    retrieval: &Retrieval<'_>,
) -> Result<Decoded> {
    let representation = &dataset["representation"];
    let expect = &representation["expect"];
    let (decoder, version) = identity(representation);
    let canonical_form = if matches!(decoder, "npy" | "hdf5") {
        2
    } else {
        1
    };
    let digest = verification_record(index, dataset, expect, canonical_form)?;
    let inputs = retrieve(dataset, retrieval)?;
    let options = &representation["options"];
    let mut decoded = Decoded {
        parts: Vec::new(),
        components: Vec::new(),
        digest: digest.to_owned(),
        canonical_form,
    };
    match (decoder, version) {
        ("libsvm-split", _) => {
            for split in ["train", "test"] {
                let components = leaf("libsvm", version, options, input(&inputs, split)?)?;
                decoded.add(Some(split), Names::LibsvmSplit, components, None, false);
            }
        }
        ("named-splits", 1) => {
            for recipe in options["splits"].as_array().expect("validated splits") {
                let name = string(recipe, "name")?;
                let (decoder, version) = identity(recipe);
                let options = &recipe["options"];
                let components = leaf(decoder, version, options, input(&inputs, name)?)?;
                decoded.add(
                    Some(name),
                    Names::Split,
                    components,
                    options["label_index_base"].as_u64(),
                    false,
                );
            }
        }
        ("named-splits", 2 | 3) => {
            let role = if version == 2 { "table" } else { "sparse" };
            let recipe = &options[role];
            let (decoder, version) = identity(recipe);
            let source = leaf(
                decoder,
                version,
                &recipe["options"],
                input(&inputs, "data")?,
            )?;
            for split in options["splits"].as_array().expect("validated splits") {
                let components = slice_rows(&source, row_range(split)?)?;
                decoded.add(
                    Some(string(split, "name")?),
                    Names::Split,
                    components,
                    None,
                    false,
                );
            }
        }
        ("sparse-label-join", _) => label_join(options, &inputs, &mut decoded)?,
        ("dense-text-splits", _) => dense_text_splits(options, &inputs, &mut decoded)?,
        ("npy", _) => {
            let recipe = NpyOptions::from_json_str(&options.to_string()).map_err(core_error)?;
            let components = recipe
                .names()
                .iter()
                .map(|name| {
                    let reader = input(&inputs, name)?.reader(&["npy"])?;
                    decode_npy_v1(reader, name.clone(), &mut || Ok(())).map_err(core_error)
                })
                .collect::<Result<Vec<_>>>()?;
            decoded.add(None, Names::Plain, components, None, false);
        }
        ("hdf5", _) => {
            let recipe = Hdf5Options::from_json_str(&options.to_string()).map_err(core_error)?;
            let input = input(&inputs, "data")?;
            input.check_standalone("hdf5")?;
            let components =
                decode_hdf5_v1(&input.object.path, &recipe, &mut || Ok(())).map_err(core_error)?;
            decoded.add(None, Names::Plain, components, None, false);
        }
        ("graph-tables" | "hif" | "ahorn", 1) => {
            let components = graph(decoder, options, &inputs)?;
            decoded.add(None, Names::Plain, components, None, false);
        }
        _ => {
            let components = leaf(decoder, version, options, input(&inputs, "data")?)?;
            decoded.add(
                None,
                Names::Plain,
                components,
                options["label_index_base"].as_u64(),
                false,
            );
        }
    }
    verify(
        &decoded,
        expect["components"]
            .as_array()
            .expect("validated components"),
    )?;
    Ok(decoded)
}
