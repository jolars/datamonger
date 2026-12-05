use std::path::{Path, PathBuf};

use datamonger_core::{decode_hdf5_v1, write_canonical_version, ErrorKind, Hdf5Options};
use serde_json::{json, Value};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/conformance/artifacts")
        .join(name)
}

#[test]
fn hdf5_arrays_match_canonical_form_2() {
    let document: Value =
        serde_json::from_str(include_str!("fixtures/conformance/hdf5.json")).unwrap();
    let case = &document["cases"][0];
    let options =
        Hdf5Options::from_json_str(&case["manifest"]["representation"]["options"].to_string())
            .unwrap();
    let components = decode_hdf5_v1(fixture("arrays.h5"), &options, &mut || Ok(())).unwrap();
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
}

#[test]
fn hdf5_rejects_unsupported_dataset_paths_and_values() {
    for path in [
        "/recording",
        "/recording/missing",
        "/overflow",
        "/infinite",
        "/text",
        "/scalar",
        "/null",
        "/outside",
        "/external_storage",
        "/lzf",
        "/color",
        "/partial_precision",
        "/virtual",
    ] {
        let options = Hdf5Options::from_json_str(
            &json!({"components": [{"name": "array", "path": path}]}).to_string(),
        )
        .unwrap();
        let error = decode_hdf5_v1(fixture("arrays.h5"), &options, &mut || Ok(())).unwrap_err();
        assert_eq!(error.kind, ErrorKind::Decode, "{path}");
        assert!(error.to_string().contains(path), "{error}");
    }
}

#[test]
fn hdf5_rejects_invalid_recipes() {
    for recipe in [
        json!({"components": []}),
        json!({"components": [{"name": "x", "path": "relative"}]}),
        json!({"components": [{"name": "x", "path": "/a/../b"}]}),
        json!({"components": [{"name": "x", "path": "/a//b"}]}),
        json!({"components": [{"name": "x", "path": "/a\u{0}b"}]}),
        json!({"components": [{"name": "x", "path": "/a", "extra": true}]}),
        json!({"components": [{"name": "x", "path": "/a"}, {"name": "x", "path": "/b"}]}),
    ] {
        let error = Hdf5Options::from_json_str(&recipe.to_string())
            .err()
            .unwrap();
        assert_eq!(error.kind, ErrorKind::UnsupportedDecoder, "{recipe}");
    }
}
