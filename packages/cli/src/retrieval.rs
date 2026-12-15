use std::cell::OnceCell;
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::cache::{self, ObjectFile};
use crate::error::{Error, Result};
use crate::http::HttpClient;
use crate::registry::{self, Index, Selector, parse_index};
use crate::store::{self, StoreObject};
use crate::terminal::Terminal;

const BUNDLED_ARTIFACTS: &[(&str, &[u8])] =
    include!(concat!(env!("OUT_DIR"), "/bundled_artifacts.rs"));

pub(crate) struct Retrieval<'a> {
    cache_root: Option<&'a Path>,
    store_dir: Option<PathBuf>,
    store_root: OnceCell<PathBuf>,
    offline: bool,
    terminal: &'a Terminal,
    http: OnceCell<HttpClient>,
}

impl<'a> Retrieval<'a> {
    pub(crate) fn new(
        cache_root: Option<&'a Path>,
        store_dir: Option<PathBuf>,
        offline: bool,
        terminal: &'a Terminal,
    ) -> Self {
        Self {
            cache_root,
            store_dir,
            store_root: OnceCell::new(),
            offline,
            terminal,
            http: OnceCell::new(),
        }
    }

    fn cache_root(&self) -> Result<PathBuf> {
        self.cache_root
            .map_or_else(cache::default_root, |path| Ok(path.to_path_buf()))
    }

    fn store_root(&self) -> Result<Option<&Path>> {
        let Some(dir) = &self.store_dir else {
            return Ok(None);
        };
        if let Some(root) = self.store_root.get() {
            return Ok(Some(root));
        }
        let root = store::accessible(dir)?;
        Ok(Some(self.store_root.get_or_init(|| root)))
    }

    fn client(&self) -> Result<&HttpClient> {
        if let Some(client) = self.http.get() {
            return Ok(client);
        }
        let client = HttpClient::new()?;
        Ok(self.http.get_or_init(|| client))
    }

    pub(crate) fn index(&self, selector: Selector) -> Result<Index> {
        parse_index(&self.index_bytes(&selector)?, selector)
    }

    pub(crate) fn index_bytes(&self, selector: &Selector) -> Result<Vec<u8>> {
        let retrieve = || self.local_or_remote_index_bytes(selector);
        match self.store_root()? {
            Some(root) => StoreObject::index(root, &selector.index_sha256)
                .index_bytes()
                .or_retrieve(retrieve),
            None => retrieve(),
        }
    }

    fn local_or_remote_index_bytes(&self, selector: &Selector) -> Result<Vec<u8>> {
        if selector.is_bundled() {
            return Ok(registry::BUNDLED_INDEX.to_vec());
        }
        let cached = cache::get_or_fetch(
            &self.cache_root()?,
            "registries",
            (&selector.index_sha256, None),
            "unsupported-registry",
            self.offline,
            (self.terminal, &selector.release),
            |temporary| {
                self.client()?.download(
                    &selector.index_url,
                    false,
                    temporary.as_file_mut(),
                    Some(
                        &self
                            .terminal
                            .stage("Downloading registry", &selector.release, None),
                    ),
                )
            },
        )?;
        cache::read_cached(&cached)
    }

    pub(crate) fn artifact(&self, request: &ArtifactRequest<'_>) -> Result<ObjectFile> {
        let retrieve = || self.cached_artifact(request, BUNDLED_ARTIFACTS);
        match self.store_root()? {
            Some(root) => {
                let store = StoreObject::artifact(root, request.digest, request.size);
                let stage =
                    self.terminal
                        .stage("Checking store for", request.name, Some(request.size));
                let probe = store.verified_path(Some(&stage));
                drop(stage);
                probe.map(ObjectFile::stored).or_retrieve(retrieve)
            }
            None => retrieve(),
        }
    }

    fn cached_artifact(
        &self,
        request: &ArtifactRequest<'_>,
        bundled_artifacts: &[(&str, &[u8])],
    ) -> Result<ObjectFile> {
        let ArtifactRequest {
            name,
            digest,
            size,
            urls,
        } = request;
        let bundled = bundled_artifacts.iter().find_map(|(key, bytes)| {
            (*key == *digest && bytes.len() as u64 == *size && registry::sha256(bytes) == *digest)
                .then_some(*bytes)
        });
        cache::get_or_fetch(
            &self.cache_root()?,
            "objects",
            (digest, Some(*size)),
            "artifact-integrity",
            self.offline && bundled.is_none(),
            (self.terminal, name),
            |temporary| {
                if let Some(bytes) = bundled {
                    return temporary
                        .write_all(bytes)
                        .map_err(|error| Error::new("cache", error.to_string()));
                }
                let client = self.client()?;
                let mut failures = Vec::new();
                let mut integrity_failure = false;
                for url in urls {
                    temporary
                        .as_file_mut()
                        .set_len(0)
                        .map_err(|error| Error::new("cache", error.to_string()))?;
                    temporary
                        .as_file_mut()
                        .seek(SeekFrom::Start(0))
                        .map_err(|error| Error::new("cache", error.to_string()))?;
                    let download = client.download(
                        url,
                        false,
                        temporary.as_file_mut(),
                        Some(&self.terminal.stage("Downloading", name, Some(*size))),
                    );
                    match download {
                        Ok(()) => {
                            let verifying =
                                self.terminal
                                    .stage("Verifying download of", name, Some(*size));
                            if cache::verify_path(temporary.path(), digest, *size, &verifying)? {
                                return Ok(());
                            }
                            integrity_failure = true;
                            failures.push(format!("{url}: size or SHA-256 mismatch"));
                        }
                        Err(error) => failures.push(format!("{url}: {error}")),
                    }
                }
                Err(Error::new(
                    if integrity_failure {
                        "artifact-integrity"
                    } else {
                        "retrieval-exhausted"
                    },
                    format!("all retrieval locations failed: {}", failures.join("; ")),
                ))
            },
        )
    }
}

pub(crate) struct ArtifactRequest<'a> {
    pub name: &'a str,
    pub digest: &'a str,
    pub size: u64,
    pub urls: Vec<&'a str>,
}

impl<'a> ArtifactRequest<'a> {
    pub(crate) fn new(artifact: &'a Value) -> Result<Self> {
        let name = artifact["name"].as_str().expect("validated name");
        if artifact["distribution"] == "metadata-only" {
            return Err(Error::new(
                "artifact-unavailable",
                format!("metadata-only artifact {name} cannot be fetched"),
            ));
        }
        let urls = artifact["downloads"]
            .as_array()
            .expect("validated downloads");
        Ok(Self {
            name,
            digest: artifact["sha256"].as_str().expect("validated digest"),
            size: artifact["size"].as_u64().expect("validated size"),
            urls: urls
                .iter()
                .map(|download| download["url"].as_str().expect("validated URL"))
                .collect(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn completes_offline_from_a_verified_bundled_artifact() {
        let cache = tempfile::tempdir().unwrap();
        let terminal = Terminal::new(true);
        let retrieval = Retrieval::new(Some(cache.path()), None, true, &terminal);
        let bytes = b"example";
        let digest = registry::sha256(bytes);
        let request = ArtifactRequest {
            name: "data",
            digest: &digest,
            size: bytes.len() as u64,
            urls: vec!["https://example.invalid/data"],
        };

        let failed = retrieval.cached_artifact(&request, &[(&digest, b"corrupt")]);
        assert!(matches!(failed, Err(error) if error.category == "artifact-offline"));
        let object = retrieval
            .cached_artifact(&request, &[(&digest, bytes)])
            .unwrap();
        let path = object.path.clone();
        drop(object);
        assert_eq!(std::fs::read(path).unwrap(), bytes);
    }
}
