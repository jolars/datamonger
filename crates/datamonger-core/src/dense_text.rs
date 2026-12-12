use std::collections::HashSet;
use std::io::BufRead;

use serde_json::Value;

use crate::decode::{integer, Records};
use crate::{Component, Control, Error, ErrorKind, Result, Shape, Values};

struct Split {
    name: String,
    labeled: bool,
}

impl Split {
    fn component_name(&self, role: &str) -> String {
        format!("{}/{role}", self.name.replace('~', "~0").replace('/', "~1"))
    }
}

/// Options for a collection of headerless integer matrices and row-aligned labels.
pub struct DenseTextOptions {
    feature_count: u64,
    splits: Vec<Split>,
}

impl DenseTextOptions {
    /// Validate the recipe and return it for decoding.
    pub fn from_json(json: &str) -> Result<Self> {
        fn parse(value: Value) -> Option<DenseTextOptions> {
            let options = value.as_object()?;
            if options.len() != 2 {
                return None;
            }
            let feature_count = options.get("feature_count")?.as_u64()?;
            let splits = options.get("splits")?.as_array()?;
            if !(1..(1 << 53)).contains(&feature_count) || splits.is_empty() {
                return None;
            }
            let mut names = HashSet::new();
            let splits = splits
                .iter()
                .map(|split| {
                    let split = split.as_object()?;
                    if split.len() != 2 {
                        return None;
                    }
                    let name = split.get("name")?.as_str()?;
                    let labeled = split.get("labeled")?.as_bool()?;
                    if name.is_empty() || name.contains('\0') || !names.insert(name) {
                        return None;
                    }
                    Some(Split {
                        name: name.into(),
                        labeled,
                    })
                })
                .collect::<Option<_>>()?;
            Some(DenseTextOptions {
                feature_count,
                splits,
            })
        }
        serde_json::from_str(json)
            .ok()
            .and_then(parse)
            .ok_or_else(|| {
                Error::new(
                    ErrorKind::UnsupportedDecoder,
                    "invalid dense text splits options",
                )
            })
    }
}

fn read_integers(
    reader: impl BufRead,
    width: u64,
    name: &str,
    control: &mut impl Control,
) -> Result<(u64, Vec<i64>)> {
    let mut records = Records::new(reader);
    let mut values = Vec::new();
    let mut rows = 0;
    while let Some(record) = records.next()? {
        control.checkpoint()?;
        rows += 1;
        let mut fields = record.split([' ', '\t']).filter(|field| !field.is_empty());
        for _ in 0..width {
            let field = fields.next().ok_or_else(|| {
                Error::new(
                    ErrorKind::Decode,
                    format!("{name} row {rows}: expected {width} fields"),
                )
            })?;
            values.push(integer(field, true).map_err(|error| {
                Error::new(ErrorKind::Decode, format!("{name} row {rows}: {error}"))
            })?);
        }
        if fields.next().is_some() {
            return Err(Error::new(
                ErrorKind::Decode,
                format!("{name} row {rows}: expected {width} fields"),
            ));
        }
    }
    Ok((rows, values))
}

/// Decode artifact readers in split order, with features before optional labels.
pub fn decode_dense_text_splits<R: BufRead>(
    readers: Vec<R>,
    options: &DenseTextOptions,
    control: &mut impl Control,
) -> Result<Vec<Component>> {
    let count = options
        .splits
        .iter()
        .map(|split| 1 + usize::from(split.labeled))
        .sum();
    if readers.len() != count {
        return Err(Error::new(
            ErrorKind::UnsupportedDecoder,
            "wrong number of dense text inputs",
        ));
    }
    let mut readers = readers.into_iter();
    let mut components = Vec::with_capacity(count);
    let columns = options.feature_count;
    for split in &options.splits {
        let name = split.component_name("features");
        let (rows, values) = read_integers(readers.next().unwrap(), columns, &name, control)?;
        components.push(Component {
            name,
            shape: Shape::Dense { rows, columns },
            valid: vec![true; values.len()],
            values: Values::Int64(values),
        });
        if split.labeled {
            let name = split.component_name("response");
            let (label_rows, values) = read_integers(readers.next().unwrap(), 1, &name, control)?;
            if label_rows != rows {
                return Err(Error::new(
                    ErrorKind::Decode,
                    format!("{name}: expected {rows} labels, found {label_rows}"),
                ));
            }
            components.push(Component {
                name,
                shape: Shape::Vector,
                valid: vec![true; values.len()],
                values: Values::Int64(values),
            });
        }
    }
    Ok(components)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options() -> DenseTextOptions {
        DenseTextOptions::from_json(
            r#"{"feature_count":2,"splits":[{"name":"train/~","labeled":true},{"name":"test","labeled":false}]}"#,
        )
        .unwrap()
    }

    #[test]
    fn preserves_row_order_and_optional_labels() {
        let inputs = vec![&b"0   7 \r\n-2\t3"[..], &b"+1\n-1\n"[..], &b"5 6\n"[..]];
        let result = decode_dense_text_splits(inputs, &options(), &mut || Ok(())).unwrap();
        assert_eq!(
            result.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(),
            ["train~1~0/features", "train~1~0/response", "test/features"]
        );
        assert_eq!(
            result[0].shape,
            Shape::Dense {
                rows: 2,
                columns: 2
            }
        );
        assert_eq!(result[0].values, Values::Int64(vec![0, 7, -2, 3]));
        assert_eq!(result[0].valid, vec![true; 4]);
        assert_eq!(result[1].values, Values::Int64(vec![1, -1]));
        assert_eq!(result[2].values, Values::Int64(vec![5, 6]));
    }

    #[test]
    fn rejects_invalid_rows_and_misaligned_labels() {
        let invalid: &[&[u8]] = &[
            b"",
            b"\n",
            b"1\n",
            b"1 2 3\n",
            b"1 1.0",
            b"1\r 2",
            b"1 9223372036854775808",
        ];
        for features in invalid {
            let inputs = vec![*features, &b"-1\n"[..], &b"1 2\n"[..]];
            let error = decode_dense_text_splits(inputs, &options(), &mut || Ok(())).unwrap_err();
            assert_eq!(error.kind, ErrorKind::Decode);
        }
        let inputs = vec![&b"1 2\n3 4\n"[..], &b"-1\n"[..], &b"1 2\n"[..]];
        let error = decode_dense_text_splits(inputs, &options(), &mut || Ok(())).unwrap_err();
        assert!(error.to_string().contains("expected 2 labels, found 1"));
    }
}
