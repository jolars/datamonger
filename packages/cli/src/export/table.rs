use std::fs::File;
use std::io::BufWriter;
use std::path::Path;
use std::sync::Arc;

use datamonger_core::{Component, DataType, Values};
use parquet::basic::{Compression, LogicalType, Repetition, Type};
use parquet::data_type::{
    BoolType, ByteArray, ByteArrayType, DataType as Physical, DoubleType, Int32Type, Int64Type,
};
use parquet::errors::Result as ParquetResult;
use parquet::file::properties::WriterProperties;
use parquet::file::writer::{SerializedColumnWriter, SerializedFileWriter};
use parquet::schema::types::Type as Schema;

pub(super) fn write_parquet(
    file: File,
    columns: &[(&str, &Component)],
    rows: usize,
) -> ParquetResult<()> {
    let fields = columns
        .iter()
        .map(|(name, component)| {
            let (physical, logical) = match component.values.data_type() {
                DataType::Float64 => (Type::DOUBLE, None),
                DataType::Int64 => (Type::INT64, None),
                DataType::String => (Type::BYTE_ARRAY, Some(LogicalType::String)),
                DataType::Bool => (Type::BOOLEAN, None),
                DataType::UInt8 => (
                    Type::INT32,
                    Some(LogicalType::Integer {
                        bit_width: 8,
                        is_signed: false,
                    }),
                ),
            };
            Ok(Arc::new(
                Schema::primitive_type_builder(name, physical)
                    .with_repetition(Repetition::OPTIONAL)
                    .with_logical_type(logical)
                    .build()?,
            ))
        })
        .collect::<ParquetResult<Vec<_>>>()?;
    let schema = Arc::new(
        Schema::group_type_builder("dataset")
            .with_fields(fields)
            .build()?,
    );
    let properties = WriterProperties::builder()
        .set_compression(Compression::ZSTD(Default::default()))
        .build();
    let mut writer = SerializedFileWriter::new(BufWriter::new(file), schema, Arc::new(properties))?;
    const BATCH_ROWS: usize = 8192;
    for start in (0..rows).step_by(BATCH_ROWS) {
        let end = (start + BATCH_ROWS).min(rows);
        let mut group = writer.next_row_group()?;
        for (_, component) in columns {
            let mut column = group.next_column()?.expect("one writer per field");
            let range = start..end;
            let valid = &component.valid[range.clone()];
            match &component.values {
                Values::Float64(values) => {
                    write_column::<DoubleType>(&mut column, valid, values[range].iter().copied())?
                }
                Values::Int64(values) => {
                    write_column::<Int64Type>(&mut column, valid, values[range].iter().copied())?
                }
                Values::Bool(values) => {
                    write_column::<BoolType>(&mut column, valid, values[range].iter().copied())?
                }
                Values::String(values) => write_column::<ByteArrayType>(
                    &mut column,
                    valid,
                    values[range]
                        .iter()
                        .map(|value| ByteArray::from(value.as_bytes())),
                )?,
                Values::UInt8(values) => write_column::<Int32Type>(
                    &mut column,
                    valid,
                    values[range].iter().copied().map(i32::from),
                )?,
            }
            column.close()?;
        }
        group.close()?;
    }
    writer.close()?;
    Ok(())
}

fn write_column<T: Physical>(
    writer: &mut SerializedColumnWriter<'_>,
    valid: &[bool],
    values: impl Iterator<Item = T::T>,
) -> ParquetResult<()> {
    let levels: Vec<i16> = valid.iter().map(|&valid| i16::from(valid)).collect();
    let values: Vec<_> = valid
        .iter()
        .zip(values)
        .filter_map(|(&valid, value)| valid.then_some(value))
        .collect();
    writer
        .typed::<T>()
        .write_batch(&values, Some(&levels), None)?;
    Ok(())
}

pub(super) fn write_csv(
    path: &Path,
    columns: &[(&str, &Component)],
    rows: usize,
) -> csv::Result<()> {
    let mut writer = csv::Writer::from_path(path)?;
    writer.write_record(columns.iter().map(|(name, _)| *name))?;
    let mut record = csv::StringRecord::new();
    for row in 0..rows {
        record.clear();
        for (_, component) in columns {
            if !component.valid[row] {
                record.push_field("");
                continue;
            }
            match &component.values {
                Values::Float64(values) => record.push_field(&values[row].to_string()),
                Values::Int64(values) => record.push_field(&values[row].to_string()),
                Values::String(values) => record.push_field(&values[row]),
                Values::Bool(values) => {
                    record.push_field(if values[row] { "true" } else { "false" })
                }
                Values::UInt8(values) => record.push_field(&values[row].to_string()),
            }
        }
        writer.write_record(&record)?;
    }
    writer.flush()?;
    Ok(())
}
