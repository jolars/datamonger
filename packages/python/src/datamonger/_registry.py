"""Provisional registry fetching, parsing, and resolution."""

from __future__ import annotations

import hashlib
import http.client
import json
import re
import urllib.error
import urllib.request
from collections.abc import Mapping, Sequence
from importlib.resources import files
from pathlib import Path
from typing import Any, cast
from urllib.parse import urlsplit

from datamonger._cache import (
    default_cache_root,
    verified_cache_lease,
    verified_download_lease,
)
from datamonger._errors import (
    RegistryError,
    RegistryIntegrityError,
    RegistryOfflineError,
    RegistryReleaseError,
    RegistryRetrievalError,
    UnknownDatasetError,
    UnsupportedRegistryError,
)
from datamonger._models import Registry
from datamonger._store import probe_store, store_fallback
from datamonger._validate import require_array

_IDENTIFIER = re.compile(r"[a-z0-9][a-z0-9._-]*\Z")
_VERSION = re.compile(r"[A-Za-z0-9][A-Za-z0-9._+-]*\Z")
_DATASET_REFERENCE = re.compile(
    r"([a-z0-9][a-z0-9._-]*):([a-z0-9][a-z0-9._-]*)"
    r"(?:@([A-Za-z0-9][A-Za-z0-9._+-]*))?\Z"
)
_RELEASE = re.compile(r"[a-z0-9][a-z0-9._-]*\Z")
_SHA256 = re.compile(r"[0-9a-f]{64}\Z")
_CATALOG_FIELDS = {"schema_version", "releases"}
_SELECTOR_FIELDS = {"schema_version", "release", "index_sha256", "index_url"}
_SELECTOR_STRING_FIELDS = {"release", "index_sha256", "index_url"}
_DEFAULT_CATALOG_URL = (
    "https://raw.githubusercontent.com/jolars/datamonger/main/registry/catalog.json"
)

BUNDLED_REGISTRY = Registry(
    release="1.12.0",
    index_sha256="fdfc328626032b818ae51d7aaaeaa8e45f1c46a6172bbe086aedf8f97697bfaf",
    index_url=(
        "https://github.com/jolars/datamonger/releases/download/"
        "registry-v1.12.0/index.json"
    ),
)
"""Strong selector for the immutable registry index shipped with the Python package.

This selector is the fallback when no session or project selector is set. Its
release and SHA-256 pin the bundled index; they do not track the latest release.
The client reads and verifies that index locally, including in offline mode.
Dataset artifacts still need retrieval or a verified cached copy.
"""


def _require_array(value: object, field: str) -> Sequence[object]:
    return require_array(value, f"registry {field}", UnsupportedRegistryError)


def validate_registry_selector(registry: Registry) -> None:
    """Require the complete grammar of a strong registry selector."""

    if (
        isinstance(registry.schema_version, bool)
        or not isinstance(registry.schema_version, int)
        or registry.schema_version != 1
    ):
        raise UnsupportedRegistryError(
            f"unsupported registry selector schema {registry.schema_version!r}"
        )
    if (
        not isinstance(registry.release, str)
        or _RELEASE.fullmatch(registry.release) is None
    ):
        raise RegistryError("registry selector release identifier is invalid")
    if (
        not isinstance(registry.index_sha256, str)
        or _SHA256.fullmatch(registry.index_sha256) is None
    ):
        raise RegistryIntegrityError(
            "registry selector SHA-256 must contain 64 lowercase hexadecimal digits"
        )
    if not _is_http_url(registry.index_url):
        raise RegistryError("registry selector index URL must be an HTTP(S) URL")


def _is_https_url(value: object) -> bool:
    if not isinstance(value, str):
        return False
    try:
        parsed_url = urlsplit(value)
    except ValueError:
        return False
    return parsed_url.scheme == "https" and bool(parsed_url.netloc)


def _is_http_url(value: object) -> bool:
    if not isinstance(value, str):
        return False
    if not value.startswith(("http://", "https://")):
        return False
    try:
        parsed_url = urlsplit(value)
    except ValueError:
        return False
    return parsed_url.scheme in {"http", "https"} and bool(parsed_url.netloc)


def _catalog_bytes(catalog_url: str) -> bytes:
    if not _is_https_url(catalog_url):
        raise RegistryError("registry catalog URL must be an absolute HTTPS URL")

    request = urllib.request.Request(
        catalog_url, headers={"Accept-Encoding": "identity"}
    )
    try:
        with urllib.request.urlopen(request, timeout=30) as response:
            final_url = response.geturl()
            if not _is_https_url(final_url):
                raise RegistryRetrievalError(
                    f"catalog request redirected to a non-HTTPS URL: {final_url}"
                )
            return cast(bytes, response.read())
    except (OSError, urllib.error.URLError, http.client.HTTPException) as error:
        raise RegistryRetrievalError(
            f"cannot retrieve catalog {catalog_url}: {error}"
        ) from error


def resolve_registry(
    release: str, *, catalog_url: str = _DEFAULT_CATALOG_URL
) -> Registry:
    """Resolve a bare release through a TLS-trusted HTTPS catalog lookup."""

    if not isinstance(release, str) or _RELEASE.fullmatch(release) is None:
        raise RegistryError("registry release identifier is invalid")
    try:
        parsed = json.loads(_catalog_bytes(catalog_url).decode("utf-8"))
    except (UnicodeDecodeError, json.JSONDecodeError) as error:
        raise RegistryError(
            f"registry catalog contains invalid JSON: {error}"
        ) from error
    if not isinstance(parsed, Mapping):
        raise RegistryError("registry catalog must be a JSON object")
    catalog_schema = parsed.get("schema_version")
    if (
        isinstance(catalog_schema, bool)
        or not isinstance(catalog_schema, int)
        or catalog_schema != 1
    ):
        raise UnsupportedRegistryError(
            f"unsupported registry catalog schema {parsed.get('schema_version')!r}"
        )
    if set(parsed) != _CATALOG_FIELDS:
        raise RegistryError(
            "registry catalog must contain exactly schema_version and releases"
        )

    selectors: dict[str, Registry] = {}
    for raw_selector in _require_array(parsed.get("releases"), "catalog releases"):
        if not isinstance(raw_selector, Mapping):
            raise RegistryError("registry catalog selector must be a JSON object")
        if set(raw_selector) != _SELECTOR_FIELDS:
            raise RegistryError(
                "registry catalog selector must contain exactly schema_version, "
                "release, index_sha256, and index_url"
            )
        if not all(
            isinstance(raw_selector[field], str) for field in _SELECTOR_STRING_FIELDS
        ):
            raise RegistryError("registry catalog selector fields must be strings")
        selector = Registry(
            release=cast(str, raw_selector["release"]),
            index_sha256=cast(str, raw_selector["index_sha256"]),
            index_url=cast(str, raw_selector["index_url"]),
            schema_version=raw_selector["schema_version"],
        )
        validate_registry_selector(selector)
        if selector.release in selectors:
            raise RegistryError(
                f"registry catalog contains duplicate release {selector.release!r}"
            )
        selectors[selector.release] = selector

    try:
        return selectors[release]
    except KeyError as error:
        raise RegistryError(f"unknown registry release {release!r}") from error


def bundled_registry_bytes() -> bytes:
    """Read the registry snapshot installed with the Python package."""

    try:
        return files("datamonger._data").joinpath("index.json").read_bytes()
    except OSError as error:
        raise RegistryRetrievalError(
            f"cannot read the bundled registry index: {error}"
        ) from error


def _is_bundled_selector(registry: Registry) -> bool:
    return (
        registry.release == BUNDLED_REGISTRY.release
        and registry.index_sha256 == BUNDLED_REGISTRY.index_sha256
    )


def _registry_bytes(
    registry: Registry,
    cache_root: Path | None,
    *,
    offline: bool,
    store_root: Path | None,
) -> bytes:
    def verified_bytes(path: Path) -> bytes | None:
        contents = path.read_bytes()
        return (
            contents
            if hashlib.sha256(contents).hexdigest() == registry.index_sha256
            else None
        )

    contents, reason = probe_store(
        store_root, "indexes", registry.index_sha256, verified_bytes
    )
    if contents is not None:
        return contents
    with store_fallback(reason):
        return _local_or_remote_registry_bytes(registry, cache_root, offline=offline)


def _local_or_remote_registry_bytes(
    registry: Registry, cache_root: Path | None, *, offline: bool
) -> bytes:
    if _is_bundled_selector(registry):
        contents = bundled_registry_bytes()
        actual = hashlib.sha256(contents).hexdigest()
        if actual != registry.index_sha256:
            raise RegistryIntegrityError(
                "bundled registry SHA-256 mismatch: "
                f"expected {registry.index_sha256}, received {actual}"
            )
        return contents

    if cache_root is None:
        cache_root = default_cache_root()
    lease = (
        verified_cache_lease(
            cache_root=cache_root,
            namespace="registries",
            digest=registry.index_sha256,
            size=None,
            integrity_error=RegistryIntegrityError,
            unavailable_error=RegistryOfflineError,
            description="registry index",
            progress_subject=f"registry {registry.release}",
        )
        if offline
        else verified_download_lease(
            cache_root=cache_root,
            namespace="registries",
            url=registry.index_url,
            digest=registry.index_sha256,
            size=None,
            integrity_error=RegistryIntegrityError,
            retrieval_error=RegistryRetrievalError,
            progress_subject=f"registry {registry.release}",
        )
    )
    with lease as index_path:
        try:
            return index_path.read_bytes()
        except OSError as error:
            raise RegistryError(
                f"cannot read verified registry index: {error}"
            ) from error


def load_registry(
    registry: Registry,
    cache_root: Path | None,
    *,
    offline: bool = False,
    store_root: Path | None = None,
) -> Mapping[str, Any]:
    """Fetch, verify, parse, and minimally validate a selected registry."""

    validate_registry_selector(registry)
    try:
        parsed = json.loads(
            _registry_bytes(
                registry, cache_root, offline=offline, store_root=store_root
            )
        )
    except (UnicodeDecodeError, json.JSONDecodeError) as error:
        raise RegistryError(
            f"verified registry index is invalid JSON: {error}"
        ) from error
    if not isinstance(parsed, Mapping):
        raise UnsupportedRegistryError("registry index must be a JSON object")
    index_schema = parsed.get("schema_version")
    if (
        isinstance(index_schema, bool)
        or not isinstance(index_schema, int)
        or index_schema not in (1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14)
    ):
        raise UnsupportedRegistryError(
            f"unsupported registry schema {parsed.get('schema_version')!r}"
        )
    if parsed.get("release") != registry.release:
        raise RegistryReleaseError(
            f"selected release {registry.release!r} does not match embedded release "
            f"{parsed.get('release')!r}"
        )
    _require_array(parsed.get("datasets"), "datasets")
    _require_array(parsed.get("defaults"), "defaults")
    return cast(Mapping[str, Any], parsed)


def parse_dataset_reference(
    name: str, *, source: str | None, version: str | None
) -> tuple[str, str, str | None]:
    """Normalize a dataset reference or separate arguments."""

    reference = name
    if ":" not in name:
        if source is None:
            reference = f"datamonger:{name}"
        elif "@" not in name:
            return source, name, version

    match = _DATASET_REFERENCE.fullmatch(reference)
    if match is None:
        raise UnknownDatasetError(f"invalid dataset reference {name!r}")
    if source is not None:
        raise ValueError("source must be omitted for a qualified dataset reference")
    embedded_version = match.group(3)
    if embedded_version is not None and version is not None:
        raise ValueError("version must be omitted when the reference includes it")
    return match.group(1), match.group(2), embedded_version or version


def _valid_identity(source: str, name: str, version: str | None) -> bool:
    return (
        _IDENTIFIER.fullmatch(source) is not None
        and _IDENTIFIER.fullmatch(name) is not None
        and (version is None or _VERSION.fullmatch(version) is not None)
    )


def resolve_dataset(
    index: Mapping[str, Any], *, source: str, name: str, version: str | None
) -> Mapping[str, Any]:
    """Resolve an explicit or default dataset version."""

    if not _valid_identity(source, name, version):
        requested = f"{source}:{name}" + (f"@{version}" if version else "")
        raise UnknownDatasetError(f"invalid or unknown dataset {requested}")

    resolved_version = version
    if resolved_version is None:
        for raw_default in _require_array(index.get("defaults"), "defaults"):
            if not isinstance(raw_default, Mapping):
                raise UnsupportedRegistryError("registry default must be an object")
            if raw_default.get("source") == source and raw_default.get("name") == name:
                candidate = raw_default.get("version")
                if not isinstance(candidate, str):
                    raise UnsupportedRegistryError("default version must be a string")
                resolved_version = candidate
                break
        if resolved_version is None:
            raise UnknownDatasetError(f"unknown dataset {source}:{name}")

    for raw_dataset in _require_array(index.get("datasets"), "datasets"):
        if not isinstance(raw_dataset, Mapping):
            raise UnsupportedRegistryError("registry dataset must be an object")
        if (
            raw_dataset.get("source") == source
            and raw_dataset.get("name") == name
            and raw_dataset.get("version") == resolved_version
        ):
            # Each index version admits only its own and earlier manifest schemas.
            dataset_schema = raw_dataset.get("schema_version")
            if (
                isinstance(dataset_schema, bool)
                or not isinstance(dataset_schema, int)
                or dataset_schema not in (1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14)
                or dataset_schema > index.get("schema_version", 0)
            ):
                raise UnsupportedRegistryError(
                    f"unsupported dataset schema {raw_dataset.get('schema_version')!r}"
                )
            return cast(Mapping[str, Any], raw_dataset)

    raise UnknownDatasetError(f"unknown dataset {source}:{name}@{resolved_version}")
