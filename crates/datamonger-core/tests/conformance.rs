use std::fs::File;
use std::io::{BufReader, Cursor, Read, Write};
use std::path::{Path, PathBuf};

use datamonger_core::*;
use serde_json::Value;

#[test]
fn parquet_matches_the_golden_digest() {
    let case = document("parquet.json");
    let recipe = &case["manifest"]["representation"];
    let options = ParquetOptions::from_json_str(&recipe["options"].to_string()).unwrap();
    let path = fixtures().join(case["artifact_paths"]["data"].as_str().unwrap());
    let components =
        decode_parquet_v1(File::open(&path).unwrap(), &options, &mut || Ok(())).unwrap();
    let expected = recipe["expect"]["verification"][0]["digest"]
        .as_str()
        .unwrap();
    assert_eq!(hex(&canonical_sha256(&components).unwrap()), expected);
    let Values::Float64(reading) = &components[4].values else {
        panic!("expected float64 readings");
    };
    assert_eq!(reading[1].to_bits(), f64::NAN.to_bits());

    let mut checkpoints = 0;
    let error = decode_parquet_v1(File::open(&path).unwrap(), &options, &mut || {
        checkpoints += 1;
        if checkpoints == 3 {
            return Err(Error::new(ErrorKind::Interrupted, "interrupted"));
        }
        Ok(())
    })
    .unwrap_err();
    assert_eq!(error.kind, ErrorKind::Interrupted);
}

#[test]
fn parquet_retains_columns_in_an_empty_table() {
    let options =
        ParquetOptions::from_json_str(r#"{"columns":[{"name":"label","type":"string"}]}"#).unwrap();
    let file = File::open(fixtures().join("artifacts/parquet-empty.parquet")).unwrap();
    let components = decode_parquet_v1(file, &options, &mut || Ok(())).unwrap();
    assert_eq!(components.len(), 1);
    assert_eq!(components[0].name, "label");
    assert_eq!(components[0].values, Values::String(Vec::new()));
    assert!(components[0].valid.is_empty());
}

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/conformance")
}
fn document(path: &str) -> Value {
    serde_json::from_reader(File::open(fixtures().join(path)).unwrap()).unwrap()
}
fn data_type(value: &str) -> DataType {
    match value {
        "float64" => DataType::Float64,
        "int64" => DataType::Int64,
        "string" => DataType::String,
        "bool" => DataType::Bool,
        _ => panic!("unknown fixture type"),
    }
}
fn svm_options(recipe: &Value) -> LibsvmOptions {
    LibsvmOptions {
        feature_count: recipe["feature_count"].as_u64().unwrap(),
        label_type: if recipe["label_type"] == "int64" {
            LabelType::Int64
        } else {
            LabelType::Float64
        },
        target_name: recipe["target_name"].as_str().unwrap().into(),
    }
}
fn csv_options(recipe: &Value) -> DelimitedOptions {
    DelimitedOptions {
        delimiter: recipe["delimiter"].as_str().unwrap().as_bytes()[0],
        columns: recipe["columns"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| Column {
                name: c["name"].as_str().unwrap().into(),
                data_type: data_type(c["type"].as_str().unwrap()),
            })
            .collect(),
        missing_values: recipe["missing_values"]
            .as_array()
            .map(|a| a.iter().map(|s| s.as_str().unwrap().into()).collect())
            .unwrap_or_default(),
    }
}
fn decode(case: &Value) -> Result<Vec<Component>> {
    let read =
        |v: &Value| BufReader::new(File::open(fixtures().join(v.as_str().unwrap())).unwrap());
    match case["decoder"].as_str().unwrap() {
        "delimited-text" => decode_delimited(read(&case["input"]), &csv_options(&case["recipe"])),
        "libsvm" => decode_libsvm(read(&case["input"]), &svm_options(&case["recipe"])),
        "libsvm-split" => decode_libsvm_split_with_control(
            read(&case["input"]["train"]),
            read(&case["input"]["test"]),
            &svm_options(&case["recipe"]),
            &mut || Ok(()),
        ),
        _ => panic!("unknown fixture decoder"),
    }
}
fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    bytes
        .iter()
        .flat_map(|b| {
            [
                DIGITS[(b >> 4) as usize] as char,
                DIGITS[(b & 15) as usize] as char,
            ]
        })
        .collect()
}
fn unhex(text: &str) -> Vec<u8> {
    text.as_bytes()
        .chunks_exact(2)
        .map(|b| u8::from_str_radix(std::str::from_utf8(b).unwrap(), 16).unwrap())
        .collect()
}

#[test]
fn shared_decoder_digests() {
    for case in document("cases.json")["cases"].as_array().unwrap() {
        let components = decode(case).unwrap();
        assert_eq!(
            hex(&canonical_sha256(&components).unwrap()),
            case["expected_sha256"].as_str().unwrap(),
            "{}",
            case["id"]
        );
    }
}

fn descriptor(d: &Value) -> Component {
    let values = d["values"].as_array().unwrap();
    let values = match data_type(d["type"].as_str().unwrap()) {
        DataType::Float64 => Values::Float64(
            values
                .iter()
                .map(|v| match v.as_str() {
                    Some("nan") => f64::NAN,
                    Some("-zero") => -0.0,
                    Some("invalid") => 0.0,
                    _ => v.as_f64().unwrap(),
                })
                .collect(),
        ),
        DataType::Int64 => Values::Int64(
            values
                .iter()
                .map(|v| {
                    if v == "invalid" {
                        0
                    } else if let Some(s) = v.as_str() {
                        s.parse().unwrap()
                    } else {
                        v.as_i64().unwrap()
                    }
                })
                .collect(),
        ),
        DataType::String => {
            Values::String(values.iter().map(|v| v.as_str().unwrap().into()).collect())
        }
        DataType::Bool => Values::Bool(values.iter().map(|v| v.as_bool().unwrap()).collect()),
        DataType::UInt8 => panic!("uint8 requires canonical form 2"),
    };
    let shape = match d["kind"].as_str().unwrap() {
        "vector" => Shape::Vector,
        "dense_matrix" => Shape::Dense {
            rows: d["rows"].as_u64().unwrap(),
            columns: d["columns"].as_u64().unwrap(),
        },
        "sparse_matrix" => Shape::Sparse {
            rows: d["rows"].as_u64().unwrap(),
            columns: d["columns"].as_u64().unwrap(),
            row_offsets: d["row_offsets"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_u64().unwrap())
                .collect(),
            column_indices: d["column_indices"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_u64().unwrap())
                .collect(),
        },
        _ => panic!("unknown shape"),
    };
    Component {
        name: d["name"].as_str().unwrap().into(),
        shape,
        values,
        valid: d["valid"]
            .as_array()
            .map(|a| a.iter().map(|v| v.as_bool().unwrap()).collect())
            .unwrap_or_default(),
    }
}

#[test]
fn shared_canonical_bytes() {
    for case in document("canonical/cases.json")["cases"]
        .as_array()
        .unwrap()
    {
        let mut bytes = Vec::new();
        write_canonical(&[descriptor(&case["component"])], &mut bytes).unwrap();
        assert_eq!(
            hex(&bytes),
            case["expected_hex"].as_str().unwrap(),
            "{}",
            case["id"]
        );
    }
}

#[test]
fn shared_malformed_and_fuzz_cases() {
    for case in document("malformed.json")["cases"].as_array().unwrap() {
        assert_eq!(
            decode(case).unwrap_err().kind,
            ErrorKind::Decode,
            "{}",
            case["id"]
        );
    }
    for case in document("fuzz-regressions.json")["cases"]
        .as_array()
        .unwrap()
    {
        let bytes = unhex(case["input_hex"].as_str().unwrap());
        let result = if case["decoder"] == "delimited-text" {
            decode_delimited(
                Cursor::new(bytes),
                &DelimitedOptions {
                    delimiter: b',',
                    columns: vec![Column {
                        name: "x".into(),
                        data_type: DataType::String,
                    }],
                    missing_values: vec![],
                },
            )
        } else {
            decode_libsvm(
                Cursor::new(bytes),
                &svm_options(&document("cases.json")["cases"][2]["recipe"]),
            )
        };
        assert_eq!(
            result.unwrap_err().kind,
            ErrorKind::Decode,
            "{}",
            case["id"]
        );
    }
}

struct OneByte<R>(R);
impl<R: Read> Read for OneByte<R> {
    fn read(&mut self, output: &mut [u8]) -> std::io::Result<usize> {
        if output.is_empty() {
            Ok(0)
        } else {
            self.0.read(&mut output[..1])
        }
    }
}

#[test]
fn short_reads_and_compressed_inputs_agree() {
    let case = &document("cases.json")["cases"][0];
    let input = std::fs::read(fixtures().join(case["input"].as_str().unwrap())).unwrap();
    let options = csv_options(&case["recipe"]);
    let short = decode_delimited(
        BufReader::with_capacity(1, OneByte(Cursor::new(input.clone()))),
        &options,
    )
    .unwrap();
    let digest = canonical_sha256(&short).unwrap();
    let mut gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    gzip.write_all(&input).unwrap();
    let gzip = gzip.finish().unwrap();
    let mut bzip = bzip2::write::BzEncoder::new(Vec::new(), bzip2::Compression::default());
    bzip.write_all(&input).unwrap();
    let bzip = bzip.finish().unwrap();
    for (bytes, compression) in [(gzip, Compression::Gzip), (bzip, Compression::Bzip2)] {
        let decoded = decode_delimited(
            artifact_reader(Cursor::new(bytes.clone()), compression),
            &options,
        )
        .unwrap();
        assert_eq!(canonical_sha256(&decoded).unwrap(), digest);
        assert!(decode_delimited(
            artifact_reader(Cursor::new(bytes[..bytes.len() - 1].to_vec()), compression),
            &options
        )
        .is_err());
    }
}

#[test]
fn delimited_reports_wrong_width_before_invalid_values() {
    let options = DelimitedOptions {
        delimiter: b',',
        columns: ["x", "y"]
            .map(|name| Column {
                name: name.into(),
                data_type: DataType::Int64,
            })
            .into(),
        missing_values: Vec::new(),
    };
    for input in [
        "x,y\ninvalid",
        "x,y\ninvalid,2,",
        "x,y\n\"invalid\"",
        "x,y\n\"invalid\",2,",
    ] {
        let error = decode_delimited(input.as_bytes(), &options).unwrap_err();
        assert!(error
            .to_string()
            .contains("data record has the wrong number of fields"));
    }

    let mut input = &b"x,y\r\n\"1\",2\r3\n4,5\n"[..];
    let error = decode_delimited(&mut input, &options).unwrap_err();
    assert!(error
        .to_string()
        .contains("bare carriage return at record 2"));
    assert_eq!(input, b"4,5\n");
}

#[test]
fn http_gzip_requires_one_complete_member() {
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    encoder.write_all(b"verified bytes").unwrap();
    let bytes = encoder.finish().unwrap();
    let mut output = Vec::new();
    decode_gzip_single_member(Cursor::new(&bytes), &mut output).unwrap();
    assert_eq!(output, b"verified bytes");
    for prefix in 0..bytes.len() {
        assert!(decode_gzip_single_member(Cursor::new(&bytes[..prefix]), std::io::sink()).is_err());
    }
    let mut invalid = [bytes.clone(), bytes.clone()].concat();
    assert!(decode_gzip_single_member(Cursor::new(&invalid), std::io::sink()).is_err());
    invalid = bytes.clone();
    invalid.push(0);
    assert!(decode_gzip_single_member(Cursor::new(&invalid), std::io::sink()).is_err());
    invalid = bytes.clone();
    invalid[bytes.len() - 8] ^= 1;
    assert!(decode_gzip_single_member(Cursor::new(&invalid), std::io::sink()).is_err());
}

#[test]
fn exact_numeric_conversion_and_invalid_lexemes() {
    assert_eq!(
        parse_binary64(
            "1.00000000000000011102230246251565404236316680908203125",
            false
        )
        .unwrap(),
        1.0
    );
    assert_eq!(
        parse_binary64(
            "1.00000000000000033306690738754696212708950042724609375",
            false
        )
        .unwrap()
        .to_bits(),
        1.0_f64.to_bits() + 2
    );
    assert_eq!(
        parse_binary64("-0.179743", false).unwrap().to_bits(),
        (-0.179743_f64).to_bits()
    );
    assert_eq!(
        parse_binary64("-0", false).unwrap().to_bits(),
        (-0.0_f64).to_bits()
    );
    for value in ["+1", "01", ".5", "1.", "1e", "1e999", "NaN", " 1"] {
        assert!(parse_binary64(value, false).is_err(), "{value}");
    }
    let options = DelimitedOptions {
        delimiter: b',',
        columns: vec![Column {
            name: "x".into(),
            data_type: DataType::Int64,
        }],
        missing_values: vec!["NA".into()],
    };
    let decoded = decode_delimited(
        &b"x\r\n9223372036854775807\r\n-9223372036854775808\r\nNA"[..],
        &options,
    )
    .unwrap();
    assert_eq!(
        decoded[0].values,
        Values::Int64(vec![i64::MAX, i64::MIN, 0])
    );
    assert_eq!(decoded[0].valid, vec![true, true, false]);
}

#[test]
fn writer_errors_and_short_writes_are_preserved() {
    struct Failing;
    impl Write for Failing {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(std::io::Error::other("sink failed"))
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let error = write_canonical(&[], Failing).unwrap_err();
    assert_eq!(error.kind, ErrorKind::Io);
    assert!(std::error::Error::source(&error).is_some());

    struct Short(Vec<u8>);
    impl Write for Short {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            let count = bytes.len().min(3);
            self.0.extend_from_slice(&bytes[..count]);
            Ok(count)
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut short = Short(Vec::new());
    write_canonical(&[], &mut short).unwrap();
    assert_eq!(short.0, b"DMCF\x01\x00\x00\x00\x00\x00");
}

#[derive(Default)]
struct BoundedWriter {
    largest: usize,
    bytes: usize,
}
impl Write for BoundedWriter {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.largest = self.largest.max(bytes.len());
        self.bytes += bytes.len();
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn emission_is_bounded_and_cancellation_propagates() {
    let component = Component {
        name: "x".into(),
        shape: Shape::Vector,
        values: Values::String(vec!["x".repeat(EMIT_BYTES * 3)]),
        valid: vec![true],
    };
    let mut writer = BoundedWriter::default();
    write_canonical(std::slice::from_ref(&component), &mut writer).unwrap();
    assert!(writer.bytes > EMIT_BYTES * 3);
    assert!(writer.largest <= EMIT_BYTES);
    let mut calls = 0;
    let mut cancel = || {
        calls += 1;
        if calls >= 3 {
            Err(Error::new(ErrorKind::Interrupted, "canceled"))
        } else {
            Ok(())
        }
    };
    assert_eq!(
        write_canonical_with_control(&[component], std::io::sink(), &mut cancel)
            .unwrap_err()
            .kind,
        ErrorKind::Interrupted
    );
    let options = svm_options(&document("cases.json")["cases"][2]["recipe"]);
    let input = b"+1 1:1\n".repeat(2048);
    let mut calls = 0;
    let mut cancel = || {
        calls += 1;
        if calls > 1 {
            Err(Error::new(ErrorKind::Interrupted, "canceled"))
        } else {
            Ok(())
        }
    };
    assert_eq!(
        decode_libsvm_with_control(Cursor::new(input), &options, &mut cancel)
            .unwrap_err()
            .kind,
        ErrorKind::Interrupted
    );
}

#[test]
fn canonical_validation_rejects_invalid_shapes_and_sparse_values() {
    let mut component = Component {
        name: "x".into(),
        shape: Shape::Sparse {
            rows: 1,
            columns: 2,
            row_offsets: vec![0, 2],
            column_indices: vec![1, 0],
        },
        values: Values::Float64(vec![1.0, 2.0]),
        valid: vec![],
    };
    assert_eq!(
        canonical_sha256(&[component.clone()]).unwrap_err().kind,
        ErrorKind::DecodedIntegrity
    );
    component.shape = Shape::Sparse {
        rows: 1,
        columns: 2,
        row_offsets: vec![0, 1],
        column_indices: vec![0],
    };
    for value in [0.0, -0.0, f64::INFINITY] {
        component.values = Values::Float64(vec![value]);
        assert!(canonical_sha256(&[component.clone()]).is_err());
    }
    component.values = Values::Float64(vec![f64::NAN]);
    assert!(canonical_sha256(&[component]).is_ok());
    let dense = Component {
        name: "x".into(),
        shape: Shape::Dense {
            rows: u64::MAX,
            columns: 2,
        },
        values: Values::Int64(vec![]),
        valid: vec![],
    };
    assert!(canonical_sha256(&[dense]).is_err());
}

#[test]
fn julia_float_underflow_compatibility_is_explicit() {
    use datamonger_core::{decode_delimited_with_options, DecodeOptions};
    let options = datamonger_core::DelimitedOptions {
        delimiter: b',',
        columns: vec![datamonger_core::Column {
            name: "x".into(),
            data_type: datamonger_core::DataType::Float64,
        }],
        missing_values: vec![],
    };
    let julia = DecodeOptions {
        reject_float_underflow: true,
    };
    for text in ["x\n1e-999\n", "x\n-1e-999\n"] {
        assert!(datamonger_core::decode_delimited(text.as_bytes(), &options).is_ok());
        assert_eq!(
            decode_delimited_with_options(text.as_bytes(), &options, julia)
                .unwrap_err()
                .kind,
            datamonger_core::ErrorKind::Decode
        );
    }
    for text in ["x\n-0e-999\n", "x\n5e-324\n", "x\n0.0e999\n"] {
        assert_eq!(
            decode_delimited_with_options(text.as_bytes(), &options, julia).unwrap(),
            datamonger_core::decode_delimited(text.as_bytes(), &options).unwrap()
        );
    }
}

#[test]
fn libsvm_splits_only_on_space_and_tab() {
    let options = LibsvmOptions {
        feature_count: 3,
        label_type: LabelType::Int64,
        target_name: "response".into(),
    };
    let expected = decode_libsvm(&b"+1 1:2 3:4\n-1\n"[..], &options).unwrap();
    let mixed = decode_libsvm(&b"+1\t1:2  \t3:4 \t\r\n-1\t"[..], &options).unwrap();
    assert_eq!(mixed, expected);

    for input in ["+1 1:2\u{a0}3:4", "+1 1:2\x0c3:4", "\t+1 1:2"] {
        assert!(decode_libsvm(input.as_bytes(), &options).is_err());
    }
}

#[test]
fn libsvm_checks_feature_index_syntax_and_range() {
    let options = LibsvmOptions {
        feature_count: (1 << 53) - 1,
        label_type: LabelType::Int64,
        target_name: "response".into(),
    };
    let decoded = decode_libsvm(&b"1 9007199254740991:2\n"[..], &options).unwrap();
    let Shape::Sparse { column_indices, .. } = &decoded[0].shape else {
        panic!("expected sparse features");
    };
    assert_eq!(column_indices, &[options.feature_count - 1]);

    for index in ["", "00", "+1", "-1", "١", "99999999999999999999x"] {
        let row = format!("1 {index}:2\n");
        let error = decode_libsvm(row.as_bytes(), &options).unwrap_err();
        assert_eq!(error.to_string(), "invalid feature index");
    }
    for index in ["0", "9007199254740992", "18446744073709551616"] {
        let row = format!("1 {index}:2\n");
        let error = decode_libsvm(row.as_bytes(), &options).unwrap_err();
        assert_eq!(error.to_string(), "feature index is out of range");
    }
}

#[test]
fn libsvm_v2_omits_zeros_without_changing_canonical_values() {
    let options = LibsvmOptions {
        feature_count: 5,
        label_type: LabelType::Int64,
        target_name: "response".into(),
    };
    let explicit = b"+1 1:0 2:-0.0 3:1e-9999 4:2 5:+0\n-1 1:0\n";
    let implicit = b"+1 4:2\n-1\n";
    let decoded =
        decode_libsvm_version_with_control(&explicit[..], &options, 2, &mut || Ok(())).unwrap();
    let expected = decode_libsvm(&implicit[..], &options).unwrap();
    assert_eq!(
        canonical_sha256(&decoded).unwrap(),
        canonical_sha256(&expected).unwrap()
    );
    assert!(decode_libsvm(&explicit[..], &options).is_err());
    assert!(
        decode_libsvm_version_with_control(&implicit[..], &options, 4, &mut || Ok(())).is_err()
    );
    let split = decode_libsvm_split_version_with_control(
        &explicit[..],
        &explicit[..],
        &options,
        2,
        &mut || Ok(()),
    )
    .unwrap();
    let expected_split = decode_libsvm_split(&implicit[..], &implicit[..], &options).unwrap();
    assert_eq!(
        canonical_sha256(&split).unwrap(),
        canonical_sha256(&expected_split).unwrap()
    );
    // Numeric compatibility must not prevent v2 feature underflow normalization.
    let compatible = decode_libsvm_version_with_options(
        &explicit[..],
        &options,
        2,
        DecodeOptions {
            reject_float_underflow: true,
        },
    )
    .unwrap();
    assert_eq!(
        canonical_sha256(&compatible).unwrap(),
        canonical_sha256(&expected).unwrap()
    );
}

#[test]
fn libsvm_v2_validates_indices_even_when_values_are_zero() {
    let options = LibsvmOptions {
        feature_count: 3,
        label_type: LabelType::Int64,
        target_name: "response".into(),
    };
    for input in [
        "1 1:0 1:2\n",
        "1 2:0 1:1\n",
        "1 0:0\n",
        "1 4:0\n",
        "1 1:NaN\n",
        "1 1:1e9999\n",
    ] {
        assert!(
            decode_libsvm_version_with_control(input.as_bytes(), &options, 2, &mut || Ok(()))
                .is_err(),
            "{input}"
        );
    }
}

#[test]
fn libsvm_v2_shared_canonical_digest() {
    let case = document("libsvm-v2.json");
    let components = decode_libsvm_version_with_control(
        case["input"].as_str().unwrap().as_bytes(),
        &svm_options(&case["recipe"]),
        2,
        &mut || Ok(()),
    )
    .unwrap();
    assert_eq!(
        hex(&canonical_sha256(&components).unwrap()),
        case["expected_sha256"].as_str().unwrap()
    );
}

#[test]
fn libsvm_v3_shared_canonical_digest() {
    let case = document("libsvm-v3.json");
    let options = svm_options(&case["recipe"]);
    let input = case["input"].as_str().unwrap().as_bytes();
    let decoded = decode_libsvm_version_with_control(input, &options, 3, &mut || Ok(())).unwrap();
    assert_eq!(
        hex(&canonical_sha256(&decoded).unwrap()),
        case["expected_sha256"].as_str().unwrap()
    );
    for version in [1, 2] {
        assert!(
            decode_libsvm_version_with_control(input, &options, version, &mut || Ok(())).is_err()
        );
    }
}

#[test]
fn libsvm_v3_decodes_partial_decimals_in_labels_and_features() {
    let options = LibsvmOptions {
        feature_count: 177,
        label_type: LabelType::Float64,
        target_name: "response".into(),
    };
    let decoded = decode_libsvm_version_with_control(
        &b".7 4:3504. 177: .18\n-1.e+2 1:-.5\n"[..],
        &options,
        3,
        &mut || Ok(()),
    )
    .unwrap();
    assert_eq!(decoded[0].values, Values::Float64(vec![3504., 0.18, -0.5]));
    assert_eq!(decoded[1].values, Values::Float64(vec![0.7, -100.]));
}

#[test]
fn libsvm_sector_preserves_metadata_and_split_order() {
    let case = document("libsvm-sector.json");
    let options = svm_options(&case["recipe"]);
    let input = case["input"].as_str().unwrap().as_bytes();
    let test = case["test_input"].as_str().unwrap().as_bytes();
    let decoded = decode_sector(input, &options, DecodeOptions::default(), &mut || Ok(())).unwrap();
    assert_eq!(
        hex(&canonical_sha256(&decoded).unwrap()),
        case["expected_sha256"].as_str().unwrap()
    );
    let split = decode_sector_split(input, test, &options, DecodeOptions::default(), &mut || {
        Ok(())
    })
    .unwrap();
    assert_eq!(
        hex(&canonical_sha256(&split).unwrap()),
        case["expected_split_sha256"].as_str().unwrap()
    );
    assert!(decode_libsvm_version_with_control(input, &options, 3, &mut || Ok(())).is_err());
}

#[test]
fn libsvm_sector_rejects_malformed_records() {
    let options = svm_options(&document("libsvm-sector.json")["recipe"]);
    for input in [
        "7",
        "missing 1",
        "9223372036854775808 1",
        "7 missing",
        "7 1 0",
        "7 1 0:2",
        "7 1 -1 2",
        "7 1 4 2",
        "7 1 2 0 2 1",
        "7 1 2 1 0 2",
        "7 1 0 inf",
    ] {
        assert!(
            decode_sector(
                input.as_bytes(),
                &options,
                DecodeOptions::default(),
                &mut || Ok(())
            )
            .is_err(),
            "{input}"
        );
    }
}

#[test]
fn libsvm_v3_rejects_malformed_pairs() {
    let options = svm_options(&document("libsvm-v3.json")["recipe"]);
    for input in [
        "1 1: ",
        "1 1: \n2",
        "1 1: 2:3",
        "1 1 : .5",
        "1 1:\u{a0}.5",
        "1 1: .",
        "1 1: -.e1",
        "1 1: 00.",
        "1 1: .5e",
        "1 1: +.5e999",
        "1 1: NaN",
        "1 1: .0 1: .5",
        "1 2: .0 1: .5",
        "1 5: .0",
        "1. 1: .5",
    ] {
        assert!(
            decode_libsvm_version_with_control(input.as_bytes(), &options, 3, &mut || Ok(()))
                .is_err(),
            "{input:?}"
        );
    }
}

#[test]
fn compressed_libsvm_shared_canonical_digest() {
    let xz = document("xz-artifact.json");
    let tar = document("tar-members.json");
    for case in std::iter::once(&xz).chain(tar["cases"].as_array().unwrap()) {
        let representation = &case["manifest"]["representation"];
        let artifact = &case["manifest"]["artifacts"][0];
        let path = fixtures().join(case["artifact_paths"]["data"].as_str().unwrap());
        let compression = match artifact["compression"].as_str().unwrap() {
            "xz" | "tar.xz" => Compression::Xz,
            "tar.bz2" => Compression::Bzip2,
            other => panic!("unexpected compression {other}"),
        };
        let source = artifact_reader(File::open(path).unwrap(), compression);
        let source = if let Some(member) = artifact["member"].as_str() {
            datamonger_core::tar_member_reader(source, member, &mut || Ok(())).unwrap()
        } else {
            source
        };
        let components = decode_libsvm_version_with_control(
            source,
            &svm_options(&representation["options"]),
            2,
            &mut || Ok(()),
        )
        .unwrap();
        assert_eq!(
            hex(&canonical_sha256(&components).unwrap()),
            representation["expect"]["verification"][0]["digest"]
                .as_str()
                .unwrap()
        );
    }
}

#[test]
fn multilabel_targets_use_declared_columns() {
    for base in [0, 1] {
        let options = LibsvmMultilabelOptions {
            feature_count: 3,
            label_count: 4,
            label_index_base: base,
            target_name: "response".into(),
        };
        let input = format!("{},{} 1:0 3:2\r\n 2:4\n{}", base + 2, base, base + 1);
        let decode = |bytes| decode_libsvm_multilabel_with_control(bytes, &options, &mut || Ok(()));
        let components = decode(input.as_bytes()).unwrap();
        assert_eq!(
            components[1].shape,
            Shape::Sparse {
                rows: 3,
                columns: 4,
                row_offsets: vec![0, 2, 2, 3],
                column_indices: vec![0, 2, 1],
            }
        );
        assert_eq!(components[1].values, Values::Float64(vec![1.0; 3]));
        assert_eq!(components[0].values, Values::Float64(vec![2.0, 4.0]));
        for invalid in [
            format!("{base},{base}"),
            format!("{base},"),
            format!("{}", base + 4),
            "\n".into(),
        ] {
            assert_eq!(
                decode_libsvm_multilabel_with_control(invalid.as_bytes(), &options, &mut || Ok(()))
                    .unwrap_err()
                    .kind,
                ErrorKind::Decode
            );
        }
    }
}

#[test]
fn ranking_preserves_query_ids_and_normalizes_index_base() {
    use datamonger_core::{
        decode_libsvm, decode_svmlight_ranking_with_control, LabelType, LibsvmOptions, Values,
    };
    let options = LibsvmOptions {
        feature_count: 2,
        label_type: LabelType::Int64,
        target_name: "relevance".into(),
    };
    let zero = b"# metadata\r\n1 qid:9223372036854775807 0:2 1:-0 # comment\r\n0 qid:0";
    let one = b"1 qid:9223372036854775807 1:2\n0 qid:0";
    let read = |bytes: &[u8], base| {
        decode_svmlight_ranking_with_control(bytes, &options, base, &mut || Ok(()))
    };
    let output = read(zero, 0).unwrap();
    assert_eq!(output, read(one, 1).unwrap());
    assert_eq!(output[2].values, Values::Int64(vec![i64::MAX, 0]));
    assert!(decode_libsvm(&one[..], &options).is_err());
    for bytes in [
        &b"1 0:2"[..],
        &b"1 qid:2 qid:3"[..],
        &b"1 qid:-1"[..],
        &b"1 qid:9223372036854775808"[..],
        &b"1 qid:2 0:0 0:2"[..],
        &b"1 qid:2 1:1 0:2"[..],
        &b"1 qid:2 2:1"[..],
    ] {
        assert!(read(bytes, 0).is_err());
    }
}

#[test]
fn ranking_named_splits_match_the_canonical_digest() {
    let case: serde_json::Value =
        serde_json::from_str(include_str!("fixtures/conformance/svmlight-ranking.json")).unwrap();
    let options = LibsvmOptions {
        feature_count: 2,
        label_type: LabelType::Int64,
        target_name: "relevance".into(),
    };
    let mut components = Vec::new();
    for (name, base, bytes) in [
        (
            "train",
            0,
            &include_bytes!("fixtures/conformance/artifacts/ranking-train.svmlight")[..],
        ),
        (
            "test",
            1,
            &include_bytes!("fixtures/conformance/artifacts/ranking-test.svmlight")[..],
        ),
    ] {
        let decoded = datamonger_core::decode_svmlight_ranking_with_control(
            bytes,
            &options,
            base,
            &mut || Ok(()),
        )
        .unwrap();
        components.extend(decoded.into_iter().map(|mut component| {
            component.name = format!("{name}/{}", component.name);
            component
        }));
    }
    let actual = canonical_sha256(&components).unwrap();
    let expected = case["manifest"]["representation"]["expect"]["verification"][0]["digest"]
        .as_str()
        .unwrap();
    assert_eq!(hex(&actual), expected);
}

#[test]
fn delimited_layout_skips_preamble_and_reads_headerless_rows() {
    let options = csv_options(&serde_json::json!({
        "delimiter": "\t",
        "columns": [
            {"name": "FromNodeId", "type": "int64"},
            {"name": "ToNodeId", "type": "int64"}
        ]
    }));
    let input = b"# Graph metadata\r\n# FromNodeId\tToNodeId\r\n0\t1\r\n1\t0";
    let layout = DelimitedLayout {
        skip_lines: 2,
        header: false,
    };
    let decoded =
        decode_delimited_with_layout(&input[..], &options, layout, DecodeOptions::default())
            .unwrap();
    assert_eq!(decoded[0].values, Values::Int64(vec![0, 1]));
    assert_eq!(decoded[1].values, Values::Int64(vec![1, 0]));
    assert!(decode_delimited(&input[..], &options).is_err());

    let layout = DelimitedLayout {
        skip_lines: 1,
        header: true,
    };
    let input = b"# Graph metadata\nFromNodeId\tToNodeId\n0\t1\n1\t0";
    assert_eq!(
        decode_delimited_with_layout(&input[..], &options, layout, DecodeOptions::default())
            .unwrap(),
        decoded
    );

    for malformed in [&b""[..], b"# \xff\n", b"# Graph\rmetadata\n"] {
        assert!(decode_delimited_with_layout(
            malformed,
            &options,
            layout,
            DecodeOptions::default()
        )
        .is_err());
    }
}

#[test]
fn literal_tsv_preserves_quotes_in_headers_and_fields() {
    let options = csv_options(&serde_json::json!({
        "delimiter": "\t",
        "columns": [
            {"name": "\"label\"", "type": "int64"},
            {"name": "text", "type": "string"}
        ],
        "missing_values": ["\"NA\""]
    }));
    let input = b"\"label\"\ttext\r\n1\t\"starts with a quote\r\n2\t\"NA\"\n3\tNA\n4\t\"\"";
    let decode = |bytes: &[u8]| {
        decode_literal_tsv_with_control(
            std::io::BufReader::with_capacity(8, bytes),
            &options,
            DelimitedLayout::default(),
            DecodeOptions::default(),
            &mut || Ok(()),
        )
    };
    let decoded = decode(input).unwrap();
    assert_eq!(decoded[0].values, Values::Int64(vec![1, 2, 3, 4]));
    assert_eq!(decoded[1].valid, [true, false, true, true]);
    assert_eq!(
        decoded[1].values,
        Values::String(
            ["\"starts with a quote", "", "NA", "\"\""]
                .map(str::to_owned)
                .to_vec(),
        )
    );
    assert!(decode_delimited(&input[..], &options).is_err());
    for row in [
        b"1".as_slice(),
        b"1\t\"has\ta tab\"",
        b"1\tbare\rCR",
        b"1\t\xff",
    ] {
        let invalid = [b"\"label\"\ttext\n", row].concat();
        assert_eq!(decode(&invalid).unwrap_err().kind, ErrorKind::Decode);
    }
}

#[test]
fn delimited_layout_checks_for_cancellation_during_the_preamble() {
    let options = csv_options(&document("cases.json")["cases"][0]["recipe"]);
    let preamble = b"metadata\n".repeat(1024);
    let mut checkpoints = 0;
    let error = decode_delimited_with_layout_and_control(
        &preamble[..],
        &options,
        DelimitedLayout {
            skip_lines: 1025,
            header: false,
        },
        DecodeOptions::default(),
        &mut || {
            checkpoints += 1;
            if checkpoints == 2 {
                Err(Error::new(ErrorKind::Interrupted, "canceled"))
            } else {
                Ok(())
            }
        },
    )
    .unwrap_err();
    assert_eq!(error.kind, ErrorKind::Interrupted);
}

#[test]
fn geo_tables_match_the_golden_digests() {
    let document = document("geo-table.json");
    for case in document["cases"].as_array().unwrap() {
        let recipe = &case["manifest"]["representation"];
        let options = GeoTableOptions::from_json_str(&recipe["options"].to_string()).unwrap();
        let data = std::fs::read(fixtures().join(case["artifact_paths"]["data"].as_str().unwrap()))
            .unwrap();
        let expected = recipe["expect"]["verification"][0]["digest"]
            .as_str()
            .unwrap();
        for capacity in [1, 16, 1024] {
            let reader = BufReader::with_capacity(capacity, data.as_slice());
            let components = decode_geo_table_v1(reader, &options, &mut || Ok(())).unwrap();
            assert_eq!(hex(&canonical_sha256(&components).unwrap()), expected);
        }
    }
}

#[test]
fn geo_series_matrix_requires_markers_and_a_matching_header() {
    let options = GeoTableOptions::from_json_str(
        r#"{"table":"series-matrix","columns":[{"name":"ID_REF","type":"int64"}]}"#,
    )
    .unwrap();
    let preamble = "!Series_title\tExample\n";
    let start = "!series_matrix_table_begin\n";
    let end = "!series_matrix_table_end";
    for (input, message) in [
        (format!("{preamble}ID_REF\n1\n{end}"), "start marker"),
        (format!("{preamble}{start}ID_REF\n1\n"), "end marker"),
        (format!("{preamble}{start}GSM1\n1\n{end}"), "header"),
    ] {
        let error = decode_geo_table_v1(input.as_bytes(), &options, &mut || Ok(())).unwrap_err();
        assert_eq!(error.kind, ErrorKind::Decode);
        assert!(error.to_string().contains(message));
    }
    let input = format!("{preamble}{start}ID_REF\n1\n{end}");
    assert!(decode_geo_table_v1(input.as_bytes(), &options, &mut || Ok(())).is_ok());
}
