import json
from pathlib import Path
from zipfile import ZIP_DEFLATED, ZipFile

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


def cases(decoder="rds"):
    return json.loads((CORPUS / f"{decoder}.json").read_bytes())["cases"]


@pytest.mark.parametrize("decoder", ["rds", "rdata"])
@pytest.mark.parametrize("compression", ["none", "gzip", "bzip2"])
def test_fetch_rds(tmp_path: Path, compression: str, decoder: str) -> None:
    for case in cases(decoder):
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
        if manifest["name"].endswith("-table"):
            assert isinstance(result.data, pd.DataFrame)
            assert result.data["score"].isna().tolist() == [True, False, False]
            assert np.isnan(result.data["score"].iloc[1])
            assert result.data["label"].iloc[2] == ""
        else:
            assert isinstance(result.data, dict)
            assert result.data["columns"].tolist() == ["a", "b", "c"]
            assert result.data["X"].tolist() == [[1, 3, None], [2, 4, 6]]


@pytest.mark.parametrize("decoder", ["rds", "rdata"])
@pytest.mark.parametrize(
    ("fault", "error"),
    [
        ("version", UnsupportedDecoderError),
        ("duplicate", UnsupportedDecoderError),
        ("missing", DecodeError),
        ("digest", DecodedIntegrityError),
    ],
)
def test_rds_fetch_errors(tmp_path, fault, error, decoder):
    case = cases(decoder)[1]
    recipe = case["manifest"]["representation"]
    components = recipe["options"]["components"]
    if fault == "version":
        recipe["decoder_version"] = 2
    elif fault == "duplicate":
        components[1]["name"] = components[0]["name"]
    elif fault == "missing":
        if decoder == "rdata":
            recipe["options"]["object"] = "absent"
        else:
            components[0]["path"] = ["absent"]
    else:
        recipe["expect"]["verification"][0]["digest"] = "0" * 64
    registry = seed(case, tmp_path)
    if error is UnsupportedDecoderError:
        artifact = case["manifest"]["artifacts"][0]
        (tmp_path / "objects" / "sha256" / artifact["sha256"]).unlink()
    with pytest.raises(error):
        fetch_data(
            f"conformance:{case['manifest']['name']}@1",
            registry=registry,
            cache_dir=tmp_path,
            offline=True,
        )


def test_workspace_fetch_from_zip(tmp_path: Path) -> None:
    case = cases("rdata")[1]
    manifest = case["manifest"]
    archive = tmp_path / "workspace.zip"
    member = "nested/arrays.rda"
    with ZipFile(archive, "w", compression=ZIP_DEFLATED) as zipped:
        zipped.write(CORPUS / case["artifact_paths"]["data"], member)
    case["artifact_paths"]["data"] = str(archive)
    manifest["artifacts"][0].update(compression="zip", member=member)

    result = fetch_data(
        "conformance:workspace-arrays@1",
        registry=seed(case, tmp_path),
        cache_dir=tmp_path,
        offline=True,
        return_info=True,
    )
    expected = manifest["representation"]["expect"]["verification"][0]["digest"]
    assert result.info.canonical_digest == expected
