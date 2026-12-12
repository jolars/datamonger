//! Private R conversions. The reusable decoder has no dependency on this crate.

use std::ffi::{c_int, c_void};
use std::fs::File;
use std::io::Cursor;

use datamonger_core as core;
use extendr_api::prelude::*;

extern "C" {
    fn R_CheckUserInterrupt();
    fn R_ToplevelExec(fun: Option<unsafe extern "C" fn(*mut c_void)>, data: *mut c_void) -> c_int;
}

unsafe extern "C" fn check_interrupt(_: *mut c_void) {
    // This callback owns nothing: R's jump returns to R_ToplevelExec without
    // bypassing any Rust destructor or leaving a borrowed buffer in use.
    unsafe { R_CheckUserInterrupt() };
}

fn checkpoint() -> core::Result<()> {
    // Catch an R interrupt inside R before returning an ordinary Rust error.
    if unsafe { R_ToplevelExec(Some(check_interrupt), std::ptr::null_mut()) } == 0 {
        Err(core::Error::new(
            core::ErrorKind::Interrupted,
            "interrupted",
        ))
    } else {
        Ok(())
    }
}

fn invalid(message: impl Into<String>) -> core::Error {
    core::Error::new(core::ErrorKind::DecodedIntegrity, message)
}

fn field(list: &List, name: &str) -> core::Result<Robj> {
    list.iter()
        .find(|(key, _)| *key == name)
        .map(|(_, value)| value)
        .ok_or_else(|| invalid(format!("missing field '{name}'")))
}

fn string(value: &Robj) -> core::Result<String> {
    value
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| invalid("expected a nonmissing string"))
}

fn strings(value: &Robj) -> core::Result<Vec<String>> {
    value
        .as_str_vector()
        .ok_or_else(|| invalid("expected strings"))
        .map(|values| values.into_iter().map(str::to_owned).collect())
}

fn numbers(value: &Robj) -> core::Result<Vec<f64>> {
    if let Some(values) = value.as_real_slice() {
        return Ok(values.to_vec());
    }
    if let Some(values) = value.as_integer_slice() {
        return Ok(values.iter().map(|&x| x as f64).collect());
    }
    Err(invalid("expected numeric values"))
}

fn unsigned(value: f64) -> core::Result<u64> {
    if !value.is_finite()
        || value < 0.0
        || value.fract() != 0.0
        || value > ((1_u64 << 53) - 1) as f64
    {
        return Err(invalid(
            "dimension or index is outside R's exact integer range",
        ));
    }
    Ok(value as u64)
}

fn dimension(list: &List, name: &str) -> core::Result<u64> {
    let values = numbers(&field(list, name)?)?;
    if values.len() != 1 {
        return Err(invalid("dimension must be a scalar"));
    }
    unsigned(values[0])
}

fn bools(value: &Robj) -> core::Result<Vec<bool>> {
    let values = value
        .as_logical_slice()
        .ok_or_else(|| invalid("expected logical values"))?;
    values
        .iter()
        .map(|x| {
            if x.is_na() {
                Err(invalid("validity cannot be missing"))
            } else {
                Ok(x.is_true())
            }
        })
        .collect()
}

fn data_type(value: &str) -> core::Result<core::DataType> {
    match value {
        "float64" => Ok(core::DataType::Float64),
        "int64" => Ok(core::DataType::Int64),
        "string" => Ok(core::DataType::String),
        "bool" => Ok(core::DataType::Bool),
        _ => Err(invalid("unsupported logical type")),
    }
}

fn compression(value: &str) -> core::Result<core::Compression> {
    match value {
        "none" => Ok(core::Compression::None),
        "gzip" => Ok(core::Compression::Gzip),
        "bzip2" => Ok(core::Compression::Bzip2),
        #[cfg(xz_artifacts)]
        "xz" => Ok(core::Compression::Xz),
        _ => Err(core::Error::new(
            core::ErrorKind::UnsupportedDecoder,
            "unsupported artifact compression",
        )),
    }
}

fn reader(path: &str, coding: &str) -> core::Result<Box<dyn std::io::BufRead>> {
    if let Some(_member) = coding.strip_prefix("zip:") {
        #[cfg(zip_members)]
        return core::zip_member_reader(File::open(path)?, _member);
        #[cfg(not(zip_members))]
        return Err(core::Error::new(
            core::ErrorKind::UnsupportedDecoder,
            "ZIP members require an updated native library",
        ));
    }
    #[cfg(local_core_v2)]
    if let Some((archive, member)) = coding.split_once(':') {
        let coding = match archive {
            "tar.xz" => core::Compression::Xz,
            "tar.bz2" => core::Compression::Bzip2,
            _ => return Err(invalid("unsupported archive compression")),
        };
        return core::tar_member_reader(
            core::artifact_reader(File::open(path)?, coding),
            member,
            &mut checkpoint,
        );
    }
    Ok(core::artifact_reader(
        File::open(path)?,
        compression(coding)?,
    ))
}

fn delimited_options(options: &List) -> core::Result<core::DelimitedOptions> {
    let columns = field(options, "columns")?
        .as_list()
        .ok_or_else(|| invalid("expected columns"))?;
    let columns = columns
        .values()
        .map(|column| {
            let column = column.as_list().ok_or_else(|| invalid("invalid column"))?;
            Ok(core::Column {
                name: string(&field(&column, "name")?)?,
                data_type: data_type(&string(&field(&column, "type")?)?)?,
            })
        })
        .collect::<core::Result<Vec<_>>>()?;
    let delimiter = string(&field(options, "delimiter")?)?;
    if delimiter.len() != 1 {
        return Err(invalid("invalid delimiter"));
    }
    let missing = field(options, "missing_values")?;
    Ok(core::DelimitedOptions {
        delimiter: delimiter.as_bytes()[0],
        columns,
        missing_values: if missing.is_null() {
            Vec::new()
        } else {
            strings(&missing)?
        },
    })
}

fn libsvm_options(options: &List) -> core::Result<core::LibsvmOptions> {
    let label = match string(&field(options, "label_type")?)?.as_str() {
        "int64" => core::LabelType::Int64,
        "float64" => core::LabelType::Float64,
        _ => return Err(invalid("unsupported label type")),
    };
    Ok(core::LibsvmOptions {
        feature_count: dimension(options, "feature_count")?,
        label_type: label,
        target_name: string(&field(options, "target_name")?)?,
    })
}

fn values_to_r(values: &core::Values) -> Robj {
    match values {
        core::Values::Float64(v) => v.iter().copied().collect_robj(),
        core::Values::Int64(v) => v.iter().map(i64::to_string).collect_robj(),
        core::Values::String(v) => v.iter().map(String::as_str).collect_robj(),
        core::Values::Bool(v) => v.iter().copied().collect_robj(),
        #[cfg(npy)]
        core::Values::UInt8(v) => Raw::from_bytes(v).into(),
    }
}

fn component_to_r(component: &core::Component) -> core::Result<Robj> {
    // R strings cannot contain NUL even though the Rust logical model can.
    if component.name.contains('\0')
        || matches!(&component.values, core::Values::String(v) if v.iter().any(|s| s.contains('\0')))
    {
        return Err(core::Error::new(
            core::ErrorKind::Decode,
            "R cannot represent embedded NUL in strings",
        ));
    }
    let logical_type = match component.values.data_type() {
        core::DataType::Float64 => "float64",
        core::DataType::Int64 => "int64",
        core::DataType::String => "string",
        core::DataType::Bool => "bool",
        #[cfg(npy)]
        core::DataType::UInt8 => "uint8",
    };
    let values = values_to_r(&component.values);
    let mut result = match &component.shape {
        core::Shape::Vector => list!(
            name = component.name.clone(),
            kind = "vector",
            logical_type = logical_type,
            values = values,
            valid = component.valid.clone()
        ),
        #[cfg(npy)]
        core::Shape::Array(shape) => list!(
            name = component.name.clone(),
            kind = "dense_array",
            logical_type = logical_type,
            shape = shape.iter().map(|&axis| axis as f64).collect::<Vec<_>>(),
            values = values,
            valid = component.valid.clone()
        ),
        core::Shape::Dense { rows, columns } => list!(
            name = component.name.clone(),
            kind = "dense_matrix",
            logical_type = logical_type,
            rows = *rows as f64,
            columns = *columns as f64,
            values = values,
            valid = component.valid.clone()
        ),
        core::Shape::Sparse {
            rows,
            columns,
            row_offsets,
            column_indices,
        } => list!(
            name = component.name.clone(),
            kind = "sparse_matrix",
            logical_type = logical_type,
            rows = *rows as f64,
            columns = *columns as f64,
            row_offsets = row_offsets.iter().map(|&v| v as f64).collect::<Vec<_>>(),
            column_indices = column_indices.iter().map(|&v| v as f64).collect::<Vec<_>>(),
            values = values
        ),
    };
    result
        .set_class(["datamonger_logical_component"])
        .map_err(|e| invalid(e.to_string()))?;
    Ok(result.into())
}

fn component_from_r(value: Robj) -> core::Result<core::Component> {
    let list = value
        .as_list()
        .ok_or_else(|| invalid("expected a logical component"))?;
    let name = string(&field(&list, "name")?)?;
    let logical_type = string(&field(&list, "logical_type")?)?;
    let raw = field(&list, "values")?;
    #[cfg(npy)]
    let value_type = if logical_type == "uint8" {
        Ok(core::DataType::UInt8)
    } else {
        data_type(&logical_type)
    };
    #[cfg(not(npy))]
    let value_type = data_type(&logical_type);
    let values = match value_type? {
        core::DataType::Float64 => core::Values::Float64(numbers(&raw)?),
        core::DataType::Int64 => core::Values::Int64(
            strings(&raw)?
                .iter()
                .map(|s| {
                    s.parse::<i64>()
                        .map_err(|_| invalid("int64 value is out of range"))
                })
                .collect::<core::Result<Vec<_>>>()?,
        ),
        core::DataType::String => core::Values::String(strings(&raw)?),
        core::DataType::Bool => core::Values::Bool(bools(&raw)?),
        #[cfg(npy)]
        core::DataType::UInt8 => core::Values::UInt8(
            raw.as_raw_slice()
                .ok_or_else(|| invalid("expected raw values"))?
                .to_vec(),
        ),
    };
    let kind = string(&field(&list, "kind")?)?;
    let shape = match kind.as_str() {
        "vector" => core::Shape::Vector,
        #[cfg(npy)]
        "dense_array" => core::Shape::Array(
            numbers(&field(&list, "shape")?)?
                .into_iter()
                .map(unsigned)
                .collect::<core::Result<_>>()?,
        ),
        "dense_matrix" => core::Shape::Dense {
            rows: dimension(&list, "rows")?,
            columns: dimension(&list, "columns")?,
        },
        "sparse_matrix" => core::Shape::Sparse {
            rows: dimension(&list, "rows")?,
            columns: dimension(&list, "columns")?,
            row_offsets: numbers(&field(&list, "row_offsets")?)?
                .into_iter()
                .map(unsigned)
                .collect::<core::Result<_>>()?,
            column_indices: numbers(&field(&list, "column_indices")?)?
                .into_iter()
                .map(unsigned)
                .collect::<core::Result<_>>()?,
        },
        _ => return Err(invalid("unsupported component kind")),
    };
    let valid = if matches!(shape, core::Shape::Sparse { .. }) {
        Vec::new()
    } else {
        bools(&field(&list, "valid")?)?
    };
    Ok(core::Component {
        name,
        shape,
        values,
        valid,
    })
}

fn hex(digest: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    digest
        .iter()
        .flat_map(|b| {
            [
                DIGITS[(b >> 4) as usize] as char,
                DIGITS[(b & 15) as usize] as char,
            ]
        })
        .collect()
}

fn envelope(result: core::Result<Robj>) -> List {
    match result {
        Ok(value) => list!(value = value, category = NULL, message = NULL),
        Err(error) => {
            let inaccessible = std::error::Error::source(&error)
                .and_then(|source| source.downcast_ref::<std::io::Error>())
                .is_some_and(|source| {
                    matches!(
                        source.kind(),
                        std::io::ErrorKind::NotFound | std::io::ErrorKind::PermissionDenied
                    )
                });
            let category = match error.kind {
                core::ErrorKind::Io if inaccessible => "cache",
                core::ErrorKind::UnsupportedDecoder => "unsupported-decoder",
                core::ErrorKind::DecodedIntegrity => "decoded-integrity",
                core::ErrorKind::Interrupted => "interrupted",
                core::ErrorKind::Decode | core::ErrorKind::Io => "decode",
            };
            list!(
                value = NULL,
                category = category,
                message = error.to_string()
            )
        }
    }
}

fn option_list(options: &List, name: &str) -> core::Result<List> {
    field(options, name)?
        .as_list()
        .ok_or_else(|| invalid(format!("expected {name} options")))
}

fn flag(options: &List, name: &str) -> core::Result<bool> {
    field(options, name)?
        .as_bool()
        .ok_or_else(|| invalid(format!("expected {name} to be a boolean")))
}

fn hif_columns(options: &List, name: &str) -> core::Result<core::HifColumns> {
    let table = option_list(options, name)?;
    let attributes = option_list(&table, "attributes")?
        .values()
        .map(|value| {
            let column = value
                .as_list()
                .ok_or_else(|| invalid("expected attribute column"))?;
            Ok((
                string(&field(&column, "name")?)?,
                data_type(&string(&field(&column, "type")?)?)?,
            ))
        })
        .collect::<core::Result<_>>()?;
    Ok(core::HifColumns {
        attributes,
        weight: flag(&table, "weight")?,
    })
}

// Decode verified artifact paths and optionally hash before converting buffers.
#[extendr]
fn dm_decode(
    decoder: &str,
    paths: Vec<String>,
    compressions: Vec<String>,
    options: List,
    hash: bool,
) -> List {
    envelope((|| {
        if paths.len() != compressions.len() || paths.is_empty() {
            return Err(invalid("invalid artifact inputs"));
        }
        let mut control = checkpoint;
        let components = match decoder {
            #[cfg(npy)]
            "npy" => {
                let recipe = core::NpyOptions::from_json_str(&string(&field(&options, "json")?)?)?;
                if paths.len() != recipe.names().len() {
                    return Err(invalid("invalid NumPy inputs"));
                }
                paths
                    .iter()
                    .zip(&compressions)
                    .zip(recipe.names())
                    .map(|((path, coding), name)| {
                        core::decode_npy_v1(reader(path, coding)?, name.clone(), &mut control)
                    })
                    .collect::<core::Result<Vec<_>>>()?
            }
            #[cfg(hdf5)]
            "hdf5" if paths.len() == 1 && compressions[0] == "none" => {
                let recipe = core::Hdf5Options::from_json_str(&string(&field(&options, "json")?)?)?;
                core::decode_hdf5_v1(&paths[0], &recipe, &mut control)?
            }
            "delimited-text" => core::decode_delimited_with_control(
                reader(&paths[0], &compressions[0])?,
                &delimited_options(&options)?,
                &mut control,
            )?,
            "delimited-text-v3" => {
                let layout = core::DelimitedLayout {
                    header: flag(&options, "header")?,
                    skip_lines: u32::try_from(dimension(&options, "skip_lines")?)
                        .map_err(|_| invalid("skip_lines exceeds uint32"))?,
                };
                // The published core exposes this layout without a control callback.
                control()?;
                let components = core::decode_delimited_with_layout(
                    reader(&paths[0], &compressions[0])?,
                    &delimited_options(&options)?,
                    layout,
                    core::DecodeOptions::default(),
                )?;
                control()?;
                components
            }
            #[cfg(delimited_v4)]
            "delimited-text-v4" => {
                let layout = core::DelimitedLayout {
                    header: flag(&options, "header")?,
                    skip_lines: u32::try_from(dimension(&options, "skip_lines")?)
                        .map_err(|_| invalid("skip_lines exceeds uint32"))?,
                };
                core::decode_literal_tsv_with_control(
                    reader(&paths[0], &compressions[0])?,
                    &delimited_options(&options)?,
                    layout,
                    core::DecodeOptions::default(),
                    &mut control,
                )?
            }
            #[cfg(xlsx)]
            "xlsx" if paths.len() == 1 && compressions[0] == "none" => {
                let options =
                    core::XlsxOptions::from_json_str(&string(&field(&options, "json")?)?)?;
                core::decode_xlsx_v1(File::open(&paths[0])?, &options, &mut control)?
            }
            #[cfg(geo_table)]
            "geo-table" if paths.len() == 1 => {
                let options =
                    core::GeoTableOptions::from_json_str(&string(&field(&options, "json")?)?)?;
                core::decode_geo_table_v1(
                    reader(&paths[0], &compressions[0])?,
                    &options,
                    &mut control,
                )?
            }
            #[cfg(parquet)]
            "parquet" if paths.len() == 1 && compressions[0] == "none" => {
                let options =
                    core::ParquetOptions::from_json_str(&string(&field(&options, "json")?)?)?;
                core::decode_parquet_v1(File::open(&paths[0])?, &options, &mut control)?
            }
            #[cfg(rds)]
            "rds" if paths.len() == 1 => {
                let options = core::RdsOptions::from_json_str(&string(&field(&options, "json")?)?)?;
                core::decode_rds_v1(reader(&paths[0], &compressions[0])?, &options, &mut control)?
            }
            #[cfg(sparse_arff)]
            "sparse-arff" if paths.len() == 1 => {
                let options =
                    core::SparseArffOptions::from_json(&string(&field(&options, "json")?)?)?;
                core::decode_sparse_arff_v1(
                    reader(&paths[0], &compressions[0])?,
                    &options,
                    &mut control,
                )?
            }
            #[cfg(rdata)]
            "rdata" if paths.len() == 1 => {
                let options =
                    core::RDataOptions::from_json_str(&string(&field(&options, "json")?)?)?;
                core::decode_rdata_v1(reader(&paths[0], &compressions[0])?, &options, &mut control)?
            }
            #[cfg(dense_text_splits)]
            "dense-text-splits" => {
                let options =
                    core::DenseTextOptions::from_json(&string(&field(&options, "json")?)?)?;
                let readers = paths
                    .iter()
                    .zip(&compressions)
                    .map(|(path, coding)| reader(path, coding))
                    .collect::<core::Result<_>>()?;
                core::decode_dense_text_splits(readers, &options, &mut control)?
            }
            #[cfg(sparse_label_join)]
            "sparse-label-join" => {
                let readers = paths
                    .iter()
                    .zip(&compressions)
                    .map(|(path, coding)| reader(path, coding))
                    .collect::<core::Result<_>>()?;
                core::decode_sparse_label_join(
                    readers,
                    dimension(&options, "train_shards")? as usize,
                    dimension(&options, "feature_count")?,
                    dimension(&options, "label_count")?,
                    &mut control,
                )?
            }
            "graph-tables" if paths.len() == 2 => {
                let nodes = core::decode_delimited_with_control(
                    reader(&paths[0], &compressions[0])?,
                    &delimited_options(&option_list(&options, "nodes")?)?,
                    &mut control,
                )?;
                let edges = core::decode_delimited_with_control(
                    reader(&paths[1], &compressions[1])?,
                    &delimited_options(&option_list(&options, "edges")?)?,
                    &mut control,
                )?;
                core::assemble_graph(flag(&options, "directed")?, nodes, edges)?
            }
            "hif" if paths.len() == 1 => core::decode_hif(
                reader(&paths[0], &compressions[0])?,
                &core::HifOptions {
                    directed: flag(&options, "directed")?,
                    node_id: data_type(&string(&field(&options, "node_id")?)?)?,
                    edge_id: data_type(&string(&field(&options, "edge_id")?)?)?,
                    nodes: hif_columns(&options, "nodes")?,
                    hyperedges: hif_columns(&options, "hyperedges")?,
                    incidences: hif_columns(&options, "incidences")?,
                },
            )?,
            #[cfg(ahorn)]
            "ahorn" if paths.len() == 1 => core::decode_ahorn_v1(
                reader(&paths[0], &compressions[0])?,
                data_type(&string(&field(&options, "node_id")?)?)?,
                &hif_columns(&options, "nodes")?,
                &hif_columns(&options, "hyperedges")?,
                &mut control,
            )?,
            "libsvm" => core::decode_libsvm_with_control(
                reader(&paths[0], &compressions[0])?,
                &libsvm_options(&options)?,
                &mut control,
            )?,
            "libsvm-split" if paths.len() == 2 => core::decode_libsvm_split_with_control(
                reader(&paths[0], &compressions[0])?,
                reader(&paths[1], &compressions[1])?,
                &libsvm_options(&options)?,
                &mut control,
            )?,
            #[cfg(local_core_v2)]
            "svmlight-ranking" => core::decode_svmlight_ranking_with_control(
                reader(&paths[0], &compressions[0])?,
                &libsvm_options(&options)?,
                dimension(&options, "index_base")?,
                &mut control,
            )?,
            #[cfg(local_core_v2)]
            "libsvm-multilabel" => {
                let options = core::LibsvmMultilabelOptions {
                    feature_count: dimension(&options, "feature_count")?,
                    label_count: dimension(&options, "label_count")?,
                    label_index_base: dimension(&options, "label_index_base")?,
                    target_name: string(&field(&options, "target_name")?)?,
                };
                core::decode_libsvm_multilabel_with_control(
                    reader(&paths[0], &compressions[0])?,
                    &options,
                    &mut control,
                )?
            }
            #[cfg(local_core_v2)]
            "sector" => core::decode_sector(
                reader(&paths[0], &compressions[0])?,
                &libsvm_options(&options)?,
                core::DecodeOptions::default(),
                &mut control,
            )?,
            #[cfg(local_core_v2)]
            "sector-split" if paths.len() == 2 => core::decode_sector_split(
                reader(&paths[0], &compressions[0])?,
                reader(&paths[1], &compressions[1])?,
                &libsvm_options(&options)?,
                core::DecodeOptions::default(),
                &mut control,
            )?,
            #[cfg(local_core_v2)]
            "libsvm-v2" | "libsvm-v3" => core::decode_libsvm_version_with_control(
                reader(&paths[0], &compressions[0])?,
                &libsvm_options(&options)?,
                if decoder == "libsvm-v3" { 3 } else { 2 },
                &mut control,
            )?,
            #[cfg(local_core_v2)]
            "libsvm-split-v2" | "libsvm-split-v3" if paths.len() == 2 => {
                core::decode_libsvm_split_version_with_control(
                    reader(&paths[0], &compressions[0])?,
                    reader(&paths[1], &compressions[1])?,
                    &libsvm_options(&options)?,
                    if decoder == "libsvm-split-v3" { 3 } else { 2 },
                    &mut control,
                )?
            }
            _ => {
                return Err(core::Error::new(
                    core::ErrorKind::UnsupportedDecoder,
                    "unsupported decoder or inputs",
                ))
            }
        };
        let digest: Robj = if hash {
            #[cfg(npy)]
            let digest = core::canonical_sha256_version(
                &components,
                if matches!(decoder, "npy" | "hdf5") {
                    2
                } else {
                    1
                },
                &mut control,
            )?;
            #[cfg(not(npy))]
            let digest = core::canonical_sha256_with_control(&components, &mut control)?;
            hex(&digest).into()
        } else {
            NULL.into()
        };
        let converted = components
            .iter()
            .map(component_to_r)
            .collect::<core::Result<Vec<_>>>()?;
        Ok(list!(
            components = List::from_values(converted),
            canonical_digest = digest
        )
        .into())
    })())
}

#[extendr]
fn dm_npy_input_roles(options: &str) -> List {
    #[cfg(npy)]
    let result = core::NpyOptions::from_json_str(options)
        .map(|recipe| recipe.names().iter().map(String::as_str).collect_robj());
    #[cfg(not(npy))]
    let result = {
        let _ = options;
        Err(core::Error::new(
            core::ErrorKind::UnsupportedDecoder,
            "NumPy requires an updated native library",
        ))
    };
    envelope(result)
}

// Encode or hash supplied logical components for conformance and diagnostics.
#[extendr]
fn dm_canonical(components: List, hash: bool) -> List {
    envelope((|| {
        let components = components
            .values()
            .map(component_from_r)
            .collect::<core::Result<Vec<_>>>()?;
        if hash {
            Ok(hex(&core::canonical_sha256_with_control(
                &components,
                &mut checkpoint,
            )?)
            .into())
        } else {
            let mut bytes = Vec::new();
            core::write_canonical_with_control(&components, &mut bytes, &mut checkpoint)?;
            Ok(Raw::from_bytes(&bytes).into())
        }
    })())
}

// Remove a single HTTP gzip content coding.
#[extendr]
fn dm_http_gzip(bytes: Raw) -> List {
    envelope((|| {
        let mut output = Vec::new();
        core::decode_gzip_single_member(Cursor::new(bytes.as_slice()), &mut output)?;
        Ok(Raw::from_bytes(&output).into())
    })())
}

// Parse a decimal for the R client's rounding regression checks.
#[extendr]
fn dm_parse_binary64(value: &str) -> List {
    envelope(core::parse_binary64(value, true).map(Robj::from))
}

// Report whether this build includes the updated core decoder API.
#[extendr]
fn dm_supports_libsvm_v2() -> bool {
    cfg!(local_core_v2)
}

#[extendr]
fn dm_supports_libsvm_v3() -> bool {
    cfg!(local_core_v2)
}

#[extendr]
fn dm_supports_delimited_v4() -> bool {
    cfg!(delimited_v4)
}

// Report whether this build includes the multilabel decoder.
#[extendr]
fn dm_supports_libsvm_multilabel() -> bool {
    cfg!(local_core_v2)
}

// Report whether this build includes the SVMLight ranking decoder.
#[extendr]
fn dm_supports_svmlight_ranking() -> bool {
    cfg!(local_core_v2)
}

// Report whether the linked core exposes the dense text splits decoder.
#[extendr]
fn dm_supports_dense_text_splits() -> bool {
    cfg!(dense_text_splits)
}

// Report whether the linked core exposes the sparse label join decoder.
#[extendr]
fn dm_supports_sparse_label_join() -> bool {
    cfg!(sparse_label_join)
}

#[extendr]
fn dm_supports_zip_members() -> bool {
    cfg!(zip_members)
}

#[extendr]
fn dm_supports_tar_members() -> bool {
    cfg!(local_core_v2)
}

#[extendr]
fn dm_supports_xz_artifacts() -> bool {
    cfg!(xz_artifacts)
}

#[extendr]
fn dm_validate_hdf5_v1(options: &str) -> List {
    #[cfg(hdf5)]
    let result = core::Hdf5Options::from_json_str(options).map(|_| Robj::from(true));
    #[cfg(not(hdf5))]
    let result = {
        let _ = options;
        Err(core::Error::new(
            core::ErrorKind::UnsupportedDecoder,
            "HDF5 requires an updated native library",
        ))
    };
    envelope(result)
}

#[extendr]
fn dm_validate_xlsx_v1(options: &str) -> List {
    #[cfg(xlsx)]
    let result = core::XlsxOptions::from_json_str(options).map(|_| Robj::from(true));
    #[cfg(not(xlsx))]
    let result = {
        let _ = options;
        Err(core::Error::new(
            core::ErrorKind::UnsupportedDecoder,
            "XLSX requires an updated native library",
        ))
    };
    envelope(result)
}

#[extendr]
fn dm_validate_geo_table_v1(options: &str) -> List {
    #[cfg(geo_table)]
    let result = core::GeoTableOptions::from_json_str(options).map(|_| Robj::from(true));
    #[cfg(not(geo_table))]
    let result = {
        let _ = options;
        Err(core::Error::new(
            core::ErrorKind::UnsupportedDecoder,
            "GEO tables require an updated native library",
        ))
    };
    envelope(result)
}

#[extendr]
fn dm_validate_parquet_v1(options: &str) -> List {
    #[cfg(parquet)]
    let result = core::ParquetOptions::from_json_str(options).map(|_| Robj::from(true));
    #[cfg(not(parquet))]
    let result = {
        let _ = options;
        Err(core::Error::new(
            core::ErrorKind::UnsupportedDecoder,
            "Parquet requires an updated native library",
        ))
    };
    envelope(result)
}

#[extendr]
fn dm_validate_sparse_arff_v1(options: &str) -> List {
    #[cfg(sparse_arff)]
    let result = core::SparseArffOptions::from_json(options).map(|_| Robj::from(true));
    #[cfg(not(sparse_arff))]
    let result = {
        let _ = options;
        Err(core::Error::new(
            core::ErrorKind::UnsupportedDecoder,
            "sparse ARFF requires an updated native library",
        ))
    };
    envelope(result)
}

#[extendr]
fn dm_validate_rds_v1(options: &str) -> List {
    #[cfg(rds)]
    let result = core::RdsOptions::from_json_str(options).map(|_| Robj::from(true));
    #[cfg(not(rds))]
    let result = {
        let _ = options;
        Err(core::Error::new(
            core::ErrorKind::UnsupportedDecoder,
            "RDS requires an updated native library",
        ))
    };
    envelope(result)
}

#[extendr]
fn dm_validate_rdata_v1(options: &str) -> List {
    #[cfg(rdata)]
    let result = core::RDataOptions::from_json_str(options).map(|_| Robj::from(true));
    #[cfg(not(rdata))]
    let result = {
        let _ = options;
        Err(core::Error::new(
            core::ErrorKind::UnsupportedDecoder,
            "RData requires an updated native library",
        ))
    };
    envelope(result)
}

#[extendr]
fn dm_store_file_status(path: &str) -> String {
    match std::fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_file() => String::from("file"),
        Ok(metadata) if metadata.is_dir() => String::from("directory"),
        Ok(_) => String::from("unsupported file type"),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::from("missing"),
        Err(error) => format!("cannot inspect file: {error}"),
    }
}

extendr_module! {
    mod datamonger;
    fn dm_decode;
    fn dm_npy_input_roles;
    fn dm_validate_hdf5_v1;
    fn dm_validate_xlsx_v1;
    fn dm_validate_geo_table_v1;
    fn dm_validate_parquet_v1;
    fn dm_validate_sparse_arff_v1;
    fn dm_validate_rds_v1;
    fn dm_validate_rdata_v1;
    fn dm_supports_zip_members;
    fn dm_supports_tar_members;
    fn dm_supports_xz_artifacts;
    fn dm_supports_sparse_label_join;
    fn dm_supports_dense_text_splits;
    fn dm_supports_libsvm_v2;
    fn dm_supports_libsvm_v3;
    fn dm_supports_delimited_v4;
    fn dm_supports_libsvm_multilabel;
    fn dm_supports_svmlight_ranking;
    fn dm_canonical;
    fn dm_http_gzip;
    fn dm_parse_binary64;
    fn dm_store_file_status;
}
