use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::Path;

use datamonger_core::Values;

pub(super) fn write_array(path: &Path, shape: &[u64], values: &Values) -> io::Result<()> {
    let descriptor = match values {
        Values::Float64(_) => "<f8",
        Values::Int64(_) => "<i8",
        Values::UInt8(_) => "|u1",
        Values::Bool(_) => "|b1",
        Values::String(_) => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "expected a numeric or boolean array",
            ));
        }
    };
    let mut writer = file_with_header(path, shape, descriptor)?;
    match values {
        Values::Float64(values) => {
            for value in values {
                writer.write_all(&value.to_le_bytes())?;
            }
        }
        Values::Int64(values) => {
            for value in values {
                writer.write_all(&value.to_le_bytes())?;
            }
        }
        Values::UInt8(values) => writer.write_all(values)?,
        Values::Bool(values) => write_bools(&mut writer, values)?,
        Values::String(_) => unreachable!("checked descriptor"),
    }
    writer.flush()
}

pub(super) fn write_validity(path: &Path, shape: &[u64], valid: &[bool]) -> io::Result<()> {
    let mut writer = file_with_header(path, shape, "|b1")?;
    write_bools(&mut writer, valid)?;
    writer.flush()
}

fn write_bools(writer: &mut impl Write, values: &[bool]) -> io::Result<()> {
    let mut bytes = [0; 8192];
    for values in values.chunks(bytes.len()) {
        for (byte, &value) in bytes.iter_mut().zip(values) {
            *byte = u8::from(value);
        }
        writer.write_all(&bytes[..values.len()])?;
    }
    Ok(())
}

fn file_with_header(path: &Path, shape: &[u64], descriptor: &str) -> io::Result<BufWriter<File>> {
    let dimension_list = shape
        .iter()
        .map(u64::to_string)
        .collect::<Vec<_>>()
        .join(", ");
    let mut header = format!(
        "{{'descr': '{descriptor}', 'fortran_order': False, 'shape': ({dimension_list},), }}"
    );
    // The 10-byte preamble plus the newline-terminated header end on a 64-byte boundary.
    let header_len = (10 + header.len() + 1).next_multiple_of(64) - 10;
    header.extend(std::iter::repeat_n(' ', header_len - header.len() - 1));
    header.push('\n');
    let header_len = u16::try_from(header_len)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error))?;

    let mut writer = BufWriter::new(File::create(path)?);
    writer.write_all(b"\x93NUMPY\x01\x00")?;
    writer.write_all(&header_len.to_le_bytes())?;
    writer.write_all(header.as_bytes())?;
    Ok(writer)
}
