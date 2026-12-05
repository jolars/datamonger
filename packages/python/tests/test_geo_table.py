import json
from pathlib import Path
from typing import Any

import pandas as pd
import pytest
from conftest import CORPUS
from test_dm_index import dm_index
from test_splits import seed

from datamonger import FetchResult, fetch_data

CASES = json.loads((CORPUS / "geo-table.json").read_bytes())["cases"]


@pytest.mark.parametrize("case", CASES, ids=lambda case: case["manifest"]["name"])
def test_fetch_geo_table(case: dict[str, Any], tmp_path: Path) -> None:
    manifest = case["manifest"]
    dm_index.validate_manifest(manifest)
    registry = seed(case, tmp_path, "gzip")
    result = fetch_data(
        f"conformance:{manifest['name']}@1",
        registry=registry,
        cache_dir=tmp_path,
        offline=True,
        return_info=True,
    )
    assert isinstance(result, FetchResult)
    assert isinstance(result.data, pd.DataFrame)
    expect = manifest["representation"]["expect"]
    assert result.info.canonical_digest == expect["verification"][0]["digest"]
    assert result.data.columns.tolist() == [c["name"] for c in expect["components"]]
    for column, values in zip(result.data.columns, case["values"], strict=True):
        assert result.data[column].tolist() == [
            pd.NA if value is None else value for value in values
        ]
