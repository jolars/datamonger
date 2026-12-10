use datamonger_core::{
    canonical_sha256, decode_libsvm, decode_sparse_arff_v1, Error, ErrorKind, LabelType,
    LibsvmOptions, Shape, SparseArffOptions,
};

const SAMPLE: &[u8] = include_bytes!("fixtures/conformance/artifacts/numeric.sparse_arff");
const HEADER: &str = "@relation sample\n@attribute x real\n@attribute target real\n@data\n";

fn options() -> SparseArffOptions {
    SparseArffOptions {
        feature_count: 1,
        target_name: "target".into(),
    }
}

#[test]
fn sparse_arff_matches_equivalent_libsvm_components() {
    let target_name = "target value".to_owned();
    let arff = decode_sparse_arff_v1(
        SAMPLE,
        &SparseArffOptions {
            feature_count: 3,
            target_name: target_name.clone(),
        },
        &mut || Ok(()),
    )
    .unwrap();
    let libsvm = decode_libsvm(
        &b"1.25 1:2 3:-0.5\n0\n-2 2:3\n"[..],
        &LibsvmOptions {
            feature_count: 3,
            label_type: LabelType::Float64,
            target_name,
        },
    )
    .unwrap();
    assert_eq!(
        canonical_sha256(&arff).unwrap(),
        canonical_sha256(&libsvm).unwrap()
    );
}

#[test]
fn sparse_arff_preserves_empty_shapes_and_handles_crlf() {
    let header = HEADER.trim_end().replace('\n', "\r\n");
    let decoded = decode_sparse_arff_v1(header.as_bytes(), &options(), &mut || Ok(())).unwrap();
    assert!(matches!(
        &decoded[0].shape,
        Shape::Sparse {
            rows: 0,
            columns: 1,
            row_offsets,
            column_indices,
        } if row_offsets == &[0] && column_indices.is_empty()
    ));
    assert!(decoded[1].values.is_empty());
}

#[test]
fn sparse_arff_rejects_malformed_or_unsupported_data() {
    for row in [
        "0,1",
        "{0 2, 0 0}",
        "{1 1, 0 2}",
        "{2 0}",
        "{-1 0}",
        "{01 0}",
        "{0 ?}",
        "{1 ?}",
        "{0 inf}",
        "{0 1e500}",
        "{0 1 2}",
        "{0 1,}",
        "{0 1",
        "{0 1}, {2}",
    ] {
        let text = format!("{HEADER}{row}");
        let error = decode_sparse_arff_v1(text.as_bytes(), &options(), &mut || Ok(())).unwrap_err();
        assert_eq!(error.kind, ErrorKind::Decode, "{row}");
    }

    for header in [
        HEADER.replace("x real", "x {red,blue}"),
        HEADER.replace("x real", "target real"),
        HEADER.replace("target real", "y real"),
        HEADER.replace("@attribute x real\n", ""),
        HEADER.replace("@data", ""),
        HEADER.replace("@relation sample", "@relation 'unterminated"),
    ] {
        let error =
            decode_sparse_arff_v1(header.as_bytes(), &options(), &mut || Ok(())).unwrap_err();
        assert_eq!(error.kind, ErrorKind::Decode, "{header}");
    }
}

#[test]
fn sparse_arff_checks_options_and_cancellation() {
    for recipe in [
        r#"{"feature_count":0,"target_name":"target"}"#,
        r#"{"feature_count":9007199254740992,"target_name":"target"}"#,
        r#"{"feature_count":true,"target_name":"target"}"#,
        r#"{"feature_count":3,"target_name":"features"}"#,
        r#"{"feature_count":3,"target_name":"target","extra":0}"#,
    ] {
        let error = SparseArffOptions::from_json(recipe).unwrap_err();
        assert_eq!(error.kind, ErrorKind::UnsupportedDecoder, "{recipe}");
    }

    let text = format!("{HEADER}{}", "{}\n".repeat(1024));
    let mut checkpoints = 0;
    let error = decode_sparse_arff_v1(text.as_bytes(), &options(), &mut || {
        checkpoints += 1;
        if checkpoints == 2 {
            return Err(Error::new(ErrorKind::Interrupted, "cancelled"));
        }
        Ok(())
    })
    .unwrap_err();
    assert_eq!(error.kind, ErrorKind::Interrupted);
}
