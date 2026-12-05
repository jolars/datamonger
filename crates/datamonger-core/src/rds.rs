//! Data-only reader for the XDR serialization used by saveRDS().
use crate::{Component, Control, Error, ErrorKind, Result, Shape, Values};
use serde_json::Value;
use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::sync::Arc;

mod expression_set;
use expression_set::ExpressionSet;

#[derive(Debug)]
struct Selector {
    name: String,
    path: Vec<String>,
    axis: Option<usize>,
}

/// Validated version 1 representation options.
#[derive(Debug)]
pub struct RdsOptions {
    table: bool,
    selectors: Vec<Selector>,
}

impl RdsOptions {
    /// Parse and validate a JSON recipe from a language binding.
    pub fn from_json_str(options: &str) -> Result<Self> {
        let options = serde_json::from_str(options)
            .map_err(|e| Error::new(ErrorKind::UnsupportedDecoder, e.to_string()))?;
        Self::from_json(&options)
    }

    /// Validate the options object before reading an artifact.
    pub fn from_json(value: &Value) -> Result<Self> {
        fn invalid() -> Error {
            Error::new(ErrorKind::UnsupportedDecoder, "invalid RDS options")
        }
        let object = value
            .as_object()
            .filter(|o| o.len() == 2)
            .ok_or_else(invalid)?;
        let table = match object.get("layout").and_then(Value::as_str) {
            Some("table") => true,
            Some("arrays") => false,
            _ => return Err(invalid()),
        };
        let mut names = HashSet::new();
        let mut selectors = Vec::new();
        let valid = |s: &str| !s.is_empty() && !s.contains('\0');
        for entry in object
            .get("components")
            .and_then(Value::as_array)
            .ok_or_else(invalid)?
        {
            let item = entry.as_object().ok_or_else(invalid)?;
            let name = item
                .get("name")
                .and_then(Value::as_str)
                .filter(|s| valid(s))
                .ok_or_else(invalid)?;
            let path = item
                .get("path")
                .and_then(Value::as_array)
                .ok_or_else(invalid)?
                .iter()
                .map(|v| {
                    v.as_str()
                        .filter(|s| valid(s))
                        .map(str::to_owned)
                        .ok_or_else(invalid)
                })
                .collect::<Result<Vec<_>>>()?;
            let axis = match item.get("axis") {
                None => None,
                Some(v) if v.as_str() == Some("rows") => Some(0),
                Some(v) if v.as_str() == Some("columns") => Some(1),
                _ => return Err(invalid()),
            };
            if item.len() != 2 + usize::from(axis.is_some())
                || !names.insert(name)
                || (table && (path.len() != 1 || axis.is_some()))
            {
                return Err(invalid());
            }
            selectors.push(Selector {
                name: name.to_owned(),
                path,
                axis,
            });
        }
        if selectors.is_empty() {
            return Err(invalid());
        }
        Ok(Self { table, selectors })
    }
}

/// Validated version 1 workspace options.
#[derive(Debug)]
pub struct RDataOptions {
    object: String,
    selection: RdsOptions,
    expression_set: bool,
}

impl RDataOptions {
    /// Validate the workspace object name and component selectors.
    pub fn from_json_str(options: &str) -> Result<Self> {
        let invalid = || Error::new(ErrorKind::UnsupportedDecoder, "invalid RData options");
        let value: Value = serde_json::from_str(options).map_err(|_| invalid())?;
        let Value::Object(mut fields) = value else {
            return Err(invalid());
        };
        let object = match fields.remove("object") {
            Some(Value::String(name)) if !name.is_empty() && !name.contains('\0') => name,
            _ => return Err(invalid()),
        };
        let expression_set = match fields.remove("object_class") {
            None => false,
            Some(Value::String(class)) if class == "ExpressionSet" => true,
            _ => return Err(invalid()),
        };
        let selection = RdsOptions::from_json(&Value::Object(fields)).map_err(|_| invalid())?;
        if expression_set
            && (selection.table
                || selection
                    .selectors
                    .iter()
                    .any(|selector| match selector.path.as_slice() {
                        [slot, _] => slot != "assayData",
                        [slot, data, _] => {
                            !matches!(slot.as_str(), "phenoData" | "featureData")
                                || data != "data"
                                || selector.axis.is_some()
                        }
                        _ => true,
                    }))
        {
            return Err(invalid());
        }
        Ok(Self {
            object,
            selection,
            expression_set,
        })
    }
}

fn bad(message: &str) -> Error {
    Error::new(ErrorKind::Decode, format!("RDS: {message}"))
}

#[derive(Default)]
enum Data {
    #[default]
    Nil,
    Int(Vec<i32>),
    Real(Vec<f64>),
    Bool(Vec<i32>),
    Text(Option<String>),
    Symbol(Arc<str>),
    Sequence(Sequence),
    Strings(Vec<Option<String>>),
    DeferredStrings(Box<Data>),
    List(Vec<Object>),
    Pair(Box<Pair>),
    S4,
    EmptyEnvironment,
    Environment(usize),
}

struct Sequence {
    len: u64,
    first: f64,
    step: f64,
    integer: bool,
}

impl Data {
    fn integer_at(&self, index: usize) -> Option<i32> {
        match self {
            Self::Int(values) => values.get(index).copied(),
            Self::Sequence(sequence) if sequence.integer && (index as u64) < sequence.len => {
                Some((sequence.first + index as f64 * sequence.step) as i32)
            }
            _ => None,
        }
    }

    fn len(&self) -> Option<usize> {
        match self {
            Self::Int(v) | Self::Bool(v) => Some(v.len()),
            Self::Real(v) => Some(v.len()),
            Self::Strings(v) => Some(v.len()),
            Self::DeferredStrings(source) => source.len(),
            Self::Sequence(sequence) => usize::try_from(sequence.len).ok(),
            _ => None,
        }
    }

    fn string_at(&self, index: usize) -> Result<Option<String>> {
        match self {
            Self::Strings(values) => values.get(index).cloned(),
            Self::DeferredStrings(source) => source
                .integer_at(index)
                .map(|value| (value != i32::MIN).then(|| value.to_string())),
            _ => None,
        }
        .ok_or_else(|| bad("invalid string index or unsupported deferred string source"))
    }

    fn string_values(&self, control: &mut dyn Control) -> Result<(Values, Vec<bool>)> {
        if let Self::Strings(values) = self {
            return Ok(strings(values));
        }
        let len = self
            .len()
            .filter(|&len| len <= 50_000_000)
            .ok_or_else(|| bad("invalid or oversized deferred string vector"))?;
        let mut values = Vec::new();
        let mut valid = Vec::new();
        for index in 0..len {
            if index % 4096 == 0 {
                control.checkpoint()?;
                values
                    .try_reserve((len - index).min(4096))
                    .map_err(|_| bad("allocation failed"))?;
                valid
                    .try_reserve((len - index).min(4096))
                    .map_err(|_| bad("allocation failed"))?;
            }
            let value = self.string_at(index)?;
            valid.push(value.is_some());
            values.push(value.unwrap_or_default());
        }
        Ok((Values::String(values), valid))
    }
}

impl Sequence {
    fn values(&self, control: &mut dyn Control) -> Result<(Values, Vec<bool>)> {
        fn materialize<T>(
            sequence: &Sequence,
            len: usize,
            control: &mut dyn Control,
            convert: impl Fn(f64) -> T,
        ) -> Result<Vec<T>> {
            let mut values = Vec::new();
            for start in (0..len).step_by(4096) {
                control.checkpoint()?;
                let end = (start + 4096).min(len);
                values
                    .try_reserve(end - start)
                    .map_err(|_| bad("allocation failed"))?;
                values.extend(
                    (start..end).map(|i| convert(sequence.first + i as f64 * sequence.step)),
                );
            }
            Ok(values)
        }

        if self.len > 50_000_000 {
            return Err(bad("oversized compact sequence"));
        }
        let len = self.len as usize;
        let values = if self.integer {
            Values::Int64(materialize(self, len, control, |n| n as i64)?)
        } else {
            Values::Float64(materialize(self, len, control, |n| n)?)
        };
        Ok((values, vec![true; len]))
    }
}

struct Pair {
    tag: Object,
    head: Object,
    tail: Object,
}

#[derive(Default)]
struct Object {
    data: Data,
    attrs: HashMap<Arc<str>, Object>,
    members: OnceCell<HashMap<String, Option<usize>>>,
}

struct Reader<'a, R> {
    input: R,
    control: &'a mut dyn Control,
    version: i32,
    encoding: String,
    references: Vec<Reference>,
    expression_set: bool,
}

enum Reference {
    Symbol(Arc<str>),
    Environment(HashMap<Arc<str>, Object>),
}

impl<R: Read> Reader<'_, R> {
    fn bytes<const N: usize>(&mut self) -> Result<[u8; N]> {
        let mut bytes = [0; N];
        self.input
            .read_exact(&mut bytes)
            .map_err(|e| bad(&e.to_string()))?;
        Ok(bytes)
    }

    fn int(&mut self) -> Result<i32> {
        Ok(i32::from_be_bytes(self.bytes()?))
    }

    fn length(&mut self) -> Result<usize> {
        usize::try_from(self.int()?).map_err(|_| bad("invalid length or unsupported long vector"))
    }

    fn vector<T>(
        &mut self,
        n: usize,
        mut read: impl FnMut(&mut Self) -> Result<T>,
    ) -> Result<Vec<T>> {
        let mut values = Vec::new();
        for i in 0..n {
            if i % 4096 == 0 {
                self.control.checkpoint()?;
                values
                    .try_reserve((n - i).min(4096))
                    .map_err(|_| bad("allocation failed"))?;
            }
            values.push(read(self)?);
        }
        Ok(values)
    }

    fn string(&mut self, n: usize, latin1: bool, utf8: bool) -> Result<String> {
        let bytes = self.vector(n, |r| Ok(r.bytes::<1>()?[0]))?;
        if bytes.contains(&0) {
            return Err(bad("embedded NUL in string"));
        }
        if latin1 {
            Ok(bytes.into_iter().map(char::from).collect())
        } else if utf8 || bytes.is_ascii() {
            String::from_utf8(bytes).map_err(|_| bad("invalid UTF-8"))
        } else {
            Err(bad("unsupported string encoding"))
        }
    }

    fn object(&mut self, depth: usize) -> Result<Object> {
        if depth > 128 {
            return Err(bad("object nesting exceeds 128"));
        }
        let flags = self.int()? as u32;
        let kind = flags & 255;
        let has_attrs = kind != 255 && flags & 512 != 0;
        let child = |r: &mut Self| r.object(depth + 1);
        let mut attrs = HashMap::new();
        let data = match kind {
            0 | 254 => Data::Nil,
            255 => {
                let mut index = flags >> 8;
                if index == 0 {
                    index = self.int()? as u32;
                }
                let index = index
                    .checked_sub(1)
                    .ok_or_else(|| bad("invalid reference"))?;
                match self.references.get(index as usize) {
                    Some(Reference::Symbol(name)) => Data::Symbol(name.clone()),
                    Some(Reference::Environment(_)) => Data::Environment(index as usize),
                    None => return Err(bad("invalid reference")),
                }
            }
            1 => {
                let Data::Text(Some(name)) = child(self)?.data else {
                    return Err(bad("invalid symbol"));
                };
                let name: Arc<str> = name.into();
                self.references.push(Reference::Symbol(name.clone()));
                Data::Symbol(name)
            }
            2 => {
                if has_attrs {
                    attrs = attributes(child(self)?)?;
                }
                let tag = if flags & 1024 != 0 {
                    child(self)?
                } else {
                    Object::default()
                };
                return Ok(Object {
                    data: Data::Pair(Box::new(Pair {
                        tag,
                        head: child(self)?,
                        tail: child(self)?,
                    })),
                    attrs,
                    ..Object::default()
                });
            }
            4 if self.expression_set => return self.environment(depth + 1),
            25 if self.expression_set => Data::S4,
            242 if self.expression_set => Data::EmptyEnvironment,
            9 => {
                let n = self.int()?;
                if n == -1 {
                    Data::Text(None)
                } else {
                    let n = usize::try_from(n).map_err(|_| bad("invalid string length"))?;
                    let encoding = (flags >> 12) & (2 | 4 | 8);
                    let latin1 = encoding == 4
                        || (encoding == 0
                            && matches!(
                                self.encoding.as_str(),
                                "ISO-8859-1" | "ISO8859-1" | "latin1"
                            ));
                    let utf8 = encoding == 8 || (encoding == 0 && self.encoding == "UTF-8");
                    Data::Text(Some(self.string(n, latin1, utf8)?))
                }
            }
            10 | 13 | 14 | 16 | 19 => {
                let n = self.length()?;
                match kind {
                    10 => Data::Bool(self.vector(n, Self::int)?),
                    13 => Data::Int(self.vector(n, Self::int)?),
                    14 => Data::Real(self.vector(n, |r| Ok(f64::from_be_bytes(r.bytes()?)))?),
                    16 => Data::Strings(self.vector(n, |r| match child(r)?.data {
                        Data::Text(value) => Ok(value),
                        _ => Err(bad("invalid character vector")),
                    })?),
                    _ => Data::List(self.vector(n, child)?),
                }
            }
            238 if self.version == 3 => {
                let info = child(self)?;
                let state = child(self)?;
                attrs = attributes(child(self)?)?;
                let Data::Pair(class) = info.data else {
                    return Err(bad("invalid ALTREP class"));
                };
                let (Data::Symbol(class), Data::Pair(package)) = (class.head.data, class.tail.data)
                else {
                    return Err(bad("invalid ALTREP class"));
                };
                if !matches!(package.head.data, Data::Symbol(ref name) if name.as_ref() == "base") {
                    return Err(bad("unsupported ALTREP package"));
                }
                return Ok(Object {
                    data: if class.as_ref() == "deferred_string" {
                        let Data::Pair(state) = state.data else {
                            return Err(bad("invalid deferred string state"));
                        };
                        if !matches!(&state.tail.data, Data::Int(info) if !info.is_empty())
                            || !matches!(
                                state.head.data,
                                Data::Int(_) | Data::Real(_) | Data::Sequence(_)
                            )
                        {
                            return Err(bad("invalid deferred string state"));
                        }
                        Data::DeferredStrings(Box::new(state.head.data))
                    } else {
                        Self::sequence(&class, state.data)?
                    },
                    attrs,
                    ..Object::default()
                });
            }
            _ => return Err(bad(&format!("unsupported serialized record {kind}"))),
        };
        if has_attrs {
            attrs = attributes(child(self)?)?;
        }
        Ok(Object {
            data,
            attrs,
            ..Object::default()
        })
    }

    fn environment(&mut self, depth: usize) -> Result<Object> {
        if !matches!(self.int()?, 0 | 1) {
            return Err(bad("invalid environment lock flag"));
        }
        let index = self.references.len();
        self.references.push(Reference::Environment(HashMap::new()));
        if !matches!(self.object(depth)?.data, Data::EmptyEnvironment) {
            return Err(bad("ExpressionSet environments must have an empty parent"));
        }
        let mut bindings = attributes(self.object(depth)?)?;
        match self.object(depth)?.data {
            Data::Nil => (),
            Data::List(buckets) => {
                for bucket in buckets {
                    for (name, value) in attributes(bucket)? {
                        if bindings.insert(name, value).is_some() {
                            return Err(bad("duplicate environment binding"));
                        }
                    }
                }
            }
            _ => return Err(bad("invalid environment hash table")),
        }
        let attrs = attributes(self.object(depth)?)?;
        self.references[index] = Reference::Environment(bindings);
        Ok(Object {
            data: Data::Environment(index),
            attrs,
            ..Object::default()
        })
    }

    fn sequence(class: &str, state: Data) -> Result<Data> {
        let state: Vec<f64> = match state {
            Data::Real(v) => v,
            Data::Int(v) if class == "compact_intseq" => v.into_iter().map(f64::from).collect(),
            _ => return Err(bad("invalid compact sequence state")),
        };
        let [n, first, step] = state.as_slice() else {
            return Err(bad("invalid compact sequence state"));
        };
        if !(0.0..=4_503_599_627_370_496.0).contains(n)
            || n.fract() != 0.0
            || !matches!(*step, -1.0 | 1.0)
            || !first.is_finite()
        {
            return Err(bad("invalid compact sequence length or bounds"));
        }
        let integer = match class {
            "compact_realseq" => false,
            "compact_intseq" => {
                let fits = |v| v > f64::from(i32::MIN) && v <= f64::from(i32::MAX);
                if first.fract() != 0.0
                    || !fits(*first)
                    || (*n != 0.0 && !fits(first + (n - 1.0) * step))
                {
                    return Err(bad("compact integer sequence exceeds R integer range"));
                }
                true
            }
            _ => return Err(bad("unsupported ALTREP class")),
        };
        Ok(Data::Sequence(Sequence {
            len: *n as u64,
            first: *first,
            step: *step,
            integer,
        }))
    }
}

fn attributes(mut node: Object) -> Result<HashMap<Arc<str>, Object>> {
    let mut attrs = HashMap::new();
    loop {
        match node.data {
            Data::Nil => return Ok(attrs),
            Data::Pair(pair) => {
                let Data::Symbol(name) = pair.tag.data else {
                    return Err(bad("invalid attribute tag"));
                };
                if attrs.insert(name, pair.head).is_some() {
                    return Err(bad("duplicate attribute"));
                }
                node = pair.tail;
            }
            _ => return Err(bad("invalid attributes")),
        }
    }
}

impl Object {
    fn strings(&self, attr: &str) -> Option<&[Option<String>]> {
        match &self.attrs.get(attr)?.data {
            Data::Strings(v) => Some(v),
            _ => None,
        }
    }

    fn has_class(&self, class: &str) -> bool {
        self.strings("class")
            .is_some_and(|v| v.iter().any(|s| s.as_deref() == Some(class)))
    }

    fn member(&self, name: &str) -> Result<&Self> {
        let Data::List(list) = &self.data else {
            return Err(bad("path traverses a non-list"));
        };
        let names = self
            .strings("names")
            .filter(|names| names.len() == list.len())
            .ok_or_else(|| bad("path traverses a list without matching names"))?;
        let members = self.members.get_or_init(|| {
            let mut members = HashMap::new();
            for (index, key) in names.iter().enumerate() {
                if let Some(key) = key {
                    members
                        .entry(key.clone())
                        .and_modify(|position| *position = None)
                        .or_insert(Some(index));
                }
            }
            members
        });
        match members.get(name) {
            Some(Some(index)) => Ok(&list[*index]),
            Some(None) => Err(bad(&format!("ambiguous member {name:?}"))),
            None => Err(bad(&format!("missing member {name:?}"))),
        }
    }

    fn dimensions(&self) -> Result<Option<(usize, usize)>> {
        let Some(dim) = self.attrs.get("dim") else {
            return Ok(None);
        };
        if dim.data.len() == Some(2) {
            if let (Some(rows), Some(columns)) = (dim.data.integer_at(0), dim.data.integer_at(1)) {
                if rows >= 0 && columns >= 0 {
                    return Ok(Some((rows as usize, columns as usize)));
                }
            }
        }
        Err(bad("invalid matrix dimensions"))
    }

    fn component(&self, selector: &Selector, control: &mut dyn Control) -> Result<Component> {
        let mut dims = self.dimensions()?;
        let (mut values, mut valid) = if let Some(axis) = selector.axis {
            let Some((rows, columns)) = dims.take() else {
                return Err(bad("axis requires a matrix"));
            };
            let Some(Data::List(names)) = self.attrs.get("dimnames").map(|o| &o.data) else {
                return Err(bad("matrix has no dimension names"));
            };
            if names.len() != 2 {
                return Err(bad("invalid matrix dimension names"));
            }
            let Some(names @ (Data::Strings(_) | Data::DeferredStrings(_))) =
                names.get(axis).map(|o| &o.data)
            else {
                return Err(bad("matrix axis has no names"));
            };
            let length = [rows, columns][axis];
            if names.len() != Some(length) || rows.checked_mul(columns) != self.data.len() {
                return Err(bad("invalid matrix shape or dimension names"));
            }
            names.string_values(control)?
        } else if self.has_class("factor") {
            let Data::Int(codes) = &self.data else {
                return Err(bad("invalid factor codes"));
            };
            let levels = self
                .attrs
                .get("levels")
                .map(|levels| &levels.data)
                .filter(|levels| matches!(levels, Data::Strings(_) | Data::DeferredStrings(_)))
                .ok_or_else(|| bad("invalid or missing factor levels"))?;
            let labels = codes
                .iter()
                .map(|&code| {
                    if code == i32::MIN {
                        return Ok(None);
                    }
                    let index = code
                        .checked_sub(1)
                        .and_then(|i| usize::try_from(i).ok())
                        .filter(|&i| levels.len().is_some_and(|len| i < len))
                        .ok_or_else(|| bad("factor code out of range"))?;
                    levels.string_at(index)
                })
                .collect::<Result<Vec<_>>>()?;
            strings(&labels)
        } else {
            let base_matrix = dims.is_some()
                && self.strings("class").is_some_and(|classes| {
                    !classes.is_empty()
                        && classes
                            .iter()
                            .all(|class| matches!(class.as_deref(), Some("matrix" | "array")))
                });
            if self.attrs.contains_key("class") && !base_matrix {
                return Err(bad("unsupported class on selected value"));
            }
            match &self.data {
                Data::Int(v) => (
                    Values::Int64(
                        v.iter()
                            .map(|&n| if n == i32::MIN { 0 } else { i64::from(n) })
                            .collect(),
                    ),
                    v.iter().map(|&n| n != i32::MIN).collect(),
                ),
                Data::Real(v) => {
                    if v.iter().any(|value| value.is_infinite()) {
                        return Err(bad("infinite numeric value"));
                    }
                    let valid: Vec<_> = v
                        .iter()
                        .map(|x| !(x.is_nan() && x.to_bits() as u32 == 1954))
                        .collect();
                    (
                        Values::Float64(
                            v.iter()
                                .zip(&valid)
                                .map(|(&x, &ok)| if ok { x } else { 0.0 })
                                .collect(),
                        ),
                        valid,
                    )
                }
                Data::Bool(v) => {
                    if v.iter().any(|&x| !matches!(x, 0 | 1 | i32::MIN)) {
                        return Err(bad("invalid logical value"));
                    }
                    (
                        Values::Bool(v.iter().map(|&n| n == 1).collect()),
                        v.iter().map(|&n| n != i32::MIN).collect(),
                    )
                }
                Data::Strings(_) | Data::DeferredStrings(_) => self.data.string_values(control)?,
                Data::Sequence(sequence) => sequence.values(control)?,
                _ => return Err(bad("expected an atomic vector or matrix")),
            }
        };
        let shape = if let Some((rows, columns)) = dims {
            if rows.checked_mul(columns) != Some(values.len()) {
                return Err(bad("invalid matrix dimensions"));
            }
            fn reorder<T: Clone>(v: &[T], rows: usize, columns: usize) -> Vec<T> {
                if v.is_empty() {
                    return Vec::new();
                }
                (0..v.len())
                    .map(|i| v[(i % columns) * rows + i / columns].clone())
                    .collect()
            }
            values = match values {
                Values::Float64(v) => Values::Float64(reorder(&v, rows, columns)),
                Values::Int64(v) => Values::Int64(reorder(&v, rows, columns)),
                Values::Bool(v) => Values::Bool(reorder(&v, rows, columns)),
                Values::String(v) => Values::String(reorder(&v, rows, columns)),
                Values::UInt8(v) => Values::UInt8(reorder(&v, rows, columns)),
            };
            valid = reorder(&valid, rows, columns);
            Shape::Dense {
                rows: rows as u64,
                columns: columns as u64,
            }
        } else {
            Shape::Vector
        };
        Ok(Component {
            name: selector.name.clone(),
            shape,
            values,
            valid,
        })
    }
}

fn strings(v: &[Option<String>]) -> (Values, Vec<bool>) {
    (
        Values::String(v.iter().map(|s| s.clone().unwrap_or_default()).collect()),
        v.iter().map(Option::is_some).collect(),
    )
}

/// Decode one decompressed RDS stream using the version 1 representation.
pub fn decode_rds_v1<R: Read>(
    input: R,
    options: &RdsOptions,
    control: &mut dyn Control,
) -> Result<Vec<Component>> {
    let mut reader = read_header(input, control, false)?;
    let root = reader.object(0)?;
    check_end(&mut reader.input)?;
    select_components(&root, options, reader.control)
}

/// Decode one named object from a decompressed XDR workspace.
pub fn decode_rdata_v1<R: Read>(
    input: R,
    options: &RDataOptions,
    control: &mut dyn Control,
) -> Result<Vec<Component>> {
    let decode = || {
        let mut reader = read_header(input, control, true)?;
        reader.expression_set = options.expression_set;
        let mut selected = None;
        loop {
            reader.control.checkpoint()?;
            let flags = reader.int()? as u32;
            if matches!(flags, 0 | 254) {
                break;
            }
            // save() writes a chain of tagged, attribute-free pairlist nodes.
            if flags & 255 != 2 || flags & (512 | 1024) != 1024 {
                return Err(bad("expected a tagged workspace entry"));
            }
            let Data::Symbol(name) = reader.object(1)?.data else {
                return Err(bad("invalid workspace object name"));
            };
            let value = reader.object(1)?;
            if name.as_ref() == options.object && selected.replace(value).is_some() {
                return Err(bad(&format!(
                    "ambiguous workspace object {:?}",
                    options.object
                )));
            }
        }
        check_end(&mut reader.input)?;
        let root = selected
            .ok_or_else(|| bad(&format!("missing workspace object {:?}", options.object)))?;
        if options.expression_set {
            let eset = ExpressionSet::new(&root, &reader.references)?;
            options
                .selection
                .selectors
                .iter()
                .map(|selector| eset.component(selector, reader.control))
                .collect()
        } else {
            select_components(&root, &options.selection, reader.control)
        }
    };
    decode().map_err(|error| {
        if let Some(message) = error.to_string().strip_prefix("RDS: ") {
            Error::new(error.kind, format!("RData: {message}"))
        } else {
            error
        }
    })
}

fn read_header<R: Read>(
    input: R,
    control: &mut dyn Control,
    workspace: bool,
) -> Result<Reader<'_, R>> {
    let mut reader = Reader {
        input,
        control,
        version: 0,
        encoding: String::new(),
        references: Vec::new(),
        expression_set: false,
    };
    reader.control.checkpoint()?;
    let workspace_version = if workspace {
        match &reader.bytes::<5>()? {
            b"RDX2\n" => Some(2),
            b"RDX3\n" => Some(3),
            _ => return Err(bad("expected an XDR workspace header")),
        }
    } else {
        None
    };
    if reader.bytes::<2>()? != *b"X\n" {
        return Err(bad("expected an XDR serialization header"));
    }
    reader.version = reader.int()?;
    if !matches!(reader.version, 2 | 3) {
        return Err(bad("unsupported serialization version"));
    }
    if workspace_version.is_some_and(|version| version != reader.version) {
        return Err(bad("workspace and serialization versions disagree"));
    }
    reader.bytes::<8>()?;
    if reader.version == 3 {
        let size = reader.length()?;
        if size > 1000 {
            return Err(bad("invalid native encoding length"));
        }
        reader.encoding = reader.string(size, false, false)?;
    }
    Ok(reader)
}

fn check_end(input: &mut impl Read) -> Result<()> {
    if input.read(&mut [0]).map_err(|e| bad(&e.to_string()))? != 0 {
        return Err(bad("trailing bytes"));
    }
    Ok(())
}

fn select_components(
    root: &Object,
    options: &RdsOptions,
    control: &mut dyn Control,
) -> Result<Vec<Component>> {
    if options.table && !root.has_class("data.frame") {
        return Err(bad("table layout requires a data frame"));
    }
    let mut components = Vec::with_capacity(options.selectors.len());
    for selector in &options.selectors {
        control.checkpoint()?;
        let target = selector
            .path
            .iter()
            .try_fold(root, |obj, name| obj.member(name))?;
        let component = target.component(selector, control)?;
        if options.table
            && (!matches!(component.shape, Shape::Vector)
                || components
                    .first()
                    .is_some_and(|first: &Component| first.values.len() != component.values.len()))
        {
            return Err(bad("table columns must be vectors of equal length"));
        }
        components.push(component);
    }
    Ok(components)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oversized_sequence_is_valid_until_selected() {
        let data =
            Reader::<&[u8]>::sequence("compact_intseq", Data::Real(vec![50_000_001.0, 1.0, 1.0]))
                .unwrap();
        let Data::Sequence(sequence) = data else {
            panic!("expected a compact sequence");
        };
        assert_eq!(sequence.len, 50_000_001);
        assert!(sequence.values(&mut || Ok(())).is_err());
    }

    #[test]
    fn member_lookup_distinguishes_duplicate_and_missing_names() {
        let object = Object {
            data: Data::List((0..3).map(|_| Object::default()).collect()),
            attrs: HashMap::from([(
                Arc::from("names"),
                Object {
                    data: Data::Strings(vec![
                        Some("duplicate".into()),
                        Some("unique".into()),
                        Some("duplicate".into()),
                    ]),
                    ..Object::default()
                },
            )]),
            ..Object::default()
        };
        assert!(object.member("unique").is_ok());
        assert!(object
            .member("duplicate")
            .err()
            .unwrap()
            .to_string()
            .contains("ambiguous"));
        assert!(object
            .member("absent")
            .err()
            .unwrap()
            .to_string()
            .contains("missing"));
    }
}
