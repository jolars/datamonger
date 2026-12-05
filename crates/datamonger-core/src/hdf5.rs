use std::collections::HashSet;
use std::path::Path;

use hdf5_reader::messages::HdfMessage;
use hdf5_reader::{ByteOrder, Dataset, Datatype, Hdf5File};
use serde_json::Value;

use crate::model::{element_count, is_identifier};
use crate::{Component, Control, Error, ErrorKind, Result, Shape, Values};

/// Ordered output names and dataset paths for HDF5 decoder v1.
pub struct Hdf5Options {
    components: Vec<(String, String)>,
}

impl Hdf5Options {
    /// Validate the options of a manifest recipe.
    pub fn from_json_str(options: &str) -> Result<Self> {
        let invalid = || Error::new(ErrorKind::UnsupportedDecoder, "invalid HDF5 options");
        let value: Value = serde_json::from_str(options).map_err(|_| invalid())?;
        let components = value
            .as_object()
            .filter(|object| object.len() == 1)
            .and_then(|object| object.get("components"))
            .and_then(Value::as_array)
            .filter(|components| !components.is_empty())
            .ok_or_else(invalid)?;
        let mut names = HashSet::new();
        let components = components
            .iter()
            .map(|component| {
                let component = component
                    .as_object()
                    .filter(|object| object.len() == 2)
                    .ok_or_else(invalid)?;
                let name = component
                    .get("name")
                    .and_then(Value::as_str)
                    .ok_or_else(invalid)?;
                let path = component
                    .get("path")
                    .and_then(Value::as_str)
                    .ok_or_else(invalid)?;
                if !is_identifier(name) || !names.insert(name) || !is_dataset_path(path) {
                    return Err(invalid());
                }
                Ok((name.to_owned(), path.to_owned()))
            })
            .collect::<Result<_>>()?;
        Ok(Self { components })
    }
}

fn is_dataset_path(path: &str) -> bool {
    !path.contains('\0')
        && path.strip_prefix('/').is_some_and(|path| {
            path.split('/')
                .all(|segment| !matches!(segment, "" | "." | ".."))
        })
}

fn bad(message: impl Into<String>) -> Error {
    Error::new(ErrorKind::Decode, message)
}

fn reader_error(error: hdf5_reader::error::Error) -> Error {
    bad(error.to_string())
}

fn standard_integer(raw: &[u8], size: u8, signed: bool) -> bool {
    // The dependency's Datatype drops bit offset, precision, and padding flags.
    let signed_flag = u8::from(signed) << 3;
    matches!(size, 1 | 2 | 4 | 8)
        && raw
            .get(1..4)
            .is_some_and(|flags| flags[0] & !1 == signed_flag && flags[1..] == [0, 0])
        && raw.get(8..12) == Some(&[0, 0, size * 8, 0])
}

fn standard_float(raw: &[u8], size: u8) -> bool {
    // IEEE binary32 and binary64 use an implied leading mantissa bit.
    let properties = match size {
        4 => [0, 0, 32, 0, 23, 8, 0, 23, 127, 0, 0, 0],
        8 => [0, 0, 64, 0, 52, 11, 0, 52, 255, 3, 0, 0],
        _ => return false,
    };
    raw.get(1..4)
        .is_some_and(|flags| flags[0] & !1 == 0x20 && flags[1] == size * 8 - 1 && flags[2] == 0)
        && raw.get(8..20) == Some(&properties)
}

enum Encoding {
    Bool,
    UInt8,
    Integer(u8, bool, ByteOrder),
    Float(u8, ByteOrder),
}

impl Encoding {
    fn from_dataset(dataset: &Dataset) -> Result<Self> {
        let raw = dataset.raw_datatype().map_err(reader_error)?;
        match dataset.dtype() {
            Datatype::FixedPoint {
                size,
                signed,
                byte_order,
            } if standard_integer(&raw, *size, *signed) => {
                if *size == 1 && !signed {
                    Ok(Self::UInt8)
                } else {
                    Ok(Self::Integer(*size, *signed, *byte_order))
                }
            }
            Datatype::FloatingPoint { size, byte_order } if standard_float(&raw, *size) => {
                Ok(Self::Float(*size, *byte_order))
            }
            Datatype::Enum { base, members } => {
                if matches!(base.as_ref(), Datatype::FixedPoint { size: 1, signed, .. }
                    if raw.get(8..).is_some_and(|raw| standard_integer(raw, 1, *signed)))
                    && members.len() == 2
                    && members
                        .iter()
                        .any(|member| member.name == "FALSE" && member.value == [0])
                    && members
                        .iter()
                        .any(|member| member.name == "TRUE" && member.value == [1])
                {
                    Ok(Self::Bool)
                } else {
                    Err(bad("unsupported enum datatype"))
                }
            }
            _ => Err(bad("unsupported datatype")),
        }
    }

    fn width(&self) -> usize {
        match *self {
            Self::Bool | Self::UInt8 => 1,
            Self::Integer(size, ..) | Self::Float(size, ..) => usize::from(size),
        }
    }

    fn decode(self, raw: Vec<u8>, control: &mut impl Control) -> Result<Values> {
        let width = self.width();
        Ok(match self {
            Self::UInt8 => Values::UInt8(raw),
            Self::Bool => Values::Bool(convert(&raw, width, control, |bytes| match bytes[0] {
                0 => Ok(false),
                1 => Ok(true),
                _ => Err(bad("invalid boolean enum value")),
            })?),
            Self::Integer(size, signed, order) => {
                Values::Int64(convert(&raw, width, control, |bytes| {
                    let value = unsigned_word(bytes, order);
                    if signed {
                        let shift = 64 - u32::from(size) * 8;
                        Ok(((value << shift) as i64) >> shift)
                    } else {
                        i64::try_from(value).map_err(|_| bad("unsigned integer exceeds int64"))
                    }
                })?)
            }
            Self::Float(size, order) => Values::Float64(convert(&raw, width, control, |bytes| {
                let word = unsigned_word(bytes, order);
                let value = if size == 4 {
                    f64::from(f32::from_bits(word as u32))
                } else {
                    f64::from_bits(word)
                };
                if value.is_infinite() {
                    return Err(bad("infinite floating-point value"));
                }
                Ok(value)
            })?),
        })
    }
}

fn unsigned_word(bytes: &[u8], order: ByteOrder) -> u64 {
    let mut word = [0; 8];
    match order {
        ByteOrder::LittleEndian => {
            word[..bytes.len()].copy_from_slice(bytes);
            u64::from_le_bytes(word)
        }
        ByteOrder::BigEndian => {
            word[8 - bytes.len()..].copy_from_slice(bytes);
            u64::from_be_bytes(word)
        }
    }
}

fn convert<T>(
    raw: &[u8],
    width: usize,
    control: &mut impl Control,
    parse: impl Fn(&[u8]) -> Result<T>,
) -> Result<Vec<T>> {
    let mut values = Vec::new();
    values
        .try_reserve_exact(raw.len() / width)
        .map_err(|_| bad("array is too large"))?;
    for batch in raw.chunks(8192 * width) {
        control.checkpoint()?;
        for bytes in batch.chunks_exact(width) {
            values.push(parse(bytes)?);
        }
    }
    Ok(values)
}

fn decode_component(
    file: &Hdf5File,
    name: &str,
    path: &str,
    control: &mut impl Control,
) -> Result<Component> {
    let dataset = file.dataset(path).map_err(reader_error)?;
    let dimensions = dataset.shape();
    if !(1..=32).contains(&dimensions.len()) {
        return Err(bad("expected a dataset of rank 1 through 32"));
    }
    let encoding = Encoding::from_dataset(&dataset)?;
    let header = file
        .get_or_parse_header(dataset.address())
        .map_err(reader_error)?;
    let mut has_fill = false;
    for message in &header.messages {
        match message {
            HdfMessage::ExternalFiles(_) => return Err(bad("external raw data is unsupported")),
            HdfMessage::FilterPipeline(filters)
                if filters
                    .filters
                    .iter()
                    .any(|filter| !matches!(filter.id, 1..=3)) =>
            {
                return Err(bad("unsupported dataset filter"));
            }
            HdfMessage::FillValue(fill) => has_fill = fill.value.is_some(),
            _ => {}
        }
    }
    // The upstream reader falls back to the NetCDF attribute in this case.
    if !has_fill
        && dataset
            .fill_value()
            .is_some_and(|fill| fill.value.is_some())
    {
        return Err(bad(
            "_FillValue attribute substitutes for missing HDF5 fill metadata",
        ));
    }

    let count = element_count(dimensions)
        .and_then(|count| usize::try_from(count).ok())
        .ok_or_else(|| bad("array dimensions overflow"))?;
    let width = encoding.width();
    let expected_bytes = count
        .checked_mul(width)
        .ok_or_else(|| bad("array is too large"))?;
    let output_width = if matches!(encoding, Encoding::Integer(..) | Encoding::Float(..)) {
        8
    } else {
        1
    };
    if count > isize::MAX as usize / output_width {
        return Err(bad("array is too large"));
    }
    let raw = if count == 0 {
        Vec::new()
    } else {
        dataset.read_raw_bytes().map_err(reader_error)?
    };
    if raw.len() != expected_bytes {
        return Err(bad("dataset payload length differs from its shape"));
    }
    control.checkpoint()?;
    let values = encoding.decode(raw, control)?;
    let mut valid = Vec::new();
    valid
        .try_reserve_exact(count)
        .map_err(|_| bad("array is too large"))?;
    valid.resize(count, true);
    let shape = match dimensions {
        [_] => Shape::Vector,
        &[rows, columns] => Shape::Dense { rows, columns },
        _ => Shape::Array(dimensions.to_vec()),
    };
    Ok(Component {
        name: name.to_owned(),
        shape,
        values,
        valid,
    })
}

/// Decode selected arrays from one verified, standalone HDF5 file.
pub fn decode_hdf5_v1(
    path: impl AsRef<Path>,
    options: &Hdf5Options,
    control: &mut impl Control,
) -> Result<Vec<Component>> {
    control.checkpoint()?;
    // Defaults leave both external link and external raw data resolvers unset.
    let file = Hdf5File::open(path).map_err(|error| bad(format!("HDF5: {error}")))?;
    options
        .components
        .iter()
        .map(|(name, path)| {
            control.checkpoint()?;
            decode_component(&file, name, path, control).map_err(|error| {
                if error.kind == ErrorKind::Decode {
                    bad(format!("HDF5 dataset {path:?}: {error}"))
                } else {
                    error
                }
            })
        })
        .collect()
}
