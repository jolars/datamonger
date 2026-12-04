use std::collections::HashSet;
use std::io::Read;

use serde_json::Value;

use crate::model::element_count;
use crate::{Component, Control, Error, ErrorKind, Result, Shape, Values};

/// Ordered output names and corresponding input roles for NumPy decoder v1.
pub struct NpyOptions {
    names: Vec<String>,
}

impl NpyOptions {
    /// Validate the options of a manifest recipe.
    pub fn from_json_str(options: &str) -> Result<Self> {
        let invalid = || Error::new(ErrorKind::UnsupportedDecoder, "invalid NumPy options");
        let value: Value = serde_json::from_str(options).map_err(|_| invalid())?;
        let names = value
            .as_object()
            .filter(|object| object.len() == 1)
            .and_then(|object| object.get("components"))
            .and_then(Value::as_array)
            .filter(|names| !names.is_empty())
            .ok_or_else(invalid)?;
        let mut seen = HashSet::new();
        let names = names
            .iter()
            .map(|name| {
                let name = name.as_str().ok_or_else(invalid)?;
                let identifier = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit();
                if !name.bytes().next().is_some_and(identifier)
                    || !name
                        .bytes()
                        .all(|byte| identifier(byte) || b"._-".contains(&byte))
                    || !seen.insert(name)
                {
                    return Err(invalid());
                }
                Ok(name.to_owned())
            })
            .collect::<Result<_>>()?;
        Ok(Self { names })
    }

    /// Input roles in canonical component order.
    pub fn names(&self) -> &[String] {
        &self.names
    }
}

fn bad(message: &str) -> Error {
    Error::new(ErrorKind::Decode, format!("NumPy: {message}"))
}

struct Header<'a>(&'a str);

impl<'a> Header<'a> {
    fn take(&mut self, token: &str) -> bool {
        self.0 = self.0.trim_start_matches([' ', '\t', '\r', '\n']);
        if let Some(rest) = self.0.strip_prefix(token) {
            self.0 = rest;
            return true;
        }
        false
    }

    fn require(&mut self, token: &str) -> Result<()> {
        self.take(token)
            .then_some(())
            .ok_or_else(|| bad("malformed header"))
    }

    fn quoted(&mut self) -> Result<&'a str> {
        for quote in ["'", "\""] {
            if self.take(quote) {
                let (value, rest) = self
                    .0
                    .split_once(quote)
                    .ok_or_else(|| bad("unterminated header string"))?;
                self.0 = rest;
                return Ok(value);
            }
        }
        Err(bad("expected header string"))
    }

    fn dimensions(&mut self) -> Result<Vec<u64>> {
        self.require("(")?;
        let mut dimensions = Vec::new();
        loop {
            self.0 = self.0.trim_start_matches([' ', '\t', '\r', '\n']);
            let end = self.0.bytes().take_while(u8::is_ascii_digit).count();
            let dimension = self.0[..end]
                .parse()
                .map_err(|_| bad("invalid dimension"))?;
            self.0 = &self.0[end..];
            dimensions.push(dimension);
            if dimensions.len() > 64 {
                return Err(bad("array rank exceeds 64"));
            }
            let comma = self.take(",");
            if self.take(")") {
                if dimensions.len() == 1 && !comma {
                    return Err(bad("one-dimensional shape must be a tuple"));
                }
                return Ok(dimensions);
            }
            if !comma {
                return Err(bad("expected comma between dimensions"));
            }
        }
    }

    fn fields(mut self) -> Result<(&'a str, bool, Vec<u64>)> {
        self.require("{")?;
        let (mut dtype, mut fortran, mut dimensions) = (None, None, None);
        loop {
            if self.take("}") {
                break;
            }
            let key = self.quoted()?;
            self.require(":")?;
            match key {
                "descr" if dtype.is_none() => dtype = Some(self.quoted()?),
                "fortran_order" if fortran.is_none() => {
                    let is_fortran = self.take("True");
                    if !is_fortran {
                        self.require("False")?;
                    }
                    fortran = Some(is_fortran);
                }
                "shape" if dimensions.is_none() => dimensions = Some(self.dimensions()?),
                _ => return Err(bad("unknown or duplicate header key")),
            }
            if !self.take(",") {
                self.require("}")?;
                break;
            }
        }
        match (dtype, fortran, dimensions) {
            (Some(dtype), Some(fortran), Some(dimensions)) if self.0.trim().is_empty() => {
                Ok((dtype, fortran, dimensions))
            }
            _ => Err(bad("invalid header fields")),
        }
    }
}

fn read_exact(reader: &mut impl Read, buffer: &mut [u8]) -> Result<()> {
    reader
        .read_exact(buffer)
        .map_err(|error| bad(&error.to_string()))
}

fn values<T: Copy>(
    reader: &mut impl Read,
    count: usize,
    dimensions: &[u64],
    fortran: bool,
    width: usize,
    control: &mut impl Control,
    parse: impl Fn(&[u8]) -> Result<T>,
) -> Result<Vec<T>> {
    let mut values = Vec::new();
    let mut buffer = [0; 8192];
    let per_chunk = buffer.len() / width;
    while values.len() < count {
        control.checkpoint()?;
        let length = (count - values.len()).min(per_chunk);
        let chunk = &mut buffer[..length * width];
        read_exact(reader, chunk)?;
        values
            .try_reserve(length)
            .map_err(|_| bad("array is too large"))?;
        for bytes in chunk.chunks_exact(width) {
            values.push(parse(bytes)?);
        }
    }

    if !fortran || count == 0 || dimensions.len() == 1 {
        return Ok(values);
    }

    let dimensions: Vec<usize> = dimensions.iter().map(|&axis| axis as usize).collect();
    let mut stride = 1;
    let strides: Vec<_> = dimensions
        .iter()
        .map(|&axis| {
            let previous = stride;
            stride *= axis;
            previous
        })
        .collect();
    let mut row_major = Vec::new();
    row_major
        .try_reserve_exact(count)
        .map_err(|_| bad("array is too large"))?;
    for index in 0..count {
        if index % per_chunk == 0 {
            control.checkpoint()?;
        }
        let mut remaining = index;
        let mut source = 0;
        for (&axis, &stride) in dimensions.iter().zip(&strides).rev() {
            source += (remaining % axis) * stride;
            remaining /= axis;
        }
        row_major.push(values[source]);
    }
    Ok(row_major)
}

/// Read one NumPy format 1.0 array with its axes in source order.
pub fn decode_npy_v1(
    mut reader: impl Read,
    name: String,
    control: &mut impl Control,
) -> Result<Component> {
    control.checkpoint()?;
    let mut prefix = [0; 10];
    read_exact(&mut reader, &mut prefix)?;
    if &prefix[..8] != b"\x93NUMPY\x01\x00" {
        return Err(bad("expected a format 1.0 header"));
    }
    let mut header = vec![0; u16::from_le_bytes([prefix[8], prefix[9]]) as usize];
    read_exact(&mut reader, &mut header)?;
    if !header.is_ascii() || header.last() != Some(&b'\n') {
        return Err(bad("invalid ASCII header"));
    }
    let (dtype, fortran, dimensions) = Header(std::str::from_utf8(&header).unwrap()).fields()?;
    let count = element_count(&dimensions)
        .and_then(|count| usize::try_from(count).ok())
        .ok_or_else(|| bad("array dimensions overflow"))?;

    macro_rules! read_values {
        ($width:literal, $parse:expr) => {{
            if count > isize::MAX as usize / $width {
                return Err(bad("array payload is too large"));
            }
            values(
                &mut reader,
                count,
                &dimensions,
                fortran,
                $width,
                control,
                $parse,
            )?
        }};
    }
    let word = |bytes: &[u8]| {
        let bytes = bytes.try_into().unwrap();
        if dtype.starts_with('<') {
            u64::from_le_bytes(bytes)
        } else {
            u64::from_be_bytes(bytes)
        }
    };
    let values = match dtype {
        "|u1" => Values::UInt8(read_values!(1, |bytes| Ok(bytes[0]))),
        "|b1" => Values::Bool(read_values!(1, |bytes| match bytes[0] {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(bad("invalid boolean byte")),
        })),
        "<i8" | ">i8" => Values::Int64(read_values!(8, |bytes| Ok(word(bytes) as i64))),
        "<f8" | ">f8" => Values::Float64(read_values!(8, |bytes| {
            let value = f64::from_bits(word(bytes));
            if value.is_infinite() {
                Err(bad("infinite float64 value"))
            } else {
                Ok(value)
            }
        })),
        _ => return Err(bad("unsupported dtype")),
    };
    if reader
        .read(&mut [0])
        .map_err(|error| bad(&error.to_string()))?
        != 0
    {
        return Err(bad("trailing bytes after array"));
    }

    let shape = match dimensions.as_slice() {
        [_] => Shape::Vector,
        &[rows, columns] => Shape::Dense { rows, columns },
        _ => Shape::Array(dimensions),
    };
    let mut valid = Vec::new();
    valid
        .try_reserve_exact(count)
        .map_err(|_| bad("array is too large"))?;
    valid.resize(count, true);
    Ok(Component {
        name,
        shape,
        values,
        valid,
    })
}
