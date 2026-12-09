use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use tempfile::Builder;

use crate::cache;
use crate::error::{Error, Result};
use crate::registry::sha256;
use crate::terminal::Stage;

pub(crate) fn selected(explicit: Option<&Path>) -> Option<PathBuf> {
    explicit.map(Path::to_path_buf).or_else(|| {
        std::env::var_os("DATAMONGER_STORE")
            .filter(|path| !path.is_empty())
            .map(PathBuf::from)
    })
}

pub(crate) fn destination(path: &Path) -> Result<PathBuf> {
    if path.as_os_str().is_empty() {
        return Err(Error::new("cache", "--into must name a directory"));
    }
    fs::create_dir_all(path).map_err(|error| access_error(path, error))?;
    accessible(path)
}

pub(crate) fn accessible(path: &Path) -> Result<PathBuf> {
    if path.as_os_str().is_empty() {
        return Err(Error::new("cache", "store path must name a directory"));
    }
    let metadata = path
        .join(".")
        .metadata()
        .map_err(|error| access_error(path, error))?;
    if !metadata.is_dir() {
        return Err(access_error(path, io::ErrorKind::NotADirectory.into()));
    }
    path.canonicalize()
        .map_err(|error| access_error(path, error))
}

pub(crate) fn stage_namespace(root: &Path, namespace: &str, create: bool) -> Result<()> {
    let mut path = root.to_path_buf();
    for component in ["store-v1", namespace, "sha256"] {
        path.push(component);
        let metadata = match path.symlink_metadata() {
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                if !create {
                    return Ok(());
                }
                match fs::create_dir(&path) {
                    Ok(()) => continue,
                    Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                        path.symlink_metadata()
                    }
                    Err(error) => return Err(access_error(&path, error)),
                }
            }
            result => result,
        }
        .map_err(|error| access_error(&path, error))?;
        if !metadata.is_dir() {
            return Err(Error::new(
                "cache",
                format!(
                    "expected a real directory in staging destination at {}",
                    path.display()
                ),
            ));
        }
    }
    Ok(())
}

fn access_error(path: &Path, error: io::Error) -> Error {
    Error::new(
        "cache",
        format!("cannot access artifact store {}: {error}", path.display()),
    )
}

pub(crate) enum Probe<T> {
    Hit(T),
    Missing(PathBuf),
    Invalid(String),
}

impl<T> Probe<T> {
    pub(crate) fn or_retrieve(self, retrieve: impl FnOnce() -> Result<T>) -> Result<T> {
        let reason = match self {
            Self::Hit(value) => return Ok(value),
            Self::Missing(path) => format!("store object {} is missing", path.display()),
            Self::Invalid(reason) => reason,
        };
        retrieve().map_err(|error| Error::new(error.category, format!("{error}\n{reason}")))
    }

    pub(crate) fn existing(self) -> Result<Option<T>> {
        match self {
            Self::Hit(value) => Ok(Some(value)),
            Self::Missing(_) => Ok(None),
            Self::Invalid(reason) => Err(Error::new("cache", reason)),
        }
    }

    pub(crate) fn map<U>(self, convert: impl FnOnce(T) -> U) -> Probe<U> {
        match self {
            Self::Hit(value) => Probe::Hit(convert(value)),
            Self::Missing(path) => Probe::Missing(path),
            Self::Invalid(reason) => Probe::Invalid(reason),
        }
    }
}

pub(crate) struct StoreObject<'a> {
    path: PathBuf,
    digest: &'a str,
    size: Option<u64>,
}

impl<'a> StoreObject<'a> {
    pub(crate) fn index(root: &Path, digest: &'a str) -> Self {
        Self::new(root, "indexes", digest, None)
    }

    pub(crate) fn artifact(root: &Path, digest: &'a str, size: u64) -> Self {
        Self::new(root, "artifacts", digest, Some(size))
    }

    fn new(root: &Path, namespace: &str, digest: &'a str, size: Option<u64>) -> Self {
        Self {
            path: root
                .join("store-v1")
                .join(namespace)
                .join("sha256")
                .join(digest),
            digest,
            size,
        }
    }

    pub(crate) fn index_bytes(&self) -> Probe<Vec<u8>> {
        self.probe(|path| {
            let bytes = fs::read(path).map_err(|error| self.error(error))?;
            Ok((sha256(&bytes) == self.digest).then_some(bytes))
        })
    }

    pub(crate) fn verified_path(&self, stage: Option<&Stage>) -> Probe<PathBuf> {
        self.probe(|path| {
            let valid = cache::matches_file(path, self.digest, self.size, stage)?;
            Ok(valid.then(|| path.to_path_buf()))
        })
    }

    fn probe<T>(&self, verify: impl FnOnce(&Path) -> Result<Option<T>>) -> Probe<T> {
        match self.path.symlink_metadata() {
            Ok(metadata) if metadata.is_file() => {}
            Ok(_) => {
                return Probe::Invalid(format!(
                    "expected a regular file for store object {}",
                    self.path.display()
                ));
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Probe::Missing(self.path.clone());
            }
            Err(error) => return Probe::Invalid(self.error(error).message),
        }
        match verify(&self.path) {
            Ok(Some(value)) => Probe::Hit(value),
            Ok(None) => Probe::Invalid(format!(
                "store object {} failed size or SHA-256 verification",
                self.path.display()
            )),
            Err(error) => Probe::Invalid(self.error(error).message),
        }
    }

    pub(crate) fn publish(
        &self,
        write: impl FnOnce(&mut fs::File) -> io::Result<()>,
    ) -> Result<bool> {
        let parent = self.path.parent().expect("store object has parent");
        let mut builder = Builder::new();
        builder.prefix(".stage-");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            builder.permissions(fs::Permissions::from_mode(0o666));
        }
        let mut temporary = builder
            .tempfile_in(parent)
            .map_err(|error| self.error(error))?;
        write(temporary.as_file_mut()).map_err(|error| self.error(error))?;
        temporary.flush().map_err(|error| self.error(error))?;
        temporary
            .as_file()
            .sync_all()
            .map_err(|error| self.error(error))?;
        if !cache::matches_file(temporary.path(), self.digest, self.size, None)? {
            return Err(self.error("staged copy failed verification"));
        }
        match fs::hard_link(temporary.path(), &self.path) {
            Ok(()) => Ok(true),
            Err(error) => {
                if self.verified_path(None).existing()?.is_some() {
                    return Ok(false);
                }
                Err(self.error(format!("cannot publish with a hard link: {error}")))
            }
        }
    }

    fn error(&self, error: impl std::fmt::Display) -> Error {
        Error::new(
            "cache",
            format!("store object {}: {error}", self.path.display()),
        )
    }
}
