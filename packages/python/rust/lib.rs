//! Private Python conversions around the language-independent decoder.

use std::fs::File;
use std::path::PathBuf;

use datamonger_core as core;
use numpy::{IntoPyArray, PyReadonlyArray1, PyUntypedArrayMethods};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::{PyBytes, PyTuple};

pyo3::import_exception!(datamonger._errors, DecodeError);
pyo3::import_exception!(datamonger._errors, UnsupportedDecoderError);

fn decode_error(error: core::Error) -> PyErr {
    match error.kind {
        core::ErrorKind::UnsupportedDecoder => UnsupportedDecoderError::new_err(error.to_string()),
        _ => DecodeError::new_err(error.to_string()),
    }
}

fn data_type(value: &str) -> PyResult<core::DataType> {
    match value {
        "float64" => Ok(core::DataType::Float64),
        "int64" => Ok(core::DataType::Int64),
        "string" => Ok(core::DataType::String),
        "bool" => Ok(core::DataType::Bool),
        _ => Err(PyValueError::new_err("unsupported logical type")),
    }
}

fn compression(value: &str) -> core::Result<core::Compression> {
    match value {
        "none" => Ok(core::Compression::None),
        "gzip" => Ok(core::Compression::Gzip),
        "bzip2" => Ok(core::Compression::Bzip2),
        "xz" => Ok(core::Compression::Xz),
        _ => Err(core::Error::new(
            core::ErrorKind::UnsupportedDecoder,
            format!("unsupported compression: {value:?}"),
        )),
    }
}

fn reader(
    path: PathBuf,
    coding: &str,
    control: &mut dyn core::Control,
) -> core::Result<Box<dyn std::io::BufRead>> {
    if let Some(member) = coding.strip_prefix("zip:") {
        return core::zip_member_reader(File::open(path)?, member);
    }
    if let Some((archive, member)) = coding.split_once(':') {
        let compression = match archive {
            "tar.xz" => core::Compression::Xz,
            "tar.bz2" => core::Compression::Bzip2,
            _ => {
                return Err(core::Error::new(
                    core::ErrorKind::UnsupportedDecoder,
                    "unsupported archive compression",
                ))
            }
        };
        return core::tar_member_reader(
            core::artifact_reader(File::open(path)?, compression),
            member,
            control,
        );
    }
    let compression = compression(coding)?;
    Ok(core::artifact_reader_with_options(
        File::open(path)?,
        compression,
        core::ArtifactReaderOptions {
            gzip_zero_padding: true,
            bzip2_trailing_data: true,
        },
    ))
}

fn artifact_error(error: core::Error, compression: &str) -> core::Error {
    if error.kind == core::ErrorKind::Io {
        let operation = if compression == "none" {
            "read".to_owned()
        } else {
            format!("decompress {compression}")
        };
        core::Error::new(error.kind, format!("cannot {operation} artifact: {error}"))
    } else {
        error
    }
}

// Store the original Python exception so cancellation preserves custom signal
// handlers as well as KeyboardInterrupt across the core's portable error type.
fn run<T: Send>(
    py: Python<'_>,
    operation: impl FnOnce(&mut dyn core::Control) -> core::Result<T> + Send,
) -> PyResult<T> {
    let mut interrupted = None;
    let result = py.detach(|| {
        operation(&mut || {
            Python::attach(|py| {
                py.check_signals().map_err(|error| {
                    interrupted = Some(error);
                    core::Error::new(core::ErrorKind::Interrupted, "interrupted")
                })
            })
        })
    });
    if let Some(error) = interrupted {
        return Err(error);
    }
    result.map_err(decode_error)
}

fn to_python(py: Python<'_>, components: Vec<core::Component>) -> PyResult<Vec<Py<PyAny>>> {
    let models = py.import("datamonger._models")?;
    components
        .into_iter()
        .map(|component| {
            let logical_type = match component.values.data_type() {
                core::DataType::Float64 => "float64",
                core::DataType::Int64 => "int64",
                core::DataType::String => "string",
                core::DataType::Bool => "bool",
                core::DataType::UInt8 => "uint8",
            };
            let values = match component.values {
                core::Values::Float64(v) => v.into_pyarray(py).into_any(),
                core::Values::Int64(v) => v.into_pyarray(py).into_any(),
                core::Values::Bool(v) => v.into_pyarray(py).into_any(),
                core::Values::UInt8(v) => v.into_pyarray(py).into_any(),
                core::Values::String(v) => PyTuple::new(py, v)?.into_any(),
            };
            let result = match component.shape {
                core::Shape::Vector => models.getattr("LogicalComponent")?.call1((
                    component.name,
                    logical_type,
                    values,
                    component.valid.into_pyarray(py),
                ))?,
                core::Shape::Sparse {
                    rows,
                    columns,
                    row_offsets,
                    column_indices,
                } => {
                    let signed = |values: Vec<u64>| -> PyResult<Vec<i64>> {
                        values
                            .into_iter()
                            .map(|v| {
                                i64::try_from(v)
                                    .map_err(|_| DecodeError::new_err("index exceeds int64"))
                            })
                            .collect()
                    };
                    models.getattr("LogicalSparseMatrix")?.call1((
                        component.name,
                        rows,
                        columns,
                        signed(row_offsets)?.into_pyarray(py),
                        signed(column_indices)?.into_pyarray(py),
                        values,
                    ))?
                }
                core::Shape::Array(shape) => models.getattr("LogicalDenseArray")?.call1((
                    component.name,
                    logical_type,
                    PyTuple::new(py, shape)?,
                    values,
                    component.valid.into_pyarray(py),
                ))?,
                core::Shape::Dense { rows, columns } => {
                    models.getattr("LogicalDenseMatrix")?.call1((
                        component.name,
                        logical_type,
                        rows,
                        columns,
                        values,
                        component.valid.into_pyarray(py),
                    ))?
                }
            };
            Ok(result.unbind())
        })
        .collect()
}

#[pyfunction]
fn npy_input_roles(options: &str) -> PyResult<Vec<String>> {
    core::NpyOptions::from_json_str(options)
        .map(|options| options.names().to_vec())
        .map_err(decode_error)
}

type DecodedWithDigest = (Vec<Py<PyAny>>, Option<String>);

#[pyfunction]
fn decode_npy_v1(
    py: Python<'_>,
    paths: Vec<PathBuf>,
    compressions: Vec<String>,
    options: &str,
    compute_digest: bool,
) -> PyResult<DecodedWithDigest> {
    let roles = npy_input_roles(options)?;
    if paths.len() != roles.len() || compressions.len() != roles.len() {
        return Err(UnsupportedDecoderError::new_err("invalid NumPy inputs"));
    }
    let components = run(py, |control| {
        roles
            .into_iter()
            .zip(paths)
            .zip(compressions)
            .map(|((name, path), compression)| {
                core::decode_npy_v1(reader(path, &compression, control)?, name, &mut || {
                    control.checkpoint()
                })
            })
            .collect::<core::Result<Vec<_>>>()
    })?;
    to_python_arrays(py, components, compute_digest)
}

#[pyfunction]
fn validate_hdf5_options(options: &str) -> PyResult<()> {
    core::Hdf5Options::from_json_str(options)
        .map(|_| ())
        .map_err(decode_error)
}

#[pyfunction]
fn decode_hdf5_v1(
    py: Python<'_>,
    path: PathBuf,
    options: &str,
    compute_digest: bool,
) -> PyResult<DecodedWithDigest> {
    let options = core::Hdf5Options::from_json_str(options).map_err(decode_error)?;
    let components = run(py, |control| {
        core::decode_hdf5_v1(path, &options, &mut || control.checkpoint())
    })?;
    to_python_arrays(py, components, compute_digest)
}

fn to_python_arrays(
    py: Python<'_>,
    components: Vec<core::Component>,
    compute_digest: bool,
) -> PyResult<DecodedWithDigest> {
    let digest = compute_digest
        .then(|| hash_version(py, &components, 2))
        .transpose()?;
    Ok((to_python(py, components)?, digest))
}

#[pyfunction]
fn validate_xlsx_options(options: &str) -> PyResult<()> {
    core::XlsxOptions::from_json_str(options)
        .map(|_| ())
        .map_err(decode_error)
}

#[pyfunction]
fn decode_xlsx_v1(py: Python<'_>, path: PathBuf, options: &str) -> PyResult<Vec<Py<PyAny>>> {
    let options = core::XlsxOptions::from_json_str(options).map_err(decode_error)?;
    let components = run(py, |control| {
        core::decode_xlsx_v1(File::open(path)?, &options, control)
    })?;
    to_python(py, components)
}

#[pyfunction]
fn validate_geo_table_options(options: &str) -> PyResult<()> {
    core::GeoTableOptions::from_json_str(options)
        .map(|_| ())
        .map_err(decode_error)
}

#[pyfunction]
fn decode_geo_table_v1(
    py: Python<'_>,
    path: PathBuf,
    compression: &str,
    options: &str,
) -> PyResult<Vec<Py<PyAny>>> {
    let options = core::GeoTableOptions::from_json_str(options).map_err(decode_error)?;
    let components = run(py, |control| {
        reader(path, compression, control)
            .and_then(|reader| {
                core::decode_geo_table_v1(reader, &options, &mut || control.checkpoint())
            })
            .map_err(|error| artifact_error(error, compression))
    })?;
    to_python(py, components)
}

#[pyfunction]
fn validate_parquet_options(options: &str) -> PyResult<()> {
    core::ParquetOptions::from_json_str(options)
        .map(|_| ())
        .map_err(decode_error)
}

#[pyfunction]
fn decode_parquet_v1(py: Python<'_>, path: PathBuf, options: &str) -> PyResult<Vec<Py<PyAny>>> {
    let options = core::ParquetOptions::from_json_str(options).map_err(decode_error)?;
    let components = run(py, |control| {
        core::decode_parquet_v1(File::open(path)?, &options, control)
    })?;
    to_python(py, components)
}

#[pyfunction]
fn validate_rds_options(options: &str) -> PyResult<()> {
    core::RdsOptions::from_json_str(options)
        .map(|_| ())
        .map_err(decode_error)
}

#[pyfunction]
fn decode_rds_v1(
    py: Python<'_>,
    path: PathBuf,
    compression: &str,
    options: &str,
) -> PyResult<Vec<Py<PyAny>>> {
    let options = core::RdsOptions::from_json_str(options).map_err(decode_error)?;
    let components = run(py, |control| {
        core::decode_rds_v1(reader(path, compression, control)?, &options, control)
    })?;
    to_python(py, components)
}

#[pyfunction]
fn validate_rdata_options(options: &str) -> PyResult<()> {
    core::RDataOptions::from_json_str(options)
        .map(|_| ())
        .map_err(decode_error)
}

#[pyfunction]
fn decode_rdata_v1(
    py: Python<'_>,
    path: PathBuf,
    compression: &str,
    options: &str,
) -> PyResult<Vec<Py<PyAny>>> {
    let options = core::RDataOptions::from_json_str(options).map_err(decode_error)?;
    let components = run(py, |control| {
        core::decode_rdata_v1(reader(path, compression, control)?, &options, control)
    })?;
    to_python(py, components)
}

#[pyfunction]
#[pyo3(signature = (path, columns, missing_values, delimiter, compression, layout, literal_tabs=false))]
#[allow(clippy::too_many_arguments)]
fn decode_delimited(
    py: Python<'_>,
    path: PathBuf,
    columns: Vec<(String, String)>,
    missing_values: Vec<String>,
    delimiter: &str,
    compression: &str,
    layout: (bool, u32),
    literal_tabs: bool,
) -> PyResult<Vec<Py<PyAny>>> {
    let options = core::DelimitedOptions {
        columns: columns
            .into_iter()
            .map(|(name, kind)| {
                Ok(core::Column {
                    name,
                    data_type: data_type(&kind)?,
                })
            })
            .collect::<PyResult<_>>()?,
        delimiter: match delimiter {
            "," => b',',
            ";" => b';',
            "\t" => b'\t',
            _ => return Err(UnsupportedDecoderError::new_err("unsupported delimiter")),
        },
        missing_values,
    };
    let (header, skip_lines) = layout;
    let layout = core::DelimitedLayout { header, skip_lines };
    let components = run(py, |control| {
        reader(path, compression, control)
            .and_then(|reader| {
                let mut checkpoint = || control.checkpoint();
                let compatibility = core::DecodeOptions::default();
                if literal_tabs {
                    core::decode_literal_tsv_with_control(
                        reader,
                        &options,
                        layout,
                        compatibility,
                        &mut checkpoint,
                    )
                } else {
                    core::decode_delimited_with_layout_and_control(
                        reader,
                        &options,
                        layout,
                        compatibility,
                        &mut checkpoint,
                    )
                }
            })
            .map_err(|error| artifact_error(error, compression))
    })?;
    to_python(py, components)
}

#[pyfunction]
fn validate_sparse_arff_options(options: &str) -> PyResult<()> {
    core::SparseArffOptions::from_json(options)
        .map(|_| ())
        .map_err(decode_error)
}

#[pyfunction]
fn decode_sparse_arff_v1(
    py: Python<'_>,
    path: PathBuf,
    compression: &str,
    options: &str,
    compute_digest: bool,
) -> PyResult<(Vec<Py<PyAny>>, Option<String>)> {
    let options = core::SparseArffOptions::from_json(options).map_err(decode_error)?;
    let components = run(py, |control| {
        reader(path, compression, control)
            .and_then(|reader| {
                core::decode_sparse_arff_v1(reader, &options, &mut || control.checkpoint())
            })
            .map_err(|error| artifact_error(error, compression))
    })?;
    let digest = compute_digest
        .then(|| hash_components(py, &components))
        .transpose()?;
    Ok((to_python(py, components)?, digest))
}

#[pyfunction(signature = (train, test, recipe, decoder_version, compute_digest))]
fn decode_libsvm(
    py: Python<'_>,
    train: (PathBuf, String),
    test: Option<(PathBuf, String)>,
    recipe: (u64, &str, String, bool),
    decoder_version: u32,
    compute_digest: bool,
) -> PyResult<(Vec<Py<PyAny>>, Option<String>)> {
    let (feature_count, label_type, target_name, sector) = recipe;
    if sector && decoder_version != 3 {
        return Err(UnsupportedDecoderError::new_err(
            "Sector layout requires LIBSVM v3",
        ));
    }
    let options = core::LibsvmOptions {
        feature_count,
        label_type: match label_type {
            "int64" => core::LabelType::Int64,
            "float64" => core::LabelType::Float64,
            _ => return Err(UnsupportedDecoderError::new_err("unsupported label_type")),
        },
        target_name,
    };
    let decode = |(path, coding): (PathBuf, String)| {
        let compression = coding.as_str();
        run(py, |control| {
            reader(path, compression, control)
                .and_then(|reader| {
                    if sector {
                        core::decode_sector(
                            reader,
                            &options,
                            core::DecodeOptions::default(),
                            &mut || control.checkpoint(),
                        )
                    } else {
                        core::decode_libsvm_version_with_control(
                            reader,
                            &options,
                            decoder_version,
                            &mut || control.checkpoint(),
                        )
                    }
                })
                .map_err(|error| artifact_error(error, &coding))
        })
    };
    let mut components = decode(train)?;
    if let Some(test) = test {
        let mut test = decode(test)?;
        for (prefix, split) in [("train", &mut components), ("test", &mut test)] {
            for component in split {
                component.name = format!("{prefix}_{}", component.name);
            }
        }
        components.extend(test);
    }
    // Hash before transferring ownership of the arrays to Python.
    let digest = compute_digest
        .then(|| hash_components(py, &components))
        .transpose()?;
    Ok((to_python(py, components)?, digest))
}

#[pyfunction]
fn decode_libsvm_multilabel(
    py: Python<'_>,
    path: PathBuf,
    coding: &str,
    recipe: (u64, u64, u64, String),
    compute_digest: bool,
) -> PyResult<(Vec<Py<PyAny>>, Option<String>)> {
    let (feature_count, label_count, label_index_base, target_name) = recipe;
    let options = core::LibsvmMultilabelOptions {
        feature_count,
        label_count,
        label_index_base,
        target_name,
    };
    let components = run(py, |control| {
        reader(path, coding, control)
            .and_then(|reader| {
                core::decode_libsvm_multilabel_with_control(reader, &options, &mut || {
                    control.checkpoint()
                })
            })
            .map_err(|error| artifact_error(error, coding))
    })?;
    let digest = compute_digest
        .then(|| hash_components(py, &components))
        .transpose()?;
    Ok((to_python(py, components)?, digest))
}

#[pyfunction]
fn decode_dense_text_splits(
    py: Python<'_>,
    inputs: Vec<(PathBuf, String)>,
    options: &str,
) -> PyResult<Vec<Py<PyAny>>> {
    let components = run(py, |control| {
        let options = core::DenseTextOptions::from_json(options)?;
        let readers = inputs
            .into_iter()
            .map(|(path, coding)| reader(path, &coding, control))
            .collect::<core::Result<_>>()?;
        core::decode_dense_text_splits(readers, &options, &mut || control.checkpoint())
    })?;
    to_python(py, components)
}

#[pyfunction]
fn decode_sparse_label_join(
    py: Python<'_>,
    inputs: Vec<(PathBuf, String)>,
    train_shards: usize,
    feature_count: u64,
    label_count: u64,
) -> PyResult<Vec<Py<PyAny>>> {
    let components = run(py, |control| {
        let readers = inputs
            .into_iter()
            .map(|(path, coding)| reader(path, &coding, control))
            .collect::<core::Result<_>>()?;
        core::decode_sparse_label_join(
            readers,
            train_shards,
            feature_count,
            label_count,
            &mut || control.checkpoint(),
        )
    })?;
    to_python(py, components)
}

#[pyfunction]
fn decode_svmlight_ranking(
    py: Python<'_>,
    path: PathBuf,
    coding: &str,
    recipe: (u64, u64, String, String),
    compute_digest: bool,
) -> PyResult<(Vec<Py<PyAny>>, Option<String>)> {
    let (feature_count, index_base, label_type, target_name) = recipe;
    let options = core::LibsvmOptions {
        feature_count,
        label_type: match label_type.as_str() {
            "int64" => core::LabelType::Int64,
            "float64" => core::LabelType::Float64,
            _ => return Err(UnsupportedDecoderError::new_err("unsupported label_type")),
        },
        target_name,
    };
    let components = run(py, |control| {
        reader(path, coding, control)
            .and_then(|reader| {
                core::decode_svmlight_ranking_with_control(
                    reader,
                    &options,
                    index_base,
                    &mut || control.checkpoint(),
                )
            })
            .map_err(|error| artifact_error(error, coding))
    })?;
    let digest = compute_digest
        .then(|| hash_components(py, &components))
        .transpose()?;
    Ok((to_python(py, components)?, digest))
}

fn array<T: numpy::Element + Copy>(value: &Bound<'_, PyAny>) -> PyResult<Vec<T>> {
    let array = value.extract::<PyReadonlyArray1<'_, T>>()?;
    // NumPy may use an unaligned sentinel pointer for an empty allocation.
    if array.is_empty() {
        return Ok(Vec::new());
    }
    // Iterate in logical order so sliced and noncontiguous arrays stay valid.
    Ok(array.as_array().iter().copied().collect())
}

fn from_python(components: &Bound<'_, PyAny>) -> PyResult<Vec<core::Component>> {
    let models = components.py().import("datamonger._models")?;
    let sparse = models.getattr("LogicalSparseMatrix")?;
    let dense = models.getattr("LogicalDenseMatrix")?;
    let dense_array = models.getattr("LogicalDenseArray")?;
    components
        .try_iter()?
        .map(|component| {
            let component = component?;
            let name = component
                .getattr("name")?
                .extract::<String>()
                .map_err(|_| PyValueError::new_err("component name is not valid UTF-8"))?;
            if name.is_empty() {
                return Err(PyValueError::new_err("component names must not be empty"));
            }
            let raw_values = component.getattr("values")?;
            let is_sparse = component.is_instance(&sparse)?;
            let valid: Vec<bool> = if is_sparse {
                Vec::new()
            } else {
                array(&component.getattr("valid")?)?
            };
            let kind = component.getattr("logical_type")?.extract::<String>()?;
            let value_type = if kind == "uint8" {
                core::DataType::UInt8
            } else {
                data_type(&kind)?
            };
            let values = match value_type {
                core::DataType::UInt8 => core::Values::UInt8(array(&raw_values)?),
                core::DataType::Float64 => core::Values::Float64(array(&raw_values)?),
                core::DataType::Int64 => core::Values::Int64(array(&raw_values)?),
                core::DataType::Bool => core::Values::Bool(array(&raw_values)?),
                core::DataType::String => core::Values::String(
                    raw_values
                        .try_iter()?
                        .enumerate()
                        .map(|(index, value)| {
                            if !valid.get(index).copied().unwrap_or(false) {
                                Ok(String::new())
                            } else {
                                value?.extract::<String>().map_err(|_| {
                                    PyValueError::new_err("logical string is not valid UTF-8")
                                })
                            }
                        })
                        .collect::<PyResult<_>>()?,
                ),
            };
            let dimension = |field| -> PyResult<u64> {
                let value = component.getattr(field)?;
                if value.is_instance_of::<pyo3::types::PyBool>() {
                    return Err(PyValueError::new_err("dimension must be an integer"));
                }
                value
                    .extract()
                    .map_err(|_| PyValueError::new_err("dimension exceeds uint64 framing"))
            };
            let shape = if is_sparse {
                let unsigned = |field| -> PyResult<Vec<u64>> {
                    array::<i64>(&component.getattr(field)?)?
                        .into_iter()
                        .map(|v| {
                            u64::try_from(v).map_err(|_| {
                                PyValueError::new_err("negative sparse index or offset")
                            })
                        })
                        .collect()
                };
                core::Shape::Sparse {
                    rows: dimension("rows")?,
                    columns: dimension("columns")?,
                    row_offsets: unsigned("row_offsets")?,
                    column_indices: unsigned("column_indices")?,
                }
            } else if component.is_instance(&dense_array)? {
                core::Shape::Array(component.getattr("shape")?.extract()?)
            } else if component.is_instance(&dense)? {
                core::Shape::Dense {
                    rows: dimension("rows")?,
                    columns: dimension("columns")?,
                }
            } else {
                core::Shape::Vector
            };
            Ok(core::Component {
                name,
                shape,
                values,
                valid,
            })
        })
        .collect()
}

#[pyfunction(signature = (components, version=1))]
fn canonical_bytes<'py>(
    py: Python<'py>,
    components: &Bound<'_, PyAny>,
    version: u16,
) -> PyResult<Bound<'py, PyBytes>> {
    let components = from_python(components)?;
    let mut bytes = Vec::new();
    // Canonical component errors have always been ValueError in the private
    // encoder; public fetch integrity failures are classified by Python.
    run(py, |control| {
        core::write_canonical_version(&components, version, &mut bytes, &mut || {
            control.checkpoint()
        })
    })
    .map_err(canonical_error)?;
    Ok(PyBytes::new(py, &bytes))
}

fn canonical_error(error: PyErr) -> PyErr {
    Python::attach(|py| {
        if error.is_instance_of::<DecodeError>(py) {
            PyValueError::new_err(error.to_string())
        } else {
            error
        }
    })
}

#[pyfunction(signature = (components, version=1))]
fn canonical_sha256(
    py: Python<'_>,
    components: &Bound<'_, PyAny>,
    version: u16,
) -> PyResult<String> {
    hash_version(py, &from_python(components)?, version)
}

fn hash_components(py: Python<'_>, components: &[core::Component]) -> PyResult<String> {
    hash_version(py, components, 1)
}

fn hash_version(py: Python<'_>, components: &[core::Component], version: u16) -> PyResult<String> {
    let digest = run(py, |control| {
        core::canonical_sha256_version(components, version, &mut || control.checkpoint())
    })
    .map_err(canonical_error)?;
    Ok(digest.iter().map(|b| format!("{b:02x}")).collect())
}

#[pyfunction]
fn assemble_graph(
    py: Python<'_>,
    directed: bool,
    nodes: &Bound<'_, PyAny>,
    edges: &Bound<'_, PyAny>,
) -> PyResult<Vec<Py<PyAny>>> {
    let nodes = from_python(nodes)?;
    let edges = from_python(edges)?;
    let components = run(py, |_| core::assemble_graph(directed, nodes, edges))?;
    to_python(py, components)
}

type HifTable = (Vec<(String, String)>, bool);
type HifRecipe = (bool, String, String, HifTable, HifTable, HifTable);

fn graph_columns((attributes, weight): HifTable) -> PyResult<core::HifColumns> {
    Ok(core::HifColumns {
        attributes: attributes
            .into_iter()
            .map(|(name, kind)| Ok((name, data_type(&kind)?)))
            .collect::<PyResult<_>>()?,
        weight,
    })
}

#[pyfunction]
fn decode_hif(
    py: Python<'_>,
    path: PathBuf,
    compression: &str,
    recipe: HifRecipe,
) -> PyResult<Vec<Py<PyAny>>> {
    let (directed, node_id, edge_id, nodes, hyperedges, incidences) = recipe;
    let options = core::HifOptions {
        directed,
        node_id: data_type(&node_id)?,
        edge_id: data_type(&edge_id)?,
        nodes: graph_columns(nodes)?,
        hyperedges: graph_columns(hyperedges)?,
        incidences: graph_columns(incidences)?,
    };
    let components = run(py, |control| {
        reader(path, compression, control)
            .and_then(|reader| core::decode_hif(reader, &options))
            .map_err(|error| artifact_error(error, compression))
    })?;
    to_python(py, components)
}

#[pyfunction]
fn decode_ahorn_v1(
    py: Python<'_>,
    path: PathBuf,
    compression: &str,
    node_id: &str,
    nodes: HifTable,
    hyperedges: HifTable,
) -> PyResult<Vec<Py<PyAny>>> {
    let node_id = data_type(node_id)?;
    let nodes = graph_columns(nodes)?;
    let hyperedges = graph_columns(hyperedges)?;
    let components = run(py, |control| {
        reader(path, compression, control)
            .and_then(|reader| {
                core::decode_ahorn_v1(reader, node_id, &nodes, &hyperedges, &mut || {
                    control.checkpoint()
                })
            })
            .map_err(|error| artifact_error(error, compression))
    })?;
    to_python(py, components)
}

#[pyfunction]
fn validate_zip_member(py: Python<'_>, path: PathBuf, member: &str) -> PyResult<()> {
    validate_artifact_stream(py, path, &format!("zip:{member}"))
}

#[pyfunction]
fn validate_tar_member(
    py: Python<'_>,
    path: PathBuf,
    compression: &str,
    member: &str,
) -> PyResult<()> {
    validate_artifact_stream(py, path, &format!("{compression}:{member}"))
}

#[pyfunction]
fn validate_xz_artifact(py: Python<'_>, path: PathBuf) -> PyResult<()> {
    validate_artifact_stream(py, path, "xz")
}

fn validate_artifact_stream(py: Python<'_>, path: PathBuf, compression: &str) -> PyResult<()> {
    run(py, |control| {
        let mut reader = reader(path, compression, control)?;
        loop {
            control.checkpoint()?;
            let count = reader.fill_buf()?.len();
            if count == 0 {
                return Ok(());
            }
            reader.consume(count);
        }
    })
}

#[pymodule]
fn _native(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_function(wrap_pyfunction!(npy_input_roles, module)?)?;
    module.add_function(wrap_pyfunction!(decode_npy_v1, module)?)?;
    module.add_function(wrap_pyfunction!(validate_hdf5_options, module)?)?;
    module.add_function(wrap_pyfunction!(decode_hdf5_v1, module)?)?;
    module.add_function(wrap_pyfunction!(assemble_graph, module)?)?;
    module.add_function(wrap_pyfunction!(validate_rds_options, module)?)?;
    module.add_function(wrap_pyfunction!(decode_rds_v1, module)?)?;
    module.add_function(wrap_pyfunction!(validate_rdata_options, module)?)?;
    module.add_function(wrap_pyfunction!(validate_xlsx_options, module)?)?;
    module.add_function(wrap_pyfunction!(decode_xlsx_v1, module)?)?;
    module.add_function(wrap_pyfunction!(validate_geo_table_options, module)?)?;
    module.add_function(wrap_pyfunction!(decode_geo_table_v1, module)?)?;
    module.add_function(wrap_pyfunction!(validate_parquet_options, module)?)?;
    module.add_function(wrap_pyfunction!(decode_parquet_v1, module)?)?;
    module.add_function(wrap_pyfunction!(decode_rdata_v1, module)?)?;
    module.add_function(wrap_pyfunction!(decode_hif, module)?)?;
    module.add_function(wrap_pyfunction!(decode_ahorn_v1, module)?)?;
    module.add_function(wrap_pyfunction!(decode_delimited, module)?)?;
    module.add_function(wrap_pyfunction!(decode_libsvm, module)?)?;
    module.add_function(wrap_pyfunction!(validate_sparse_arff_options, module)?)?;
    module.add_function(wrap_pyfunction!(decode_sparse_arff_v1, module)?)?;
    module.add_function(wrap_pyfunction!(validate_zip_member, module)?)?;
    module.add_function(wrap_pyfunction!(validate_tar_member, module)?)?;
    module.add_function(wrap_pyfunction!(validate_xz_artifact, module)?)?;
    module.add_function(wrap_pyfunction!(decode_svmlight_ranking, module)?)?;
    module.add_function(wrap_pyfunction!(decode_sparse_label_join, module)?)?;
    module.add_function(wrap_pyfunction!(decode_dense_text_splits, module)?)?;
    module.add_function(wrap_pyfunction!(decode_libsvm_multilabel, module)?)?;
    module.add_function(wrap_pyfunction!(canonical_bytes, module)?)?;
    module.add_function(wrap_pyfunction!(canonical_sha256, module)?)?;
    Ok(())
}
