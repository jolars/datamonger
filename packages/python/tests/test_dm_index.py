from __future__ import annotations

import copy
import importlib.util
import json
import os
import shutil
from pathlib import Path
from typing import Any

import pytest
import yaml

ROOT = Path(__file__).resolve().parents[3]
TOOL = ROOT / "tools" / "dm_index.py"
SPEC = importlib.util.spec_from_file_location("dm_index", TOOL)
assert SPEC is not None and SPEC.loader is not None
dm_index = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(dm_index)


def manifest_template() -> dict[str, Any]:
    index = json.loads((ROOT / "registry/releases/2026.09/index.json").read_bytes())
    return next(
        d for d in index["datasets"] if d["source"] == "uci" and d["name"] == "iris"
    )


def make_manifest(
    *,
    source: str = "uci",
    name: str = "iris",
    version: str = "1",
    schema_version: int = 1,
    sha256: str | None = None,
) -> dict[str, Any]:
    manifest = manifest_template()
    manifest.update(
        source=source,
        name=name,
        version=version,
        schema_version=schema_version,
    )
    if sha256 is not None:
        manifest["artifacts"][0]["sha256"] = sha256
    return manifest


def prepare_root(tmp_path: Path) -> None:
    shutil.copytree(ROOT / "spec/schema", tmp_path / "spec/schema")


def make_release(
    root: Path,
    manifests: list[dict[str, Any]],
    defaults: list[dict[str, str]],
    *,
    release: str = "test",
    sequence: int = 0,
    errata: list[dict[str, Any]] | None = None,
) -> Path:
    manifest_directory = root / "manifests"
    manifest_directory.mkdir(exist_ok=True)
    paths = []
    for number, manifest in enumerate(manifests):
        path = manifest_directory / f"manifest-{number}.yaml"
        path.write_text(yaml.safe_dump(manifest, sort_keys=False), encoding="utf-8")
        paths.append(str(path.relative_to(root)))

    erratum_paths = []
    for number, erratum in enumerate(errata or []):
        path = root / f"erratum-{number}.yaml"
        path.write_text(yaml.safe_dump(erratum, sort_keys=False), encoding="utf-8")
        erratum_paths.append(str(path.relative_to(root)))

    descriptor: dict[str, object] = {
        "schema_version": 1,
        "release": release,
        "sequence": sequence,
        "repository": "jolars/datamonger",
        "tag": release,
        "manifests": paths,
        "defaults": defaults,
    }
    if erratum_paths:
        descriptor["errata"] = erratum_paths
    release_path = root / "release.yaml"
    release_path.write_text(
        yaml.safe_dump(descriptor, sort_keys=False), encoding="utf-8"
    )
    return release_path


def default(version: str = "1") -> dict[str, str]:
    return {"source": "uci", "name": "iris", "version": version}


def test_schema_resources_reuse_identical_copies(tmp_path: Path) -> None:
    prepare_root(tmp_path)
    first = dm_index._schema_resources(ROOT / "spec/schema")
    copied = dm_index._schema_resources(tmp_path / "spec/schema")
    assert copied is first


def test_manifest_validation_observes_schema_edits(tmp_path: Path) -> None:
    prepare_root(tmp_path)
    manifest = manifest_template()
    path = tmp_path / "spec/schema/manifest-v1.schema.json"
    schema = {
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "$id": "https://example.com/manifest.schema.json",
        "properties": {"source": {"const": "uci"}},
    }
    path.write_text(json.dumps(schema))
    dm_index.validate_manifest(manifest, root=tmp_path)
    original_stat = path.stat()

    schema["properties"]["source"]["const"] = "xxx"
    path.write_text(json.dumps(schema))
    # Equal-size edits with restored timestamps must still invalidate cached schemas.
    os.utime(path, ns=(original_stat.st_atime_ns, original_stat.st_mtime_ns))
    with pytest.raises(ValueError, match="violates manifest-v1"):
        dm_index.validate_manifest(manifest, root=tmp_path)

    schema["properties"]["source"]["const"] = "uci"
    path.write_text(json.dumps(schema))
    dm_index.validate_manifest(manifest, root=tmp_path)


def test_schema_resources_observe_added_and_removed_files(tmp_path: Path) -> None:
    prepare_root(tmp_path)
    directory = tmp_path / "spec/schema"
    original = dm_index._schema_resources(directory)
    path = directory / "extra.schema.json"
    path.write_text(
        json.dumps(
            {
                "$schema": "https://json-schema.org/draft/2020-12/schema",
                "$id": "https://example.com/extra",
                "type": "string",
            }
        )
    )
    _, schemas = dm_index._schema_resources(directory)
    assert "extra.schema.json" in schemas

    path.unlink()
    restored = dm_index._schema_resources(directory)
    assert restored is original


def test_curated_dataset_manifests_are_valid_and_cover_mvp() -> None:
    expected_identities = {
        ("libsvm", "cadata", "1"),
        ("libsvm", "colon-cancer", "1"),
        ("libsvm", "dna_scale", "1"),
        ("libsvm", "glass_scale", "1"),
        ("libsvm", "heart_scale", "1"),
        ("uci", "abalone", "1"),
        ("uci", "breast-cancer-wisconsin-diagnostic", "1"),
        ("uci", "iris", "1"),
        ("uci", "wholesale-customers", "1"),
        ("uci", "wine-quality", "1"),
    }
    manifests = [
        dm_index.load_yaml(path)
        for path in sorted((ROOT / "registry/datasets").glob("*/*.yaml"))
    ]

    for manifest in manifests:
        dm_index.validate_manifest(manifest, root=ROOT)

    identities = {
        (manifest["source"], manifest["name"], manifest["version"])
        for manifest in manifests
    }
    decoders = {manifest["representation"]["decoder"] for manifest in manifests}
    task_types = {
        task["type"] for manifest in manifests for task in manifest.get("tasks", [])
    }
    assert expected_identities <= identities
    assert len(manifests) >= 10
    assert decoders >= {"delimited-text", "libsvm", "libsvm-split"}
    assert task_types >= {"classification", "regression"}
    assert any(not manifest.get("tasks") for manifest in manifests)

    immutable_proof_identities = {
        ("libsvm", "heart_scale", "1"),
        ("uci", "iris", "1"),
    }
    reviewed_manifests = [
        manifest
        for manifest in manifests
        if (manifest["source"], manifest["name"], manifest["version"])
        not in immutable_proof_identities
    ]
    assert all(manifest["license"].get("evidence") for manifest in reviewed_manifests)

    uci_manifests = [
        manifest for manifest in reviewed_manifests if manifest["source"] == "uci"
    ]
    assert all(manifest["provenance"].get("upstream_id") for manifest in uci_manifests)
    assert all(manifest["provenance"].get("authors") for manifest in uci_manifests)
    for manifest in uci_manifests:
        provenance = manifest["provenance"]
        assert provenance.get("citation") or provenance.get("citations"), manifest[
            "name"
        ]


def test_candidate_release_preserves_its_curated_snapshot() -> None:
    release_path = ROOT / "registry/releases/candidate-0002/release.yaml"
    release = dm_index.load_yaml(release_path)
    snapshot = json.loads((release_path.parent / "index.json").read_bytes())
    manifest_paths = sorted(
        f"registry/datasets/{record['source']}/"
        f"{record['name']}-{record['version']}.yaml"
        for record in snapshot["datasets"]
    )
    manifests = [dm_index.load_yaml(ROOT / path) for path in manifest_paths]
    identities = {
        (manifest["source"], manifest["name"], manifest["version"])
        for manifest in manifests
    }

    assert release["release"] == "candidate-0002"
    assert release["tag"] == "registry-candidate-0002"
    assert release["sequence"] == 2
    assert release["manifests"] == manifest_paths
    assert {
        (default["source"], default["name"], default["version"])
        for default in release["defaults"]
    } == identities


def test_manifests_are_selected_or_referenced_by_a_release() -> None:
    collection, identities = dm_index.load_collection(ROOT)
    paths = {
        path.relative_to(ROOT).as_posix()
        for path in (ROOT / "registry/datasets").glob("*/*.yaml")
    }
    selected = set(collection["manifests"])
    historical = {
        manifest
        for release in (ROOT / "registry/releases").glob("*/release.yaml")
        for manifest in dm_index.load_yaml(release)["manifests"]
    }
    assert selected <= paths
    assert paths - selected <= historical
    for path in selected:
        manifest = dm_index.load_yaml(ROOT / path)
        assert identities[path] == (
            manifest["source"],
            manifest["name"],
            manifest["version"],
        )


def test_first_stable_release_preserves_certified_candidate_records() -> None:
    candidate = json.loads(
        (ROOT / "registry/releases/candidate-0002/index.json").read_bytes()
    )
    release_path = ROOT / "registry/releases/2026.09/release.yaml"
    release = dm_index.load_yaml(release_path)
    index_bytes, _ = dm_index.build(release_path)
    stable = json.loads(index_bytes)

    assert release["release"] == "2026.09"
    assert release["tag"] == "registry-2026.09"
    assert release["sequence"] == 3
    assert stable == {**candidate, "release": "2026.09"}


def test_valid_release_builds_and_validates_generated_documents(tmp_path: Path) -> None:
    prepare_root(tmp_path)
    release_path = make_release(tmp_path, [make_manifest()], [default()])

    index_bytes, selector_bytes = dm_index.build(release_path, root=tmp_path)

    index = json.loads(index_bytes)
    selector = json.loads(selector_bytes)
    assert index_bytes.endswith(b"\n")
    assert selector_bytes.endswith(b"\n")
    assert (
        selector["index_sha256"]
        == __import__("hashlib").sha256(index_bytes).hexdigest()
    )
    assert selector["schema_version"] == 1
    assert index["datasets"][0]["source"] == "uci"


def test_release_source_requires_its_schema_version(tmp_path: Path) -> None:
    prepare_root(tmp_path)
    release_path = make_release(tmp_path, [make_manifest()], [default()])
    release = yaml.safe_load(release_path.read_text(encoding="utf-8"))
    del release["schema_version"]
    release_path.write_text(yaml.safe_dump(release, sort_keys=False), encoding="utf-8")

    with pytest.raises(ValueError, match=r"schema_version.*required"):
        dm_index.build(release_path, root=tmp_path)


@pytest.mark.parametrize("release", ["Uppercase", "has space", "slash/name"])
def test_release_identifiers_have_a_portable_grammar(
    tmp_path: Path, release: str
) -> None:
    prepare_root(tmp_path)
    release_path = make_release(
        tmp_path, [make_manifest()], [default()], release=release
    )

    with pytest.raises(ValueError, match="release"):
        dm_index.build(release_path, root=tmp_path)


def write_release_outputs(release_path: Path, root: Path) -> None:
    index_bytes, selector_bytes = dm_index.build(release_path, root=root)
    (release_path.parent / "index.json").write_bytes(index_bytes)
    (release_path.parent / "selector.json").write_bytes(selector_bytes)


def test_catalog_is_generated_deterministically_from_release_selectors(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    prepare_root(tmp_path)
    releases = tmp_path / "registry/releases"
    first_root = releases / "z-release"
    second_root = releases / "a-release"
    first_root.mkdir(parents=True)
    second_root.mkdir()
    first_path = make_release(
        tmp_path,
        [make_manifest()],
        [default()],
        release="z-release",
        sequence=0,
    )
    first_path.replace(first_root / "release.yaml")
    write_release_outputs(first_root / "release.yaml", tmp_path)
    second_path = make_release(
        tmp_path,
        [make_manifest()],
        [default()],
        release="a-release",
        sequence=1,
    )
    second_path.replace(second_root / "release.yaml")
    write_release_outputs(second_root / "release.yaml", tmp_path)

    validated_releases = []
    validate_schema = dm_index._validate_schema

    def track_schema_validation(
        value: Any, schema: str, directory: Path, field: str
    ) -> None:
        if schema.startswith("index-"):
            validated_releases.append(value["release"])
        validate_schema(value, schema, directory, field)

    monkeypatch.setattr(dm_index, "_validate_schema", track_schema_validation)
    contents = dm_index.build_catalog(root=tmp_path)
    catalog = json.loads(contents)

    assert sorted(validated_releases) == ["a-release", "z-release"]

    assert contents.endswith(b"\n")
    assert [release["release"] for release in catalog["releases"]] == [
        "a-release",
        "z-release",
    ]
    dm_index._validate_schema(
        catalog,
        "catalog-v1.schema.json",
        tmp_path / "spec/schema",
        "catalog",
    )


def test_catalog_generation_rejects_stale_release_outputs(tmp_path: Path) -> None:
    prepare_root(tmp_path)
    release_root = tmp_path / "registry/releases/release"
    release_root.mkdir(parents=True)
    release_path = make_release(tmp_path, [make_manifest()], [default()])
    release_path.replace(release_root / "release.yaml")
    write_release_outputs(release_root / "release.yaml", tmp_path)
    (release_root / "selector.json").write_bytes(b"stale")

    with pytest.raises(ValueError, match="release selector is stale"):
        dm_index.build_catalog(root=tmp_path)


def test_equivalent_source_trees_generate_identical_bytes(tmp_path: Path) -> None:
    first = tmp_path / "first"
    second = tmp_path / "second"
    first.mkdir()
    second.mkdir()
    prepare_root(first)
    prepare_root(second)
    manifests = [make_manifest(version="2"), make_manifest(version="1")]
    first_release = make_release(first, manifests, [default("1")], release="equivalent")
    second_release = make_release(
        second, list(reversed(manifests)), [default("1")], release="equivalent"
    )

    assert dm_index.build(first_release, root=first) == dm_index.build(
        second_release, root=second
    )


def test_two_default_versions_for_one_dataset_are_rejected(tmp_path: Path) -> None:
    prepare_root(tmp_path)
    release_path = make_release(
        tmp_path,
        [make_manifest(version="1"), make_manifest(version="2")],
        [default("1"), default("2")],
    )

    with pytest.raises(ValueError, match="at most one default"):
        dm_index.build(release_path, root=tmp_path)


@pytest.mark.parametrize(
    ("manifest", "message"),
    [
        (make_manifest(source="UCI"), "does not match"),
        (make_manifest(sha256="A" * 64), "does not match"),
        (make_manifest(schema_version=99), "schema_version"),
        (make_manifest() | {"surprise": True}, "Additional properties"),
    ],
)
def test_closed_manifest_schema_rejects_malformed_records(
    tmp_path: Path, manifest: dict[str, Any], message: str
) -> None:
    prepare_root(tmp_path)
    release_path = make_release(tmp_path, [manifest], [default()])

    with pytest.raises(ValueError, match=message):
        dm_index.build(release_path, root=tmp_path)


def test_duplicate_yaml_keys_are_rejected(tmp_path: Path) -> None:
    prepare_root(tmp_path)
    release_path = make_release(tmp_path, [make_manifest()], [default()])
    release_path.write_text(
        "release: test\nrelease: other\nrepository: jolars/datamonger\n"
        "tag: test\nmanifests: []\ndefaults: []\n",
        encoding="utf-8",
    )

    with pytest.raises(ValueError, match="duplicate YAML"):
        dm_index.build(release_path, root=tmp_path)


@pytest.mark.parametrize(
    ("mutation", "message"),
    [
        ("duplicate-artifact", "unique name"),
        ("dangling-input", "unknown artifact"),
        ("wrong-delimiter", "format and delimiter"),
        ("policy-location", "upstream-only"),
        ("wrong-components", "declared columns"),
        ("dangling-task", "unknown component"),
    ],
)
def test_semantic_manifest_validation_rejects_cross_field_errors(
    tmp_path: Path, mutation: str, message: str
) -> None:
    prepare_root(tmp_path)
    manifest = make_manifest()
    if mutation == "duplicate-artifact":
        manifest["artifacts"].append(copy.deepcopy(manifest["artifacts"][0]))
    elif mutation == "dangling-input":
        manifest["representation"]["inputs"]["data"] = "missing"
    elif mutation == "wrong-delimiter":
        manifest["representation"]["options"]["delimiter"] = "\t"
    elif mutation == "policy-location":
        manifest["artifacts"][0]["downloads"][0]["kind"] = "mirror"
    elif mutation == "wrong-components":
        manifest["representation"]["expect"]["components"][0]["name"] = "wrong"
    else:
        manifest["tasks"][0]["target"] = "missing"
    release_path = make_release(tmp_path, [manifest], [default()])

    with pytest.raises(ValueError, match=message):
        dm_index.build(release_path, root=tmp_path)


def test_duplicate_download_locations_are_rejected(tmp_path: Path) -> None:
    prepare_root(tmp_path)
    manifest = make_manifest()
    manifest["artifacts"][0]["downloads"].append(
        copy.deepcopy(manifest["artifacts"][0]["downloads"][0])
    )
    release_path = make_release(tmp_path, [manifest], [default()])

    with pytest.raises(ValueError, match="unique url"):
        dm_index.build(release_path, root=tmp_path)


def test_download_locations_must_be_http_urls(tmp_path: Path) -> None:
    prepare_root(tmp_path)
    manifest = make_manifest()
    manifest["artifacts"][0]["downloads"][0]["url"] = "file:///tmp/data.csv"
    release_path = make_release(tmp_path, [manifest], [default()])

    with pytest.raises(ValueError, match="url"):
        dm_index.build(release_path, root=tmp_path)


def test_wire_integers_are_limited_to_the_json_exact_range(tmp_path: Path) -> None:
    prepare_root(tmp_path)
    manifest = make_manifest()
    manifest["artifacts"][0]["size"] = 2**53
    release_path = make_release(tmp_path, [manifest], [default()])

    with pytest.raises(ValueError, match="size"):
        dm_index.build(release_path, root=tmp_path)


@pytest.mark.parametrize(
    "task",
    [
        {"name": "missing-target", "type": "classification", "features": "x"},
        {"name": "targeted", "type": "unsupervised", "target": "class"},
        {
            "name": "overlapping-roles",
            "type": "classification",
            "features": ["class", "sepal length"],
            "target": "class",
        },
        {
            "name": "mixed-scopes",
            "type": "regression",
            "target": "class",
            "splits": {"train": {"target": "class"}},
        },
    ],
)
def test_task_roles_are_unambiguous(tmp_path: Path, task: dict[str, Any]) -> None:
    prepare_root(tmp_path)
    manifest = make_manifest()
    manifest["tasks"] = [task]
    release_path = make_release(tmp_path, [manifest], [default()])

    with pytest.raises(ValueError, match=r"task|tasks|feature and target"):
        dm_index.build(release_path, root=tmp_path)


@pytest.fixture
def task_column_manifest() -> dict[str, Any]:
    path = ROOT / "tests/conformance/task-feature-columns.json"
    return json.loads(path.read_bytes())["manifest"]


def test_task_feature_columns_require_schema_15(
    tmp_path: Path, task_column_manifest: dict[str, Any]
) -> None:
    prepare_root(tmp_path)
    release = make_release(tmp_path, [make_manifest(), task_column_manifest], [])
    index = json.loads(dm_index.build(release, root=tmp_path)[0])
    assert index["schema_version"] == 15
    assert index["datasets"][0] == task_column_manifest

    task_column_manifest["schema_version"] = 14
    with pytest.raises(ValueError, match="features"):
        dm_index.validate_manifest(task_column_manifest)


@pytest.mark.parametrize("columns", [[], [0], [1, 1], [True], [5]])
def test_task_feature_columns_must_be_unique_and_within_the_matrix(
    task_column_manifest: dict[str, Any], columns: list[int]
) -> None:
    task_column_manifest["tasks"][0]["features"]["columns"] = columns
    with pytest.raises(ValueError, match=r"features|matrix width"):
        dm_index.validate_manifest(task_column_manifest)


@pytest.mark.parametrize(
    ("features", "target", "error"),
    [
        ("unknown", "response", "unknown component"),
        ("features", "features", "feature and target roles must be distinct"),
        ("response", None, "column selection requires a matrix"),
    ],
)
def test_task_feature_columns_require_a_distinct_matrix_component(
    task_column_manifest: dict[str, Any], features: str, target: str | None, error: str
) -> None:
    task = task_column_manifest["tasks"][0]
    task["features"]["component"] = features
    if target is None:
        task["type"] = "unsupervised"
        del task["target"]
    else:
        task["target"] = target
    with pytest.raises(ValueError, match=error):
        dm_index.validate_manifest(task_column_manifest)


def test_task_feature_columns_refer_to_their_own_split() -> None:
    path = ROOT / "tests/conformance/named-splits.json"
    manifest = json.loads(path.read_bytes())["cases"][0]["manifest"]
    manifest["schema_version"] = 15
    selection = {"component": "train/features", "columns": [4, 2]}
    manifest["tasks"][0]["splits"]["train"]["features"] = selection
    dm_index.validate_manifest(manifest)

    selection["component"] = "validation/features"
    with pytest.raises(ValueError, match="another split"):
        dm_index.validate_manifest(manifest)


def test_conflicting_verification_records_require_an_erratum(tmp_path: Path) -> None:
    prepare_root(tmp_path)
    manifest = make_manifest()
    verification = manifest["representation"]["expect"]["verification"]
    verification.append(verification[0] | {"digest": "0" * 64})
    release_path = make_release(tmp_path, [manifest], [default()])

    with pytest.raises(ValueError, match="one active verification"):
        dm_index.build(release_path, root=tmp_path)


def make_historical_release(root: Path, manifest: dict[str, Any]) -> None:
    release_root = root / "registry/releases/base"
    release_root.mkdir(parents=True)
    release_path = make_release(root, [manifest], [default()], release="base")
    release_path.replace(release_root / "release.yaml")
    index_bytes, _ = dm_index.build(release_root / "release.yaml", root=root)
    (release_root / "index.json").write_bytes(index_bytes)


def test_identity_bearing_mutation_is_rejected_against_history(tmp_path: Path) -> None:
    prepare_root(tmp_path)
    make_historical_release(tmp_path, make_manifest())
    candidate_root = tmp_path / "registry/releases/candidate"
    candidate_root.mkdir()
    release_path = make_release(
        tmp_path,
        [make_manifest(sha256="0" * 64)],
        [default()],
        release="candidate",
        sequence=1,
    )
    release_path.replace(candidate_root / "release.yaml")

    with pytest.raises(ValueError, match="identity-bearing"):
        dm_index.build(candidate_root / "release.yaml", root=tmp_path)


@pytest.mark.parametrize(
    ("mutation", "message"),
    [("task", "task"), ("verification", "append-only")],
)
def test_append_only_release_records_cannot_be_mutated_or_removed(
    tmp_path: Path, mutation: str, message: str
) -> None:
    prepare_root(tmp_path)
    original = make_manifest()
    make_historical_release(tmp_path, original)
    candidate = copy.deepcopy(original)
    if mutation == "task":
        candidate["tasks"] = []
    else:
        candidate["representation"]["expect"]["verification"][0]["digest"] = "0" * 64
    candidate_root = tmp_path / "registry/releases/candidate"
    candidate_root.mkdir()
    release_path = make_release(
        tmp_path, [candidate], [default()], release="candidate", sequence=1
    )
    release_path.replace(candidate_root / "release.yaml")

    with pytest.raises(ValueError, match=message):
        dm_index.build(candidate_root / "release.yaml", root=tmp_path)


def test_release_may_append_tasks_and_verification_records(tmp_path: Path) -> None:
    prepare_root(tmp_path)
    original = make_manifest()
    make_historical_release(tmp_path, original)
    candidate = copy.deepcopy(original)
    candidate["tasks"].append(
        {
            "name": "unsupervised",
            "type": "unsupervised",
            "features": ["sepal length", "sepal width"],
        }
    )
    candidate["representation"]["expect"]["verification"].append(
        {"canonical_form": 2, "algorithm": "sha256", "digest": "0" * 64}
    )
    candidate_root = tmp_path / "registry/releases/candidate"
    candidate_root.mkdir()
    release_path = make_release(
        tmp_path, [candidate], [default()], release="candidate", sequence=1
    )
    release_path.replace(candidate_root / "release.yaml")

    index_bytes, _ = dm_index.build(candidate_root / "release.yaml", root=tmp_path)

    dataset = json.loads(index_bytes)["datasets"][0]
    assert len(dataset["tasks"]) == 2
    assert len(dataset["representation"]["expect"]["verification"]) == 2


def test_newer_release_is_not_history_when_rechecking_an_older_release(
    tmp_path: Path,
) -> None:
    prepare_root(tmp_path)
    make_historical_release(tmp_path, make_manifest())
    newer_root = tmp_path / "registry/releases/newer"
    newer_root.mkdir()
    release_path = make_release(
        tmp_path,
        [make_manifest()],
        [default()],
        release="newer",
        sequence=1,
    )
    release_path.replace(newer_root / "release.yaml")

    base = tmp_path / "registry/releases/base/release.yaml"
    index_bytes, _ = dm_index.build(base, root=tmp_path)

    assert json.loads(index_bytes)["release"] == "base"


def test_approved_component_erratum_allows_exact_replacement(tmp_path: Path) -> None:
    prepare_root(tmp_path)
    corrected = make_manifest()
    make_historical_release(tmp_path, corrected)
    history_path = tmp_path / "registry/releases/base/index.json"
    history = json.loads(history_path.read_bytes())
    old_component = copy.deepcopy(
        history["datasets"][0]["representation"]["expect"]["components"][0]
    )
    old_component["length"] = 151
    history["datasets"][0]["representation"]["expect"]["components"][0] = old_component
    history_path.write_text(json.dumps(history), encoding="utf-8")
    replacement = corrected["representation"]["expect"]["components"][0]
    erratum = {
        "schema_version": 1,
        "id": "iris-length",
        "release": "base",
        "dataset": default(),
        "target": {"kind": "component", "name": "sepal length"},
        "original": old_component,
        "replacement": replacement,
        "reason": "The published expected length was incorrect.",
        "approval": {"maintainer": "jolars", "approved_at": "2026-08-29"},
    }
    candidate_root = tmp_path / "registry/releases/candidate"
    candidate_root.mkdir()
    release_path = make_release(
        tmp_path,
        [corrected],
        [default()],
        release="candidate",
        sequence=1,
        errata=[erratum],
    )
    release_path.replace(candidate_root / "release.yaml")

    index_bytes, _ = dm_index.build(candidate_root / "release.yaml", root=tmp_path)

    assert json.loads(index_bytes)["errata"][0]["id"] == "iris-length"


def test_verification_erratum_replacement_must_match_target_key(
    tmp_path: Path,
) -> None:
    prepare_root(tmp_path)
    original = make_manifest()
    make_historical_release(tmp_path, original)
    candidate = copy.deepcopy(original)
    replacement = {
        "canonical_form": 2,
        "algorithm": "sha256",
        "digest": "0" * 64,
    }
    candidate["representation"]["expect"]["verification"].append(replacement)
    erratum = {
        "schema_version": 1,
        "id": "iris-verification",
        "release": "base",
        "dataset": default(),
        "target": {
            "kind": "verification",
            "canonical_form": 1,
            "algorithm": "sha256",
        },
        "original": original["representation"]["expect"]["verification"][0],
        "replacement": replacement,
        "reason": "The published digest was incorrect.",
        "approval": {"maintainer": "jolars", "approved_at": "2026-08-29"},
    }
    candidate_root = tmp_path / "registry/releases/candidate"
    candidate_root.mkdir()
    release_path = make_release(
        tmp_path,
        [candidate],
        [default()],
        release="candidate",
        sequence=1,
        errata=[erratum],
    )
    release_path.replace(candidate_root / "release.yaml")

    with pytest.raises(ValueError, match="replacement must match the target"):
        dm_index.build(candidate_root / "release.yaml", root=tmp_path)


def test_errata_preserve_authored_order(tmp_path: Path) -> None:
    prepare_root(tmp_path)
    corrected = make_manifest()
    published = copy.deepcopy(corrected)
    published_components = published["representation"]["expect"]["components"]
    corrected_components = corrected["representation"]["expect"]["components"]
    for component in published_components:
        component["length"] += 1
    make_historical_release(tmp_path, published)
    erratum_ids = ["z-first", "a-second", "m-third", "n-fourth", "o-fifth"]
    errata = [
        {
            "schema_version": 1,
            "id": erratum_id,
            "release": "base",
            "dataset": default(),
            "target": {"kind": "component", "name": original["name"]},
            "original": original,
            "replacement": replacement,
            "reason": "The published expected length was incorrect.",
            "approval": {"maintainer": "jolars", "approved_at": "2026-08-29"},
        }
        for erratum_id, original, replacement in zip(
            erratum_ids,
            published_components,
            corrected_components,
            strict=True,
        )
    ]
    candidate_root = tmp_path / "registry/releases/candidate"
    candidate_root.mkdir()
    release_path = make_release(
        tmp_path,
        [corrected],
        [default()],
        release="candidate",
        sequence=1,
        errata=errata,
    )
    release_path.replace(candidate_root / "release.yaml")

    index_bytes, _ = dm_index.build(candidate_root / "release.yaml", root=tmp_path)

    assert [erratum["id"] for erratum in json.loads(index_bytes)["errata"]] == (
        erratum_ids
    )


@pytest.mark.parametrize("explicit_release", [False, True])
def test_cli_resolves_release_against_alternate_root(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, explicit_release: bool
) -> None:
    prepare_root(tmp_path)
    release_root = tmp_path / dm_index.DEFAULT_RELEASE.parent
    release_root.mkdir(parents=True)
    release_path = make_release(
        tmp_path, [make_manifest()], [default()], release=release_root.name
    )
    release_path.replace(release_root / "release.yaml")
    index_bytes, selector_bytes = dm_index.build(
        release_root / "release.yaml", root=tmp_path
    )
    (release_root / "index.json").write_bytes(index_bytes)
    (release_root / "selector.json").write_bytes(selector_bytes)
    (tmp_path / "registry/catalog.json").write_bytes(
        dm_index.build_catalog(root=tmp_path)
    )
    arguments = ["dm-index", "check"]
    if explicit_release:
        arguments.append(dm_index.DEFAULT_RELEASE.as_posix())
    arguments.extend(["--root", str(tmp_path)])
    monkeypatch.setattr("sys.argv", arguments)

    assert dm_index.main() == 0


def test_cli_build_refreshes_production_catalog(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    prepare_root(tmp_path)
    release_root = tmp_path / "registry/releases/proof-0001"
    release_root.mkdir(parents=True)
    release_path = make_release(
        tmp_path,
        [make_manifest()],
        [default()],
        release="proof-0001",
    )
    release_path.replace(release_root / "release.yaml")
    arguments = [
        "dm-index",
        "build",
        "registry/releases/proof-0001/release.yaml",
        "--root",
        str(tmp_path),
    ]
    monkeypatch.setattr("sys.argv", arguments)

    assert dm_index.main() == 0
    assert (
        json.loads((tmp_path / "registry/catalog.json").read_bytes())["releases"][0][
            "release"
        ]
        == "proof-0001"
    )


def test_cli_check_reports_stale_production_catalog(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    prepare_root(tmp_path)
    release_root = tmp_path / "registry/releases/proof-0001"
    release_root.mkdir(parents=True)
    release_path = make_release(
        tmp_path,
        [make_manifest()],
        [default()],
        release="proof-0001",
    )
    release_path.replace(release_root / "release.yaml")
    write_release_outputs(release_root / "release.yaml", tmp_path)
    (tmp_path / "registry/catalog.json").write_bytes(b"stale")
    arguments = [
        "dm-index",
        "check",
        "registry/releases/proof-0001/release.yaml",
        "--root",
        str(tmp_path),
    ]
    monkeypatch.setattr("sys.argv", arguments)

    assert dm_index.main() == 1
    assert "generated file is stale" in capsys.readouterr().err


def test_changed_existing_output_is_never_overwritten(tmp_path: Path) -> None:
    target = tmp_path / "index.json"
    target.write_bytes(b"old")

    with pytest.raises(ValueError, match="immutable"):
        dm_index._write_or_check(target, b"new", check=False)
    assert target.read_bytes() == b"old"


@pytest.mark.parametrize(
    ("release", "expected_digest"),
    [
        (
            ROOT / "registry/releases/2026.09/release.yaml",
            "4c1676acbd8c1164d900161605b60da5b04503e633620230185254a7beff7d61",
        ),
        (
            ROOT / "registry/releases/candidate-0002/release.yaml",
            "3eee3e1cb6730d73d3a2a1f251d693b17f4e8c3fc520ebf256b4304ac82584c6",
        ),
        (
            ROOT / "registry/releases/candidate-0001/release.yaml",
            "e956a6dfb2a0504bdb9d0a44094bb5711af815f0b42b3dd5c071eec181743257",
        ),
        (
            ROOT / "registry/releases/proof-0001/release.yaml",
            "98cdbc7c8c795dcd021775de4c955c2442e6e1f2d7911e4c53b72327d90f6578",
        ),
        (
            ROOT / "tests/registry/releases/test-0001/release.yaml",
            "446d89ae6cc785a34688a7c83c19a6f45e0a115994081d0065452a16ff349253",
        ),
        (
            ROOT / "tests/registry/releases/test-0002/release.yaml",
            "f7a47e709a17eecf14ff3a7e8d76fa6b1cc4d7c1a9ba573c089de3c109da9033",
        ),
    ],
)
def test_checked_in_release_bytes_are_immutable(
    release: Path, expected_digest: str
) -> None:
    index_bytes, selector_bytes = dm_index.build(release, root=ROOT)

    assert index_bytes == (release.parent / "index.json").read_bytes()
    assert selector_bytes == (release.parent / "selector.json").read_bytes()
    assert __import__("hashlib").sha256(index_bytes).hexdigest() == expected_digest


def test_citation_schema_generates_a_version_2_index(tmp_path: Path) -> None:
    prepare_root(tmp_path)
    dataset = make_manifest(schema_version=2)
    dataset["provenance"]["citations"] = [
        {"citation": "Dataset deposit.", "role": "dataset", "recommended": True},
        {
            "citation": "Associated paper.",
            "role": "paper",
            "recommended": True,
            "note": "Describes data collection.",
        },
        {"citation": "Collection reference.", "role": "collection"},
    ]
    dataset["provenance"]["citation_instructions"] = "Cite both recommended references."
    release = make_release(
        tmp_path, [dataset, make_manifest(name="other")], [default()]
    )
    index_bytes, selector_bytes = dm_index.build(release, root=tmp_path)
    index = json.loads(index_bytes)
    assert index["schema_version"] == 2
    assert [d["schema_version"] for d in index["datasets"]] == [2, 1]
    assert index["datasets"][0]["provenance"] == dataset["provenance"]
    assert json.loads(selector_bytes)["schema_version"] == 1
    assert dm_index.build(release, root=tmp_path)[0] == index_bytes


@pytest.mark.parametrize(
    "provenance",
    [
        {"citations": [{"citation": "", "role": "dataset"}]},
        {"citations": [{"citation": "Text", "role": "other"}]},
        {"citations": [{"citation": "Text", "recommended": "yes"}]},
        {"citations": [{"citation": "Text", "unexpected": True}]},
        {"citations": [], "citation": "Ambiguous legacy reference."},
        {"citation_instructions": ""},
    ],
)
def test_citation_schema_rejects_invalid_metadata(provenance: dict[str, Any]) -> None:
    dataset = make_manifest(schema_version=2)
    dataset["provenance"].update(provenance)
    with pytest.raises(ValueError):
        dm_index.validate_manifest(dataset)


def test_version_1_manifest_remains_closed_to_multiple_citations() -> None:
    dataset = make_manifest()
    dataset["provenance"]["citations"] = []
    with pytest.raises(ValueError, match="Additional properties"):
        dm_index.validate_manifest(dataset)


def test_citation_corrections_preserve_dataset_identity_across_version_2_releases(
    tmp_path: Path,
) -> None:
    prepare_root(tmp_path)
    first_root = tmp_path / "registry/releases/first"
    second_root = tmp_path / "registry/releases/second"
    first_root.mkdir(parents=True)
    second_root.mkdir()
    dataset = make_manifest(schema_version=2)
    dataset["provenance"]["citations"] = [{"citation": "Initial reference."}]
    first = make_release(tmp_path, [dataset], [default()], release="first", sequence=0)
    first = first.replace(first_root / "release.yaml")
    write_release_outputs(first, tmp_path)
    initial = json.loads((first_root / "index.json").read_bytes())
    dataset["provenance"]["citations"] = [
        {"citation": "Corrected reference.", "role": "dataset", "recommended": True},
        {"citation": "Paper.", "role": "paper", "recommended": True},
    ]
    second = make_release(
        tmp_path, [dataset], [default()], release="second", sequence=1
    )
    second = second.replace(second_root / "release.yaml")
    updated = json.loads(dm_index.build(second, root=tmp_path)[0])
    assert initial["datasets"][0]["version"] == updated["datasets"][0]["version"] == "1"
    assert len(updated["datasets"][0]["provenance"]["citations"]) == 2


def test_preprocessing_updates_leave_published_snapshots_unchanged(
    tmp_path: Path,
) -> None:
    prepare_root(tmp_path)
    first_root = tmp_path / "registry/releases/first"
    second_root = tmp_path / "registry/releases/second"
    first_root.mkdir(parents=True)
    second_root.mkdir()
    dataset = make_manifest()
    first = make_release(tmp_path, [dataset], [default()], release="first", sequence=0)
    first = first.replace(first_root / "release.yaml")
    write_release_outputs(first, tmp_path)
    original = dm_index.build(first, root=tmp_path)
    dataset["schema_version"] = 3
    dataset["preprocessing"] = {
        "upstream": {"status": "unknown"},
        "datamonger": {"status": "none", "evidence": ["The fixture decoder."]},
    }
    second = make_release(
        tmp_path,
        [dataset, make_manifest(name="other", schema_version=2)],
        [default()],
        release="second",
        sequence=1,
    )
    second = second.replace(second_root / "release.yaml")
    assert dm_index.build(first, root=tmp_path) == original
    generated, selector = dm_index.build(second, root=tmp_path)
    updated = json.loads(generated)
    assert updated["schema_version"] == 3
    assert [record["schema_version"] for record in updated["datasets"]] == [3, 2]
    assert updated["datasets"][0]["preprocessing"] == dataset["preprocessing"]
    assert json.loads(selector)["schema_version"] == 1
    write_release_outputs(second, tmp_path)
    dataset["preprocessing"]["upstream"]["notes"] = "History is still unknown."
    manifest_path = tmp_path / "manifests/manifest-0.yaml"
    manifest_path.write_text(yaml.safe_dump(dataset, sort_keys=False), encoding="utf-8")
    assert dm_index.build(second, root=tmp_path)[0] == generated
    assert dm_index.build(second, root=tmp_path, use_snapshot=False)[0] != generated
    dataset["representation"]["options"]["missing_values"] = ["NA"]
    manifest_path.write_text(yaml.safe_dump(dataset, sort_keys=False), encoding="utf-8")
    with pytest.raises(ValueError, match="identity-bearing"):
        dm_index.build(first, root=tmp_path)


def test_collection_preprocessing_covers_both_stages_without_changing_identity() -> (
    None
):
    snapshots: dict[tuple[str, str, str], dict[str, Any]] = {}
    for path in (ROOT / "registry/releases").glob("*/index.json"):
        for dataset in json.loads(path.read_bytes())["datasets"]:
            snapshots[(dataset["source"], dataset["name"], dataset["version"])] = (
                dataset
            )
    collection, _ = dm_index.load_collection(ROOT)
    for path in collection["manifests"]:
        dataset = dm_index.load_yaml(ROOT / path)
        assert dataset["schema_version"] >= 3
        assert set(dataset["preprocessing"]) == {"upstream", "datamonger"}
        identity = dataset["source"], dataset["name"], dataset["version"]
        if identity in snapshots:
            assert dm_index._identity_projection(
                dataset
            ) == dm_index._identity_projection(snapshots[identity])


def test_libsvm_v2_requires_new_schema_and_restricts_decoder_versions() -> None:
    dataset = dict(dm_index.load_yaml(ROOT / "registry/datasets/libsvm/madelon-1.yaml"))
    dm_index.validate_manifest(dataset)
    dataset["schema_version"] = 4
    with pytest.raises(ValueError):
        dm_index.validate_manifest(dataset)
    dataset["schema_version"] = 5
    for version in (0, 3, True):
        dataset["representation"]["decoder_version"] = version
        with pytest.raises(ValueError):
            dm_index.validate_manifest(dataset)


def test_build_mixed_graph_index(tmp_path: Path) -> None:
    prepare_root(tmp_path)
    cases = json.loads((ROOT / "tests/conformance/graphs.json").read_bytes())["cases"]
    manifests = [make_manifest(), *(case["manifest"] for case in cases)]
    release = make_release(tmp_path, manifests, [default()])
    data, _ = dm_index.build(release, root=tmp_path)
    index = json.loads(data)
    assert index["schema_version"] == 13
    assert {d["schema_version"] for d in index["datasets"]} == {1, 8, 13}
    assert {d["modality"] for d in index["datasets"]} == {
        "graph",
        "hypergraph",
        "tabular",
    }

    graph = manifests[1]
    graph["representation"]["expect"]["components"][0]["length"] = 2
    with pytest.raises(ValueError, match="directed component must have length one"):
        dm_index.validate_manifest(graph)
