use std::collections::HashSet;
use std::io::BufRead;

use serde_json::Value;

use crate::decode::{feature_index, parse_binary64_with_options, Records};
use crate::{Component, Control, DecodeOptions, Error, ErrorKind, Result, Shape, Values};

/// Recipe for numeric supervised sparse ARFF.
#[derive(Clone, Debug)]
pub struct SparseArffOptions {
    /// Number of attributes excluding the target.
    pub feature_count: u64,
    /// Exact name of the numeric target attribute and response component.
    pub target_name: String,
}

impl SparseArffOptions {
    /// Parse and validate a JSON recipe.
    pub fn from_json(json: &str) -> Result<Self> {
        let value: Value = serde_json::from_str(json).map_err(|error| {
            Error::new(
                ErrorKind::UnsupportedDecoder,
                format!("invalid sparse ARFF recipe: {error}"),
            )
        })?;
        let options = Self::parse(&value).ok_or_else(|| {
            Error::new(
                ErrorKind::UnsupportedDecoder,
                "sparse ARFF options must specify feature_count and target_name",
            )
        })?;
        options.validate()?;
        Ok(options)
    }

    fn parse(value: &Value) -> Option<Self> {
        let fields = value.as_object()?;
        if fields.len() != 2 {
            return None;
        }
        Some(Self {
            feature_count: fields.get("feature_count")?.as_u64()?,
            target_name: fields.get("target_name")?.as_str()?.to_owned(),
        })
    }

    fn validate(&self) -> Result<()> {
        if !(1..(1 << 53)).contains(&self.feature_count)
            || self.target_name.is_empty()
            || self.target_name.contains('\0')
            || self.target_name == "features"
        {
            return Err(Error::new(
                ErrorKind::UnsupportedDecoder,
                "invalid sparse ARFF feature count or target name",
            ));
        }
        Ok(())
    }
}

fn invalid(message: impl Into<String>) -> Error {
    Error::new(ErrorKind::Decode, message)
}

fn trim(text: &str) -> &str {
    text.trim_matches([' ', '\t'])
}

fn before_comment(text: &str) -> &str {
    trim(text.split_once('%').map_or(text, |(value, _)| value))
}

fn header_name(text: &str) -> Result<(String, &str)> {
    let (name, rest) = if let Some(quote) = text.chars().next().filter(|c| matches!(c, '\'' | '"'))
    {
        let mut name = String::new();
        let mut chars = text[1..].char_indices();
        let rest = loop {
            match chars.next() {
                Some((i, c)) if c == quote => break &text[i + 2..],
                Some((_, '\\')) => match chars.next() {
                    Some((_, c @ ('\\' | '\'' | '"'))) => name.push(c),
                    _ => return Err(invalid("invalid escape in ARFF header name")),
                },
                Some((_, c)) => name.push(c),
                None => return Err(invalid("unterminated quoted ARFF header name")),
            }
        };
        (name, rest)
    } else {
        let end = text.find([' ', '\t', '%']).unwrap_or(text.len());
        let (name, rest) = text.split_at(end);
        if name.contains(['{', '}', ',', '\'', '"', '\\']) {
            return Err(invalid("invalid unquoted ARFF header name"));
        }
        (name.to_owned(), rest)
    };
    if name.is_empty()
        || name.contains('\0')
        || (!rest.is_empty() && !rest.starts_with([' ', '\t', '%']))
    {
        return Err(invalid("invalid ARFF header name or separator"));
    }
    Ok((name, before_comment(rest)))
}

fn read_header(
    records: &mut Records<impl BufRead>,
    options: &SparseArffOptions,
    control: &mut impl Control,
) -> Result<u64> {
    let mut relation = false;
    let mut names = HashSet::new();
    let mut target_index = None;
    let mut line = 0;
    while let Some(record) = records.next()? {
        line += 1;
        if line % 1024 == 0 {
            control.checkpoint()?;
        }
        let record = trim(record);
        let end = record.find([' ', '\t', '%']).unwrap_or(record.len());
        let (directive, rest) = record.split_at(end);
        let rest = trim(rest);
        if directive.is_empty() {
            continue;
        }
        if !relation && directive.eq_ignore_ascii_case("@relation") {
            let (_, rest) = header_name(rest)?;
            if !rest.is_empty() {
                return Err(invalid("unexpected text after ARFF relation name"));
            }
            relation = true;
        } else if relation && directive.eq_ignore_ascii_case("@attribute") {
            let (name, data_type) = header_name(rest)?;
            if !["numeric", "real", "integer"]
                .iter()
                .any(|kind| data_type.eq_ignore_ascii_case(kind))
            {
                return Err(invalid("sparse ARFF requires numeric attributes"));
            }
            let index = names.len() as u64;
            if name == options.target_name {
                target_index = Some(index);
            }
            if index > options.feature_count || !names.insert(name) {
                return Err(invalid("wrong number of ARFF attributes or duplicate name"));
            }
        } else if relation
            && directive.eq_ignore_ascii_case("@data")
            && before_comment(rest).is_empty()
        {
            if names.len() as u64 != options.feature_count + 1 {
                return Err(invalid("ARFF attribute count differs from the recipe"));
            }
            return target_index.ok_or_else(|| invalid("ARFF target attribute is missing"));
        } else {
            return Err(invalid(format!("unexpected ARFF header at line {line}")));
        }
    }
    Err(invalid("ARFF header is missing @data"))
}

/// Decode numeric sparse ARFF directly into CSR features and a response vector.
pub fn decode_sparse_arff_v1(
    reader: impl BufRead,
    options: &SparseArffOptions,
    control: &mut impl Control,
) -> Result<Vec<Component>> {
    options.validate()?;
    control.checkpoint()?;
    let mut records = Records::new(reader);
    let target_index = read_header(&mut records, options, control)?;
    let mut row_offsets = vec![0];
    let mut column_indices = Vec::new();
    let mut features = Vec::new();
    let mut response = Vec::new();
    let mut line = 0;
    while let Some(record) = records.next()? {
        line += 1;
        if line % 1024 == 0 {
            control.checkpoint()?;
        }
        let record = before_comment(record);
        if record.is_empty() {
            continue;
        }
        let fields = record
            .strip_prefix('{')
            .and_then(|body| body.strip_suffix('}'))
            .ok_or_else(|| invalid(format!("expected a sparse ARFF row at data line {line}")))?;
        let mut previous = None;
        let mut target = 0.0;
        if !trim(fields).is_empty() {
            for entry in fields.split(',') {
                let (index, value) = trim(entry).split_once([' ', '\t']).ok_or_else(|| {
                    invalid(format!("invalid sparse ARFF entry at data line {line}"))
                })?;
                let index = feature_index(index)?;
                if index > options.feature_count || previous.is_some_and(|last| index <= last) {
                    return Err(invalid(format!(
                        "sparse ARFF indices must be in range and strictly increasing at data line {line}"
                    )));
                }
                previous = Some(index);
                let value =
                    parse_binary64_with_options(trim(value), true, DecodeOptions::default(), true)
                        .map_err(|error| {
                            invalid(format!("sparse ARFF data line {line}: {error}"))
                        })?;
                if index == target_index {
                    target = value;
                } else if value != 0.0 {
                    column_indices.push(index - u64::from(index > target_index));
                    features.push(value);
                }
            }
        }
        row_offsets.push(features.len() as u64);
        response.push(target);
    }
    control.checkpoint()?;
    let rows = response.len();
    Ok(vec![
        Component {
            name: "features".into(),
            shape: Shape::Sparse {
                rows: rows as u64,
                columns: options.feature_count,
                row_offsets,
                column_indices,
            },
            values: Values::Float64(features),
            valid: Vec::new(),
        },
        Component {
            name: options.target_name.clone(),
            shape: Shape::Vector,
            values: Values::Float64(response),
            valid: vec![true; rows],
        },
    ])
}
