mod numpy;
mod table;

use std::fs::{self, File};
use std::io::{self, BufWriter, Write};
use std::path::Path;

use datamonger_core::{Component, Shape, Values};
use serde::Serialize;
use serde_json::Value;

use crate::cli::ExportFormat;
use crate::decode::{self, Part};
use crate::error::{Error, Result};
use crate::registry::{Index, Selector, dataset_id};
use crate::retrieval::Retrieval;

#[derive(Serialize)]
pub(crate) struct FetchReport<'a> {
    destination: &'a Path,
    #[serde(flatten)]
    pub(crate) dataset: DatasetReport<'a>,
}

#[derive(Serialize)]
pub(crate) struct DatasetReport<'a> {
    schema_version: u32,
    pub(crate) dataset_id: String,
    registry: &'a Selector,
    verification: &'static str,
    canonical_form: u16,
    canonical_digest: String,
    tasks: &'a Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    directed: Option<bool>,
    parts: Vec<PartReport>,
}

#[derive(Serialize)]
struct PartReport {
    split: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    label_index_base: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    label_codes: Option<&'static str>,
    components: Vec<ComponentReport>,
}

#[derive(Serialize)]
struct ComponentReport {
    name: String,
    #[serde(rename = "type")]
    data_type: &'static str,
    shape: Vec<u64>,
    file: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    column: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    validity_file: Option<String>,
}

fn output_error(path: &Path, error: impl std::fmt::Display) -> Error {
    Error::new("output", format!("{}: {error}", path.display()))
}

pub(crate) fn check_destination(path: &Path) -> Result<()> {
    match path.symlink_metadata() {
        Ok(_) => Err(output_error(path, "output already exists")),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(output_error(path, error)),
    }
}

pub(crate) fn fetch<'a>(
    index: &'a Index,
    id: &str,
    destination: &'a Path,
    format: ExportFormat,
    retrieval: &Retrieval<'_>,
) -> Result<FetchReport<'a>> {
    let entry = index.resolve(id)?;
    let representation = &entry["representation"];
    decode::check_recipe(representation)?;
    let numpy = decode::uses_numpy(representation);
    let graph_tables: &[&str] = match entry["modality"].as_str() {
        Some("graph") => &["nodes", "edges"],
        Some("hypergraph") => &["nodes", "hyperedges", "incidences"],
        _ => &[],
    };
    if !graph_tables.is_empty() && format == ExportFormat::Csv {
        return Err(Error::new(
            "output",
            "graph and hypergraph exports require --format auto or parquet",
        ));
    }
    if graph_tables.is_empty()
        && format != ExportFormat::Auto
        && (numpy
            || representation["expect"]["components"]
                .as_array()
                .expect("validated components")
                .iter()
                .any(|component| component["kind"] != "vector"))
    {
        return Err(Error::new(
            "output",
            "explicit CSV and Parquet formats require a table dataset",
        ));
    }
    let decoded = decode::dataset(index, entry, retrieval)?;
    let directed = if graph_tables.is_empty() {
        None
    } else {
        let Values::Bool(values) = &decoded.components[0].values else {
            unreachable!("graph decoders emit directedness as the first component");
        };
        Some(values[0])
    };
    let parent = destination
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent).map_err(|error| output_error(parent, error))?;
    let staging = tempfile::Builder::new()
        .prefix(".datamonger-")
        .tempdir_in(parent)
        .map_err(|error| output_error(parent, error))?;

    let has_label_codes = decoded.parts.iter().any(|part| part.label_codes);
    let parts = decoded
        .parts
        .iter()
        .enumerate()
        .map(|(position, part)| {
            let components = &decoded.components[part.components.clone()];
            let path = part.split.as_deref().map(|split| match split {
                "train" | "test" | "validation" => split.to_owned(),
                _ => format!("split-{}", position + 1),
            });
            let components = if directed.is_some() {
                write_graph_tables(staging.path(), graph_tables, &components[1..])?
            } else if numpy {
                write_arrays(staging.path(), path.as_deref(), part, components)?
            } else {
                write_part(staging.path(), path.as_deref(), part, components, format)?
            };
            Ok(PartReport {
                split: part.split.clone(),
                label_index_base: part.label_index_base,
                label_codes: (has_label_codes && part.split.is_some()).then_some("label_codes"),
                components,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let dataset = DatasetReport {
        schema_version: 1,
        dataset_id: dataset_id(entry),
        registry: &index.selector,
        verification: "decoded",
        canonical_form: decoded.canonical_form,
        canonical_digest: decoded.digest,
        tasks: &entry["tasks"],
        directed,
        parts,
    };
    let metadata = staging.path().join("dataset.json");
    let mut file =
        BufWriter::new(File::create(&metadata).map_err(|error| output_error(&metadata, error))?);
    serde_json::to_writer_pretty(&mut file, &dataset)
        .map_err(|error| output_error(&metadata, error))?;
    writeln!(file)
        .and_then(|()| file.flush())
        .map_err(|error| output_error(&metadata, error))?;
    drop(file);
    publish(staging.path(), destination).map_err(|error| output_error(destination, error))?;
    Ok(FetchReport {
        destination,
        dataset,
    })
}

fn write_graph_tables(
    root: &Path,
    roles: &[&str],
    components: &[Component],
) -> Result<Vec<ComponentReport>> {
    let mut reports = Vec::with_capacity(components.len());
    for role in roles {
        let prefix = format!("{role}/");
        let columns: Vec<_> = components
            .iter()
            .filter_map(|component| Some((component.name.strip_prefix(&prefix)?, component)))
            .collect();
        let rows = columns[0].1.values.len();
        let file = format!("{role}.parquet");
        write_parquet(&root.join(&file), &columns, rows)?;
        reports.extend(
            columns
                .into_iter()
                .map(|(column, component)| ComponentReport {
                    name: component.name.clone(),
                    data_type: decode::data_type(component.values.data_type()),
                    shape: vec![rows as u64],
                    file: file.clone(),
                    column: Some(column.to_owned()),
                    validity_file: None,
                }),
        );
    }
    Ok(reports)
}

fn write_parquet(path: &Path, columns: &[(&str, &Component)], rows: usize) -> Result<()> {
    let file = File::create(path).map_err(|error| output_error(path, error))?;
    table::write_parquet(file, columns, rows).map_err(|error| output_error(path, error))
}

fn publish(staging: &Path, destination: &Path) -> io::Result<()> {
    // Claim the destination exclusively. The manifest marks a complete export.
    fs::create_dir(destination)?;
    let mut published = Vec::new();
    let result = (|| {
        for entry in fs::read_dir(staging)? {
            let entry = entry?;
            if entry.file_name() == "dataset.json" {
                continue;
            }
            let target = destination.join(entry.file_name());
            let directory = entry.file_type()?.is_dir();
            fs::rename(entry.path(), &target)?;
            published.push((target, directory));
        }
        fs::rename(
            staging.join("dataset.json"),
            destination.join("dataset.json"),
        )
    })();
    if result.is_err() {
        for (path, directory) in published {
            if directory {
                let _ = fs::remove_dir_all(path);
            } else {
                let _ = fs::remove_file(path);
            }
        }
        let _ = fs::remove_dir(destination);
    }
    result
}

fn write_part(
    root: &Path,
    directory: Option<&str>,
    part: &Part,
    components: &[Component],
    format: ExportFormat,
) -> Result<Vec<ComponentReport>> {
    let file_path = |name: &str| match directory {
        Some(dir) => format!("{dir}/{name}"),
        None => name.to_owned(),
    };
    if let Some(directory) = directory {
        let path = root.join(directory);
        fs::create_dir(&path).map_err(|error| output_error(&path, error))?;
    }
    let sparse = components
        .iter()
        .any(|component| matches!(component.shape, Shape::Sparse { .. }));
    let table_file = file_path(match (part.label_codes, sparse, format) {
        (true, _, _) => "label-codes.parquet",
        (_, true, _) => "response.parquet",
        (_, _, ExportFormat::Csv) => "data.csv",
        _ => "data.parquet",
    });
    let names: Vec<_> = components
        .iter()
        .map(|component| part.local_name(&component.name))
        .collect();
    let mut vectors = Vec::new();
    let mut files = Vec::new();
    for (position, (component, name)) in components.iter().zip(&names).enumerate() {
        let (file, column, shape) = match &component.shape {
            Shape::Vector => {
                vectors.push((name.as_ref(), component));
                (
                    table_file.clone(),
                    Some(name.to_string()),
                    vec![component.values.len() as u64],
                )
            }
            Shape::Sparse { rows, columns, .. } => {
                let basename = match name.as_ref() {
                    "features" => "features.mtx".to_owned(),
                    "response" => "response.mtx".to_owned(),
                    _ => format!("matrix-{}.mtx", position + 1),
                };
                let relative = file_path(&basename);
                let path = root.join(&relative);
                write_matrix_market(&path, component)
                    .map_err(|error| output_error(&path, error))?;
                (relative, None, vec![*rows, *columns])
            }
            _ => return Err(decode::unsupported("unsupported export component shape")),
        };
        files.push(ComponentReport {
            name: component.name.clone(),
            data_type: decode::data_type(component.values.data_type()),
            shape,
            file,
            column,
            validity_file: None,
        });
    }
    if let Some((_, first)) = vectors.first() {
        let rows = first.values.len();
        if vectors.iter().any(|(_, component)| component.values.len() != rows)
            || components.iter().any(|component| matches!(component.shape, Shape::Sparse { rows: count, .. } if count != rows as u64))
        {
            return Err(Error::new("decoded-integrity", "table columns or sparse response rows do not align"));
        }
        let path = root.join(table_file);
        if format == ExportFormat::Csv {
            table::write_csv(&path, &vectors, rows).map_err(|error| output_error(&path, error))?;
        } else {
            write_parquet(&path, &vectors, rows)?;
        }
    }
    Ok(files)
}

fn write_arrays(
    root: &Path,
    directory: Option<&str>,
    part: &Part,
    components: &[Component],
) -> Result<Vec<ComponentReport>> {
    if let Some(directory) = directory {
        let path = root.join(directory);
        fs::create_dir(&path).map_err(|error| output_error(&path, error))?;
    }
    components
        .iter()
        .enumerate()
        .map(|(position, component)| {
            let basename = match part.local_name(&component.name).as_ref() {
                "features" => "features".to_owned(),
                "response" => "response".to_owned(),
                _ => format!("array-{}", position + 1),
            };
            write_array_component(root, directory, &basename, component)
        })
        .collect()
}

fn write_array_component(
    root: &Path,
    directory: Option<&str>,
    basename: &str,
    component: &Component,
) -> Result<ComponentReport> {
    let shape = match &component.shape {
        Shape::Vector => vec![component.values.len() as u64],
        Shape::Dense { rows, columns } => vec![*rows, *columns],
        Shape::Array(shape) => shape.clone(),
        Shape::Sparse { .. } => return Err(decode::unsupported("expected a dense array")),
    };
    let prefix = match directory {
        Some(directory) => format!("{directory}/{basename}"),
        None => basename.to_owned(),
    };
    let file = format!("{prefix}.npy");
    let path = root.join(&file);
    numpy::write_array(&path, &shape, &component.values)
        .map_err(|error| output_error(&path, error))?;
    let validity_file = if component.valid.iter().all(|&valid| valid) {
        None
    } else {
        let file = format!("{prefix}.valid.npy");
        let path = root.join(&file);
        numpy::write_validity(&path, &shape, &component.valid)
            .map_err(|error| output_error(&path, error))?;
        Some(file)
    };
    Ok(ComponentReport {
        name: component.name.clone(),
        data_type: decode::data_type(component.values.data_type()),
        shape,
        file,
        column: None,
        validity_file,
    })
}

fn write_matrix_market(path: &Path, component: &Component) -> io::Result<()> {
    let Shape::Sparse {
        rows,
        columns,
        row_offsets,
        column_indices,
    } = &component.shape
    else {
        unreachable!("only sparse matrices are exported as Matrix Market");
    };
    let Values::Float64(values) = &component.values else {
        unreachable!("canonical form 1 requires float64 sparse values");
    };
    let mut writer = BufWriter::new(File::create(path)?);
    writeln!(writer, "%%MatrixMarket matrix coordinate real general")?;
    writeln!(writer, "{rows} {columns} {}", values.len())?;
    for (row, offsets) in row_offsets.windows(2).enumerate() {
        let range = offsets[0] as usize..offsets[1] as usize;
        for (column, value) in column_indices[range.clone()].iter().zip(&values[range]) {
            writeln!(writer, "{} {} {:e}", row + 1, column + 1, value)?;
        }
    }
    writer.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numpy_array_writes_validity_in_the_same_axis_order() {
        use datamonger_core::decode_npy_v1;
        use serde_json::json;

        let root = tempfile::tempdir().unwrap();
        let component = Component {
            name: "matrix".into(),
            shape: Shape::Dense {
                rows: 2,
                columns: 3,
            },
            values: Values::Int64(vec![1, 0, 3, 10, 20, 0]),
            valid: vec![true, false, true, true, true, false],
        };
        let report = write_array_component(root.path(), None, "array-1", &component).unwrap();
        assert_eq!(serde_json::to_value(&report.shape).unwrap(), json!([2, 3]));
        let read = |path: &str| {
            decode_npy_v1(
                File::open(root.path().join(path)).unwrap(),
                component.name.clone(),
                &mut || Ok(()),
            )
            .unwrap()
        };
        let mut values = read(&report.file);
        let validity = read(report.validity_file.as_deref().unwrap());
        assert_eq!(validity.shape, component.shape);
        let Values::Bool(valid) = validity.values else {
            panic!("expected boolean validity array")
        };
        values.valid = valid;
        assert_eq!(values, component);
    }

    #[test]
    fn publish_claims_destination_and_rolls_back_on_missing_manifest() {
        let root = tempfile::tempdir().unwrap();
        let staging = root.path().join("staging");
        let target = root.path().join("target");
        fs::create_dir(&staging).unwrap();
        fs::write(staging.join("data.parquet"), b"fixture").unwrap();

        fs::create_dir(&target).unwrap();
        fs::write(target.join("keep"), b"original").unwrap();
        assert_eq!(
            publish(&staging, &target).unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
        assert_eq!(fs::read(target.join("keep")).unwrap(), b"original");
        fs::remove_dir_all(&target).unwrap();

        assert_eq!(
            publish(&staging, &target).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
        assert!(!target.exists());
    }
}
