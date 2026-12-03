use datamonger_core::{canonical_sha256, decode_rds_v1, ErrorKind, RdsOptions};
use serde_json::Value;

#[test]
fn rds_goldens_and_invalid_payloads() {
    let source = include_str!("fixtures/conformance/rds.json");
    let document: Value = serde_json::from_str(source).unwrap();
    let artifacts: [&[u8]; 2] = [
        include_bytes!("fixtures/conformance/artifacts/rds-table.rds"),
        include_bytes!("fixtures/conformance/artifacts/rds-arrays.rds"),
    ];
    for (case, input) in document["cases"].as_array().unwrap().iter().zip(artifacts) {
        let representation = &case["manifest"]["representation"];
        let options = RdsOptions::from_json(&representation["options"]).unwrap();
        let components = decode_rds_v1(input, &options, &mut || Ok(())).unwrap();
        let expected = representation["expect"]["verification"][0]["digest"]
            .as_str()
            .unwrap();
        let expected: Vec<_> = (0..expected.len())
            .step_by(2)
            .map(|index| u8::from_str_radix(&expected[index..index + 2], 16).unwrap())
            .collect();
        assert_eq!(canonical_sha256(&components).unwrap().as_slice(), expected);

        let mut trailing = input.to_vec();
        trailing.push(0);
        let mut unknown_version = input.to_vec();
        unknown_version[5] = 4;
        for bad in [&input[..input.len() - 1], &trailing, &unknown_version] {
            let error = decode_rds_v1(bad, &options, &mut || Ok(())).unwrap_err();
            assert_eq!(error.kind, ErrorKind::Decode);
        }
    }
}

#[test]
fn rds_uses_native_latin1_for_unmarked_strings() {
    // XDR v3 header followed by one unmarked CHARSXP in a character vector.
    let mut input = b"X\n".to_vec();
    for field in [3_i32, 0x40601, 0x30500, 10] {
        input.extend(field.to_be_bytes());
    }
    input.extend(b"ISO-8859-1");
    for field in [16_i32, 1, 9, 4] {
        input.extend(field.to_be_bytes());
    }
    input.extend(b"caf\xe9");
    let options = RdsOptions::from_json_str(
        r#"{"layout":"arrays","components":[{"name":"label","path":[]}]}"#,
    )
    .unwrap();
    let result = decode_rds_v1(input.as_slice(), &options, &mut || Ok(())).unwrap();
    assert_eq!(
        result[0].values,
        datamonger_core::Values::String(vec!["café".to_owned()])
    );
}

#[test]
fn rds_decodes_compact_dimensions_explicit_matrices_and_integer_factors() {
    // Produced by saveRDS() in XDR v3 from structure(1:6, dim = 2:3),
    // a copy with explicit matrix/array classes, and a frame with factor(1:3).
    let input = include_bytes!("fixtures/rds/base-objects.rds");
    let options = RdsOptions::from_json_str(
        r#"{"layout":"arrays","components":[
          {"name":"compact","path":["compact"]},
          {"name":"explicit","path":["explicit"]},
          {"name":"group","path":["table","group"]},
          {"name":"value","path":["table","value"]}
        ]}"#,
    )
    .unwrap();
    let result = decode_rds_v1(input.as_slice(), &options, &mut || Ok(())).unwrap();
    for matrix in &result[..2] {
        assert_eq!(
            matrix.shape,
            datamonger_core::Shape::Dense {
                rows: 2,
                columns: 3
            }
        );
        assert_eq!(
            matrix.values,
            datamonger_core::Values::Int64(vec![1, 3, 5, 2, 4, 6])
        );
    }
    assert_eq!(
        result[2].values,
        datamonger_core::Values::String(vec!["1".into(), "2".into(), "3".into()])
    );
    assert_eq!(
        result[3].values,
        datamonger_core::Values::Int64(vec![17, 18, 19])
    );
}

#[test]
fn workspace_goldens_and_invalid_payloads() {
    use datamonger_core::{decode_rdata_v1, RDataOptions};

    let document: Value =
        serde_json::from_str(include_str!("fixtures/conformance/rdata.json")).unwrap();
    let artifacts: [&[u8]; 2] = [
        include_bytes!("fixtures/conformance/artifacts/workspace-table.RData"),
        include_bytes!("fixtures/conformance/artifacts/workspace-arrays.rda"),
    ];
    for (case, input) in document["cases"].as_array().unwrap().iter().zip(artifacts) {
        let representation = &case["manifest"]["representation"];
        let recipe = &representation["options"];
        let options = RDataOptions::from_json_str(&recipe.to_string()).unwrap();
        let components = decode_rdata_v1(input, &options, &mut || Ok(())).unwrap();
        let expected = representation["expect"]["verification"][0]["digest"]
            .as_str()
            .unwrap();
        let expected: Vec<_> = (0..expected.len())
            .step_by(2)
            .map(|index| u8::from_str_radix(&expected[index..index + 2], 16).unwrap())
            .collect();
        assert_eq!(canonical_sha256(&components).unwrap().as_slice(), expected);

        let mut trailing = input.to_vec();
        trailing.push(0);
        let mut mismatch = input.to_vec();
        mismatch[3] = if input[3] == b'3' { b'2' } else { b'3' };
        for malformed in [&input[..input.len() - 1], &trailing, &mismatch] {
            let error = decode_rdata_v1(malformed, &options, &mut || Ok(())).unwrap_err();
            assert_eq!(error.kind, ErrorKind::Decode);
        }

        let mut invalid_options = recipe.clone();
        for object in [Value::Null, "".into(), "x\0y".into()] {
            invalid_options["object"] = object;
            assert_eq!(
                RDataOptions::from_json_str(&invalid_options.to_string())
                    .unwrap_err()
                    .kind,
                ErrorKind::UnsupportedDecoder,
            );
        }
        invalid_options["object"] = "absent".into();
        let absent = RDataOptions::from_json_str(&invalid_options.to_string()).unwrap();
        let error = decode_rdata_v1(input, &absent, &mut || Ok(())).unwrap_err();
        assert!(error.to_string().contains("missing workspace object"));
    }
}

#[test]
fn workspace_checks_entries_after_the_selected_object() {
    use datamonger_core::{decode_rdata_v1, RDataOptions};

    let options = RDataOptions::from_json_str(
        r#"{"object":"x","layout":"arrays","components":[{"name":"x","path":[]}]}"#,
    )
    .unwrap();
    let mut input = b"RDX2\nX\n".to_vec();
    for field in [2_i32, 0x40601, 0x20300, 1026, 1, 0x40009, 1] {
        input.extend(field.to_be_bytes());
    }
    input.push(b'x');
    for field in [13_i32, 1, 42] {
        input.extend(field.to_be_bytes());
    }
    // A second binding tagged with the first symbol, or an unsupported raw vector.
    for (suffix, message) in [
        (
            &[1026_i32, 511, 13, 1, 99, 254][..],
            "ambiguous workspace object",
        ),
        (&[1026_i32, 511, 24][..], "unsupported serialized record"),
    ] {
        let mut workspace = input.clone();
        for &field in suffix {
            workspace.extend(field.to_be_bytes());
        }
        let error = decode_rdata_v1(workspace.as_slice(), &options, &mut || Ok(())).unwrap_err();
        assert_eq!(error.kind, ErrorKind::Decode);
        assert!(error.to_string().contains(message));
    }
}
