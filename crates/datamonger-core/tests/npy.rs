use std::fs::File;
use std::path::Path;

use datamonger_core::{decode_npy_v1, write_canonical_version, Shape, Values};
use serde_json::Value;

#[test]
fn shared_arrays_match_canonical_goldens() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/conformance");
    let fixture: Value =
        serde_json::from_slice(&std::fs::read(root.join("npy.json")).unwrap()).unwrap();
    for case in fixture["cases"].as_array().unwrap() {
        let options = &case["manifest"]["representation"]["options"];
        let recipe = datamonger_core::NpyOptions::from_json_str(&options.to_string()).unwrap();
        let components: Vec<_> = recipe
            .names()
            .iter()
            .map(|name| {
                let path = root.join(case["artifact_paths"][name].as_str().unwrap());
                decode_npy_v1(File::open(path).unwrap(), name.clone(), &mut || Ok(())).unwrap()
            })
            .collect();

        let mut bytes = Vec::new();
        write_canonical_version(&components, 2, &mut bytes, &mut || Ok(())).unwrap();
        let expected: Vec<_> = case["canonical_hex"]
            .as_str()
            .unwrap()
            .as_bytes()
            .chunks_exact(2)
            .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
            .collect();
        assert_eq!(bytes, expected);
        assert!(datamonger_core::write_canonical(&components, std::io::sink()).is_err());
    }
}

fn artifact(header: &str, payload: &[u8]) -> Vec<u8> {
    let mut file = b"\x93NUMPY\x01\x00".to_vec();
    file.extend((header.len() as u16 + 1).to_le_bytes());
    file.extend(header.as_bytes());
    file.push(b'\n');
    file.extend(payload);
    file
}

#[test]
fn handles_zero_axes_and_little_endian_float() {
    let empty = artifact(
        "{'shape': (2, 0, 3), 'descr': '|u1', 'fortran_order': True}",
        &[],
    );
    let decoded = decode_npy_v1(&empty[..], "empty".into(), &mut || Ok(())).unwrap();
    assert_eq!(decoded.shape, Shape::Array(vec![2, 0, 3]));
    assert_eq!(decoded.values, Values::UInt8(vec![]));
    let float = artifact(
        "{'descr': '<f8', 'fortran_order': False, 'shape': (1,)}",
        &1.25f64.to_le_bytes(),
    );
    let decoded = decode_npy_v1(&float[..], "float".into(), &mut || Ok(())).unwrap();
    assert_eq!(decoded.values, Values::Float64(vec![1.25]));
}

#[test]
fn rejects_invalid_array_bytes() {
    let header = "{'descr': '|u1', 'fortran_order': False, 'shape': (2,)}";
    let inputs = [
        artifact(header, &[1]),
        artifact(header, &[1, 2, 3]),
        artifact(
            "{'descr': '|O', 'fortran_order': False, 'shape': (2,)}",
            &[],
        ),
        artifact(
            "{'descr': '|b1', 'fortran_order': False, 'shape': (1,)}",
            &[2],
        ),
        artifact("{'descr': '|u1', 'shape': (2,), 'shape': (2,)}", &[1, 2]),
        artifact(
            "{'descr': '|u1', 'fortran_order': False, 'shape': (18446744073709551615, 2)}",
            &[],
        ),
    ];
    for input in inputs {
        let error = decode_npy_v1(&input[..], "invalid".into(), &mut || Ok(())).unwrap_err();
        assert_eq!(error.kind, datamonger_core::ErrorKind::Decode);
    }
}
