//! C ABI 1. The public contract and ownership rules are in include/datamonger.h.
//!
//! Unsafe code is confined to borrowing caller-owned slices and result handles.
//! The decoder and canonical encoder themselves live in the safe core crate.
#![allow(clippy::missing_safety_doc)]

use std::ffi::c_void;
use std::fs::File;
use std::mem::{align_of, size_of};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::ptr;
use std::slice;

use datamonger_core::{
    artifact_reader, assemble_graph, assemble_hypergraph, canonical_sha256, decode_ahorn_v1,
    decode_delimited_with_layout, decode_hif, decode_libsvm_split_version_with_options,
    decode_libsvm_version_with_options, decode_literal_tsv_with_control, decode_sector,
    decode_sector_split, write_canonical, Column, Component, Compression, DataType, DecodeOptions,
    DelimitedLayout, DelimitedOptions, Error, ErrorKind, HifColumns, HifOptions, LabelType,
    LibsvmOptions, Result, Shape, Values,
};

const JULIA_NUMBERS: DecodeOptions = DecodeOptions {
    reject_float_underflow: true,
};

#[repr(C)]
#[derive(Clone, Copy)]
pub struct DmBytes {
    pub data: *const u8,
    pub len: usize,
}
impl DmBytes {
    fn new(bytes: &[u8]) -> Self {
        Self {
            data: bytes.as_ptr(),
            len: bytes.len(),
        }
    }
    const EMPTY: Self = Self {
        data: ptr::null(),
        len: 0,
    };
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct DmU64s {
    pub data: *const u64,
    pub len: usize,
}
impl DmU64s {
    fn new(values: &[u64]) -> Self {
        Self {
            data: values.as_ptr(),
            len: values.len(),
        }
    }
    const EMPTY: Self = Self {
        data: ptr::null(),
        len: 0,
    };
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct DmColumn {
    pub name: DmBytes,
    pub data_type: u32,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct DmHifColumns {
    pub attributes: *const DmColumn,
    pub count: usize,
    pub weight: u32,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct DmHifOptions {
    pub directed: u32,
    pub node_id: u32,
    pub edge_id: u32,
    pub nodes: DmHifColumns,
    pub hyperedges: DmHifColumns,
    pub incidences: DmHifColumns,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct DmDelimitedOptions {
    pub delimiter: u32,
    pub columns: *const DmColumn,
    pub column_count: usize,
    pub missing_values: *const DmBytes,
    pub missing_count: usize,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct DmLibsvmOptions {
    pub feature_count: u64,
    pub label_type: u32,
    pub target_name: DmBytes,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct DmLibsvmMultilabelOptions {
    pub feature_count: u64,
    pub label_count: u64,
    pub label_index_base: u64,
    pub target_name: DmBytes,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct DmArtifact {
    pub path: DmBytes,
    pub compression: u32,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct DmComponent {
    pub name: DmBytes,
    pub kind: u32,
    pub data_type: u32,
    pub rows: u64,
    pub columns: u64,
    pub values: *const c_void,
    pub len: usize,
    pub valid: DmBytes,
    pub row_offsets: DmU64s,
    pub column_indices: DmU64s,
}

// These buffers are never resized after the views have been constructed. Moving
// the owning result does not move any of its heap-allocated backing buffers.
pub struct DmResult {
    status: u32,
    error: String,
    components: Vec<Component>,
    _valid: Vec<Vec<u8>>,
    _strings: Vec<Vec<DmBytes>>,
    _bools: Vec<Vec<u8>>,
    views: Vec<DmComponent>,
    digest: Vec<u8>,
    bytes: Vec<u8>,
}
impl DmResult {
    fn new(components: Vec<Component>) -> Self {
        let valid: Vec<Vec<u8>> = components
            .iter()
            .map(|c| c.valid.iter().map(|&v| u8::from(v)).collect())
            .collect();
        let strings: Vec<Vec<DmBytes>> = components
            .iter()
            .map(|c| match &c.values {
                Values::String(v) => v.iter().map(|s| DmBytes::new(s.as_bytes())).collect(),
                _ => Vec::new(),
            })
            .collect();
        // Vec<bool> has no C representation, so expose explicit bytes instead.
        let bools: Vec<Vec<u8>> = components
            .iter()
            .map(|c| match &c.values {
                Values::Bool(v) => v.iter().map(|&v| u8::from(v)).collect(),
                _ => Vec::new(),
            })
            .collect();
        let views = components
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let (kind, rows, columns, row_offsets, column_indices) = match &c.shape {
                    Shape::Vector => (1, c.values.len() as u64, 1, DmU64s::EMPTY, DmU64s::EMPTY),
                    Shape::Dense { rows, columns } => {
                        (3, *rows, *columns, DmU64s::EMPTY, DmU64s::EMPTY)
                    }
                    Shape::Array(_) => (4, 0, 0, DmU64s::EMPTY, DmU64s::EMPTY),
                    Shape::Sparse {
                        rows,
                        columns,
                        row_offsets,
                        column_indices,
                    } => (
                        2,
                        *rows,
                        *columns,
                        DmU64s::new(row_offsets),
                        DmU64s::new(column_indices),
                    ),
                };
                let (data_type, values) = match &c.values {
                    Values::Float64(v) => (1, v.as_ptr().cast()),
                    Values::Int64(v) => (2, v.as_ptr().cast()),
                    Values::String(_) => (3, strings[i].as_ptr().cast()),
                    Values::Bool(_) => (4, bools[i].as_ptr().cast()),
                    Values::UInt8(v) => (5, v.as_ptr().cast()),
                };
                DmComponent {
                    name: DmBytes::new(c.name.as_bytes()),
                    kind,
                    data_type,
                    rows,
                    columns,
                    values,
                    len: c.values.len(),
                    valid: DmBytes::new(&valid[i]),
                    row_offsets,
                    column_indices,
                }
            })
            .collect();
        Self {
            status: 0,
            error: String::new(),
            components,
            _valid: valid,
            _strings: strings,
            _bools: bools,
            views,
            digest: Vec::new(),
            bytes: Vec::new(),
        }
    }
    fn error(error: Error) -> Self {
        let mut result = Self::new(Vec::new());
        result.status = match error.kind {
            ErrorKind::UnsupportedDecoder => 1,
            ErrorKind::DecodedIntegrity => 3,
            _ => 2,
        };
        result.error = error.to_string();
        result
    }
}
fn boundary(f: impl FnOnce() -> Result<DmResult>) -> *mut DmResult {
    let result = match catch_unwind(AssertUnwindSafe(f)) {
        Ok(Ok(result)) => result,
        Ok(Err(error)) => DmResult::error(error),
        Err(_) => {
            let mut result = DmResult::new(Vec::new());
            result.status = 4;
            result.error = "internal native panic".into();
            result
        }
    };
    Box::into_raw(Box::new(result))
}
fn invalid(kind: ErrorKind, message: &str) -> Error {
    Error::new(kind, message)
}

// The caller guarantees readable storage. Check mechanical slice constraints
// before invoking from_raw_parts, including for malformed ABI requests.
unsafe fn borrow<'a, T>(data: *const T, len: usize, kind: ErrorKind) -> Result<&'a [T]> {
    if len == 0 {
        return Ok(&[]);
    }
    if data.is_null()
        || (data as usize) % align_of::<T>() != 0
        || len > isize::MAX as usize / size_of::<T>()
    {
        return Err(invalid(kind, "invalid native buffer"));
    }
    Ok(unsafe { slice::from_raw_parts(data, len) })
}
unsafe fn text(bytes: DmBytes, kind: ErrorKind) -> Result<String> {
    let bytes = unsafe { borrow(bytes.data, bytes.len, kind)? };
    String::from_utf8(bytes.to_vec()).map_err(|_| invalid(kind, "invalid UTF-8 in native request"))
}
fn data_type(tag: u32, kind: ErrorKind) -> Result<DataType> {
    match tag {
        1 => Ok(DataType::Float64),
        2 => Ok(DataType::Int64),
        3 => Ok(DataType::String),
        4 => Ok(DataType::Bool),
        _ => Err(invalid(kind, "invalid logical type")),
    }
}
#[no_mangle]
pub extern "C" fn dm_supports_zip_members() -> u32 {
    1
}

#[no_mangle]
pub extern "C" fn dm_supports_xz_artifacts() -> u32 {
    1
}

#[no_mangle]
pub extern "C" fn dm_supports_tar_members() -> u32 {
    1
}

unsafe fn reader(artifact: DmArtifact) -> Result<Box<dyn std::io::BufRead>> {
    if matches!(artifact.compression, 3 | 5 | 6) {
        let descriptor = unsafe { text(artifact.path, ErrorKind::Decode)? };
        let (path, member) = descriptor
            .split_once('\0')
            .filter(|(path, member)| {
                !path.is_empty() && !member.is_empty() && !member.contains('\0')
            })
            .ok_or_else(|| {
                invalid(
                    ErrorKind::UnsupportedDecoder,
                    "invalid archive artifact descriptor",
                )
            })?;
        let file = File::open(path)?;
        if artifact.compression == 3 {
            return datamonger_core::zip_member_reader(file, member);
        }
        let compression = if artifact.compression == 5 {
            Compression::Xz
        } else {
            Compression::Bzip2
        };
        return datamonger_core::tar_member_reader(
            artifact_reader(file, compression),
            member,
            &mut || Ok(()),
        );
    }
    let compression = match artifact.compression {
        0 => Compression::None,
        1 => Compression::Gzip,
        2 => Compression::Bzip2,
        4 => Compression::Xz,
        _ => {
            return Err(invalid(
                ErrorKind::UnsupportedDecoder,
                "unsupported artifact compression",
            ))
        }
    };
    let path = unsafe { text(artifact.path, ErrorKind::Decode)? };
    Ok(artifact_reader(File::open(path)?, compression))
}
unsafe fn svm_options(options: DmLibsvmOptions) -> Result<LibsvmOptions> {
    let kind = ErrorKind::UnsupportedDecoder;
    let label_type = match options.label_type {
        1 => LabelType::Float64,
        2 => LabelType::Int64,
        _ => return Err(invalid(kind, "invalid label type")),
    };
    Ok(LibsvmOptions {
        feature_count: options.feature_count,
        label_type,
        target_name: unsafe { text(options.target_name, kind)? },
    })
}

#[no_mangle]
pub extern "C" fn dm_abi_version() -> u32 {
    1
}

#[no_mangle]
pub unsafe extern "C" fn dm_decode_delimited(
    artifact: DmArtifact,
    options: DmDelimitedOptions,
) -> *mut DmResult {
    unsafe { dm_decode_delimited_v3(artifact, options, 1, 0) }
}

#[no_mangle]
pub unsafe extern "C" fn dm_decode_delimited_v3(
    artifact: DmArtifact,
    options: DmDelimitedOptions,
    header: u32,
    skip_lines: u32,
) -> *mut DmResult {
    unsafe { decode_delimited(artifact, options, header, skip_lines, false) }
}

#[no_mangle]
pub unsafe extern "C" fn dm_decode_delimited_v4(
    artifact: DmArtifact,
    options: DmDelimitedOptions,
    header: u32,
    skip_lines: u32,
) -> *mut DmResult {
    unsafe { decode_delimited(artifact, options, header, skip_lines, true) }
}

unsafe fn decode_delimited(
    artifact: DmArtifact,
    options: DmDelimitedOptions,
    header: u32,
    skip_lines: u32,
    literal_tabs: bool,
) -> *mut DmResult {
    boundary(|| {
        let kind = ErrorKind::UnsupportedDecoder;
        let header = match header {
            0 => false,
            1 => true,
            _ => return Err(invalid(kind, "header must be 0 or 1")),
        };
        let columns = unsafe { borrow(options.columns, options.column_count, kind)? }
            .iter()
            .map(|c| {
                Ok(Column {
                    name: unsafe { text(c.name, kind)? },
                    data_type: data_type(c.data_type, kind)?,
                })
            })
            .collect::<Result<_>>()?;
        let missing_values =
            unsafe { borrow(options.missing_values, options.missing_count, kind)? }
                .iter()
                .map(|&v| unsafe { text(v, kind) })
                .collect::<Result<_>>()?;
        let delimiter =
            u8::try_from(options.delimiter).map_err(|_| invalid(kind, "invalid delimiter"))?;
        let options = DelimitedOptions {
            delimiter,
            columns,
            missing_values,
        };
        let reader = unsafe { reader(artifact)? };
        let layout = DelimitedLayout { header, skip_lines };
        let components = if literal_tabs {
            decode_literal_tsv_with_control(
                reader,
                &options,
                layout,
                JULIA_NUMBERS,
                &mut || Ok(()),
            )?
        } else {
            decode_delimited_with_layout(reader, &options, layout, JULIA_NUMBERS)?
        };
        Ok(DmResult::new(components))
    })
}
#[no_mangle]
pub unsafe extern "C" fn dm_decode_libsvm(
    artifact: DmArtifact,
    options: DmLibsvmOptions,
    prefix: DmBytes,
) -> *mut DmResult {
    unsafe { decode_libsvm(artifact, options, prefix, 1, false) }
}
#[no_mangle]
pub unsafe extern "C" fn dm_decode_libsvm_split(
    train: DmArtifact,
    test: DmArtifact,
    options: DmLibsvmOptions,
) -> *mut DmResult {
    unsafe { decode_libsvm_split(train, test, options, 1, false) }
}
#[no_mangle]
pub unsafe extern "C" fn dm_decode_libsvm_v2(
    artifact: DmArtifact,
    options: DmLibsvmOptions,
    prefix: DmBytes,
) -> *mut DmResult {
    unsafe { decode_libsvm(artifact, options, prefix, 2, false) }
}
#[no_mangle]
pub unsafe extern "C" fn dm_decode_libsvm_split_v2(
    train: DmArtifact,
    test: DmArtifact,
    options: DmLibsvmOptions,
) -> *mut DmResult {
    unsafe { decode_libsvm_split(train, test, options, 2, false) }
}
#[no_mangle]
pub unsafe extern "C" fn dm_decode_libsvm_v3(
    artifact: DmArtifact,
    options: DmLibsvmOptions,
    prefix: DmBytes,
) -> *mut DmResult {
    unsafe { decode_libsvm(artifact, options, prefix, 3, false) }
}
#[no_mangle]
pub unsafe extern "C" fn dm_decode_libsvm_split_v3(
    train: DmArtifact,
    test: DmArtifact,
    options: DmLibsvmOptions,
) -> *mut DmResult {
    unsafe { decode_libsvm_split(train, test, options, 3, false) }
}
#[no_mangle]
pub unsafe extern "C" fn dm_decode_sector(
    artifact: DmArtifact,
    options: DmLibsvmOptions,
    prefix: DmBytes,
) -> *mut DmResult {
    unsafe { decode_libsvm(artifact, options, prefix, 3, true) }
}
#[no_mangle]
pub unsafe extern "C" fn dm_decode_sector_split(
    train: DmArtifact,
    test: DmArtifact,
    options: DmLibsvmOptions,
) -> *mut DmResult {
    unsafe { decode_libsvm_split(train, test, options, 3, true) }
}
unsafe fn decode_libsvm(
    artifact: DmArtifact,
    options: DmLibsvmOptions,
    prefix: DmBytes,
    version: u32,
    sector: bool,
) -> *mut DmResult {
    boundary(|| {
        let options = unsafe { svm_options(options)? };
        let prefix = unsafe { text(prefix, ErrorKind::UnsupportedDecoder)? };
        let reader = unsafe { reader(artifact)? };
        let mut components = if sector {
            decode_sector(reader, &options, JULIA_NUMBERS, &mut || Ok(()))?
        } else {
            decode_libsvm_version_with_options(reader, &options, version, JULIA_NUMBERS)?
        };
        for component in &mut components {
            component.name.insert_str(0, &prefix);
        }
        Ok(DmResult::new(components))
    })
}

unsafe fn decode_libsvm_split(
    train: DmArtifact,
    test: DmArtifact,
    options: DmLibsvmOptions,
    version: u32,
    sector: bool,
) -> *mut DmResult {
    boundary(|| {
        let options = unsafe { svm_options(options)? };
        let (train, test) = unsafe { (reader(train)?, reader(test)?) };
        let components = if sector {
            decode_sector_split(train, test, &options, JULIA_NUMBERS, &mut || Ok(()))?
        } else {
            decode_libsvm_split_version_with_options(train, test, &options, version, JULIA_NUMBERS)?
        };
        Ok(DmResult::new(components))
    })
}
#[no_mangle]
pub unsafe extern "C" fn dm_decode_libsvm_multilabel(
    artifact: DmArtifact,
    options: DmLibsvmMultilabelOptions,
) -> *mut DmResult {
    boundary(|| {
        let options = datamonger_core::LibsvmMultilabelOptions {
            feature_count: options.feature_count,
            label_count: options.label_count,
            label_index_base: options.label_index_base,
            target_name: unsafe { text(options.target_name, ErrorKind::UnsupportedDecoder)? },
        };
        Ok(DmResult::new(
            datamonger_core::decode_libsvm_multilabel_with_control(
                unsafe { reader(artifact)? },
                &options,
                &mut || Ok(()),
            )?,
        ))
    })
}
#[no_mangle]
pub unsafe extern "C" fn dm_decode_dense_text_splits(
    inputs: *const DmArtifact,
    input_count: usize,
    options: DmBytes,
) -> *mut DmResult {
    boundary(|| {
        let options = datamonger_core::DenseTextOptions::from_json(&unsafe {
            text(options, ErrorKind::UnsupportedDecoder)?
        })?;
        let inputs = unsafe { borrow(inputs, input_count, ErrorKind::UnsupportedDecoder)? };
        let readers = inputs
            .iter()
            .map(|&input| unsafe { reader(input) })
            .collect::<Result<_>>()?;
        Ok(DmResult::new(datamonger_core::decode_dense_text_splits(
            readers,
            &options,
            &mut || Ok(()),
        )?))
    })
}
#[no_mangle]
pub unsafe extern "C" fn dm_decode_sparse_label_join(
    inputs: *const DmArtifact,
    input_count: usize,
    train_shards: usize,
    feature_count: u64,
    label_count: u64,
) -> *mut DmResult {
    boundary(|| {
        let inputs = unsafe { borrow(inputs, input_count, ErrorKind::UnsupportedDecoder)? };
        let readers = inputs
            .iter()
            .map(|&input| unsafe { reader(input) })
            .collect::<Result<_>>()?;
        Ok(DmResult::new(datamonger_core::decode_sparse_label_join(
            readers,
            train_shards,
            feature_count,
            label_count,
            &mut || Ok(()),
        )?))
    })
}
#[no_mangle]
pub unsafe extern "C" fn dm_decode_svmlight_ranking(
    artifact: DmArtifact,
    options: DmLibsvmOptions,
    index_base: u64,
) -> *mut DmResult {
    boundary(|| {
        Ok(DmResult::new(
            datamonger_core::decode_svmlight_ranking_with_control(
                unsafe { reader(artifact)? },
                &unsafe { svm_options(options)? },
                index_base,
                &mut || Ok(()),
            )?,
        ))
    })
}

unsafe fn component(view: &DmComponent) -> Result<Component> {
    unsafe { component_with_dimensions(view, None) }
}

unsafe fn component_with_dimensions(
    view: &DmComponent,
    dimensions: Option<DmU64s>,
) -> Result<Component> {
    let kind = ErrorKind::DecodedIntegrity;
    let name = unsafe { text(view.name, kind)? };
    let valid_bytes = unsafe { borrow(view.valid.data, view.valid.len, kind)? };
    if valid_bytes.iter().any(|&v| v > 1) {
        return Err(invalid(kind, "validity bytes must be 0 or 1"));
    }
    let valid = valid_bytes.iter().map(|&v| v != 0).collect();
    let value_type = if dimensions.is_some() && view.data_type == 5 {
        DataType::UInt8
    } else {
        data_type(view.data_type, kind)?
    };
    let values = match value_type {
        DataType::UInt8 => {
            Values::UInt8(unsafe { borrow(view.values.cast(), view.len, kind)? }.to_vec())
        }
        DataType::Float64 => {
            Values::Float64(unsafe { borrow(view.values.cast(), view.len, kind)? }.to_vec())
        }
        DataType::Int64 => {
            Values::Int64(unsafe { borrow(view.values.cast(), view.len, kind)? }.to_vec())
        }
        DataType::String => Values::String(
            unsafe { borrow(view.values.cast::<DmBytes>(), view.len, kind)? }
                .iter()
                .enumerate()
                .map(|(i, &v)| {
                    // Invalid string storage is not interpreted by the canonical form.
                    if valid_bytes.get(i) == Some(&0) {
                        Ok(String::new())
                    } else {
                        unsafe { text(v, kind) }
                    }
                })
                .collect::<Result<_>>()?,
        ),
        DataType::Bool => {
            let bytes: &[u8] = unsafe { borrow(view.values.cast(), view.len, kind)? };
            if bytes.iter().any(|&v| v > 1) {
                return Err(invalid(kind, "boolean bytes must be 0 or 1"));
            }
            Values::Bool(bytes.iter().map(|&v| v != 0).collect())
        }
    };
    let shape = match view.kind {
        1 => {
            if view.rows != view.len as u64 || view.columns != 1 {
                return Err(invalid(kind, "invalid vector dimensions"));
            }
            Shape::Vector
        }
        3 => Shape::Dense {
            rows: view.rows,
            columns: view.columns,
        },
        2 => Shape::Sparse {
            rows: view.rows,
            columns: view.columns,
            row_offsets: unsafe { borrow(view.row_offsets.data, view.row_offsets.len, kind)? }
                .to_vec(),
            column_indices: unsafe {
                borrow(view.column_indices.data, view.column_indices.len, kind)?
            }
            .to_vec(),
        },
        4 if dimensions.is_some() => {
            let dimensions = dimensions.unwrap();
            if view.rows != 0 || view.columns != 0 || !(3..=64).contains(&dimensions.len) {
                return Err(invalid(kind, "invalid dense array dimensions"));
            }
            Shape::Array(unsafe { borrow(dimensions.data, dimensions.len, kind)? }.to_vec())
        }
        _ => return Err(invalid(kind, "invalid component kind")),
    };
    Ok(Component {
        name,
        shape,
        values,
        valid,
    })
}
fn graph_flag(flag: u32) -> Result<bool> {
    match flag {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(invalid(
            ErrorKind::UnsupportedDecoder,
            "expected a 0 or 1 flag",
        )),
    }
}

unsafe fn hif_columns(options: DmHifColumns) -> Result<HifColumns> {
    let kind = ErrorKind::UnsupportedDecoder;
    let attributes = unsafe { borrow(options.attributes, options.count, kind)? }
        .iter()
        .map(|column| {
            Ok((
                unsafe { text(column.name, kind)? },
                data_type(column.data_type, kind)?,
            ))
        })
        .collect::<Result<_>>()?;
    Ok(HifColumns {
        attributes,
        weight: graph_flag(options.weight)?,
    })
}

#[no_mangle]
pub unsafe extern "C" fn dm_decode_hif(
    artifact: DmArtifact,
    options: DmHifOptions,
) -> *mut DmResult {
    boundary(|| {
        let kind = ErrorKind::UnsupportedDecoder;
        let options = HifOptions {
            directed: graph_flag(options.directed)?,
            node_id: data_type(options.node_id, kind)?,
            edge_id: data_type(options.edge_id, kind)?,
            nodes: unsafe { hif_columns(options.nodes)? },
            hyperedges: unsafe { hif_columns(options.hyperedges)? },
            incidences: unsafe { hif_columns(options.incidences)? },
        };
        Ok(DmResult::new(decode_hif(
            std::io::BufReader::new(unsafe { reader(artifact)? }),
            &options,
        )?))
    })
}

#[no_mangle]
pub unsafe extern "C" fn dm_decode_ahorn_v1(
    artifact: DmArtifact,
    node_id: u32,
    nodes: DmHifColumns,
    hyperedges: DmHifColumns,
) -> *mut DmResult {
    boundary(|| {
        Ok(DmResult::new(decode_ahorn_v1(
            std::io::BufReader::new(unsafe { reader(artifact)? }),
            data_type(node_id, ErrorKind::UnsupportedDecoder)?,
            &unsafe { hif_columns(nodes)? },
            &unsafe { hif_columns(hyperedges)? },
            &mut || Ok(()),
        )?))
    })
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct DmTable {
    pub columns: *const DmComponent,
    pub count: usize,
}

unsafe fn graph_table(table: DmTable) -> Result<Vec<Component>> {
    unsafe { borrow(table.columns, table.count, ErrorKind::Decode)? }
        .iter()
        .map(|view| {
            unsafe { component(view) }
                .map_err(|error| invalid(ErrorKind::Decode, &error.to_string()))
        })
        .collect()
}

#[no_mangle]
pub unsafe extern "C" fn dm_assemble_graph(
    directed: u32,
    nodes: DmTable,
    edges: DmTable,
) -> *mut DmResult {
    boundary(|| {
        Ok(DmResult::new(assemble_graph(
            graph_flag(directed)?,
            unsafe { graph_table(nodes)? },
            unsafe { graph_table(edges)? },
        )?))
    })
}

#[no_mangle]
pub unsafe extern "C" fn dm_assemble_hypergraph(
    directed: u32,
    nodes: DmTable,
    hyperedges: DmTable,
    incidences: DmTable,
) -> *mut DmResult {
    boundary(|| {
        Ok(DmResult::new(assemble_hypergraph(
            graph_flag(directed)?,
            unsafe { graph_table(nodes)? },
            unsafe { graph_table(hyperedges)? },
            unsafe { graph_table(incidences)? },
        )?))
    })
}

#[no_mangle]
pub unsafe extern "C" fn dm_canonical(
    views: *const DmComponent,
    count: usize,
    emit_bytes: u32,
) -> *mut DmResult {
    boundary(|| {
        if emit_bytes > 1 {
            return Err(invalid(
                ErrorKind::DecodedIntegrity,
                "invalid canonical output mode",
            ));
        }
        let components = unsafe { borrow(views, count, ErrorKind::DecodedIntegrity)? }
            .iter()
            .map(|v| unsafe { component(v) })
            .collect::<Result<Vec<_>>>()?;
        let digest = canonical_sha256(&components)?.to_vec();
        let mut bytes = Vec::new();
        if emit_bytes == 1 {
            write_canonical(&components, &mut bytes)?;
        }
        let mut result = DmResult::new(Vec::new());
        result.digest = digest;
        result.bytes = bytes;
        Ok(result)
    })
}
/// A canonical form 2 input with dimensions for higher-rank arrays.
#[repr(C)]
pub struct DmComponentV2 {
    pub component: DmComponent,
    pub dimensions: DmU64s,
}

#[no_mangle]
pub unsafe extern "C" fn dm_canonical_v2(
    views: *const DmComponentV2,
    count: usize,
    emit_bytes: u32,
) -> *mut DmResult {
    boundary(|| {
        let kind = ErrorKind::DecodedIntegrity;
        if emit_bytes > 1 {
            return Err(invalid(kind, "invalid canonical output mode"));
        }
        let components = unsafe { borrow(views, count, kind)? }
            .iter()
            .map(|view| {
                if view.component.kind != 4 && view.dimensions.len != 0 {
                    return Err(invalid(kind, "unexpected dimensions buffer"));
                }
                unsafe { component_with_dimensions(&view.component, Some(view.dimensions)) }
            })
            .collect::<Result<Vec<_>>>()?;
        let mut result = DmResult::new(Vec::new());
        result.digest =
            datamonger_core::canonical_sha256_version(&components, 2, &mut || Ok(()))?.to_vec();
        if emit_bytes == 1 {
            datamonger_core::write_canonical_version(
                &components,
                2,
                &mut result.bytes,
                &mut || Ok(()),
            )?;
        }
        Ok(result)
    })
}

#[no_mangle]
pub unsafe extern "C" fn dm_validate_npy_v1(options: DmBytes) -> *mut DmResult {
    boundary(|| {
        datamonger_core::NpyOptions::from_json_str(&unsafe {
            text(options, ErrorKind::UnsupportedDecoder)?
        })?;
        Ok(DmResult::new(Vec::new()))
    })
}

#[no_mangle]
pub unsafe extern "C" fn dm_decode_npy_v1(
    inputs: *const DmArtifact,
    count: usize,
    options: DmBytes,
    compute_digest: u32,
) -> *mut DmResult {
    boundary(|| {
        let kind = ErrorKind::UnsupportedDecoder;
        let options = datamonger_core::NpyOptions::from_json_str(&unsafe { text(options, kind)? })?;
        if count != options.names().len() || compute_digest > 1 {
            return Err(invalid(kind, "invalid NumPy inputs"));
        }
        let components = unsafe { borrow(inputs, count, kind)? }
            .iter()
            .zip(options.names())
            .map(|(&input, name)| {
                datamonger_core::decode_npy_v1(unsafe { reader(input)? }, name.clone(), &mut || {
                    Ok(())
                })
            })
            .collect::<Result<Vec<_>>>()?;
        array_result(components, compute_digest == 1)
    })
}

/// Validate the options of an HDF5 decoder recipe.
///
/// # Safety
/// The options buffer must satisfy the borrowing contract in the C header.
#[no_mangle]
pub unsafe extern "C" fn dm_validate_hdf5_v1(options: DmBytes) -> *mut DmResult {
    boundary(|| {
        let options = unsafe { text(options, ErrorKind::UnsupportedDecoder)? };
        datamonger_core::Hdf5Options::from_json_str(&options)?;
        Ok(DmResult::new(Vec::new()))
    })
}

/// Decode selected arrays from one verified, standalone HDF5 file.
///
/// # Safety
/// All buffers must satisfy the borrowing contract in the C header.
#[no_mangle]
pub unsafe extern "C" fn dm_decode_hdf5_v1(
    artifact: DmArtifact,
    options: DmBytes,
    compute_digest: u32,
) -> *mut DmResult {
    boundary(|| {
        let kind = ErrorKind::UnsupportedDecoder;
        if artifact.compression != 0 || compute_digest > 1 {
            return Err(invalid(kind, "invalid HDF5 input or digest flag"));
        }
        let options =
            datamonger_core::Hdf5Options::from_json_str(&unsafe { text(options, kind)? })?;
        let path = unsafe { text(artifact.path, ErrorKind::Decode)? };
        let components = datamonger_core::decode_hdf5_v1(path, &options, &mut || Ok(()))?;
        array_result(components, compute_digest == 1)
    })
}

fn array_result(components: Vec<Component>, compute_digest: bool) -> Result<DmResult> {
    let digest = if compute_digest {
        datamonger_core::canonical_sha256_version(&components, 2, &mut || Ok(()))?.to_vec()
    } else {
        Vec::new()
    };
    let mut result = DmResult::new(components);
    result.digest = digest;
    Ok(result)
}

#[no_mangle]
pub unsafe extern "C" fn dm_result_dimensions(result: *const DmResult, index: usize) -> DmU64s {
    match unsafe { result.as_ref() }.and_then(|r| r.components.get(index)) {
        Some(Component {
            shape: Shape::Array(dimensions),
            ..
        }) => DmU64s::new(dimensions),
        _ => DmU64s::EMPTY,
    }
}

#[no_mangle]
pub unsafe extern "C" fn dm_result_status(result: *const DmResult) -> u32 {
    unsafe { result.as_ref() }.map_or(4, |r| r.status)
}
#[no_mangle]
pub unsafe extern "C" fn dm_result_error(result: *const DmResult) -> DmBytes {
    unsafe { result.as_ref() }.map_or(DmBytes::EMPTY, |r| DmBytes::new(r.error.as_bytes()))
}
#[no_mangle]
pub unsafe extern "C" fn dm_result_count(result: *const DmResult) -> usize {
    unsafe { result.as_ref() }.map_or(0, |r| r.views.len())
}
#[no_mangle]
pub unsafe extern "C" fn dm_result_component(
    result: *const DmResult,
    index: usize,
) -> *const DmComponent {
    unsafe { result.as_ref() }
        .and_then(|r| r.views.get(index))
        .map_or(ptr::null(), |v| v)
}
#[no_mangle]
pub unsafe extern "C" fn dm_result_digest(result: *const DmResult) -> DmBytes {
    unsafe { result.as_ref() }.map_or(DmBytes::EMPTY, |r| DmBytes::new(&r.digest))
}
#[no_mangle]
pub unsafe extern "C" fn dm_result_bytes(result: *const DmResult) -> DmBytes {
    unsafe { result.as_ref() }.map_or(DmBytes::EMPTY, |r| DmBytes::new(&r.bytes))
}
#[no_mangle]
pub unsafe extern "C" fn dm_result_free(result: *mut DmResult) {
    if !result.is_null() {
        drop(unsafe { Box::from_raw(result) });
    }
}

/// Validate the JSON options for the version 1 RDS decoder.
///
/// # Safety
/// The options buffer must satisfy the borrowing contract in the C header.
#[no_mangle]
pub unsafe extern "C" fn dm_validate_rds_v1(options: DmBytes) -> *mut DmResult {
    boundary(|| {
        let options = unsafe { text(options, ErrorKind::UnsupportedDecoder)? };
        datamonger_core::RdsOptions::from_json_str(&options)?;
        Ok(DmResult::new(Vec::new()))
    })
}

/// Decode a verified RDS artifact with the version 1 decoder.
///
/// # Safety
/// All buffers must satisfy the borrowing contract in the C header.
#[no_mangle]
pub unsafe extern "C" fn dm_decode_rds_v1(artifact: DmArtifact, options: DmBytes) -> *mut DmResult {
    boundary(|| {
        let options = unsafe { text(options, ErrorKind::UnsupportedDecoder)? };
        let options = datamonger_core::RdsOptions::from_json_str(&options)?;
        let components =
            datamonger_core::decode_rds_v1(unsafe { reader(artifact)? }, &options, &mut || Ok(()))?;
        Ok(DmResult::new(components))
    })
}

/// Validate the JSON options for the version 1 RData decoder.
///
/// # Safety
/// The options buffer must satisfy the borrowing contract in the C header.
#[no_mangle]
pub unsafe extern "C" fn dm_validate_rdata_v1(options: DmBytes) -> *mut DmResult {
    boundary(|| {
        let options = unsafe { text(options, ErrorKind::UnsupportedDecoder)? };
        datamonger_core::RDataOptions::from_json_str(&options)?;
        Ok(DmResult::new(Vec::new()))
    })
}

/// Decode a verified RData artifact with the version 1 decoder.
///
/// # Safety
/// All buffers must satisfy the borrowing contract in the C header.
#[no_mangle]
pub unsafe extern "C" fn dm_decode_rdata_v1(
    artifact: DmArtifact,
    options: DmBytes,
) -> *mut DmResult {
    boundary(|| {
        let options = unsafe { text(options, ErrorKind::UnsupportedDecoder)? };
        let options = datamonger_core::RDataOptions::from_json_str(&options)?;
        let components =
            datamonger_core::decode_rdata_v1(unsafe { reader(artifact)? }, &options, &mut || {
                Ok(())
            })?;
        Ok(DmResult::new(components))
    })
}

/// Validate XLSX recipe options.
///
/// # Safety
/// The options buffer must satisfy the borrowing contract in the C header.
#[no_mangle]
pub unsafe extern "C" fn dm_validate_xlsx_v1(options: DmBytes) -> *mut DmResult {
    boundary(|| {
        let options = unsafe { text(options, ErrorKind::UnsupportedDecoder)? };
        datamonger_core::XlsxOptions::from_json_str(&options)?;
        Ok(DmResult::new(Vec::new()))
    })
}

/// Decode a verified XLSX workbook.
///
/// # Safety
/// All buffers must satisfy the borrowing contract in the C header.
#[no_mangle]
pub unsafe extern "C" fn dm_decode_xlsx_v1(
    artifact: DmArtifact,
    options: DmBytes,
) -> *mut DmResult {
    boundary(|| {
        if artifact.compression != 0 {
            return Err(invalid(
                ErrorKind::UnsupportedDecoder,
                "XLSX requires a direct workbook artifact",
            ));
        }
        let options = unsafe { text(options, ErrorKind::UnsupportedDecoder)? };
        let options = datamonger_core::XlsxOptions::from_json_str(&options)?;
        let path = unsafe { text(artifact.path, ErrorKind::Decode)? };
        let components =
            datamonger_core::decode_xlsx_v1(File::open(path)?, &options, &mut || Ok(()))?;
        Ok(DmResult::new(components))
    })
}

/// Validate Parquet recipe options.
///
/// # Safety
/// The options buffer must satisfy the borrowing contract in the C header.
#[no_mangle]
pub unsafe extern "C" fn dm_validate_parquet_v1(options: DmBytes) -> *mut DmResult {
    boundary(|| {
        let options = unsafe { text(options, ErrorKind::UnsupportedDecoder)? };
        datamonger_core::ParquetOptions::from_json_str(&options)?;
        Ok(DmResult::new(Vec::new()))
    })
}

/// Decode a verified standalone Parquet file.
///
/// # Safety
/// All buffers must satisfy the borrowing contract in the C header.
#[no_mangle]
pub unsafe extern "C" fn dm_decode_parquet_v1(
    artifact: DmArtifact,
    options: DmBytes,
) -> *mut DmResult {
    boundary(|| {
        if artifact.compression != 0 {
            return Err(invalid(
                ErrorKind::UnsupportedDecoder,
                "Parquet requires a direct Parquet artifact",
            ));
        }
        let options = unsafe { text(options, ErrorKind::UnsupportedDecoder)? };
        let options = datamonger_core::ParquetOptions::from_json_str(&options)?;
        let path = unsafe { text(artifact.path, ErrorKind::Decode)? };
        let components =
            datamonger_core::decode_parquet_v1(File::open(path)?, &options, &mut || Ok(()))?;
        Ok(DmResult::new(components))
    })
}

/// Validate sparse ARFF recipe options.
///
/// # Safety
/// The options buffer must satisfy the borrowing contract in the C header.
#[no_mangle]
pub unsafe extern "C" fn dm_validate_sparse_arff_v1(options: DmBytes) -> *mut DmResult {
    boundary(|| {
        let options = unsafe { text(options, ErrorKind::UnsupportedDecoder)? };
        datamonger_core::SparseArffOptions::from_json(&options)?;
        Ok(DmResult::new(Vec::new()))
    })
}

/// Decode a verified numeric sparse ARFF artifact.
///
/// # Safety
/// All buffers must satisfy the borrowing contract in the C header.
#[no_mangle]
pub unsafe extern "C" fn dm_decode_sparse_arff_v1(
    artifact: DmArtifact,
    options: DmBytes,
) -> *mut DmResult {
    boundary(|| {
        let options = unsafe { text(options, ErrorKind::UnsupportedDecoder)? };
        let options = datamonger_core::SparseArffOptions::from_json(&options)?;
        let components = datamonger_core::decode_sparse_arff_v1(
            unsafe { reader(artifact)? },
            &options,
            &mut || Ok(()),
        )?;
        Ok(DmResult::new(components))
    })
}

/// Validate GEO table recipe options.
///
/// # Safety
/// The options buffer must satisfy the borrowing contract in the C header.
#[no_mangle]
pub unsafe extern "C" fn dm_validate_geo_table_v1(options: DmBytes) -> *mut DmResult {
    boundary(|| {
        let options = unsafe { text(options, ErrorKind::UnsupportedDecoder)? };
        datamonger_core::GeoTableOptions::from_json_str(&options)?;
        Ok(DmResult::new(Vec::new()))
    })
}

/// Decode a verified GEO table artifact.
///
/// # Safety
/// All buffers must satisfy the borrowing contract in the C header.
#[no_mangle]
pub unsafe extern "C" fn dm_decode_geo_table_v1(
    artifact: DmArtifact,
    options: DmBytes,
) -> *mut DmResult {
    boundary(|| {
        let options = unsafe { text(options, ErrorKind::UnsupportedDecoder)? };
        let options = datamonger_core::GeoTableOptions::from_json_str(&options)?;
        let components = datamonger_core::decode_geo_table_v1(
            unsafe { reader(artifact)? },
            &options,
            &mut || Ok(()),
        )?;
        Ok(DmResult::new(components))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn panic_is_contained() {
        let result = boundary(|| panic!("test panic"));
        unsafe {
            assert_eq!(dm_result_status(result), 4);
            dm_result_free(result);
        }
    }
    #[test]
    fn null_and_invalid_buffers() {
        unsafe {
            assert_eq!(dm_result_status(ptr::null()), 4);
            assert!(dm_result_component(ptr::null(), 0).is_null());
            dm_result_free(ptr::null_mut());
            let result = dm_canonical(ptr::null(), 1, 0);
            assert_eq!(dm_result_status(result), 3);
            dm_result_free(result);
            let result = dm_canonical(ptr::null(), 0, 0);
            assert_eq!(dm_result_status(result), 0);
            assert_eq!(dm_result_digest(result).len, 32);
            assert_eq!(dm_result_bytes(result).len, 0);
            dm_result_free(result);
        }
    }
}
