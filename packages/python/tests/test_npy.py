import copy
import json
from pathlib import Path

import numpy as np
import pytest
from conftest import CORPUS
from test_dm_index import dm_index
from test_splits import seed

from datamonger import fetch_data
from datamonger._canonical import canonical_bytes
from datamonger._npy import decode_npy
from datamonger.errors import DecodedIntegrityError

CASES = json.loads((CORPUS / "npy.json").read_bytes())["cases"]


@pytest.mark.parametrize("case", CASES)
def test_npy_fetch(case, tmp_path: Path) -> None:
    manifest = case["manifest"]
    dm_index.validate_manifest(manifest)
    reference = f"conformance:{manifest['name']}@1"
    result = fetch_data(
        reference,
        cache_dir=tmp_path,
        registry=seed(case, tmp_path, "gzip"),
        offline=True,
        return_info=True,
    )
    assert result.info.canonical_form == 2
    recipe = manifest["representation"]
    assert result.info.canonical_digest == recipe["expect"]["verification"][0]["digest"]
    assert isinstance(result.data, dict)
    paths = []
    for name in recipe["options"]["components"]:
        path = CORPUS / case["artifact_paths"][name]
        paths.append(path)
        expected = np.load(path, allow_pickle=False)
        np.testing.assert_array_equal(result.data[name], expected)
        assert result.data[name].dtype == expected.dtype.newbyteorder("=")
    decoded = decode_npy(
        paths, recipe["options"], ["none"] * len(paths), compute_digest=False
    )
    assert canonical_bytes(decoded.components, version=2).hex() == case["canonical_hex"]
    assert decoded.canonical_digest is None


@pytest.mark.parametrize("field", ["shape", "type", "digest"])
def test_npy_verification_failure(field: str, tmp_path: Path) -> None:
    case = copy.deepcopy(CASES[0])
    expect = case["manifest"]["representation"]["expect"]
    if field == "digest":
        expect["verification"][0]["digest"] = "0" * 64
    elif field == "shape":
        expect["components"][0]["shape"] = [2, 5, 4, 3]
    else:
        expect["components"][0]["type"] = "bool"
    registry = seed(case, tmp_path)
    kwargs = dict(cache_dir=tmp_path, registry=registry, offline=True)
    with pytest.raises(DecodedIntegrityError):
        fetch_data("conformance:sidd-arrays@1", **kwargs)
    result = fetch_data(
        "conformance:sidd-arrays@1", **kwargs, verify_decoded=False, return_info=True
    )
    assert result.info.verification == "artifact"
    assert result.info.canonical_digest is None
