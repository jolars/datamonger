use std::collections::HashSet;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::panic::{catch_unwind, AssertUnwindSafe};

use parquet::{
    basic::{ConvertedType, LogicalType, Type},
    column::reader::{ColumnReader, ColumnReaderImpl},
    data_type::DataType as PhysicalType,
    file::reader::{FileReader, SerializedFileReader},
    schema::types::ColumnDescriptor,
};
use serde_json::Value;

use crate::{Column, Component, Control, DataType, Error, ErrorKind, Result, Shape, Values};

const BATCH_ROWS: usize = 4096;

/// The ordered columns of a Parquet version 1 recipe.
pub struct ParquetOptions {
    columns: Vec<Column>,
}

impl ParquetOptions {
    /// Parse and validate a JSON Parquet recipe.
    pub fn from_json_str(json: &str) -> Result<Self> {
        fn parse(value: Value) -> Option<ParquetOptions> {
            let object = value.as_object()?;
            let entries = object.get("columns")?.as_array()?;
            if object.len() != 1 || entries.is_empty() {
                return None;
            }
            let mut names = HashSet::new();
            let mut columns = Vec::with_capacity(entries.len());
            for entry in entries {
                let entry = entry.as_object()?;
                let name = entry.get("name")?.as_str()?;
                if entry.len() != 2 || name.is_empty() || name.contains('\0') || !names.insert(name)
                {
                    return None;
                }
                let data_type = match entry.get("type")?.as_str()? {
                    "bool" => DataType::Bool,
                    "float64" => DataType::Float64,
                    "int64" => DataType::Int64,
                    "string" => DataType::String,
                    _ => return None,
                };
                columns.push(Column {
                    name: name.to_owned(),
                    data_type,
                });
            }
            Some(ParquetOptions { columns })
        }

        serde_json::from_str(json)
            .ok()
            .and_then(parse)
            .ok_or_else(|| Error::new(ErrorKind::UnsupportedDecoder, "invalid Parquet options"))
    }
}

fn invalid(message: impl std::fmt::Display) -> Error {
    Error::new(
        ErrorKind::Decode,
        format!("invalid Parquet data: {message}"),
    )
}

fn read_parquet<T>(read: impl FnOnce() -> parquet::errors::Result<T>) -> Result<T> {
    // The dependency can panic while parsing malformed metadata or pages.
    catch_unwind(AssertUnwindSafe(read))
        .map_err(|_| invalid("malformed metadata or page"))?
        .map_err(invalid)
}

fn logical_type(column: &ColumnDescriptor) -> Option<DataType> {
    use ConvertedType::*;

    if !matches!(
        column.logical_type(),
        None | Some(LogicalType::Integer { .. } | LogicalType::String)
    ) {
        return None;
    }
    match (column.physical_type(), column.converted_type()) {
        (Type::BOOLEAN, NONE) => Some(DataType::Bool),
        (Type::FLOAT | Type::DOUBLE, NONE) => Some(DataType::Float64),
        (Type::INT32, NONE | INT_8 | INT_16 | INT_32 | UINT_8 | UINT_16 | UINT_32)
        | (Type::INT64, NONE | INT_64 | UINT_64) => Some(DataType::Int64),
        (Type::BYTE_ARRAY, UTF8) => Some(DataType::String),
        _ => None,
    }
}

fn int32_value(value: i32, annotation: ConvertedType) -> Result<i64> {
    let value = match annotation {
        ConvertedType::INT_8 => i8::try_from(value).ok().map(i64::from),
        ConvertedType::INT_16 => i16::try_from(value).ok().map(i64::from),
        ConvertedType::UINT_8 => u8::try_from(value).ok().map(i64::from),
        ConvertedType::UINT_16 => u16::try_from(value).ok().map(i64::from),
        ConvertedType::UINT_32 => Some(i64::from(value as u32)),
        _ => Some(i64::from(value)),
    };
    value.ok_or_else(|| invalid("integer outside its annotated range"))
}

fn float_value(value: f64) -> Result<f64> {
    if value.is_infinite() {
        return Err(invalid("infinite floating-point value"));
    }
    // R reserves a NaN payload for NA, which Parquet stores as a separate null.
    Ok(if value.is_nan() { f64::NAN } else { value })
}

fn append_column<R: PhysicalType, T: Default>(
    mut reader: ColumnReaderImpl<R>,
    optional: bool,
    rows: usize,
    values: &mut Vec<T>,
    valid: &mut Vec<bool>,
    control: &mut dyn Control,
    convert: impl Fn(R::T) -> Result<T>,
) -> Result<()> {
    let start = values.len();
    let mut buffer = Vec::new();
    let mut levels = Vec::new();
    loop {
        control.checkpoint()?;
        let (records, present, _) = read_parquet(|| {
            reader.read_records(
                BATCH_ROWS,
                optional.then_some(&mut levels),
                None,
                &mut buffer,
            )
        })?;
        let decoded = values.len() - start;
        if records == 0 && decoded == rows {
            return Ok(());
        }
        if records == 0 || records > rows - decoded {
            return Err(invalid("column length disagrees with its row group"));
        }
        if !optional {
            levels.resize(records, 1);
        }
        if levels.len() != records || buffer.len() != present {
            return Err(invalid("inconsistent column values or validity"));
        }
        let mut batch = buffer.drain(..);
        for level in levels.drain(..) {
            let value = match level {
                0 => T::default(),
                1 => convert(
                    batch
                        .next()
                        .ok_or_else(|| invalid("missing column value"))?,
                )?,
                _ => return Err(invalid("invalid column definition level")),
            };
            valid.push(level == 1);
            values.push(value);
        }
        if batch.next().is_some() {
            return Err(invalid("extra column values"));
        }
    }
}

/// Decode a verified, standalone Parquet file into vector components.
pub fn decode_parquet_v1(
    mut file: File,
    options: &ParquetOptions,
    control: &mut dyn Control,
) -> Result<Vec<Component>> {
    control.checkpoint()?;
    let file_size = file.metadata()?.len();
    if file_size < 12 {
        return Err(invalid("incomplete file"));
    }
    file.seek(SeekFrom::Start(0))?;
    let mut magic = [0; 4];
    file.read_exact(&mut magic)?;
    if &magic != b"PAR1" {
        return Err(invalid("expected a PAR1 file header"));
    }
    let reader = read_parquet(|| SerializedFileReader::new(file))?;
    let metadata = reader.metadata().file_metadata();
    let schema = metadata.schema_descr();
    let columns = schema.columns();
    if schema.root_schema().get_fields().len() != options.columns.len()
        || columns.len() != options.columns.len()
    {
        return Err(invalid("file schema disagrees with declared columns"));
    }
    let mut components = Vec::with_capacity(columns.len());
    for (column, declared) in columns.iter().zip(&options.columns) {
        if column.path().parts().len() != 1
            || column.max_rep_level() != 0
            || column.name() != declared.name
            || logical_type(column) != Some(declared.data_type)
        {
            return Err(invalid(format!(
                "file schema disagrees with declared column {:?}",
                declared.name
            )));
        }
        components.push(Component {
            name: declared.name.clone(),
            shape: Shape::Vector,
            values: Values::empty(declared.data_type),
            valid: Vec::new(),
        });
    }

    let expected_rows = usize::try_from(metadata.num_rows()).map_err(invalid)?;
    let mut total_rows = 0_usize;
    for index in 0..reader.num_row_groups() {
        control.checkpoint()?;
        let group = reader.get_row_group(index).map_err(invalid)?;
        let rows = usize::try_from(group.metadata().num_rows()).map_err(invalid)?;
        total_rows = total_rows
            .checked_add(rows)
            .filter(|&count| count <= expected_rows)
            .ok_or_else(|| invalid("row groups exceed the declared row count"))?;
        for (index, (column, component)) in columns.iter().zip(&mut components).enumerate() {
            let chunk = group.metadata().column(index);
            let offset = chunk
                .dictionary_page_offset()
                .unwrap_or(chunk.data_page_offset());
            let size = chunk.compressed_size();
            if chunk.file_path().is_some()
                || chunk.num_values() != group.metadata().num_rows()
                || offset < 0
                || size < 0
                || (size != 0 && offset < 4)
                || offset as u64 + size as u64 > file_size
            {
                return Err(invalid("invalid or external column chunk"));
            }
            let optional = column.max_def_level() == 1;
            let reader = group.get_column_reader(index).map_err(invalid)?;
            let valid = &mut component.valid;
            match (reader, &mut component.values) {
                (ColumnReader::BoolColumnReader(reader), Values::Bool(values)) => {
                    append_column(reader, optional, rows, values, valid, control, Ok)?;
                }
                (ColumnReader::Int32ColumnReader(reader), Values::Int64(values)) => {
                    append_column(reader, optional, rows, values, valid, control, |value| {
                        int32_value(value, column.converted_type())
                    })?;
                }
                (ColumnReader::Int64ColumnReader(reader), Values::Int64(values)) => {
                    append_column(reader, optional, rows, values, valid, control, |value| {
                        if column.converted_type() == ConvertedType::UINT_64 && value < 0 {
                            return Err(invalid("unsigned integer exceeds int64"));
                        }
                        Ok(value)
                    })?;
                }
                (ColumnReader::FloatColumnReader(reader), Values::Float64(values)) => {
                    append_column(reader, optional, rows, values, valid, control, |value| {
                        float_value(f64::from(value))
                    })?;
                }
                (ColumnReader::DoubleColumnReader(reader), Values::Float64(values)) => {
                    append_column(reader, optional, rows, values, valid, control, float_value)?;
                }
                (ColumnReader::ByteArrayColumnReader(reader), Values::String(values)) => {
                    append_column(reader, optional, rows, values, valid, control, |value| {
                        let text = std::str::from_utf8(value.data()).map_err(invalid)?;
                        if text.contains('\0') {
                            return Err(invalid("embedded NUL in string"));
                        }
                        Ok(text.to_owned())
                    })?;
                }
                _ => return Err(invalid("unsupported column type")),
            }
        }
    }
    if total_rows != expected_rows {
        return Err(invalid("row groups disagree with the declared row count"));
    }
    Ok(components)
}
