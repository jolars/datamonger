use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

use jsonschema::Registry;
use reqwest::Url;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::error::{Error, Result};

pub const BUNDLED_INDEX: &[u8] = include_bytes!("../assets/index.json");
const BUNDLED_SELECTOR: &[u8] = include_bytes!("../assets/selector.json");
const SCHEMAS: &[(&str, &str)] = &[
    (
        "https://datamonger.dev/spec/schema/index-v15.schema.json",
        include_str!("../assets/index-v15.schema.json"),
    ),
    (
        "https://datamonger.dev/spec/schema/manifest-v15.schema.json",
        include_str!("../assets/manifest-v15.schema.json"),
    ),
    (
        "https://datamonger.dev/spec/schema/index-v14.schema.json",
        include_str!("../assets/index-v14.schema.json"),
    ),
    (
        "https://datamonger.dev/spec/schema/manifest-v14.schema.json",
        include_str!("../assets/manifest-v14.schema.json"),
    ),
    (
        "https://datamonger.dev/spec/schema/index-v13.schema.json",
        include_str!("../assets/index-v13.schema.json"),
    ),
    (
        "https://datamonger.dev/spec/schema/index-v12.schema.json",
        include_str!("../assets/index-v12.schema.json"),
    ),
    (
        "https://datamonger.dev/spec/schema/manifest-v13.schema.json",
        include_str!("../assets/manifest-v13.schema.json"),
    ),
    (
        "https://datamonger.dev/spec/schema/manifest-v12.schema.json",
        include_str!("../assets/manifest-v12.schema.json"),
    ),
    (
        "https://datamonger.dev/spec/schema/index-v11.schema.json",
        include_str!("../assets/index-v11.schema.json"),
    ),
    (
        "https://datamonger.dev/spec/schema/manifest-v11.schema.json",
        include_str!("../assets/manifest-v11.schema.json"),
    ),
    (
        "https://datamonger.dev/spec/schema/index-v10.schema.json",
        include_str!("../assets/index-v10.schema.json"),
    ),
    (
        "https://datamonger.dev/spec/schema/manifest-v10.schema.json",
        include_str!("../assets/manifest-v10.schema.json"),
    ),
    (
        "https://datamonger.dev/spec/schema/index-v9.schema.json",
        include_str!("../assets/index-v9.schema.json"),
    ),
    (
        "https://datamonger.dev/spec/schema/manifest-v9.schema.json",
        include_str!("../assets/manifest-v9.schema.json"),
    ),
    (
        "https://datamonger.dev/spec/schema/index-v8.schema.json",
        include_str!("../assets/index-v8.schema.json"),
    ),
    (
        "https://datamonger.dev/spec/schema/manifest-v8.schema.json",
        include_str!("../assets/manifest-v8.schema.json"),
    ),
    (
        "https://datamonger.dev/spec/schema/index-v7.schema.json",
        include_str!("../assets/index-v7.schema.json"),
    ),
    (
        "https://datamonger.dev/spec/schema/manifest-v7.schema.json",
        include_str!("../assets/manifest-v7.schema.json"),
    ),
    (
        "https://datamonger.dev/spec/schema/index-v6.schema.json",
        include_str!("../assets/index-v6.schema.json"),
    ),
    (
        "https://datamonger.dev/spec/schema/manifest-v6.schema.json",
        include_str!("../assets/manifest-v6.schema.json"),
    ),
    (
        "https://datamonger.dev/spec/schema/index-v5.schema.json",
        include_str!("../assets/index-v5.schema.json"),
    ),
    (
        "https://datamonger.dev/spec/schema/manifest-v5.schema.json",
        include_str!("../assets/manifest-v5.schema.json"),
    ),
    (
        "https://datamonger.dev/spec/schema/index-v4.schema.json",
        include_str!("../assets/index-v4.schema.json"),
    ),
    (
        "https://datamonger.dev/spec/schema/manifest-v4.schema.json",
        include_str!("../assets/manifest-v4.schema.json"),
    ),
    (
        "https://datamonger.dev/spec/schema/index-v3.schema.json",
        include_str!("../assets/index-v3.schema.json"),
    ),
    (
        "https://datamonger.dev/spec/schema/manifest-v3.schema.json",
        include_str!("../assets/manifest-v3.schema.json"),
    ),
    (
        "https://datamonger.dev/spec/schema/index-v2.schema.json",
        include_str!("../assets/index-v2.schema.json"),
    ),
    (
        "https://datamonger.dev/spec/schema/manifest-v2.schema.json",
        include_str!("../assets/manifest-v2.schema.json"),
    ),
    (
        "https://datamonger.dev/spec/schema/index-v1.schema.json",
        include_str!("../assets/index-v1.schema.json"),
    ),
    (
        "https://datamonger.dev/spec/schema/manifest-v1.schema.json",
        include_str!("../assets/manifest-v1.schema.json"),
    ),
    (
        "https://datamonger.dev/spec/schema/erratum-v1.schema.json",
        include_str!("../assets/erratum-v1.schema.json"),
    ),
    (
        "https://datamonger.dev/spec/schema/selector-v1.schema.json",
        include_str!("../assets/selector-v1.schema.json"),
    ),
    (
        "https://datamonger.dev/spec/schema/catalog-v1.schema.json",
        include_str!("../assets/catalog-v1.schema.json"),
    ),
];

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Selector {
    pub schema_version: u64,
    pub release: String,
    pub index_sha256: String,
    pub index_url: String,
}

impl Selector {
    pub fn is_bundled(&self) -> bool {
        let bundled = bundled_selector().expect("bundled selector is valid");
        self.release == bundled.release && self.index_sha256 == bundled.index_sha256
    }
}

pub struct Index {
    pub selector: Selector,
    pub document: Value,
}

pub fn sha256(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn validate_schema(value: &Value, schema_name: &str) -> Result<()> {
    let mut registry = Registry::new();
    for &(uri, raw) in SCHEMAS {
        let schema: Value = serde_json::from_str(raw)
            .map_err(|error| Error::new("unsupported-registry", error.to_string()))?;
        registry = registry
            .add(uri, schema)
            .map_err(|error| Error::new("unsupported-registry", error.to_string()))?;
    }
    let registry = registry
        .prepare()
        .map_err(|error| Error::new("unsupported-registry", error.to_string()))?;
    let version = value["schema_version"].as_u64().unwrap_or(0);
    let schema = serde_json::json!({
        "$ref": format!("https://datamonger.dev/spec/schema/{schema_name}-v{version}.schema.json")
    });
    let validator = jsonschema::options()
        .with_registry(&registry)
        .offline()
        .build(&schema)
        .map_err(|error| Error::new("unsupported-registry", error.to_string()))?;
    if let Err(error) = validator.validate(value) {
        return Err(Error::new(
            "unsupported-registry",
            format!("{schema_name} schema validation failed: {error}"),
        ));
    }
    Ok(())
}

pub fn parse_selector(bytes: &[u8]) -> Result<Selector> {
    let value: Value = serde_json::from_slice(bytes).map_err(|error| {
        Error::new(
            "unsupported-registry",
            format!("invalid selector JSON: {error}"),
        )
    })?;
    validate_schema(&value, "selector")?;
    let selector: Selector = serde_json::from_value(value)
        .map_err(|error| Error::new("unsupported-registry", error.to_string()))?;
    let url = Url::parse(&selector.index_url)
        .map_err(|error| Error::new("unsupported-registry", error.to_string()))?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return Err(Error::new("unsupported-registry", "invalid index URL"));
    }
    Ok(selector)
}

pub fn bundled_selector() -> Result<Selector> {
    parse_selector(BUNDLED_SELECTOR)
}

pub fn active_selector(explicit: Option<&Path>, cwd: &Path) -> Result<Selector> {
    if let Some(path) = explicit {
        return read_selector(path);
    }
    let start = cwd
        .canonicalize()
        .map_err(|error| Error::new("unsupported-registry", error.to_string()))?;
    for directory in start.ancestors() {
        let path = directory.join(".datamonger").join("selector.json");
        match fs::metadata(&path) {
            Ok(_) => return read_selector(&path),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(Error::new("unsupported-registry", error.to_string())),
        }
    }
    bundled_selector()
}

fn read_selector(path: &Path) -> Result<Selector> {
    let bytes = fs::read(path).map_err(|error| {
        Error::new(
            "unsupported-registry",
            format!("cannot read selector {}: {error}", path.display()),
        )
    })?;
    parse_selector(&bytes)
}

pub fn parse_catalog(bytes: &[u8], release: &str) -> Result<Selector> {
    let value: Value = serde_json::from_slice(bytes).map_err(|error| {
        Error::new(
            "unsupported-registry",
            format!("invalid catalog JSON: {error}"),
        )
    })?;
    validate_schema(&value, "catalog")?;
    let mut seen = HashSet::new();
    let mut result = None;
    for raw in value["releases"].as_array().expect("schema checked array") {
        let selector = parse_selector(
            &serde_json::to_vec(raw)
                .map_err(|error| Error::new("unsupported-registry", error.to_string()))?,
        )?;
        if !seen.insert(selector.release.clone()) {
            return Err(Error::new(
                "unsupported-registry",
                "duplicate catalog release",
            ));
        }
        if selector.release == release {
            result = Some(selector);
        }
    }
    result.ok_or_else(|| Error::new("unsupported-registry", format!("unknown release {release}")))
}

pub fn parse_index(bytes: &[u8], selector: Selector) -> Result<Index> {
    let digest = sha256(bytes);
    if digest != selector.index_sha256 {
        return Err(Error::new(
            "unsupported-registry",
            format!(
                "registry index SHA-256 mismatch: expected {}, got {digest}",
                selector.index_sha256
            ),
        ));
    }
    let value: Value = serde_json::from_slice(bytes).map_err(|error| {
        Error::new(
            "unsupported-registry",
            format!("invalid index JSON: {error}"),
        )
    })?;
    validate_schema(&value, "index")?;
    if value["release"] != selector.release {
        return Err(Error::new(
            "unsupported-registry",
            "registry index release differs from selector",
        ));
    }
    validate_index_semantics(&value)?;
    Ok(Index {
        selector,
        document: value,
    })
}

fn validate_index_semantics(index: &Value) -> Result<()> {
    let mut identities = HashSet::new();
    for dataset in index["datasets"].as_array().expect("schema checked array") {
        let id = dataset_id(dataset);
        if !identities.insert(id) {
            return Err(Error::new(
                "unsupported-registry",
                "duplicate dataset identity",
            ));
        }
        let mut formats = HashMap::new();
        for artifact in dataset["artifacts"]
            .as_array()
            .expect("schema checked array")
        {
            let name = artifact["name"].as_str().expect("schema checked string");
            if formats.insert(name, &artifact["format"]).is_some() {
                return Err(Error::new(
                    "unsupported-registry",
                    "duplicate artifact name",
                ));
            }
            let mut urls = HashSet::new();
            for download in artifact["downloads"]
                .as_array()
                .expect("schema checked array")
            {
                let url = download["url"].as_str().expect("schema checked string");
                if !urls.insert(url) {
                    return Err(Error::new("unsupported-registry", "duplicate artifact URL"));
                }
            }
        }
        let representation = &dataset["representation"];
        if representation["decoder"] == "npy" {
            let options = representation["options"]["components"]
                .as_array()
                .expect("schema checked components");
            let inputs = representation["inputs"]
                .as_object()
                .expect("schema checked inputs");
            let expected = representation["expect"]["components"]
                .as_array()
                .expect("schema checked expectations");
            if inputs.len() != options.len()
                || expected.len() != options.len()
                || options.iter().zip(expected).any(|(name, expectation)| {
                    name != &expectation["name"]
                        || !inputs.contains_key(name.as_str().expect("schema checked name"))
                })
            {
                return Err(Error::new(
                    "unsupported-registry",
                    "NumPy inputs and expectations must match declared components",
                ));
            }
        }
        if representation["decoder"] == "hdf5" {
            let components = representation["options"]["components"]
                .as_array()
                .expect("schema checked components");
            let expected = representation["expect"]["components"]
                .as_array()
                .expect("schema checked expectations");
            let mut names = HashSet::new();
            if expected.len() != components.len()
                || components
                    .iter()
                    .zip(expected)
                    .any(|(component, expectation)| {
                        let name = component["name"].as_str().expect("schema checked name");
                        let path = component["path"].as_str().expect("schema checked path");
                        component["name"] != expectation["name"]
                            || !names.insert(name)
                            || path.split('/').any(|segment| matches!(segment, "." | ".."))
                    })
            {
                return Err(Error::new(
                    "unsupported-registry",
                    "invalid HDF5 component paths, names, or expectations",
                ));
            }
        }

        for (role, artifact_name) in representation["inputs"]
            .as_object()
            .expect("schema checked object")
        {
            let name = artifact_name.as_str().expect("schema checked string");
            let format = formats.get(name).ok_or_else(|| {
                Error::new(
                    "unsupported-registry",
                    "representation refers to unknown artifact",
                )
            })?;
            if representation["decoder"] == "npy" && **format != "npy" {
                return Err(Error::new(
                    "unsupported-registry",
                    "NumPy inputs require NPY artifacts",
                ));
            }
            if representation["decoder"] == "geo-table" && **format != "geo-table" {
                return Err(Error::new(
                    "unsupported-registry",
                    "GEO table requires a GEO table artifact",
                ));
            }
            if representation["decoder"] == "hdf5" && **format != "hdf5" {
                return Err(Error::new(
                    "unsupported-registry",
                    "HDF5 requires a direct HDF5 artifact",
                ));
            }
            if representation["decoder"] == "ahorn" && **format != "ahorn" {
                return Err(Error::new(
                    "unsupported-registry",
                    "the AHORN decoder requires an AHORN artifact",
                ));
            }
            if representation["decoder"] == "dense-text-splits" && **format != "whitespace-integers"
            {
                return Err(Error::new(
                    "unsupported-registry",
                    "dense text inputs require whitespace-integers artifacts",
                ));
            }
            if representation["decoder"] == "sparse-arff" && **format != "sparse-arff" {
                return Err(Error::new(
                    "unsupported-registry",
                    "the sparse ARFF decoder requires a sparse ARFF artifact",
                ));
            }
            let recipe = match (
                representation["decoder"].as_str(),
                representation["decoder_version"].as_u64(),
            ) {
                (Some("named-splits"), Some(1)) => representation["options"]["splits"]
                    .as_array()
                    .expect("schema checked split array")
                    .iter()
                    .find(|split| split["name"] == role.as_str()),
                (Some("named-splits"), Some(2)) => Some(&representation["options"]["table"]),
                _ => Some(representation),
            };
            if recipe.is_some_and(|recipe| {
                recipe["decoder"] == "delimited-text" && recipe["decoder_version"] == 4
            }) && **format != "tsv"
            {
                return Err(Error::new(
                    "unsupported-registry",
                    "delimited-text version 4 requires a TSV artifact",
                ));
            }
        }
    }
    let mut defaults = HashSet::new();
    for default in index["defaults"].as_array().expect("schema checked array") {
        let id = dataset_id(default);
        let key = format!(
            "{}:{}",
            default["source"].as_str().expect("schema checked source"),
            default["name"].as_str().expect("schema checked name")
        );
        if !defaults.insert(key) || !identities.contains(&id) {
            return Err(Error::new(
                "unsupported-registry",
                "duplicate or unresolved default",
            ));
        }
    }
    Ok(())
}

pub fn dataset_id(dataset: &Value) -> String {
    format!(
        "{}:{}@{}",
        dataset["source"].as_str().unwrap_or_default(),
        dataset["name"].as_str().unwrap_or_default(),
        dataset["version"].as_str().unwrap_or_default()
    )
}

pub fn split_id<'a>(
    id: &'a str,
    default_source: Option<&'a str>,
) -> Result<(&'a str, &'a str, Option<&'a str>)> {
    let (source, rest) = id
        .split_once(':')
        .or_else(|| default_source.map(|source| (source, id)))
        .ok_or_else(|| Error::new("unknown-dataset", "expected SOURCE:NAME[@VERSION]"))?;
    let (name, version) = match rest.split_once('@') {
        Some((name, version)) => (name, Some(version)),
        None => (rest, None),
    };
    let valid_part = |part: &str| {
        let mut bytes = part.bytes();
        bytes
            .next()
            .is_some_and(|byte| byte.is_ascii_alphanumeric())
            && bytes.all(|byte| {
                byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'+' | b'-')
            })
    };
    if !valid_part(source) || !valid_part(name) || version.is_some_and(|value| !valid_part(value)) {
        return Err(Error::new("unknown-dataset", "invalid dataset identifier"));
    }
    Ok((source, name, version))
}

impl Index {
    pub fn datasets(&self) -> &[Value] {
        self.document["datasets"]
            .as_array()
            .expect("validated index")
    }

    pub fn resolve(&self, id: &str) -> Result<&Value> {
        let (source, name, version) = split_id(id, Some("datamonger"))?;
        let selected_version = match version {
            Some(version) => version,
            None => self.document["defaults"]
                .as_array()
                .expect("validated defaults")
                .iter()
                .find(|entry| entry["source"] == source && entry["name"] == name)
                .and_then(|entry| entry["version"].as_str())
                .ok_or_else(|| Error::new("unknown-dataset", format!("unknown dataset {id}")))?,
        };
        self.datasets()
            .iter()
            .find(|entry| {
                entry["source"] == source
                    && entry["name"] == name
                    && entry["version"] == selected_version
            })
            .ok_or_else(|| Error::new("unknown-dataset", format!("unknown dataset {id}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn schema_test_index() -> Value {
        serde_json::from_str(include_str!(
            "../../../tests/registry/releases/test-0001/index.json"
        ))
        .unwrap()
    }

    #[test]
    fn libsvm_v2_requires_schema_5() {
        let mut index: Value = schema_test_index();
        index["schema_version"] = json!(5);
        let position = index["datasets"]
            .as_array()
            .unwrap()
            .iter()
            .position(|dataset| dataset["representation"]["decoder"] == "libsvm")
            .unwrap();
        index["datasets"][position]["schema_version"] = json!(5);
        index["datasets"][position]["representation"]["decoder_version"] = json!(2);
        validate_schema(&index, "index").unwrap();
        index["datasets"][position]["schema_version"] = json!(4);
        assert!(validate_schema(&index, "index").is_err());
        index["datasets"][position]["schema_version"] = json!(5);
        index["datasets"][position]["representation"]["decoder_version"] = json!(3);
        assert!(validate_schema(&index, "index").is_err());
    }

    #[test]
    fn libsvm_v3_layouts_require_manifest_schema_13() {
        let index: Value = serde_json::from_str(include_str!(
            "../../../tests/registry/releases/test-0002/index.json"
        ))
        .unwrap();
        for decoder in ["libsvm", "libsvm-split"] {
            let mut dataset = index["datasets"]
                .as_array()
                .unwrap()
                .iter()
                .find(|dataset| dataset["representation"]["decoder"] == decoder)
                .unwrap()
                .clone();
            dataset["representation"]["decoder_version"] = json!(3);
            dataset["schema_version"] = json!(12);
            assert!(validate_schema(&dataset, "manifest").is_err());
            dataset["schema_version"] = json!(13);
            validate_schema(&dataset, "manifest").unwrap();

            dataset["representation"]["options"]["layout"] = json!("sector");
            assert!(validate_schema(&dataset, "manifest").is_err());
            dataset["representation"]["options"]["index_base"] = json!(0);
            validate_schema(&dataset, "manifest").unwrap();
            dataset["representation"]["decoder_version"] = json!(2);
            assert!(validate_schema(&dataset, "manifest").is_err());
        }
    }

    #[test]
    fn delimited_layout_requires_manifest_schema_10_and_decoder_version_3() {
        let case: Value = serde_json::from_str(include_str!(
            "../../../tests/conformance/headerless-delimited.json"
        ))
        .unwrap();
        let mut index = schema_test_index();
        index["schema_version"] = json!(10);
        index["datasets"]
            .as_array_mut()
            .unwrap()
            .push(case["manifest"].clone());
        validate_schema(&index, "index").unwrap();
        validate_index_semantics(&index).unwrap();

        let dataset = index["datasets"]
            .as_array_mut()
            .unwrap()
            .last_mut()
            .unwrap();
        dataset["schema_version"] = json!(9);
        assert!(validate_schema(dataset, "manifest").is_err());
        dataset["schema_version"] = json!(10);
        let representation = &mut dataset["representation"];
        representation["decoder_version"] = json!(2);
        representation["options"]["header"] = json!(true);
        assert!(validate_schema(dataset, "manifest").is_err());
        let options = dataset["representation"]["options"]
            .as_object_mut()
            .unwrap();
        options.remove("skip_lines");
        options.insert("header".into(), json!(false));
        assert!(validate_schema(dataset, "manifest").is_err());
        dataset["representation"]["options"]["header"] = json!(true);
        validate_schema(dataset, "manifest").unwrap();
    }

    #[test]
    fn literal_tabs_require_schema_13_decoder_version_4_and_a_tsv_artifact() {
        let case: Value =
            serde_json::from_str(include_str!("../../../tests/conformance/literal-tabs.json"))
                .unwrap();
        let mut index = schema_test_index();
        index["schema_version"] = json!(13);
        index["datasets"]
            .as_array_mut()
            .unwrap()
            .push(case["manifest"].clone());
        validate_schema(&index, "index").unwrap();
        validate_index_semantics(&index).unwrap();

        let mut dataset = case["manifest"].clone();
        dataset["schema_version"] = json!(12);
        assert!(validate_schema(&dataset, "manifest").is_err());
        dataset["schema_version"] = json!(13);
        dataset["representation"]["decoder_version"] = json!(3);
        assert!(validate_schema(&dataset, "manifest").is_err());
        dataset["representation"]["decoder_version"] = json!(4);
        dataset["representation"]["options"]["quote"] = json!("\"");
        assert!(validate_schema(&dataset, "manifest").is_err());

        index["datasets"]
            .as_array_mut()
            .unwrap()
            .last_mut()
            .unwrap()["artifacts"][0]["format"] = json!("csv");
        assert!(validate_index_semantics(&index).is_err());
    }

    #[test]
    fn npy_requires_schema_13_and_ordered_array_expectations() {
        let cases: Value =
            serde_json::from_str(include_str!("../../../tests/conformance/npy.json")).unwrap();
        let dataset = &cases["cases"][0]["manifest"];
        let mut index = json!({
            "schema_version": 13,
            "release": "array-test",
            "defaults": [],
            "datasets": [dataset],
        });
        validate_schema(&index, "index").unwrap();
        validate_index_semantics(&index).unwrap();

        index["schema_version"] = json!(12);
        assert!(validate_schema(&index, "index").is_err());
        index["schema_version"] = json!(13);
        index["datasets"][0]["representation"]["options"]["components"] =
            json!(["reference", "noisy", "pair_ids"]);
        assert!(validate_index_semantics(&index).is_err());
        index["datasets"][0] = dataset.clone();
        index["datasets"][0]["artifacts"][0]["format"] = json!("csv");
        assert!(validate_index_semantics(&index).is_err());
        index["datasets"][0] = dataset.clone();
        index["datasets"][0]["representation"]["expect"]["verification"][0]["canonical_form"] =
            json!(1);
        assert!(validate_schema(&index, "index").is_err());
    }

    #[test]
    fn hdf5_requires_a_direct_artifact_and_ordered_components() {
        let cases: Value =
            serde_json::from_str(include_str!("../../../tests/conformance/hdf5.json")).unwrap();
        let dataset = &cases["cases"][0]["manifest"];
        let mut index = json!({
            "schema_version": 13,
            "release": "array-test",
            "defaults": [],
            "datasets": [dataset],
        });
        validate_schema(&index, "index").unwrap();
        validate_index_semantics(&index).unwrap();

        let artifact = &mut index["datasets"][0]["artifacts"][0];
        artifact["compression"] = json!("gzip");
        assert!(validate_schema(&index, "index").is_err());
        index["datasets"][0] = dataset.clone();
        index["datasets"][0]["artifacts"][0]["format"] = json!("npy");
        assert!(validate_index_semantics(&index).is_err());
        index["datasets"][0] = dataset.clone();

        let selections = &mut index["datasets"][0]["representation"]["options"]["components"];
        selections.as_array_mut().unwrap().swap(0, 1);
        assert!(validate_index_semantics(&index).is_err());
        index["datasets"][0] = dataset.clone();
        let selections = &mut index["datasets"][0]["representation"]["options"]["components"];
        selections[0]["path"] = json!("/recording/../frames");
        assert!(validate_index_semantics(&index).is_err());
    }

    #[test]
    fn multilabel_requires_schema_6() {
        let mut index: Value = schema_test_index();
        let case: Value = serde_json::from_str(include_str!(
            "../../../tests/conformance/libsvm-multilabel.json"
        ))
        .unwrap();
        index["schema_version"] = json!(6);
        index["datasets"]
            .as_array_mut()
            .unwrap()
            .push(case["manifest"].clone());
        validate_schema(&index, "index").unwrap();

        index["schema_version"] = json!(5);
        assert!(validate_schema(&index, "index").is_err());
    }

    #[test]
    fn sparse_arff_requires_schema_14_and_a_sparse_arff_artifact() {
        let case: Value =
            serde_json::from_str(include_str!("../../../tests/conformance/sparse-arff.json"))
                .unwrap();
        let mut index = schema_test_index();
        index["datasets"]
            .as_array_mut()
            .unwrap()
            .push(case["manifest"].clone());
        index["schema_version"] = json!(13);
        assert!(validate_schema(&index, "index").is_err());
        index["schema_version"] = json!(14);
        validate_schema(&index, "index").unwrap();
        validate_index_semantics(&index).unwrap();
        let dataset = index["datasets"]
            .as_array_mut()
            .unwrap()
            .last_mut()
            .unwrap();
        dataset["artifacts"][0]["format"] = json!("libsvm");
        assert!(validate_index_semantics(&index).is_err());
    }

    #[test]
    fn dense_text_splits_require_whitespace_integer_artifacts() {
        let case: Value = serde_json::from_str(include_str!(
            "../../../tests/conformance/dense-text-splits.json"
        ))
        .unwrap();
        let mut index = json!({
            "schema_version": 15,
            "release": "dense-splits-test",
            "defaults": [],
            "datasets": [case["manifest"]],
        });
        validate_schema(&index, "index").unwrap();
        validate_index_semantics(&index).unwrap();

        index["datasets"][0]["artifacts"][0]["format"] = json!("csv");
        assert!(validate_index_semantics(&index).is_err());
    }

    #[test]
    fn task_feature_columns_require_schema_15() {
        let case: Value = serde_json::from_str(include_str!(
            "../../../tests/conformance/task-feature-columns.json"
        ))
        .unwrap();
        let mut index = json!({
            "schema_version": 15,
            "release": "task-columns-test",
            "defaults": [],
            "datasets": [case["manifest"]],
        });
        let bytes = serde_json::to_vec(&index).unwrap();
        let mut selector = bundled_selector().unwrap();
        selector.release = "task-columns-test".into();
        selector.index_sha256 = sha256(&bytes);
        assert_eq!(parse_index(&bytes, selector).unwrap().document, index);

        index["schema_version"] = json!(14);
        index["datasets"][0]["schema_version"] = json!(14);
        assert!(validate_schema(&index, "index").is_err());
    }

    #[test]
    fn graph_manifests_require_schema_8() {
        let mut index = schema_test_index();
        let fixture: Value =
            serde_json::from_str(include_str!("../../../tests/conformance/graphs.json")).unwrap();
        let datasets = index["datasets"].as_array_mut().unwrap();
        let cases = fixture["cases"].as_array().unwrap();
        for case in cases.iter().filter(|case| case["id"] != "ahorn") {
            datasets.push(case["manifest"].clone());
        }

        index["schema_version"] = json!(8);
        validate_schema(&index, "index").unwrap();
        validate_index_semantics(&index).unwrap();

        index["schema_version"] = json!(7);
        assert!(validate_schema(&index, "index").is_err());

        let ahorn = cases.iter().find(|case| case["id"] == "ahorn").unwrap();
        index["datasets"]
            .as_array_mut()
            .unwrap()
            .push(ahorn["manifest"].clone());
        index["schema_version"] = json!(12);
        assert!(validate_schema(&index, "index").is_err());
        index["schema_version"] = json!(13);
        validate_schema(&index, "index").unwrap();
        validate_index_semantics(&index).unwrap();
        index["datasets"]
            .as_array_mut()
            .unwrap()
            .last_mut()
            .unwrap()["artifacts"][0]["format"] = json!("hif");
        assert!(validate_index_semantics(&index).is_err());
    }

    #[test]
    fn ranking_requires_schema_7() {
        let mut index: Value = schema_test_index();
        let case: Value = serde_json::from_str(include_str!(
            "../../../tests/conformance/svmlight-ranking.json"
        ))
        .unwrap();
        index["schema_version"] = json!(7);
        index["datasets"]
            .as_array_mut()
            .unwrap()
            .push(case["manifest"].clone());
        validate_schema(&index, "index").unwrap();

        index["schema_version"] = json!(6);
        assert!(validate_schema(&index, "index").is_err());
    }

    fn citation_index() -> Value {
        let mut index: Value = serde_json::from_str(include_str!(
            "../../../tests/registry/releases/test-0001/index.json"
        ))
        .unwrap();
        index["release"] = json!(bundled_selector().unwrap().release);
        index["schema_version"] = json!(2);
        index["datasets"][0]["schema_version"] = json!(2);
        let provenance = index["datasets"][0]["provenance"].as_object_mut().unwrap();
        provenance.remove("citation");
        provenance.insert(
            "citations".into(),
            json!([
                {"citation": "Deposit.", "role": "dataset", "recommended": true},
                {"citation": "Paper.", "role": "paper", "recommended": true},
                {"citation": "Collection.", "role": "collection", "note": "Distribution source."}
            ]),
        );
        index
    }

    #[test]
    fn citation_indexes_accept_mixed_manifest_versions() {
        let index = citation_index();
        let bytes = serde_json::to_vec(&index).unwrap();
        let mut selector = bundled_selector().unwrap();
        selector.index_sha256 = sha256(&bytes);
        let parsed = parse_index(&bytes, selector).unwrap();
        assert_eq!(
            parsed.document["datasets"][0]["provenance"]["citations"]
                .as_array()
                .unwrap()
                .len(),
            3
        );
    }

    #[test]
    fn citation_schemas_reject_ambiguous_or_invalid_records() {
        let mut index = citation_index();
        index["schema_version"] = json!(1);
        assert!(validate_schema(&index, "index").is_err());
        index["schema_version"] = json!(2);
        index["datasets"][0]["provenance"]["citations"][0]["recommended"] = json!(1);
        assert!(validate_schema(&index, "index").is_err());
        index["datasets"][0]["provenance"]["citations"][0]["recommended"] = json!(true);
        index["datasets"][0]["provenance"]["citation"] = json!("Ambiguous legacy citation.");
        assert!(validate_schema(&index, "index").is_err());
    }

    #[test]
    fn registry_schema_supports_named_row_ranges() {
        let case: Value = serde_json::from_str(include_str!(
            "../../../tests/conformance/row-range-splits.json"
        ))
        .unwrap();
        let mut index = schema_test_index();
        index["schema_version"] = json!(12);
        index["datasets"]
            .as_array_mut()
            .unwrap()
            .push(case["manifest"].clone());
        validate_schema(&index, "index").unwrap();

        index["datasets"]
            .as_array_mut()
            .unwrap()
            .last_mut()
            .unwrap()["representation"]["options"]["splits"][0]["start"] = json!(-1);
        assert!(validate_schema(&index, "index").is_err());
    }

    #[test]
    fn registry_schema_supports_rds() {
        let cases: Value =
            serde_json::from_str(include_str!("../../../tests/conformance/rds.json")).unwrap();
        let mut index = schema_test_index();
        index["schema_version"] = json!(13);
        let datasets = index["datasets"].as_array_mut().unwrap();
        for case in cases["cases"].as_array().unwrap() {
            datasets.push(case["manifest"].clone());
        }
        validate_schema(&index, "index").unwrap();
        validate_index_semantics(&index).unwrap();

        index["datasets"]
            .as_array_mut()
            .unwrap()
            .last_mut()
            .unwrap()["representation"]["decoder_version"] = json!(2);
        assert!(validate_schema(&index, "index").is_err());
    }

    #[test]
    fn registry_schema_accepts_direct_table_artifacts() {
        for fixture in [
            include_str!("../../../tests/conformance/xlsx.json"),
            include_str!("../../../tests/conformance/parquet.json"),
        ] {
            let case: Value = serde_json::from_str(fixture).unwrap();
            let mut index = schema_test_index();
            index["schema_version"] = json!(13);
            index["datasets"]
                .as_array_mut()
                .unwrap()
                .push(case["manifest"].clone());
            validate_schema(&index, "index").unwrap();
            validate_index_semantics(&index).unwrap();

            let table = index["datasets"]
                .as_array_mut()
                .unwrap()
                .last_mut()
                .unwrap();
            table["artifacts"][0]["compression"] = json!("gzip");
            assert!(validate_schema(&index, "index").is_err());
        }
    }

    #[test]
    fn registry_schema_accepts_gzip_geo_tables() {
        let cases: Value =
            serde_json::from_str(include_str!("../../../tests/conformance/geo-table.json"))
                .unwrap();
        let mut index = schema_test_index();
        index["schema_version"] = json!(13);
        let mut dataset = cases["cases"][0]["manifest"].clone();
        dataset["artifacts"][0]["compression"] = json!("gzip");
        index["datasets"].as_array_mut().unwrap().push(dataset);
        validate_schema(&index, "index").unwrap();
        validate_index_semantics(&index).unwrap();

        let dataset = index["datasets"]
            .as_array_mut()
            .unwrap()
            .last_mut()
            .unwrap();
        dataset["artifacts"][0]["format"] = json!("tsv");
        assert!(validate_index_semantics(&index).is_err());
    }

    #[test]
    fn named_splits_preserve_feature_only_test_data() {
        let mut index = citation_index();
        index["schema_version"] = json!(4);
        let dataset = &mut index["datasets"][0];
        dataset["schema_version"] = json!(4);
        let original = dataset["representation"].clone();
        let artifact = original["inputs"]["data"].clone();
        dataset["representation"] = json!({
            "decoder": "named-splits", "decoder_version": 1,
            "inputs": {"train": artifact, "test": artifact},
            "options": {"splits": [
                {"name": "train", "decoder": original["decoder"],
                 "decoder_version": 1, "options": original["options"]},
                {"name": "test", "decoder": original["decoder"],
                 "decoder_version": 1, "options": original["options"]},
            ]},
            "expect": original["expect"],
        });
        let component = original["expect"]["components"][0]["name"]
            .as_str()
            .unwrap();
        dataset["tasks"] = json!([{
            "name": "default", "type": "regression", "splits": {
                "train": {"target": format!("train/{component}")},
                "test": {"features": format!("test/{component}")},
            },
        }]);
        let bytes = serde_json::to_vec(&index).unwrap();
        let mut selector = bundled_selector().unwrap();
        selector.index_sha256 = sha256(&bytes);
        let parsed = parse_index(&bytes, selector).unwrap();
        assert_eq!(parsed.document, index);
        index["schema_version"] = json!(3);
        assert!(validate_schema(&index, "index").is_err());
    }

    #[test]
    fn preprocessing_metadata_is_preserved_and_requires_version_3() {
        let mut index = citation_index();
        index["schema_version"] = json!(3);
        index["datasets"][0]["schema_version"] = json!(3);
        let metadata = json!({
            "upstream": {"status": "unknown"},
            "datamonger": {
                "status": "documented",
                "evidence": ["Fixture preparation."],
                "steps": [{
                    "kind": "response-dichotomization",
                    "description": "Prepare a binary response.",
                    "parameters": {"threshold": "7"}
                }]
            }
        });
        index["datasets"][0]["preprocessing"] = metadata.clone();
        let bytes = serde_json::to_vec(&index).unwrap();
        let mut selector = bundled_selector().unwrap();
        selector.index_sha256 = sha256(&bytes);
        let parsed = parse_index(&bytes, selector).unwrap();
        assert_eq!(parsed.document["datasets"][0]["preprocessing"], metadata);
        index["schema_version"] = json!(2);
        assert!(validate_schema(&index, "index").is_err());
        index["schema_version"] = json!(3);
        index["datasets"][0]["preprocessing"]["datamonger"]["steps"][0]["parameters"]["threshold"] =
            json!(7);
        assert!(validate_schema(&index, "index").is_err());
    }
}
