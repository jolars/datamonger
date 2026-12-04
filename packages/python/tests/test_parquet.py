import json
from pathlib import Path

import numpy as np
import pandas as pd
import pytest
from conftest import CORPUS
from test_dm_index import dm_index
from test_splits import seed

from datamonger import FetchResult, fetch_data
from datamonger.errors import (
    DecodedIntegrityError,
    DecodeError,
    UnsupportedDecoderError,
)

REFERENCE = "conformance:parquet-table@1"


def test_fetch_parquet(tmp_path: Path) -> None:
    case = json.loads((CORPUS / "parquet.json").read_bytes())
    manifest = case["manifest"]
    dm_index.validate_manifest(manifest)
    registry = seed(case, tmp_path)
    result = fetch_data(
        REFERENCE, registry=registry, cache_dir=tmp_path, offline=True, return_info=True
    )
    assert isinstance(result, FetchResult)
    assert result.info.verification == "decoded"
    assert result.info.artifact_digests["data"] == manifest["artifacts"][0]["sha256"]
    expect = manifest["representation"]["expect"]
    assert result.info.canonical_digest == expect["verification"][0]["digest"]
    assert isinstance(result.data, pd.DataFrame)
    assert result.data.columns.tolist() == [c["name"] for c in expect["components"]]
    assert result.data.dtypes.astype(str).tolist() == [
        "string",
        "Int64",
        "Float64",
        "boolean",
        "Float64",
        "Int64",
    ]
    assert np.signbit(result.data["score"].iloc[1])
    for component, values in zip(expect["components"], case["values"], strict=True):
        for actual, expected in zip(
            result.data[component["name"]], values, strict=True
        ):
            if expected is None:
                assert actual is pd.NA
            elif expected == "nan" and component["type"] == "float64":
                assert np.isnan(actual)
            elif component["type"] == "int64":
                assert actual == int(expected)
            else:
                assert actual == expected


@pytest.mark.parametrize("fault", ["version", "compression", "format", "duplicate"])
def test_parquet_rejects_bad_recipes_before_retrieval(
    tmp_path: Path, fault: str
) -> None:
    case = json.loads((CORPUS / "parquet.json").read_bytes())
    manifest = case["manifest"]
    recipe = manifest["representation"]
    artifact = manifest["artifacts"][0]
    if fault == "version":
        recipe["decoder_version"] = 2
    elif fault == "compression":
        artifact["compression"] = "gzip"
    elif fault == "format":
        artifact["format"] = "csv"
    else:
        recipe["options"]["columns"][1]["name"] = "label"
    with pytest.raises(ValueError):
        dm_index.validate_manifest(manifest)
    registry = seed(case, tmp_path)
    (tmp_path / "objects" / "sha256" / artifact["sha256"]).unlink()
    with pytest.raises(UnsupportedDecoderError):
        fetch_data(REFERENCE, registry=registry, cache_dir=tmp_path, offline=True)


@pytest.mark.parametrize("fault", ["order", "type", "truncated"])
def test_parquet_rejects_bad_files_with_decoded_verification_disabled(
    tmp_path: Path, fault: str
) -> None:
    case = json.loads((CORPUS / "parquet.json").read_bytes())
    columns = case["manifest"]["representation"]["options"]["columns"]
    if fault == "order":
        columns.reverse()
    elif fault == "type":
        columns[0]["type"] = "int64"
    else:
        source = CORPUS / case["artifact_paths"]["data"]
        path = tmp_path / "truncated.parquet"
        path.write_bytes(source.read_bytes()[:-1])
        case["artifact_paths"]["data"] = str(path)
    with pytest.raises(DecodeError):
        fetch_data(
            REFERENCE,
            registry=seed(case, tmp_path),
            cache_dir=tmp_path,
            offline=True,
            verify_decoded=False,
        )


def test_parquet_verifies_decoded_digest(tmp_path: Path) -> None:
    case = json.loads((CORPUS / "parquet.json").read_bytes())
    expect = case["manifest"]["representation"]["expect"]
    expect["verification"][0]["digest"] = "0" * 64
    with pytest.raises(DecodedIntegrityError):
        fetch_data(
            REFERENCE, registry=seed(case, tmp_path), cache_dir=tmp_path, offline=True
        )
