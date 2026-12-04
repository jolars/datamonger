use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::BufReader;

use jiff::{
    civil::{date, DateTime, DateTimeRound},
    SignedDuration, Unit,
};
use quick_xml::{
    events::{BytesStart, Event},
    name::ResolveResult,
    NsReader,
};
use serde_json::Value;

use crate::{
    compression::open_zip_member, Component, Control, DataType, Error, ErrorKind, Result, Shape,
    Values,
};

/// The worksheet name and declared columns of an XLSX version 1 recipe.
pub struct XlsxOptions {
    sheet: String,
    columns: Vec<(String, DataType, bool)>,
}

fn invalid(message: impl std::fmt::Display) -> Error {
    Error::new(ErrorKind::Decode, message.to_string())
}

impl XlsxOptions {
    /// Parse and validate a JSON worksheet recipe.
    pub fn from_json_str(json: &str) -> Result<Self> {
        fn options(value: Value) -> Option<XlsxOptions> {
            let object = value.as_object()?;
            if object.len() != 2 {
                return None;
            }
            let sheet = object.get("sheet")?.as_str()?;
            let entries = object.get("columns")?.as_array()?;
            if sheet.is_empty() || sheet.contains('\0') || !(1..=16_384).contains(&entries.len()) {
                return None;
            }
            let mut names = HashSet::new();
            let mut columns = Vec::new();
            for entry in entries {
                let entry = entry.as_object()?;
                let name = entry.get("name")?.as_str()?;
                let dtype = match entry.get("type")?.as_str()? {
                    "string" => DataType::String,
                    "int64" => DataType::Int64,
                    "float64" => DataType::Float64,
                    "bool" => DataType::Bool,
                    _ => return None,
                };
                let datetime = entry.contains_key("format");
                if entry.len() != 2 + usize::from(datetime)
                    || (datetime
                        && (dtype != DataType::String || entry["format"] != "excel-datetime"))
                    || name.is_empty()
                    || name.contains('\0')
                    || !names.insert(name)
                {
                    return None;
                }
                columns.push((name.to_owned(), dtype, datetime));
            }
            Some(XlsxOptions {
                sheet: sheet.to_owned(),
                columns,
            })
        }

        serde_json::from_str(json)
            .ok()
            .and_then(options)
            .ok_or_else(|| Error::new(ErrorKind::UnsupportedDecoder, "invalid XLSX options"))
    }
}

fn attr(element: &BytesStart<'_>, name: &[u8]) -> Result<Option<String>> {
    element
        .try_get_attribute(name)
        .map_err(invalid)?
        .map(|attribute| {
            attribute
                .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                .map(|value| value.into_owned())
                .map_err(invalid)
        })
        .transpose()
}

fn scan(
    file: &File,
    part: &str,
    control: &mut dyn Control,
    mut visit: impl FnMut(Event<'_>, usize) -> Result<()>,
) -> Result<()> {
    let source = open_zip_member(file.try_clone()?, part, true)?;
    let source = encoding_rs_io::DecodeReaderBytesBuilder::new()
        .utf8_passthru(true)
        .build(source);
    let mut reader = NsReader::from_reader(BufReader::new(source));
    reader.config_mut().expand_empty_elements = true;
    let mut buffer = Vec::new();
    let mut events = 0;
    let mut depth = 0_usize;
    let mut root = false;
    let mut skipped_depth = None;
    loop {
        if events % 4096 == 0 {
            control.checkpoint()?;
        }
        let (namespace, event) = reader
            .read_resolved_event_into(&mut buffer)
            .map_err(invalid)?;
        match event {
            Event::Eof if root && depth == 0 => return Ok(()),
            Event::Eof => return Err(invalid("incomplete XLSX XML part")),
            Event::Start(ref element) => {
                if depth == 0 && std::mem::replace(&mut root, true) {
                    return Err(invalid("multiple roots in XLSX XML part"));
                }
                depth += 1;
                if skipped_depth.is_none() {
                    let recognized = matches!(namespace, ResolveResult::Bound(ns) if matches!(
                        ns.as_ref(),
                        b"http://schemas.openxmlformats.org/spreadsheetml/2006/main"
                            | b"http://purl.oclc.org/ooxml/spreadsheetml/main"
                            | b"http://schemas.openxmlformats.org/package/2006/relationships"
                    ));
                    if recognized && element.local_name().as_ref() != b"extLst" {
                        visit(event, depth)?;
                    } else {
                        skipped_depth = Some(depth);
                    }
                }
            }
            Event::End(_) => {
                if skipped_depth == Some(depth) {
                    skipped_depth = None;
                } else if skipped_depth.is_none() {
                    visit(event, depth)?;
                }
                depth = depth
                    .checked_sub(1)
                    .ok_or_else(|| invalid("unmatched XML end tag"))?;
            }
            Event::DocType(_) => return Err(invalid("unexpected XLSX XML doctype")),
            _ if skipped_depth.is_none() => visit(event, depth)?,
            _ => {}
        }
        events += 1;
        buffer.clear();
    }
}

fn text(event: &Event<'_>, output: &mut String) -> Result<()> {
    match event {
        Event::Text(value) => output.push_str(&value.xml10_content().map_err(invalid)?),
        Event::CData(value) => output.push_str(&value.xml10_content().map_err(invalid)?),
        Event::GeneralRef(reference) => {
            if let Some(ch) = reference.resolve_char_ref().map_err(invalid)? {
                output.push(ch);
            } else {
                let name = reference.decode().map_err(invalid)?;
                let entity = quick_xml::escape::resolve_xml_entity(&name)
                    .ok_or_else(|| invalid("invalid XLSX XML entity"))?;
                output.push_str(entity);
            }
        }
        _ => {}
    }
    Ok(())
}

struct Relationship {
    kind: String,
    target: String,
    external: bool,
}

fn relationships(
    file: &File,
    part: &str,
    control: &mut dyn Control,
) -> Result<HashMap<String, Relationship>> {
    let mut relationships = HashMap::new();
    scan(file, part, control, |event, _| {
        if let Event::Start(element) = event {
            if element.local_name().as_ref() == b"Relationship" {
                let required = |key| {
                    attr(&element, key)?.ok_or_else(|| invalid("incomplete XLSX relationship"))
                };
                let edge = Relationship {
                    kind: required(b"Type")?,
                    target: required(b"Target")?,
                    external: attr(&element, b"TargetMode")?.as_deref() == Some("External"),
                };
                if relationships.insert(required(b"Id")?, edge).is_some() {
                    return Err(invalid("duplicate XLSX relationship ID"));
                }
            }
        }
        Ok(())
    })?;
    Ok(relationships)
}

fn by_kind<'a>(
    edges: &'a HashMap<String, Relationship>,
    kind: &str,
) -> Result<Option<&'a Relationship>> {
    let mut matches = edges
        .values()
        .filter(|edge| edge.kind.rsplit('/').next() == Some(kind));
    let found = matches.next();
    if matches.next().is_some() {
        return Err(invalid(format!("ambiguous XLSX {kind} relationship")));
    }
    Ok(found)
}

fn target(base: &str, edge: &Relationship) -> Result<String> {
    let path = &edge.target;
    if edge.external || path.contains(['\\', ':', '#', '?', '\0']) || path.is_empty() {
        return Err(invalid("invalid internal XLSX part target"));
    }
    let mut parts = Vec::new();
    if !path.starts_with('/') && !base.is_empty() {
        parts.extend(base.split('/'));
    }
    for part in path.trim_start_matches('/').split('/') {
        match part {
            "." => {}
            ".." if parts.pop().is_some() => {}
            ".." | "" => return Err(invalid("invalid relative XLSX part target")),
            _ => parts.push(part),
        }
    }
    if parts.is_empty() {
        return Err(invalid("empty XLSX part target"));
    }
    Ok(parts.join("/"))
}

fn shared_strings(file: &File, part: &str, control: &mut dyn Control) -> Result<Vec<String>> {
    let mut strings = Vec::new();
    let mut current = String::new();
    let mut run = String::new();
    let mut reading = false;
    let mut phonetic = false;
    scan(file, part, control, |event, _| {
        match &event {
            Event::Start(e) if e.local_name().as_ref() == b"rPh" => phonetic = true,
            Event::End(e) if e.local_name().as_ref() == b"rPh" => phonetic = false,
            Event::Start(e) if e.local_name().as_ref() == b"t" => reading = !phonetic,
            Event::End(e) if reading && e.local_name().as_ref() == b"t" => {
                current.push_str(&decode_escapes(&run)?);
                run.clear();
                reading = false;
            }
            Event::End(e) if e.local_name().as_ref() == b"si" => {
                strings.push(std::mem::take(&mut current))
            }
            _ if reading => text(&event, &mut run)?,
            _ => {}
        }
        Ok(())
    })?;
    Ok(strings)
}

fn coordinate(address: &str) -> Option<(usize, usize)> {
    let digits = address.find(|ch: char| !ch.is_ascii_uppercase())?;
    if !(1..=3).contains(&digits) {
        return None;
    }
    let column = address[..digits]
        .bytes()
        .fold(0, |col, ch| col * 26 + usize::from(ch - b'A' + 1));
    let row = address[digits..].parse().ok()?;
    ((1..=1_048_576).contains(&row) && column <= 16_384).then_some((row, column))
}

fn datetime(serial: f64, mac: bool) -> Result<String> {
    const DAY_MS: i64 = 86_400_000;
    if !(0.0..3_000_000.0).contains(&serial) {
        return Err(invalid("Excel date serial is out of range"));
    }
    let mut millis = (serial * DAY_MS as f64).round() as i64;
    let epoch = if mac {
        date(1904, 1, 1)
    } else {
        if serial.floor() == 60.0 {
            return Err(invalid("Excel date serial 60 has no Gregorian date"));
        }
        if serial >= 61.0 {
            millis -= DAY_MS;
        }
        date(1899, 12, 31)
    };
    let value = epoch
        .at(0, 0, 0, 0)
        .checked_add(SignedDuration::from_millis(millis))
        .map_err(invalid)?;
    Ok(value.to_string())
}

fn iso_datetime(value: &str) -> Result<String> {
    // ISO dates retain their displayed civil time even when a source offset is present.
    let value = value.strip_suffix('Z').unwrap_or(value);
    let datetime = if value.len() == 10 {
        value
            .parse::<jiff::civil::Date>()
            .map_err(invalid)?
            .at(0, 0, 0, 0)
    } else {
        value.parse::<DateTime>().map_err(invalid)?
    };
    Ok(datetime
        .round(DateTimeRound::new().smallest(Unit::Millisecond))
        .map_err(invalid)?
        .to_string())
}

fn escaped_unit(value: &str) -> Option<u16> {
    let escape = value.as_bytes().get(..7)?;
    if &escape[..2] != b"_x" || escape[6] != b'_' {
        return None;
    }
    let digits = value.get(2..6)?;
    if !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    u16::from_str_radix(digits, 16).ok()
}

fn decode_escapes(mut value: &str) -> Result<std::borrow::Cow<'_, str>> {
    if !value.contains("_x") {
        return Ok(value.into());
    }
    let mut output = String::new();
    while let Some(index) = value.find("_x") {
        output.push_str(&value[..index]);
        value = &value[index..];
        let Some(unit) = escaped_unit(value) else {
            output.push('_');
            value = &value[1..];
            continue;
        };
        value = &value[7..];
        let mut units = [unit, 0];
        let count = if (0xD800..=0xDBFF).contains(&unit) {
            units[1] = escaped_unit(value).ok_or_else(|| invalid("unpaired XLSX surrogate"))?;
            value = &value[7..];
            2
        } else {
            1
        };
        for ch in char::decode_utf16(units[..count].iter().copied()) {
            output.push(ch.map_err(invalid)?);
        }
    }
    output.push_str(value);
    Ok(output.into())
}

fn fill(component: &mut Component, len: usize) {
    component.valid.resize(len, false);
    match &mut component.values {
        Values::String(values) => values.resize_with(len, String::new),
        Values::Int64(values) => values.resize(len, 0),
        Values::Float64(values) => values.resize(len, 0.0),
        Values::Bool(values) => values.resize(len, false),
        Values::UInt8(values) => values.resize(len, 0),
    }
}

fn append(
    component: &mut Component,
    kind: &str,
    value: &str,
    date_column: bool,
    mac: bool,
) -> Result<()> {
    let number = || {
        if kind == "n" {
            let parsed = value.trim().parse::<f64>().map_err(invalid)?;
            if parsed.is_finite() {
                return Ok(parsed);
            }
            return Err(invalid("non-finite XLSX numeric cell"));
        }
        Err(invalid("expected a numeric XLSX cell"))
    };
    let string = matches!(kind, "s" | "str" | "inlineStr" | "d");
    match &mut component.values {
        Values::String(values) if kind == "n" && date_column => {
            values.push(datetime(number()?, mac)?)
        }
        Values::String(values) if kind == "d" && date_column => values.push(iso_datetime(value)?),
        Values::String(values) if string && !date_column => values.push(value.to_owned()),
        Values::String(values) if kind == "n" => values.push(number()?.to_string()),
        Values::Float64(values) => values.push(number()?),
        Values::Int64(values) => {
            let number = number()?;
            if number.fract() != 0.0 || !(i64::MIN as f64..-(i64::MIN as f64)).contains(&number) {
                return Err(invalid(
                    "XLSX cell is outside the int64 range or fractional",
                ));
            }
            values.push(number as i64);
        }
        Values::Bool(values) if kind == "b" && matches!(value, "0" | "1") => {
            values.push(value == "1")
        }
        _ => return Err(invalid("XLSX cell type disagrees with the declared column")),
    }
    component.valid.push(true);
    Ok(())
}

#[derive(Default)]
struct Cell {
    column: usize,
    kind: String,
    value: String,
    present: bool,
}

/// Decode a verified, direct XLSX artifact into ordered table columns.
pub fn decode_xlsx_v1(
    file: File,
    options: &XlsxOptions,
    control: &mut dyn Control,
) -> Result<Vec<Component>> {
    let roots = relationships(&file, "_rels/.rels", control)?;
    let workbook = target(
        "",
        by_kind(&roots, "officeDocument")?.ok_or_else(|| invalid("missing XLSX workbook"))?,
    )?;
    let (base, name) = workbook.rsplit_once('/').unwrap_or(("", &workbook));
    let prefix = if base.is_empty() {
        String::new()
    } else {
        format!("{base}/")
    };
    let edges = relationships(&file, &format!("{prefix}_rels/{name}.rels"), control)?;
    let mut sheet = None;
    let mut mac = false;
    scan(&file, &workbook, control, |event, _| {
        if let Event::Start(element) = event {
            match element.local_name().as_ref() {
                b"workbookPr" => {
                    mac = match attr(&element, b"date1904")?.as_deref() {
                        Some("1" | "true") => true,
                        None | Some("0" | "false") => false,
                        _ => return Err(invalid("invalid XLSX date system")),
                    }
                }
                b"sheet" if attr(&element, b"name")?.as_deref() == Some(&options.sheet) => {
                    let mut id = None;
                    for attribute in element.attributes() {
                        let attribute = attribute.map_err(invalid)?;
                        if attribute.key.local_name().as_ref() == b"id" {
                            id = Some(
                                attribute
                                    .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                                    .map_err(invalid)?
                                    .into_owned(),
                            );
                        }
                    }
                    if sheet.is_some() {
                        return Err(invalid("duplicate XLSX worksheet name"));
                    }
                    sheet = Some(id.ok_or_else(|| invalid("missing XLSX worksheet ID"))?);
                }
                _ => {}
            }
        }
        Ok(())
    })?;
    let relation = sheet
        .and_then(|id| edges.get(&id))
        .filter(|edge| edge.kind.rsplit('/').next() == Some("worksheet"))
        .ok_or_else(|| invalid(format!("XLSX worksheet {:?} not found", options.sheet)))?;
    let sheet = target(base, relation)?;
    let strings = match by_kind(&edges, "sharedStrings")? {
        Some(edge) => shared_strings(&file, &target(base, edge)?, control)?,
        None => Vec::new(),
    };

    let mut components: Vec<_> = options
        .columns
        .iter()
        .map(|(name, dtype, _)| Component {
            name: name.clone(),
            shape: Shape::Vector,
            values: Values::empty(*dtype),
            valid: Vec::new(),
        })
        .collect();
    let width = components.len();
    let mut row = 0;
    let mut column = 0;
    let mut header_count = 0;
    let mut length = 0;
    let mut in_data = false;
    let mut in_row = false;
    let mut reading = false;
    let mut phonetic = false;
    let mut cell = None::<Cell>;
    let mut inline_run = String::new();

    scan(&file, &sheet, control, |event, depth| {
        match &event {
            Event::Start(e) if e.local_name().as_ref() == b"sheetData" && depth == 2 => {
                in_data = true
            }
            Event::End(e) if e.local_name().as_ref() == b"sheetData" && depth == 2 => {
                in_data = false
            }
            Event::Start(e) if in_data && depth == 3 && e.local_name().as_ref() == b"row" => {
                let next = attr(e, b"r")?.map_or(Ok(row + 1), |r| r.parse().map_err(invalid))?;
                if in_row || next <= row || next > 1_048_576 {
                    return Err(invalid("invalid XLSX row order"));
                }
                row = next;
                column = 0;
                in_row = true;
            }
            Event::End(e) if in_row && depth == 3 && e.local_name().as_ref() == b"row" => {
                in_row = false
            }
            Event::Start(e) if in_row && depth == 4 && e.local_name().as_ref() == b"c" => {
                let (r, c) = match attr(e, b"r")? {
                    Some(address) => {
                        coordinate(&address).ok_or_else(|| invalid("invalid XLSX cell address"))?
                    }
                    None => (row, column + 1),
                };
                if cell.is_some() || r != row || c <= column || c > 16_384 {
                    return Err(invalid("invalid XLSX cell order"));
                }
                column = c;
                cell = Some(Cell {
                    column: c,
                    kind: attr(e, b"t")?.unwrap_or_else(|| "n".to_owned()),
                    ..Cell::default()
                });
            }
            Event::Start(e) if cell.is_some() && e.local_name().as_ref() == b"rPh" => {
                phonetic = true
            }
            Event::End(e) if cell.is_some() && e.local_name().as_ref() == b"rPh" => {
                phonetic = false
            }
            Event::Start(e)
                if cell.is_some()
                    && !phonetic
                    && matches!(e.local_name().as_ref(), b"v" | b"t" | b"is") =>
            {
                if let Some(cell) = cell.as_mut() {
                    cell.present = true;
                    reading = e.local_name().as_ref() != b"is";
                }
            }
            Event::End(e) if reading && e.local_name().as_ref() == b"t" => {
                if let Some(cell) = cell.as_mut() {
                    cell.value.push_str(&decode_escapes(&inline_run)?);
                    inline_run.clear();
                }
                reading = false;
            }
            Event::End(e) if e.local_name().as_ref() == b"v" => reading = false,
            Event::End(e) if depth == 4 && e.local_name().as_ref() == b"c" => {
                let Some(cell) = cell.take() else {
                    return Ok(());
                };
                if !cell.present || (cell.kind == "n" && cell.value.is_empty()) {
                    return Ok(());
                }
                let index = cell.column - 1;
                if index >= width {
                    return Err(invalid(format!(
                        "populated cell beyond declared columns at row {row}"
                    )));
                }
                let decoded;
                let value = if cell.kind == "s" {
                    let reference = cell.value.parse::<usize>().map_err(invalid)?;
                    strings
                        .get(reference)
                        .ok_or_else(|| invalid("invalid XLSX shared string reference"))?
                } else if cell.kind == "str" {
                    decoded = decode_escapes(&cell.value)?;
                    decoded.as_ref()
                } else {
                    &cell.value
                };
                if row == 1 {
                    if !matches!(cell.kind.as_str(), "s" | "str" | "inlineStr")
                        || value != components[index].name
                    {
                        return Err(invalid("XLSX header disagrees with declared columns"));
                    }
                    header_count += 1;
                } else {
                    let component = &mut components[index];
                    fill(component, row - 2);
                    append(component, &cell.kind, value, options.columns[index].2, mac).map_err(
                        |error| invalid(format!("XLSX row {row}, column {}: {error}", index + 1)),
                    )?;
                    length = row - 1;
                }
            }
            _ if reading => {
                if let Some(cell) = cell.as_mut() {
                    if cell.kind == "inlineStr" {
                        text(&event, &mut inline_run)?;
                    } else {
                        text(&event, &mut cell.value)?;
                    }
                }
            }
            _ => {}
        }
        Ok(())
    })?;
    if header_count != width {
        return Err(invalid("XLSX header disagrees with declared columns"));
    }
    for component in &mut components {
        fill(component, length);
    }
    Ok(components)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canonical_sha256;
    use std::path::Path;

    #[test]
    fn workbook_matches_independent_digest() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/conformance");
        let fixture: serde_json::Value =
            serde_json::from_slice(&std::fs::read(root.join("xlsx.json")).unwrap()).unwrap();
        let recipe = &fixture["manifest"]["representation"];
        let options = XlsxOptions::from_json_str(&recipe["options"].to_string()).unwrap();
        let open = || File::open(root.join("artifacts/table.xlsx")).unwrap();
        let components = decode_xlsx_v1(open(), &options, &mut || Ok(())).unwrap();
        use std::fmt::Write as _;
        let mut digest = String::new();
        for byte in canonical_sha256(&components).unwrap() {
            write!(digest, "{byte:02x}").unwrap();
        }
        assert_eq!(digest, recipe["expect"]["verification"][0]["digest"]);
        let error = decode_xlsx_v1(open(), &options, &mut || {
            Err(Error::new(ErrorKind::Interrupted, "cancelled"))
        })
        .unwrap_err();
        assert_eq!(error.kind, ErrorKind::Interrupted);
    }

    #[test]
    fn text_escapes_and_xml_line_endings() {
        assert_eq!(decode_escapes("_x005F_x000D_").unwrap(), "_x000D_");
        assert_eq!(decode_escapes("_xD83D__xDE00__x000D_").unwrap(), "😀\r");
        let mut output = String::new();
        text(
            &Event::CData(quick_xml::events::BytesCData::new("one\r\ntwo")),
            &mut output,
        )
        .unwrap();
        assert_eq!(output, "one\ntwo");
    }

    #[test]
    fn excel_date_systems_and_leap_day() {
        assert_eq!(
            datetime(40_513.351_388_888_89, false).unwrap(),
            "2010-12-01T08:26:00"
        );
        assert_eq!(datetime(1.5, true).unwrap(), "1904-01-02T12:00:00");
        assert_eq!(datetime(59.0, false).unwrap(), "1900-02-28T00:00:00");
        assert_eq!(datetime(61.0, false).unwrap(), "1900-03-01T00:00:00");
        assert!(datetime(60.0, false).is_err());
        assert_eq!(
            datetime(59.999_999_999, false).unwrap(),
            "1900-03-01T00:00:00"
        );
        assert!(datetime(60.999_999_999, false).is_err());
    }
}
