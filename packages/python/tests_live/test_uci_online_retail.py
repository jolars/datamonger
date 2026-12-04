import hashlib
import json
from pathlib import Path

import yaml

from datamonger import Registry, fetch_data

ROOT = Path(__file__).resolve().parents[3]


def test_fetch_uci_online_retail(tmp_path: Path) -> None:
    manifest = yaml.safe_load(
        (ROOT / "registry/datasets/uci/online-retail-1.yaml").read_bytes()
    )
    identity = {key: manifest[key] for key in ("source", "name", "version")}
    release = "online-retail-test"
    index = json.dumps(
        {
            "schema_version": 13,
            "release": release,
            "datasets": [manifest],
            "defaults": [identity],
        }
    ).encode()
    digest = hashlib.sha256(index).hexdigest()
    directory = tmp_path / "registries/sha256"
    directory.mkdir(parents=True)
    (directory / digest).write_bytes(index)
    result = fetch_data(
        "uci:online-retail@1",
        registry=Registry(release, digest, "https://example.invalid/index"),
        cache_dir=tmp_path,
        return_info=True,
    )
    table = result.data
    assert table.shape == (541_909, 8)
    assert table.columns.tolist() == [
        "InvoiceNo",
        "StockCode",
        "Description",
        "Quantity",
        "InvoiceDate",
        "UnitPrice",
        "CustomerID",
        "Country",
    ]
    assert table["Description"].isna().sum() == 1_454
    assert table["CustomerID"].isna().sum() == 135_080
    assert table["InvoiceDate"].iloc[0] == "2010-12-01T08:26:00"
    assert table["InvoiceDate"].iloc[-1] == "2011-12-09T12:50:00"
    assert table["InvoiceNo"].iloc[141] == "C536379"
    assert table["StockCode"].iloc[0] == "85123A"
    assert table["StockCode"].iloc[1] == "71053"
    assert (
        result.info.canonical_digest
        == (manifest["representation"]["expect"]["verification"][0]["digest"])
    )
