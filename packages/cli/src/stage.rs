use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::Value;

use crate::error::{Error, Result};
use crate::registry::{Selector, dataset_id, parse_index, split_id};
use crate::retrieval::{ArtifactRequest, Retrieval};
use crate::store::{StoreObject, stage_namespace};

#[derive(Serialize)]
pub(crate) struct StageReport {
    pub destination: PathBuf,
    pub registry: Selector,
    pub dataset_ids: Vec<String>,
    pub artifacts_added: usize,
    pub artifacts_reused: usize,
}

pub(crate) fn prepare(
    into: &Path,
    datasets: &[String],
    artifacts: &[String],
    selector: Selector,
    retrieval: &Retrieval<'_>,
) -> Result<StageReport> {
    if !artifacts.is_empty() && datasets.len() != 1 {
        return Err(Error::new(
            "artifact-selection",
            "--artifact requires a single dataset reference",
        ));
    }
    for reference in datasets {
        if split_id(reference, Some("datamonger"))?.2.is_none() {
            return Err(Error::new(
                "unknown-dataset",
                format!("staging requires an explicit dataset version for {reference}"),
            ));
        }
    }
    stage_namespace(into, "indexes", false)?;
    stage_namespace(into, "artifacts", false)?;
    let dest_index = StoreObject::index(into, &selector.index_sha256);
    let stored = dest_index.index_bytes().existing()?;
    let has_index = stored.is_some();
    let bytes = match stored {
        Some(bytes) => bytes,
        None => retrieval.index_bytes(&selector)?,
    };
    let index = parse_index(&bytes, selector.clone())?;
    let mut ids = Vec::new();
    let mut requests: BTreeMap<&str, ArtifactRequest<'_>> = BTreeMap::new();
    for reference in datasets {
        let dataset = index.resolve(reference)?;
        let id = dataset_id(dataset);
        if !ids.contains(&id) {
            ids.push(id);
        }
        for artifact in requested_artifacts(dataset, artifacts)? {
            let request = ArtifactRequest::new(artifact)?;
            if let Some(existing) = requests.get_mut(request.digest) {
                if existing.size != request.size {
                    return Err(Error::new(
                        "unsupported-registry",
                        "conflicting sizes for the same SHA-256",
                    ));
                }
                for url in request.urls {
                    if !existing.urls.contains(&url) {
                        existing.urls.push(url);
                    }
                }
            } else {
                requests.insert(request.digest, request);
            }
        }
    }
    if !has_index {
        stage_namespace(into, "indexes", true)?;
        dest_index.publish(|file| file.write_all(&bytes))?;
    }
    let mut added = 0;
    for request in requests.values() {
        let target = StoreObject::artifact(into, request.digest, request.size);
        if target.verified_path(None).existing()?.is_some() {
            continue;
        }
        let source = retrieval.artifact(request)?;
        stage_namespace(into, "artifacts", true)?;
        if target.publish(|file| {
            let mut input = File::open(&source.path)?;
            io::copy(&mut input, file)?;
            Ok(())
        })? {
            added += 1;
        }
    }
    Ok(StageReport {
        destination: into.to_path_buf(),
        registry: selector,
        dataset_ids: ids,
        artifacts_added: added,
        artifacts_reused: requests.len() - added,
    })
}

fn requested_artifacts<'a>(dataset: &'a Value, names: &[String]) -> Result<Vec<&'a Value>> {
    let registered = dataset["artifacts"]
        .as_array()
        .expect("validated artifacts");
    let selected: Vec<&str> = if names.is_empty() {
        dataset["representation"]["inputs"]
            .as_object()
            .expect("validated inputs")
            .values()
            .map(|name| name.as_str().expect("validated artifact name"))
            .collect()
    } else {
        names.iter().map(String::as_str).collect()
    };
    selected
        .iter()
        .map(|name| {
            registered
                .iter()
                .find(|artifact| artifact["name"] == *name)
                .ok_or_else(|| {
                    Error::new("artifact-selection", format!("unknown artifact '{name}'"))
                })
        })
        .collect()
}
