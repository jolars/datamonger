import hashlib
import json
import os
import shutil
from pathlib import Path

import pytest
from conftest import CORPUS

from datamonger import (
    Registry,
    cite_data,
    data_info,
    fetch_artifact,
    fetch_data,
    list_data,
)
from datamonger.errors import CacheError, OfflineError, RegistryOfflineError


@pytest.fixture
def staged_store(tmp_path: Path) -> tuple[Path, Registry, Path, Path]:
    release = CORPUS.parent / "registry" / "releases" / "test-0001"
    registry = Registry(**json.loads((release / "selector.json").read_bytes()))
    source = CORPUS / "artifacts" / "mixed.csv"
    store = tmp_path / "store"
    index = store / "store-v1" / "indexes" / "sha256" / registry.index_sha256
    object_dir = store / "store-v1" / "artifacts" / "sha256"
    object_dir.mkdir(parents=True)
    index.parent.mkdir(parents=True)
    shutil.copyfile(release / "index.json", index)
    artifact = object_dir / hashlib.sha256(source.read_bytes()).hexdigest()
    shutil.copyfile(source, artifact)
    return store, registry, index, artifact


def test_store_decodes_and_reads_metadata_without_cache_writes(
    staged_store: tuple[Path, Registry, Path, Path],
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    store, registry, _, artifact = staged_store
    cache = tmp_path / "unused-cache"
    monkeypatch.setenv("DATAMONGER_STORE", str(store))
    name = "conformance:mixed_csv@1"
    assert data_info(name, registry=registry, cache_dir=cache).dataset_id == name
    assert any(
        item.dataset_id == name
        for item in list_data(registry=registry, cache_dir=cache)
    )
    assert isinstance(cite_data(name, registry=registry, cache_dir=cache), str)
    result = fetch_data(
        name, registry=registry, cache_dir=cache, offline=True, return_info=True
    )
    assert result.info.verification == "decoded"
    assert result.data.shape == (5, 4)

    def unexpected_cache_lookup() -> Path:
        pytest.fail("store hit resolved the default cache")

    monkeypatch.setattr("datamonger._api.default_cache_root", unexpected_cache_lookup)
    monkeypatch.setattr(
        "datamonger._registry.default_cache_root", unexpected_cache_lookup
    )
    if os.name == "posix":
        store.chmod(0o100)
    try:
        assert fetch_artifact(name, registry=registry, offline=True) == artifact
    finally:
        if os.name == "posix":
            store.chmod(0o700)

    monkeypatch.setenv("DATAMONGER_STORE", str(tmp_path / "missing"))
    assert (
        fetch_artifact(name, registry=registry, cache_dir=cache, store_dir=store)
        == artifact
    )
    with pytest.raises(CacheError, match="cannot access artifact store"):
        fetch_artifact(name, registry=registry, cache_dir=cache)
    assert not cache.exists()
    assert sorted(path.name for path in store.iterdir()) == ["store-v1"]


def test_corrupt_store_objects_fall_back_locally_and_report_failure(
    staged_store: tuple[Path, Registry, Path, Path],
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    store, registry, index, artifact = staged_store
    cache = tmp_path / "cache"
    cached_index = cache / "registries" / "sha256" / index.name
    cached_artifact = cache / "objects" / "sha256" / artifact.name
    for source, target in [(index, cached_index), (artifact, cached_artifact)]:
        target.parent.mkdir(parents=True)
        shutil.copyfile(source, target)
        source.write_bytes(b"corrupt")

    def unexpected_http(*_args: object, **_kwargs: object) -> None:
        pytest.fail("offline store lookup attempted HTTP")

    monkeypatch.setattr("urllib.request.urlopen", unexpected_http)
    options = dict(registry=registry, cache_dir=cache, store_dir=store, offline=True)
    name = "conformance:mixed_csv@1"
    assert fetch_artifact(name, **options) == cached_artifact
    cached_artifact.unlink()
    with pytest.raises(OfflineError, match=r"store object .*SHA-256"):
        fetch_artifact(name, **options)
    cached_index.unlink()
    with pytest.raises(RegistryOfflineError, match=r"store object .*SHA-256"):
        data_info(name, **options)
    assert artifact.read_bytes() == index.read_bytes() == b"corrupt"


def test_bundled_artifact_is_checked_between_store_and_cache(
    staged_store: tuple[Path, Registry, Path, Path],
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    store, registry, _, artifact = staged_store
    bundled = tmp_path / "bundled"
    bundled_artifact = bundled / artifact.relative_to(store)
    bundled_artifact.parent.mkdir(parents=True)
    shutil.copyfile(artifact, bundled_artifact)
    monkeypatch.setattr("datamonger._api._BUNDLED_STORE", bundled)
    cache = tmp_path / "cache"
    name = "conformance:mixed_csv@1"
    options = dict(registry=registry, cache_dir=cache, store_dir=store, offline=True)

    assert fetch_artifact(name, **options) == artifact
    artifact.unlink()
    assert fetch_artifact(name, **options) == bundled_artifact
    result = fetch_data(
        name,
        registry=registry,
        cache_dir=cache,
        store_dir=store,
        offline=True,
        return_info=True,
    )
    assert result.info.verification == "decoded"
    assert result.data.shape == (5, 4)
    assert not cache.exists()

    cached = cache / "objects" / "sha256" / artifact.name
    cached.parent.mkdir(parents=True)
    shutil.copyfile(bundled_artifact, cached)
    bundled_artifact.write_bytes(b"corrupt")
    assert fetch_artifact(name, **options) == cached
