import json
from pathlib import Path

import numpy as np
import pandas as pd
import pytest
from test_dm_index import dm_index
from test_splits import CORPUS, seed

from datamonger import fetch_data
from datamonger.errors import (
    DecodedIntegrityError,
    DecodeError,
    UnsupportedDecoderError,
)


def cases():
    return json.loads((CORPUS / "rds.json").read_bytes())["cases"]


@pytest.mark.parametrize("compression", ["none", "gzip"])
def test_fetch_rds(tmp_path: Path, compression: str) -> None:
    for case in cases():
        manifest = case["manifest"]
        dm_index.validate_manifest(manifest)
        result = fetch_data(
            f"conformance:{manifest['name']}@1",
            registry=seed(case, tmp_path, compression),
            cache_dir=tmp_path,
            offline=True,
            return_info=True,
        )
        expected = manifest["representation"]["expect"]["verification"][0]["digest"]
        assert result.info.canonical_digest == expected
        if manifest["name"] == "rds-table":
            assert isinstance(result.data, pd.DataFrame)
            assert result.data["score"].isna().tolist() == [True, False, False]
            assert np.isnan(result.data["score"].iloc[1])
            assert result.data["label"].iloc[2] == ""
        else:
            assert isinstance(result.data, dict)
            assert result.data["columns"].tolist() == ["a", "b", "c"]
            assert result.data["X"].tolist() == [[1, 3, None], [2, 4, 6]]


@pytest.mark.parametrize(
    ("fault", "error"),
    [
        ("version", UnsupportedDecoderError),
        ("duplicate", UnsupportedDecoderError),
        ("missing", DecodeError),
        ("digest", DecodedIntegrityError),
    ],
)
def test_rds_fetch_errors(tmp_path, fault, error):
    case = cases()[1]
    recipe = case["manifest"]["representation"]
    components = recipe["options"]["components"]
    if fault == "version":
        recipe["decoder_version"] = 2
    elif fault == "duplicate":
        components[1]["name"] = components[0]["name"]
    elif fault == "missing":
        components[0]["path"] = ["absent"]
    else:
        recipe["expect"]["verification"][0]["digest"] = "0" * 64
    registry = seed(case, tmp_path)
    if error is UnsupportedDecoderError:
        artifact = case["manifest"]["artifacts"][0]
        (tmp_path / "objects" / "sha256" / artifact["sha256"]).unlink()
    with pytest.raises(error):
        fetch_data(
            "conformance:rds-arrays@1",
            registry=registry,
            cache_dir=tmp_path,
            offline=True,
        )
