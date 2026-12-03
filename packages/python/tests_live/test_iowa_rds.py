import hashlib
import json
from pathlib import Path

from datamonger import Registry, fetch_data

CORPUS = Path(__file__).resolve().parents[3] / "tests" / "conformance"
URL = (
    "https://media.githubusercontent.com/media/IowaBiostat/data-sets/"
    "f6b782b919a76898dbc1f0421e96274ef6987b6d/spam/spam.rds"
)


def test_fetch_iowa_spambase(tmp_path: Path) -> None:
    template = json.loads((CORPUS / "rds.json").read_bytes())["cases"][1]["manifest"]
    identity = {"source": "iowabiostat", "name": "spam", "version": "1"}
    template.update(
        identity,
        title="Spambase",
        description="Iowa Biostatistics' training and test partitions of Spambase.",
        license={"status": "unknown"},
    )
    template["provenance"].update(
        provider="Iowa Biostatistics",
        upstream_name="spam",
        retrieved_at="2026-12-03",
        landing_page="https://iowabiostat.github.io/data-sets/spam/spam.html",
    )
    artifact = template["artifacts"][0]
    artifact.update(
        compression="gzip",
        size=170162,
        sha256="891b8057efa62c0ff7ccac107e32b5931d0e9918ad9245fa546cf8f0a214387b",
        downloads=[{"kind": "upstream", "url": URL}],
    )
    recipe = template["representation"]
    recipe["options"]["components"] = [
        {"name": name, "path": [name]} for name in ("X", "y", "Xtest", "ytest")
    ] + [{"name": "feature_names", "path": ["X"], "axis": "columns"}]
    digest = "9b641227c00b5ea5c4c10863c3a324b545cb89fc70fd9dc051d5990a2b88b869"
    recipe["expect"] = {
        "components": [
            {
                "name": "X",
                "kind": "dense_matrix",
                "type": "float64",
                "rows": 3000,
                "columns": 57,
            },
            {"name": "y", "kind": "vector", "type": "int64", "length": 3000},
            {
                "name": "Xtest",
                "kind": "dense_matrix",
                "type": "float64",
                "rows": 1601,
                "columns": 57,
            },
            {"name": "ytest", "kind": "vector", "type": "int64", "length": 1601},
            {"name": "feature_names", "kind": "vector", "type": "string", "length": 57},
        ],
        "verification": [
            {"algorithm": "sha256", "canonical_form": 1, "digest": digest}
        ],
    }
    index = json.dumps(
        {
            "schema_version": 13,
            "release": "iowa-rds-test",
            "datasets": [template],
            "defaults": [identity],
        }
    ).encode()
    index_digest = hashlib.sha256(index).hexdigest()
    registry_cache = tmp_path / "registries" / "sha256"
    registry_cache.mkdir(parents=True)
    (registry_cache / index_digest).write_bytes(index)
    registry = Registry("iowa-rds-test", index_digest, "https://example.invalid/index")
    result = fetch_data(
        "iowabiostat:spam", registry=registry, cache_dir=tmp_path, return_info=True
    )
    assert result.info.canonical_digest == digest
    assert isinstance(result.data, dict)
    assert result.data["X"].shape == (3000, 57)
    assert result.data["Xtest"].shape == (1601, 57)
    assert result.data["y"].sum() == 1194
    assert result.data["ytest"].sum() == 619
    assert result.data["feature_names"][0] == "word_freq_make"
