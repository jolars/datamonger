from __future__ import annotations

import bz2
import copy
import gzip
import hashlib
import json
from pathlib import Path
from typing import Any

import numpy as np
import pandas as pd
import pytest
from conftest import CORPUS, EXPECTED_DIGEST
from test_dm_index import dm_index, make_release, prepare_root

from datamonger import (
    DatasetSplits,
    DenseDataset,
    FetchResult,
    Registry,
    SparseDataset,
    data_info,
    fetch_data,
)
from datamonger._canonical import canonical_bytes
from datamonger._decode import decode_delimited_text
from datamonger._decode_libsvm import decode_libsvm, decode_libsvm_split
from datamonger._npy import decode_npy
from datamonger._splits import assemble_splits
from datamonger.errors import (
    DecodedIntegrityError,
    DecodeError,
    OfflineError,
    UnsupportedDecoderError,
)

DOCUMENT = json.loads((CORPUS / "named-splits.json").read_bytes())


def test_named_split_registry_build(tmp_path: Path) -> None:
    prepare_root(tmp_path)
    dataset = copy.deepcopy(DOCUMENT["cases"][0]["manifest"])
    release = make_release(
        tmp_path,
        [dataset],
        [{"source": "conformance", "name": dataset["name"], "version": "1"}],
    )
    index_bytes, _ = dm_index.build(release, root=tmp_path)
    index = json.loads(index_bytes)
    assert index["schema_version"] == 4
    assert index["datasets"] == [dataset]


def seed(case: dict[str, Any], cache: Path, compression: str = "none") -> Registry:
    dataset = copy.deepcopy(case["manifest"])
    objects = cache / "objects/sha256"
    objects.mkdir(parents=True, exist_ok=True)
    for artifact in dataset["artifacts"]:
        contents = (CORPUS / case["artifact_paths"][artifact["name"]]).read_bytes()
        if compression == "gzip":
            contents = gzip.compress(contents, mtime=0)
        elif compression == "bzip2":
            contents = bz2.compress(contents)
        artifact.update(
            compression=artifact["compression"]
            if compression == "none"
            else compression,
            size=len(contents),
            sha256=hashlib.sha256(contents).hexdigest(),
        )
        (objects / artifact["sha256"]).write_bytes(contents)
    index = {
        "schema_version": dataset["schema_version"],
        "release": "named-splits-test",
        "datasets": [dataset],
        "defaults": [],
    }
    contents = json.dumps(index, ensure_ascii=False).encode()
    digest = hashlib.sha256(contents).hexdigest()
    registries = cache / "registries/sha256"
    registries.mkdir(parents=True, exist_ok=True)
    (registries / digest).write_bytes(contents)
    return Registry(index["release"], digest, "https://example.invalid/index")


def test_headerless_public_fetch(tmp_path: Path) -> None:
    case = json.loads((CORPUS / "headerless-delimited.json").read_bytes())
    dm_index.validate_manifest(case["manifest"])
    registry = seed(case, tmp_path, "bzip2")
    result = fetch_data(
        "conformance:headerless-delimited@1",
        registry=registry,
        cache_dir=tmp_path,
        offline=True,
        return_info=True,
    )
    assert result.info.canonical_digest == EXPECTED_DIGEST
    assert isinstance(result.data, pd.DataFrame)
    assert list(result.data) == ["measurement", "count", "label", "enabled"]
    assert result.data.iloc[0].tolist() == [1.5, 1, "alpha", True]
    assert result.data.dtypes.astype(str).tolist() == [
        "Float64",
        "Int64",
        "string",
        "boolean",
    ]


@pytest.mark.parametrize("compression", ["none", "gzip"])
def test_sparse_arff_public_fetch(tmp_path: Path, compression: str) -> None:
    case = json.loads((CORPUS / "sparse-arff.json").read_bytes())
    dm_index.validate_manifest(case["manifest"])
    result = fetch_data(
        "conformance:sparse-arff-regression@1",
        registry=seed(case, tmp_path, compression),
        cache_dir=tmp_path,
        offline=True,
        return_info=True,
    )
    expected = case["manifest"]["representation"]["expect"]["verification"][0]
    assert result.info.canonical_digest == expected["digest"]
    assert isinstance(result.data, SparseDataset)
    assert result.data.features.nnz == 3
    np.testing.assert_array_equal(
        result.data.features.toarray(), [[2, 0, -0.5], [0, 0, 0], [0, 3, 0]]
    )
    np.testing.assert_array_equal(result.data.response, [1.25, 0, -2])


def test_task_feature_columns_are_preserved_without_projecting_data(
    tmp_path: Path,
) -> None:
    case = json.loads((CORPUS / "task-feature-columns.json").read_bytes())
    registry = seed(case, tmp_path)
    reference = "conformance:small_libsvm@1"
    info = data_info(reference, registry=registry, cache_dir=tmp_path, offline=True)
    result = fetch_data(
        reference, registry=registry, cache_dir=tmp_path, offline=True, return_info=True
    )

    assert info.tasks == tuple(case["manifest"]["tasks"])
    expected = case["manifest"]["representation"]["expect"]["verification"][0]
    assert result.info.canonical_digest == expected["digest"]
    assert isinstance(result.data, SparseDataset)
    assert result.data.features.shape == (2, 4)
    columns = [column - 1 for column in info.tasks[0]["features"]["columns"]]
    np.testing.assert_array_equal(
        result.data.features[:, columns].toarray(), case["expected_predictors"]
    )


@pytest.mark.parametrize("split_version", [None, 1, 2])
def test_literal_tabs_public_fetch(tmp_path: Path, split_version: int | None) -> None:
    case = json.loads((CORPUS / "literal-tabs.json").read_bytes())
    dataset = case["manifest"]
    table_recipe = dataset["representation"]
    if split_version is not None:
        child = {
            key: table_recipe[key] for key in ("decoder", "decoder_version", "options")
        }
        dataset["representation"] = {
            "decoder": "named-splits",
            "decoder_version": split_version,
            "inputs": {"train" if split_version == 1 else "data": "data"},
            "options": (
                {"splits": [{"name": "train", **child}]}
                if split_version == 1
                else {
                    "splits": [{"name": "train", "start": 0, "stop": 2}],
                    "table": child,
                }
            ),
            "expect": {
                "components": [
                    {**column, "name": f"train/{column['name']}"}
                    for column in table_recipe["expect"]["components"]
                ],
                "verification": [
                    {
                        "algorithm": "sha256",
                        "canonical_form": 1,
                        "digest": (
                            "f9df960078dd88005190376d6ce173dd9"
                            "b1aec1934d01b720bfed9d089ea8898"
                        ),
                    },
                ],
            },
        }
    dm_index.validate_manifest(dataset)
    registry = seed(case, tmp_path, "bzip2")
    result = fetch_data(
        "conformance:literal-tabs@1",
        registry=registry,
        cache_dir=tmp_path,
        offline=True,
    )
    table = result if split_version is None else result["train"]
    assert isinstance(table, pd.DataFrame)
    assert table["document_id"].tolist() == ["32001R0001", "32019L0002"]
    assert table["labels"].tolist() == ["12 34", ""]
    assert table["text"].tolist() == [
        '"Rules" apply to café owners.',
        'Keep "" and an unmatched ".',
    ]


def test_headerless_named_split_public_fetch(tmp_path: Path) -> None:
    case = copy.deepcopy(DOCUMENT["cases"][0])
    dataset = case["manifest"]
    dataset["schema_version"] = 10
    split = dataset["representation"]["options"]["splits"][-1]
    # Skip the column labels in the existing fixture to use its data as-is.
    split["decoder_version"] = 3
    split["options"].update(header=False, skip_lines=1)
    dm_index.validate_manifest(dataset)
    registry = seed(case, tmp_path)
    result = fetch_data(
        "conformance:three-provider-splits@1",
        registry=registry,
        cache_dir=tmp_path,
        offline=True,
        return_info=True,
    )
    assert (
        result.info.canonical_digest
        == hashlib.sha256(bytes.fromhex(case["expected_hex"])).hexdigest()
    )


def test_libsvm_v3_named_split_public_fetch(tmp_path: Path) -> None:
    case = copy.deepcopy(DOCUMENT["cases"][0])
    grammar = json.loads((CORPUS / "libsvm-v3.json").read_bytes())
    source = tmp_path / "train.libsvm"
    source.write_bytes(grammar["input"].encode("ascii"))
    case["artifact_paths"]["artifact-0"] = source
    dataset = case["manifest"]
    dataset["representation"]["options"]["splits"][0]["decoder_version"] = 3
    dataset["schema_version"] = 12
    with pytest.raises(ValueError):
        dm_index.validate_manifest(dataset)
    dataset["schema_version"] = 13
    dm_index.validate_manifest(dataset)
    registry = seed(case, tmp_path)
    result = fetch_data(
        "conformance:three-provider-splits@1",
        registry=registry,
        cache_dir=tmp_path,
        offline=True,
        return_info=True,
    )
    assert (
        result.info.canonical_digest
        == hashlib.sha256(bytes.fromhex(case["expected_hex"])).hexdigest()
    )


def test_libsvm_sector_named_split_public_fetch(tmp_path: Path) -> None:
    case = copy.deepcopy(DOCUMENT["cases"][0])
    grammar = json.loads((CORPUS / "libsvm-sector.json").read_bytes())
    source = tmp_path / "train.sector"
    source.write_text(grammar["input"], encoding="ascii")
    test = tmp_path / "test.sector"
    test.write_text(grammar["test_input"], encoding="ascii")
    case["artifact_paths"]["artifact-0"] = source

    dataset = case["manifest"]
    representation = dataset["representation"]
    split = representation["options"]["splits"][0]
    split.update(decoder_version=3, options=grammar["recipe"])
    expect = representation["expect"]
    expect["verification"][0]["digest"] = (
        "8b2fb38d418131456a84308414b3b7102ee90d42417871e9a23c566005200d96"
    )
    expect["components"][0]["rows"] = 3
    expect["components"][1]["length"] = 3
    expect["components"].insert(
        2, {"name": "train/metadata", "kind": "vector", "type": "int64", "length": 3}
    )
    dataset["schema_version"] = 12
    with pytest.raises(ValueError):
        dm_index.validate_manifest(dataset)
    dataset["schema_version"] = 13
    split["options"]["index_base"] = 1
    with pytest.raises(ValueError):
        dm_index.validate_manifest(dataset)
    split["options"]["index_base"] = 0
    dm_index.validate_manifest(dataset)

    data = fetch_data(
        "conformance:three-provider-splits@1",
        registry=seed(case, tmp_path, "bzip2"),
        cache_dir=tmp_path,
        offline=True,
    )
    assert isinstance(data, DatasetSplits)
    train = data["train"]
    assert isinstance(train, SparseDataset)
    assert train.metadata is not None
    assert train.metadata.tolist() == [7, -9, 2**63 - 1]
    assert train.response.tolist() == [1, -1, 2]
    assert train.features.toarray().tolist() == [
        [1.5, 0, 0, -2],
        [0, 3, 0, 0],
        [0, 0, 0, 0],
    ]

    decoded = decode_libsvm_split(
        source, test, grammar["recipe"], decoder_version=3, compute_digest=True
    )
    assert decoded.canonical_digest == grammar["expected_split_sha256"]
    assert decoded.data.test.metadata is not None
    assert decoded.data.test.metadata.tolist() == [42]


@pytest.mark.parametrize("case", DOCUMENT["cases"], ids=lambda c: c["id"])
@pytest.mark.parametrize("compression", ["none", "gzip", "bzip2"])
def test_named_splits_public_fetch(
    case: dict[str, Any], compression: str, tmp_path: Path
) -> None:
    dm_index.validate_manifest(case["manifest"])
    registry = seed(case, tmp_path, compression)
    result = fetch_data(
        case["manifest"]["name"],
        source="conformance",
        version="1",
        registry=registry,
        cache_dir=tmp_path,
        offline=True,
        return_info=True,
    )
    assert isinstance(result, FetchResult)
    assert isinstance(result.data, DatasetSplits)
    assert list(result.data) == [s["name"] for s in case["expected_splits"]]
    assert (
        result.info.canonical_digest
        == hashlib.sha256(bytes.fromhex(case["expected_hex"])).hexdigest()
    )
    assert result.info.verification == "decoded"
    assert set(result.info.artifact_digests) == set(case["artifact_paths"])
    for expected in case["expected_splits"]:
        split = result.data[expected["name"]]
        if expected["kind"] == "sparse":
            assert isinstance(split, SparseDataset)
            assert split.features.toarray().tolist() == expected["features"]
            assert split.response.tolist() == expected["response"]
        else:
            assert isinstance(split, pd.DataFrame)
            assert list(split.columns) == expected["columns"]
            assert {c: split[c].tolist() for c in split} == expected["values"]

    unchecked = fetch_data(
        f"conformance:{case['id']}@1",
        registry=registry,
        cache_dir=tmp_path,
        offline=True,
        verify_decoded=False,
        return_info=True,
    )
    assert isinstance(unchecked.data, DatasetSplits)
    assert list(unchecked.data) == list(result.data)
    assert unchecked.info.verification == "artifact"
    assert unchecked.info.canonical_digest is None


@pytest.mark.parametrize("case", DOCUMENT["cases"], ids=lambda c: c["id"])
def test_named_split_canonical_bytes(case: dict[str, Any]) -> None:
    manifest = case["manifest"]
    representation = manifest["representation"]
    recipes = representation["options"]["splits"]
    children = []
    for recipe in recipes:
        artifact = representation["inputs"][recipe["name"]]
        path = CORPUS / case["artifact_paths"][artifact]
        decoder = (
            decode_libsvm if recipe["decoder"] == "libsvm" else decode_delimited_text
        )
        children.append(decoder(path, recipe["options"]))
    assembled = assemble_splits(recipes, children)
    assert canonical_bytes(assembled.components).hex() == case["expected_hex"]


@pytest.mark.parametrize("invalid", DOCUMENT["invalid"], ids=lambda c: c["id"])
def test_invalid_named_split_recipes(invalid: dict[str, Any], tmp_path: Path) -> None:
    case = copy.deepcopy(DOCUMENT["cases"][0])
    case["manifest"]["representation"] = invalid["representation"]
    with pytest.raises(ValueError):
        dm_index.validate_manifest(case["manifest"])
    registry = seed(case, tmp_path)
    with pytest.raises(UnsupportedDecoderError):
        fetch_data(
            "conformance:three-provider-splits@1",
            registry=registry,
            cache_dir=tmp_path,
            offline=True,
        )


@pytest.mark.parametrize("mutation", ["order", "membership", "shape", "missing-labels"])
def test_named_splits_verification_detects_changes(
    mutation: str, tmp_path: Path
) -> None:
    case = copy.deepcopy(DOCUMENT["cases"][0])
    representation = case["manifest"]["representation"]
    if mutation == "order":
        representation["options"]["splits"].reverse()
    elif mutation == "membership":
        representation["inputs"]["validation"] = representation["inputs"]["train"]
    elif mutation == "shape":
        representation["expect"]["components"][0]["rows"] += 1
    else:
        representation["expect"]["components"].pop()
    registry = seed(case, tmp_path)
    with pytest.raises(DecodedIntegrityError):
        fetch_data(
            "conformance:three-provider-splits@1",
            registry=registry,
            cache_dir=tmp_path,
            offline=True,
        )


@pytest.mark.parametrize(
    "mutation", ["cross-split", "no-target", "unknown-split", "old-schema"]
)
def test_named_split_metadata_validation(mutation: str) -> None:
    dataset = copy.deepcopy(DOCUMENT["cases"][0]["manifest"])
    roles = dataset["tasks"][0]["splits"]
    if mutation == "cross-split":
        roles["test"]["features"] = "train/features"
    elif mutation == "no-target":
        for split in roles.values():
            split.pop("target", None)
    elif mutation == "unknown-split":
        roles["other"] = roles.pop("test")
    else:
        dataset["schema_version"] = 3
    with pytest.raises(ValueError):
        dm_index.validate_manifest(dataset)


def test_named_splits_can_select_libsvm_v2(tmp_path: Path) -> None:
    case = copy.deepcopy(DOCUMENT["cases"][0])
    case["manifest"]["schema_version"] = 5
    for recipe in case["manifest"]["representation"]["options"]["splits"]:
        if recipe["decoder"] == "libsvm":
            recipe["decoder_version"] = 2
    dm_index.validate_manifest(case["manifest"])
    registry = seed(case, tmp_path)
    result = fetch_data(
        case["manifest"]["name"],
        source="conformance",
        version="1",
        registry=registry,
        cache_dir=tmp_path,
        offline=True,
        return_info=True,
    )
    assert (
        result.info.canonical_digest
        == case["manifest"]["representation"]["expect"]["verification"][0]["digest"]
    )


def test_multilabel_public_fetch(tmp_path: Path) -> None:
    from datamonger import MultilabelSparseDataset

    case = json.loads((CORPUS / "libsvm-multilabel.json").read_bytes())
    dm_index.validate_manifest(case["manifest"])
    registry = seed(case, tmp_path, "bzip2")
    result = fetch_data(
        "conformance:multilabel@1",
        registry=registry,
        cache_dir=tmp_path,
        offline=True,
        return_info=True,
    )
    assert isinstance(result.data, DatasetSplits)
    train = result.data["train"]
    assert isinstance(train, MultilabelSparseDataset)
    assert train.label_index_base == 0
    assert train.response.toarray().tolist() == [
        [1, 0, 1, 0],
        [0, 0, 0, 0],
        [0, 1, 0, 0],
    ]
    assert (
        result.info.canonical_digest
        == hashlib.sha256(bytes.fromhex(case["expected_hex"])).hexdigest()
    )

    case["manifest"]["representation"]["expect"]["verification"][0]["digest"] = "0" * 64
    registry = seed(case, tmp_path)
    with pytest.raises(DecodedIntegrityError):
        fetch_data(
            "conformance:multilabel@1",
            registry=registry,
            cache_dir=tmp_path,
            offline=True,
        )


def test_multilabel_single_artifact(tmp_path: Path) -> None:
    from datamonger import MultilabelSparseDataset

    case = json.loads((CORPUS / "libsvm-multilabel.json").read_bytes())
    manifest = case["manifest"]
    assembled = manifest["representation"]
    options = assembled["options"]["splits"][0]["options"]
    manifest["representation"] = {
        "decoder": "libsvm-multilabel",
        "decoder_version": 1,
        "inputs": {"data": "train"},
        "options": options,
    }
    manifest["artifacts"] = manifest["artifacts"][:1]
    registry = seed(case, tmp_path)
    data = fetch_data(
        "conformance:multilabel@1",
        registry=registry,
        cache_dir=tmp_path,
        offline=True,
        verify_decoded=False,
    )
    assert isinstance(data, MultilabelSparseDataset)
    assert data.response.shape == (3, 4)
    assert data.response.nnz == 3


def test_ranking_named_splits(tmp_path: Path) -> None:
    from datamonger import RankingSparseDataset

    case = json.loads((CORPUS / "svmlight-ranking.json").read_bytes())
    dm_index.validate_manifest(case["manifest"])
    registry = seed(case, tmp_path, "gzip")
    data = fetch_data(
        "conformance:ranking@1", registry=registry, cache_dir=tmp_path, offline=True
    )
    assert isinstance(data, DatasetSplits)
    assert list(data) == ["train", "test"]
    train = data["train"]
    assert isinstance(train, RankingSparseDataset)
    assert train.query_id.tolist() == [7, 2**63 - 1, 7]
    assert train.response.tolist() == [1, 0, 2]
    assert train.features.toarray().tolist() == [[2, 0], [0, 0], [0, -3]]
    older = copy.deepcopy(case["manifest"])
    older["schema_version"] = 6
    with pytest.raises(ValueError, match="manifest"):
        dm_index.validate_manifest(older)


def test_sparse_label_join_public_fetch(tmp_path: Path) -> None:
    from datamonger import MultilabelSparseDataset

    case = json.loads((CORPUS / "sparse-label-join.json").read_bytes())
    manifest = case["manifest"]
    dm_index.validate_manifest(manifest)
    registry = seed(case, tmp_path, "gzip")
    result = fetch_data(
        "conformance:sparse-label-join@1",
        registry=registry,
        cache_dir=tmp_path,
        offline=True,
        return_info=True,
    )
    assert isinstance(result.data, DatasetSplits)
    assert list(result.data) == ["train", "test"]
    train, test = result.data["train"], result.data["test"]
    assert isinstance(train, MultilabelSparseDataset)
    assert isinstance(test, MultilabelSparseDataset)
    assert train.label_codes == test.label_codes == ("A", "Z")
    assert train.document_id is not None and train.document_id.tolist() == [20, 10]
    assert test.document_id is not None and test.document_id.tolist() == [30]
    assert train.features.toarray().tolist() == [[0, 0.125, 0, 0], [0.5, 0, 0, 0]]
    assert train.response.toarray().tolist() == [[0, 1], [1, 1]]
    assert test.features.nnz == 0
    assert test.response.toarray().tolist() == [[1, 0]]
    assert result.info.verification == "decoded"
    assert set(result.info.artifact_digests) == set(case["artifact_paths"])

    manifest["representation"]["options"]["test"] = ["train_one"]
    with pytest.raises(ValueError, match="distinct inputs"):
        dm_index.validate_manifest(manifest)
    invalid_registry = seed(case, tmp_path)
    with pytest.raises(UnsupportedDecoderError, match="distinct"):
        fetch_data(
            "conformance:sparse-label-join@1",
            registry=invalid_registry,
            cache_dir=tmp_path,
            offline=True,
        )


def test_xz_artifact_public_fetch(tmp_path: Path) -> None:
    case = json.loads((CORPUS / "xz-artifact.json").read_bytes())
    manifest = case["manifest"]
    dm_index.validate_manifest(manifest)
    registry = seed(case, tmp_path)
    ref = "conformance:xz-libsvm@1"
    result = fetch_data(
        ref, registry=registry, cache_dir=tmp_path, offline=True, return_info=True
    )
    assert isinstance(result, FetchResult)
    assert (
        result.info.canonical_digest
        == (manifest["representation"]["expect"]["verification"][0]["digest"])
    )
    artifact = manifest["artifacts"][0]
    cached = tmp_path / "objects/sha256" / artifact["sha256"]
    cached.write_bytes(cached.read_bytes()[:-1])
    with pytest.raises(OfflineError):
        fetch_data(ref, registry=registry, cache_dir=tmp_path, offline=True)

    corrupt = tmp_path / "truncated.xz"
    corrupt.write_bytes((CORPUS / case["artifact_paths"]["data"]).read_bytes()[:-1])
    case["artifact_paths"]["data"] = str(corrupt)
    registry = seed(case, tmp_path)
    with pytest.raises(DecodeError):
        fetch_data(
            ref,
            registry=registry,
            cache_dir=tmp_path,
            offline=True,
            verify_decoded=False,
        )


@pytest.mark.parametrize(("schema", "member"), [(12, None), (13, "small.libsvm")])
def test_invalid_xz_artifact_declaration(
    tmp_path: Path, schema: int, member: str | None
) -> None:
    case = json.loads((CORPUS / "xz-artifact.json").read_bytes())
    manifest = case["manifest"]
    manifest["schema_version"] = schema
    if member is not None:
        manifest["artifacts"][0]["member"] = member
    with pytest.raises(ValueError):
        dm_index.validate_manifest(manifest)
    registry = seed(case, tmp_path)
    with pytest.raises(UnsupportedDecoderError):
        fetch_data(
            "conformance:xz-libsvm@1",
            registry=registry,
            cache_dir=tmp_path,
            offline=True,
        )


@pytest.mark.parametrize("member", [None, "tables/SMALL.libsvm"])
def test_zip_members_public_fetch(tmp_path: Path, member: str | None) -> None:
    case = json.loads((CORPUS / "zip-members.json").read_bytes())
    if member is not None:
        case["manifest"]["artifacts"][0]["member"] = member
    dm_index.validate_manifest(case["manifest"])
    registry = seed(case, tmp_path)
    if member is not None:
        with pytest.raises(DecodeError, match="ZIP member"):
            fetch_data(
                "conformance:three-provider-splits@1",
                registry=registry,
                cache_dir=tmp_path,
                offline=True,
                return_info=True,
            )
    else:
        result = fetch_data(
            "conformance:three-provider-splits@1",
            registry=registry,
            cache_dir=tmp_path,
            offline=True,
            return_info=True,
        )
        assert isinstance(result, FetchResult)
        assert (
            result.info.canonical_digest
            == hashlib.sha256(bytes.fromhex(case["expected_hex"])).hexdigest()
        )


def test_zip_member_is_required_and_part_of_dataset_identity() -> None:
    case = json.loads((CORPUS / "zip-members.json").read_bytes())
    original = case["manifest"]
    changed = copy.deepcopy(original)
    artifact = changed["artifacts"][0]
    artifact["member"] = "unrelated.txt"
    dm_index.validate_manifest(changed)
    with pytest.raises(ValueError, match="identity-bearing"):
        dm_index._compare_dataset(changed, original, "test-0001", [])
    del artifact["member"]
    with pytest.raises(ValueError, match="member"):
        dm_index.validate_manifest(changed)
    artifact["compression"] = "gzip"
    artifact["member"] = "unrelated.txt"
    with pytest.raises(ValueError, match="member"):
        dm_index.validate_manifest(changed)


def test_zip_archive_digest_is_verified_before_decoding(tmp_path: Path) -> None:
    case = json.loads((CORPUS / "zip-members.json").read_bytes())
    registry = seed(case, tmp_path)
    digest = case["manifest"]["artifacts"][0]["sha256"]
    path = tmp_path / "objects/sha256" / digest
    data = path.read_bytes()
    path.write_bytes(bytes([data[0] ^ 1]) + data[1:])
    with pytest.raises(OfflineError):
        fetch_data(
            "conformance:three-provider-splits@1",
            registry=registry,
            cache_dir=tmp_path,
            offline=True,
        )


def test_zip_member_checksum_is_verified_before_returning_data(tmp_path: Path) -> None:
    case = json.loads((CORPUS / "zip-members.json").read_bytes())
    archive = bytearray((CORPUS / "artifacts/named-members.zip").read_bytes())
    # Change the stored member's central-directory CRC without changing its data.
    name = b"tables/small-test.svmlight"
    entry = archive.rindex(name) - 46
    assert archive[entry : entry + 4] == b"PK\x01\x02"
    archive[entry + 16] ^= 1
    (tmp_path / "corrupt.zip").write_bytes(archive)
    case["artifact_paths"] = dict.fromkeys(
        case["artifact_paths"], str(tmp_path / "corrupt.zip")
    )
    registry = seed(case, tmp_path)
    with pytest.raises(DecodeError, match="ZIP member checksum mismatch"):
        fetch_data(
            "conformance:three-provider-splits@1",
            registry=registry,
            cache_dir=tmp_path,
            offline=True,
        )


@pytest.mark.parametrize("distribution", ["upstream-only", "metadata-only"])
def test_zip_schema_preserves_download_requirements(distribution: str) -> None:
    case = json.loads((CORPUS / "zip-members.json").read_bytes())
    artifact = case["manifest"]["artifacts"][0]
    artifact["distribution"] = distribution
    if distribution == "upstream-only":
        artifact["downloads"] = []
    with pytest.raises(ValueError, match="downloads"):
        dm_index.validate_manifest(case["manifest"])


def row_range_case() -> dict[str, Any]:
    return json.loads((CORPUS / "row-range-splits.json").read_bytes())


def test_row_range_registry_and_public_fetch(tmp_path: Path) -> None:
    case = row_range_case()
    dataset = case["manifest"]
    prepare_root(tmp_path)
    release = make_release(tmp_path, [dataset], [])
    index_bytes, _ = dm_index.build(release, root=tmp_path)
    assert json.loads(index_bytes)["schema_version"] == 12

    registry = seed(case, tmp_path)
    result = fetch_data(
        "conformance:row-range-splits@1",
        registry=registry,
        cache_dir=tmp_path,
        offline=True,
        return_info=True,
    )
    data = result.data
    assert isinstance(data, DatasetSplits)
    assert list(data) == ["Test / ~", "train", "empty"]
    assert data["train"]["label"].tolist() == ["alpha", "quoted, value", 'says "hello"']
    assert data["Test / ~"]["count"].tolist() == [3, 4, 5]
    assert pd.isna(data["train"]["count"].iloc[1])
    assert data["empty"].shape == (0, 4)
    assert result.info.artifact_digests == {"data": dataset["artifacts"][0]["sha256"]}
    assert (
        result.info.canonical_digest
        == (dataset["representation"]["expect"]["verification"][0]["digest"])
    )


def test_sparse_row_ranges(tmp_path: Path) -> None:
    case = json.loads((CORPUS / "sparse-row-range-splits.json").read_bytes())
    dataset = case["manifest"]
    dm_index.validate_manifest(dataset)
    result = fetch_data(
        "conformance:sparse-row-range-splits@1",
        registry=seed(case, tmp_path),
        cache_dir=tmp_path,
        offline=True,
        return_info=True,
    )
    assert isinstance(result.data, DatasetSplits)
    assert list(result.data) == ["test/~", "train", "empty"]
    train, test, empty = (result.data[name] for name in ("train", "test/~", "empty"))
    assert isinstance(train, SparseDataset)
    assert isinstance(test, SparseDataset)
    assert isinstance(empty, SparseDataset)
    assert train.features.toarray().tolist() == [[1.5, 0, 0, -2], [0, 3, 0, 0]]
    assert test.features.toarray().tolist() == [[0, 3, 0, 0]]
    assert test.response.tolist() == [-1]
    assert empty.features.shape == (0, 4)
    representation = dataset["representation"]
    assert (
        result.info.canonical_digest
        == representation["expect"]["verification"][0]["digest"]
    )

    # Bounds are checked even when declared output shapes match the recipe.
    representation["options"]["splits"][-1].update(start=3, stop=3)
    dm_index.validate_manifest(dataset)
    with pytest.raises(DecodeError, match="exceeds"):
        fetch_data(
            "conformance:sparse-row-range-splits@1",
            registry=seed(case, tmp_path),
            cache_dir=tmp_path,
            offline=True,
            verify_decoded=False,
        )

    representation["expect"]["components"][0]["rows"] = 2
    with pytest.raises(ValueError, match="row range"):
        dm_index.validate_manifest(dataset)


@pytest.mark.parametrize("bad_start", [-1, 1.5, True, 2**53, 6])
def test_invalid_row_range_fails_before_retrieval(
    tmp_path: Path, bad_start: object
) -> None:
    case = row_range_case()
    case["manifest"]["representation"]["options"]["splits"][0]["start"] = bad_start
    with pytest.raises(ValueError):
        dm_index.validate_manifest(case["manifest"])
    registry = seed(case, tmp_path)
    (tmp_path / "objects/sha256" / case["manifest"]["artifacts"][0]["sha256"]).unlink()
    with pytest.raises(UnsupportedDecoderError, match="invalid row range"):
        fetch_data(
            "conformance:row-range-splits@1",
            registry=registry,
            cache_dir=tmp_path,
            offline=True,
            verify_decoded=False,
        )


@pytest.mark.parametrize("fault", ["duplicate", "bounds", "unselected", "digest"])
def test_row_range_errors(tmp_path: Path, fault: str) -> None:
    case = row_range_case()
    dataset = case["manifest"]
    representation = dataset["representation"]
    ranges = representation["options"]["splits"]
    if fault == "duplicate":
        ranges[1]["name"] = ranges[0]["name"]
        error = UnsupportedDecoderError
    elif fault == "bounds":
        ranges[0]["stop"] = 6
        error = DecodeError
    elif fault == "unselected":
        dataset["artifacts"][0]["member"] = "bad.csv"
        error = DecodeError
    else:
        representation["expect"]["verification"][0]["digest"] = "0" * 64
        error = DecodedIntegrityError
    registry = seed(case, tmp_path)
    with pytest.raises(error):
        fetch_data(
            "conformance:row-range-splits@1",
            registry=registry,
            cache_dir=tmp_path,
            offline=True,
            verify_decoded=fault == "digest",
        )


@pytest.mark.parametrize(
    "field, value", [("length", 4), ("type", "string"), ("name", "x")]
)
def test_row_range_manifest_checks_component_expectations(
    field: str, value: object
) -> None:
    dataset = row_range_case()["manifest"]
    dataset["representation"]["expect"]["components"][0][field] = value
    with pytest.raises(ValueError):
        dm_index.validate_manifest(dataset)


@pytest.mark.parametrize(
    "case", json.loads((CORPUS / "tar-members.json").read_bytes())["cases"]
)
def test_tar_member_public_fetch(tmp_path: Path, case: dict[str, Any]) -> None:
    manifest = case["manifest"]
    dm_index.validate_manifest(manifest)
    registry = seed(case, tmp_path)
    result = fetch_data(
        f"conformance:{case['id']}@1",
        registry=registry,
        cache_dir=tmp_path,
        offline=True,
        return_info=True,
    )
    assert isinstance(result, FetchResult)
    assert (
        result.info.canonical_digest
        == (manifest["representation"]["expect"]["verification"][0]["digest"])
    )


@pytest.mark.parametrize("member", [None, "", "bad\0name"])
def test_invalid_tar_member_declaration(member: str | None) -> None:
    case = json.loads((CORPUS / "tar-members.json").read_bytes())["cases"][0]
    artifact = case["manifest"]["artifacts"][0]
    if member is None:
        del artifact["member"]
    else:
        artifact["member"] = member
    with pytest.raises(ValueError):
        dm_index.validate_manifest(case["manifest"])


def hdf5_case() -> dict[str, Any]:
    return json.loads((CORPUS / "hdf5.json").read_bytes())["cases"][0]


def test_hdf5_arrays_match_numpy(tmp_path: Path) -> None:
    case = hdf5_case()
    dm_index.validate_manifest(case["manifest"])
    registry = seed(case, tmp_path)
    result = fetch_data(
        "conformance:hdf5-arrays@1",
        registry=registry,
        cache_dir=tmp_path,
        offline=True,
        return_info=True,
    )
    frames = np.arange(24, dtype=np.float64).reshape(2, 3, 4) / 4
    frames[0, 1, 1] = np.nan
    expected = {
        "frames": frames,
        "ids": np.array([0, (1 << 53) + 1, (1 << 63) - 1], dtype=np.int64),
        "offsets": np.array([[-32768, -1, 0], [1, 4, 32767]], dtype=np.int64),
        "mask": np.array([False, True, True]),
        "pixels": np.array([[0, 255, 1], [9, 8, 7]], dtype=np.uint8),
        "empty": np.empty((2, 0, 3)),
        "filled": np.array([1.5, -0.0, -3.25, -3.25, -3.25]),
    }
    assert isinstance(result.data, dict)
    assert list(result.data) == list(expected)
    paths = []
    for name, array in expected.items():
        actual = result.data[name]
        np.testing.assert_array_equal(actual, array, strict=True)
        path = tmp_path / f"{name}.npy"
        np.save(path, array, allow_pickle=False)
        paths.append(path)
    npy = decode_npy(
        paths,
        {"components": list(expected)},
        ["none"] * len(paths),
        compute_digest=True,
    )
    assert result.info.canonical_form == 2
    assert result.info.canonical_digest == npy.canonical_digest
    assert (
        result.info.canonical_digest
        == (case["manifest"]["representation"]["expect"]["verification"][0]["digest"])
    )


@pytest.mark.parametrize("fault", ["digest", "path", "wrapped", "truncated"])
def test_hdf5_fetch_errors(tmp_path: Path, fault: str) -> None:
    case = hdf5_case()
    representation = case["manifest"]["representation"]
    if fault == "digest":
        representation["expect"]["verification"][0]["digest"] = "0" * 64
        error = DecodedIntegrityError
    elif fault == "path":
        representation["options"]["components"][0]["path"] = "/missing"
        error = DecodeError
    elif fault == "wrapped":
        case["manifest"]["artifacts"][0]["compression"] = "gzip"
        error = UnsupportedDecoderError
    else:
        path = tmp_path / "truncated.h5"
        path.write_bytes((CORPUS / case["artifact_paths"]["arrays"]).read_bytes()[:512])
        case["artifact_paths"]["arrays"] = path
        error = DecodeError
    registry = seed(case, tmp_path)
    with pytest.raises(error):
        fetch_data(
            "conformance:hdf5-arrays@1",
            registry=registry,
            cache_dir=tmp_path,
            offline=True,
        )


@pytest.mark.parametrize("fault", ["order", "name", "dot", "format", "wrapped"])
def test_hdf5_manifest_checks_recipe(fault: str) -> None:
    manifest = hdf5_case()["manifest"]
    selections = manifest["representation"]["options"]["components"]
    if fault == "order":
        selections.reverse()
    elif fault == "name":
        selections[1]["name"] = selections[0]["name"]
    elif fault == "dot":
        selections[0]["path"] = "/recording/./samples"
    elif fault == "format":
        manifest["artifacts"][0]["format"] = "npy"
    else:
        manifest["artifacts"][0]["compression"] = "gzip"
    with pytest.raises(ValueError):
        dm_index.validate_manifest(manifest)


@pytest.mark.parametrize("compression", ["none", "gzip"])
def test_dense_text_splits_public_fetch(tmp_path: Path, compression: str) -> None:
    case = json.loads((CORPUS / "dense-text-splits.json").read_bytes())
    dataset = case["manifest"]
    dm_index.validate_manifest(dataset)
    result = fetch_data(
        "conformance:dense-text-splits@1",
        registry=seed(case, tmp_path, compression),
        cache_dir=tmp_path,
        offline=True,
        return_info=True,
    )
    expected = dataset["representation"]["expect"]["verification"][0]
    assert result.info.canonical_digest == expected["digest"]
    assert isinstance(result.data, DatasetSplits)
    assert list(result.data) == ["train/~", "test"]
    train = result.data["train/~"]
    test = result.data["test"]
    assert isinstance(train, DenseDataset)
    assert isinstance(test, DenseDataset)
    np.testing.assert_array_equal(train.features, [[0, 7], [-2, 3]])
    np.testing.assert_array_equal(train.response, [1, -1])
    np.testing.assert_array_equal(test.features, [[5, 6]])
    assert test.response is None


def test_dense_split_validation_rejects_misaligned_labels() -> None:
    case = json.loads((CORPUS / "dense-text-splits.json").read_bytes())
    dataset = case["manifest"]
    dataset["representation"]["expect"]["components"][1]["length"] += 1
    with pytest.raises(ValueError, match="components disagree"):
        dm_index.validate_manifest(dataset)
