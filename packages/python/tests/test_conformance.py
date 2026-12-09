from __future__ import annotations

import hashlib
import json
from collections.abc import Iterator, Mapping
from contextlib import contextmanager, suppress
from pathlib import Path
from typing import Any

import pytest
from conftest import CONFORMANCE_ARTIFACTS_BY_SHA256, CORPUS, LIBSVM_OPTIONS, OPTIONS
from hypothesis import HealthCheck, given, settings
from hypothesis import strategies as st

from datamonger import FetchResult, Registry, _api, fetch_data
from datamonger._canonical import canonical_sha256
from datamonger._decode import decode_delimited_text
from datamonger._decode_libsvm import decode_libsvm, decode_libsvm_split
from datamonger.errors import (
    ArtifactIntegrityError,
    ArtifactUnavailableError,
    CacheError,
    DecodedIntegrityError,
    DecodeError,
    OfflineError,
    RetrievalLocationsError,
    UnknownDatasetError,
    UnsupportedDecoderError,
    UnsupportedRegistryError,
)


def load_cases(name: str) -> list[dict[str, object]]:
    document = json.loads((CORPUS / name).read_bytes())
    assert document["schema_version"] == 1
    cases = document["cases"]
    assert isinstance(cases, list)
    assert all(isinstance(case, dict) for case in cases)
    return cases


def test_shared_decoder_case_descriptors_are_closed_and_resolvable() -> None:
    document = json.loads((CORPUS / "cases.json").read_bytes())
    assert document["canonical_form"] == 1
    cases = load_cases("cases.json")
    identifiers = [case["id"] for case in cases]

    assert len(identifiers) == len(set(identifiers))
    for case in cases:
        assert set(case) == {
            "id",
            "decoder",
            "decoder_version",
            "input",
            "recipe",
            "expected_sha256",
            "dataset",
        }
        assert case["decoder_version"] == 1
        inputs = case["input"]
        if isinstance(inputs, str):
            assert (CORPUS / inputs).is_file()
        else:
            assert isinstance(inputs, dict)
            assert set(inputs) == {"train", "test"}
            assert all((CORPUS / str(path)).is_file() for path in inputs.values())
        assert case["expected_sha256"] is not None
        assert isinstance(case["dataset"], str)


@pytest.mark.parametrize(
    "case",
    [case for case in load_cases("cases.json") if case["decoder"] == "delimited-text"],
    ids=lambda case: case["id"],
)
def test_required_delimited_text_cases_match_golden_digest(
    case: dict[str, object],
) -> None:
    recipe = case["recipe"]
    assert isinstance(recipe, dict)

    decoded = decode_delimited_text(CORPUS / str(case["input"]), recipe)

    assert canonical_sha256(decoded.components) == case["expected_sha256"]


@pytest.mark.parametrize(
    "case",
    [case for case in load_cases("cases.json") if case["decoder"] == "libsvm"],
    ids=lambda case: case["id"],
)
def test_required_libsvm_cases_match_golden_digest(
    case: dict[str, object],
) -> None:
    recipe = case["recipe"]
    assert isinstance(recipe, dict)

    decoded = decode_libsvm(CORPUS / str(case["input"]), recipe)

    assert canonical_sha256(decoded.components) == case["expected_sha256"]


@pytest.mark.parametrize(
    "case",
    [case for case in load_cases("cases.json") if case["decoder"] == "libsvm-split"],
    ids=lambda case: case["id"],
)
def test_required_libsvm_split_cases_match_golden_digest(
    case: dict[str, object],
) -> None:
    inputs = case["input"]
    recipe = case["recipe"]
    assert isinstance(inputs, dict)
    assert isinstance(recipe, dict)

    decoded = decode_libsvm_split(
        CORPUS / str(inputs["train"]),
        CORPUS / str(inputs["test"]),
        recipe,
    )

    assert canonical_sha256(decoded.components) == case["expected_sha256"]


def test_canonical_case_descriptors_have_exact_hex_golden_values() -> None:
    document = json.loads((CORPUS / "canonical/cases.json").read_bytes())
    assert document["canonical_form"] == 1
    cases = load_cases("canonical/cases.json")
    identifiers = [case["id"] for case in cases]

    assert len(identifiers) == len(set(identifiers))
    for case in cases:
        assert set(case) == {"id", "component", "expected_hex"}
        expected = case["expected_hex"]
        assert isinstance(expected, str)
        assert expected == expected.lower()
        assert bytes.fromhex(expected).startswith(b"DMCF\x01\x00")


def test_shared_error_cases_map_to_distinct_python_types() -> None:
    document = json.loads((CORPUS / "errors.json").read_bytes())
    assert document["error_taxonomy_version"] == 1
    cases = load_cases("errors.json")
    python_types = {
        "unknown-dataset": UnknownDatasetError,
        "unsupported-registry": UnsupportedRegistryError,
        "unsupported-decoder": UnsupportedDecoderError,
        "artifact-unavailable": ArtifactUnavailableError,
        "artifact-offline": OfflineError,
        "retrieval-exhausted": RetrievalLocationsError,
        "artifact-integrity": ArtifactIntegrityError,
        "decoded-integrity": DecodedIntegrityError,
        "cache": CacheError,
        "decode": DecodeError,
    }

    assert {case["expected"] for case in cases} == set(python_types)
    assert len(set(python_types.values())) == len(python_types)
    for case in cases:
        assert set(case) == {"id", "expected"}
        assert isinstance(case["id"], str)
        assert python_types[case["expected"]].__module__ == "datamonger._errors"


@pytest.mark.parametrize(
    "case", load_cases("malformed.json"), ids=lambda case: case["id"]
)
def test_shared_malformed_decoder_cases_are_rejected(
    case: dict[str, object],
) -> None:
    document = json.loads((CORPUS / "malformed.json").read_bytes())
    assert document["error_taxonomy_version"] == 1
    assert set(case) == {
        "id",
        "decoder",
        "decoder_version",
        "input",
        "recipe",
        "expected",
    }
    assert case["decoder"] in {"delimited-text", "libsvm", "libsvm-split"}
    assert case["decoder_version"] == 1
    assert case["expected"] == "decode"
    recipe = case["recipe"]
    inputs = case["input"]
    assert isinstance(recipe, dict)

    input_paths: tuple[Path, ...]
    if case["decoder"] in {"delimited-text", "libsvm"}:
        assert isinstance(inputs, str)
        input_paths = (CORPUS / inputs,)
    else:
        assert isinstance(inputs, dict)
        assert set(inputs) == {"train", "test"}
        input_paths = (
            CORPUS / str(inputs["train"]),
            CORPUS / str(inputs["test"]),
        )
    assert all(path.is_file() for path in input_paths)

    with pytest.raises(DecodeError):
        if case["decoder"] == "delimited-text":
            decode_delimited_text(input_paths[0], recipe)
        elif case["decoder"] == "libsvm":
            decode_libsvm(input_paths[0], recipe)
        else:
            decode_libsvm_split(
                input_paths[0],
                input_paths[1],
                recipe,
            )


def test_every_initial_representation_round_trips_its_registry_golden(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    root = CORPUS.parent
    release = root / "registry/releases/test-0002"
    index = json.loads((release / "index.json").read_bytes())
    cases = {case["dataset"]: case for case in load_cases("cases.json")}
    selector = Registry(**json.loads((release / "selector.json").read_bytes()))
    monkeypatch.setattr(_api, "_load_registry", lambda *_args, **_kwargs: index)

    @contextmanager
    def retrieve(
        artifact: Mapping[str, Any],
        _cache_root: Path,
        *,
        offline: bool,
        store_root: Path | None,
    ) -> Iterator[Path]:
        assert offline and store_root is None
        digest = str(artifact["sha256"])
        path = CONFORMANCE_ARTIFACTS_BY_SHA256[digest]
        contents = path.read_bytes()
        assert len(contents) == artifact["size"]
        assert hashlib.sha256(contents).hexdigest() == digest
        yield path

    monkeypatch.setattr(_api, "_retrieve_artifact_lease", retrieve)

    registry_dataset_ids = {
        f"{dataset['source']}:{dataset['name']}@{dataset['version']}"
        for dataset in index["datasets"]
    }
    assert registry_dataset_ids == set(cases)
    for dataset in index["datasets"]:
        dataset_id = ":".join((dataset["source"], dataset["name"]))
        dataset_id = f"{dataset_id}@{dataset['version']}"
        result = fetch_data(
            dataset["name"],
            source=dataset["source"],
            version=dataset["version"],
            registry=selector,
            cache_dir=tmp_path,
            offline=True,
            return_info=True,
        )

        assert isinstance(result, FetchResult)
        assert result.info.verification == "decoded"
        assert result.info.canonical_digest == cases[dataset_id]["expected_sha256"]


@pytest.mark.parametrize(
    "case", load_cases("fuzz-regressions.json"), ids=lambda c: c["id"]
)
def test_committed_fuzz_regressions_are_decode_errors(
    case: dict[str, object], tmp_path: Path
) -> None:
    assert case["decoder_version"] == 1
    assert set(case) == {
        "id",
        "decoder",
        "decoder_version",
        "input_hex",
        "expected",
    }
    artifact = tmp_path / "fuzz-input"
    artifact.write_bytes(bytes.fromhex(str(case["input_hex"])))

    with pytest.raises(DecodeError):
        if case["decoder"] == "delimited-text":
            decode_delimited_text(
                artifact,
                OPTIONS | {"columns": [{"name": "x", "type": "string"}]},
            )
        else:
            decode_libsvm(artifact, LIBSVM_OPTIONS)


@settings(
    max_examples=100,
    deadline=None,
    suppress_health_check=[HealthCheck.function_scoped_fixture],
)
@given(raw=st.binary(max_size=96))
def test_arbitrary_libsvm_bytes_never_escape_the_decoder_contract(
    raw: bytes, tmp_path: Path
) -> None:
    artifact = tmp_path / "random.libsvm"
    artifact.write_bytes(raw)

    with suppress(DecodeError):
        decode_libsvm(artifact, LIBSVM_OPTIONS)
