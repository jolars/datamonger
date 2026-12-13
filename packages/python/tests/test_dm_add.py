from __future__ import annotations

import bz2
import copy
import gzip
import hashlib
import importlib.util
import json
import lzma
import struct
import sys
import threading
import zipfile
import zlib
from collections.abc import Callable, Iterator
from dataclasses import dataclass, field
from datetime import date
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from types import SimpleNamespace
from typing import Any

import pytest
import yaml
from conftest import (
    EXPECTED_DIGEST,
    FIXTURE,
    LIBSVM_FIXTURE,
    LIBSVM_OPTIONS,
    LIBSVM_SPLIT_DIGEST,
    OPTIONS,
)

from datamonger.errors import RetrievalError

ROOT = Path(__file__).resolve().parents[3]
TOOLS = ROOT / "tools"
if str(TOOLS) not in sys.path:
    sys.path.insert(0, str(TOOLS))
SPEC = importlib.util.spec_from_file_location("dm_add", TOOLS / "dm_add.py")
assert SPEC is not None and SPEC.loader is not None
dm_add = importlib.util.module_from_spec(SPEC)
sys.modules[SPEC.name] = dm_add
SPEC.loader.exec_module(dm_add)


@dataclass
class ServerState:
    bodies: dict[str, bytes] = field(default_factory=dict)
    headers: dict[str, dict[str, str | list[str]]] = field(default_factory=dict)
    requests: list[tuple[str, str | None]] = field(default_factory=list)


@pytest.fixture
def local_server() -> Iterator[tuple[str, ServerState]]:
    state = ServerState()

    class Handler(BaseHTTPRequestHandler):
        def do_GET(self) -> None:
            state.requests.append((self.path, self.headers.get("Accept-Encoding")))
            if self.path not in state.bodies:
                self.send_error(503)
                return
            body = state.bodies[self.path]
            self.send_response(200)
            self.send_header("Content-Length", str(len(body)))
            for name, value in state.headers.get(self.path, {}).items():
                for item in value if isinstance(value, list) else [value]:
                    self.send_header(name, item)
            self.end_headers()
            self.wfile.write(body)

        def log_message(self, format: str, *args: object) -> None:
            pass

    server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    host, port = server.server_address
    try:
        yield f"http://{host}:{port}", state
    finally:
        server.shutdown()
        thread.join()
        server.server_close()


def delimited_draft(base_url: str) -> dict[str, Any]:
    return {
        "schema_version": 1,
        "source": "fixture",
        "name": "mixed",
        "version": "1",
        "title": "Mixed logical types",
        "description": "A small conformance dataset.",
        "modality": "tabular",
        "provenance": {
            "provider": "Datamonger",
            "upstream_name": "mixed",
            "landing_page": f"{base_url}/",
        },
        "license": {"status": "unknown"},
        "artifacts": [
            {
                "name": "data",
                "format": "csv",
                "compression": "none",
                "distribution": "upstream-only",
                "downloads": [{"kind": "upstream", "url": f"{base_url}/mixed.csv"}],
            }
        ],
        "representation": {
            "decoder": "delimited-text",
            "decoder_version": 1,
            "inputs": {"data": "data"},
            "options": copy.deepcopy(OPTIONS),
        },
        "tasks": [
            {
                "name": "default",
                "type": "classification",
                "features": ["measurement", "count", "label"],
                "target": "enabled",
            }
        ],
    }


def write_draft(tmp_path: Path, draft: dict[str, Any]) -> Path:
    path = tmp_path / "draft.yaml"
    path.write_text(yaml.safe_dump(draft, sort_keys=False), encoding="utf-8")
    return path


@pytest.mark.parametrize("header", [True, False])
def test_build_derives_and_validates_delimited_manifest(
    tmp_path: Path, local_server: tuple[str, ServerState], header: bool
) -> None:
    base_url, state = local_server
    draft = delimited_draft(base_url)
    contents = FIXTURE.read_bytes()
    if not header:
        contents = contents.split(b"\n", 1)[1]
        draft["schema_version"] = 10
        draft["representation"]["decoder_version"] = 3
        draft["representation"]["options"]["header"] = False
    state.bodies["/mixed.csv"] = contents

    result = dm_add.build(
        write_draft(tmp_path, draft),
        root=ROOT,
        retrieved_at=date(2026, 9, 5),
    )

    artifact = result.manifest["artifacts"][0]
    assert artifact["size"] == len(contents)
    assert artifact["sha256"] == hashlib.sha256(contents).hexdigest()
    assert result.manifest["provenance"]["retrieved_at"] == "2026-09-05"
    assert result.manifest["representation"]["expect"] == {
        "components": [
            {
                "name": "measurement",
                "kind": "vector",
                "type": "float64",
                "length": 5,
            },
            {"name": "count", "kind": "vector", "type": "int64", "length": 5},
            {"name": "label", "kind": "vector", "type": "string", "length": 5},
            {"name": "enabled", "kind": "vector", "type": "bool", "length": 5},
        ],
        "verification": [
            {
                "canonical_form": 1,
                "algorithm": "sha256",
                "digest": EXPECTED_DIGEST,
            }
        ],
    }
    assert "measurement: vector float64 length=5" in result.report
    assert "<missing>" in result.report
    assert state.requests == [("/mixed.csv", "identity")]


def test_build_checks_every_location_and_rejects_disagreement(
    tmp_path: Path, local_server: tuple[str, ServerState]
) -> None:
    base_url, state = local_server
    contents = FIXTURE.read_bytes()
    state.bodies.update({"/first.csv": contents, "/second.csv": contents})
    draft = delimited_draft(base_url)
    draft["artifacts"][0]["downloads"] = [
        {"kind": "upstream", "url": f"{base_url}/first.csv"},
        {"kind": "upstream", "url": f"{base_url}/second.csv"},
    ]

    dm_add.build(write_draft(tmp_path, draft), root=ROOT)

    assert [request[0] for request in state.requests] == [
        "/first.csv",
        "/second.csv",
    ]

    state.requests.clear()
    state.bodies["/second.csv"] = contents + b"changed"
    with pytest.raises(ValueError, match="does not match the other locations"):
        dm_add.build(write_draft(tmp_path, draft), root=ROOT)


@pytest.mark.parametrize("field", ["size", "sha256"])
def test_build_rejects_stale_derived_artifact_values(
    tmp_path: Path,
    local_server: tuple[str, ServerState],
    field: str,
) -> None:
    base_url, state = local_server
    state.bodies["/mixed.csv"] = FIXTURE.read_bytes()
    draft = delimited_draft(base_url)
    draft["artifacts"][0][field] = 0 if field == "size" else "0" * 64

    with pytest.raises(ValueError, match=rf"artifact data {field}"):
        dm_add.build(write_draft(tmp_path, draft), root=ROOT)


def test_build_accepts_matching_existing_derived_values(
    tmp_path: Path, local_server: tuple[str, ServerState]
) -> None:
    base_url, state = local_server
    contents = FIXTURE.read_bytes()
    state.bodies["/mixed.csv"] = contents
    path = write_draft(tmp_path, delimited_draft(base_url))
    first = dm_add.build(path, root=ROOT, retrieved_at=date(2026, 9, 5))
    path.write_text(yaml.safe_dump(first.manifest, sort_keys=False), encoding="utf-8")

    second = dm_add.build(path, root=ROOT, retrieved_at=date(2026, 9, 6))

    assert second.manifest == first.manifest


def test_build_rejects_declared_compression_mismatch(
    tmp_path: Path, local_server: tuple[str, ServerState]
) -> None:
    base_url, state = local_server
    state.bodies["/mixed.csv"] = gzip.compress(FIXTURE.read_bytes())
    draft = delimited_draft(base_url)

    with pytest.raises(ValueError, match=r"declares compression 'none'.*actually gzip"):
        dm_add.build(write_draft(tmp_path, draft), root=ROOT)


@pytest.mark.parametrize(
    ("compression", "compress"),
    [("gzip", gzip.compress), ("bzip2", bz2.compress), ("xz", lzma.compress)],
)
def test_build_hashes_compressed_artifact_before_decoding(
    tmp_path: Path,
    local_server: tuple[str, ServerState],
    compression: str,
    compress: Callable[[bytes], bytes],
) -> None:
    base_url, state = local_server
    contents = compress(FIXTURE.read_bytes())
    state.bodies["/mixed.csv"] = contents
    draft = delimited_draft(base_url)
    draft["artifacts"][0]["compression"] = compression
    if compression == "xz":
        draft["schema_version"] = 13

    result = dm_add.build(write_draft(tmp_path, draft), root=ROOT)

    artifact = result.manifest["artifacts"][0]
    assert artifact["size"] == len(contents)
    assert artifact["sha256"] == hashlib.sha256(contents).hexdigest()
    assert (
        result.manifest["representation"]["expect"]["verification"][0]["digest"]
        == EXPECTED_DIGEST
    )


def test_build_removes_ordinary_http_gzip_before_hashing(
    tmp_path: Path, local_server: tuple[str, ServerState]
) -> None:
    base_url, state = local_server
    contents = FIXTURE.read_bytes()
    state.bodies["/mixed.csv"] = gzip.compress(contents)
    state.headers["/mixed.csv"] = {"Content-Encoding": "gzip"}

    result = dm_add.build(write_draft(tmp_path, delimited_draft(base_url)), root=ROOT)

    artifact = result.manifest["artifacts"][0]
    assert artifact["size"] == len(contents)
    assert artifact["sha256"] == hashlib.sha256(contents).hexdigest()


def test_build_rejects_mislabeled_content_encoding_hazard(
    tmp_path: Path, local_server: tuple[str, ServerState]
) -> None:
    base_url, state = local_server
    state.bodies["/mixed.csv.gz"] = gzip.compress(FIXTURE.read_bytes())
    state.headers["/mixed.csv.gz"] = {"Content-Encoding": "gzip"}
    draft = delimited_draft(base_url)
    artifact = draft["artifacts"][0]
    artifact["compression"] = "gzip"
    artifact["downloads"][0]["url"] = f"{base_url}/mixed.csv.gz"

    with pytest.raises(ValueError, match=r"Content-Encoding.*compression hazard"):
        dm_add.build(write_draft(tmp_path, draft), root=ROOT)


@pytest.mark.parametrize("decoder_version", [1, 2])
def test_build_supports_libsvm_split_and_reports_sparse_samples(
    tmp_path: Path, local_server: tuple[str, ServerState], decoder_version: int
) -> None:
    base_url, state = local_server
    test_contents = (
        ROOT / "tests/conformance/artifacts/small-test.svmlight"
    ).read_bytes()
    state.bodies.update(
        {"/train.libsvm": LIBSVM_FIXTURE.read_bytes(), "/test.svmlight": test_contents}
    )
    draft = delimited_draft(base_url)
    draft["name"] = "small_split"
    if decoder_version == 2:
        draft["schema_version"] = 5
        state.bodies["/train.libsvm"] = state.bodies["/train.libsvm"].replace(
            b"1:1.5 4:-2", b"1:1.5 3:0 4:-2"
        )
    draft["artifacts"] = [
        {
            "name": "train",
            "format": "libsvm",
            "compression": "none",
            "distribution": "upstream-only",
            "downloads": [{"kind": "upstream", "url": f"{base_url}/train.libsvm"}],
        },
        {
            "name": "test",
            "format": "svmlight",
            "compression": "none",
            "distribution": "upstream-only",
            "downloads": [{"kind": "upstream", "url": f"{base_url}/test.svmlight"}],
        },
    ]
    draft["representation"] = {
        "decoder": "libsvm-split",
        "decoder_version": decoder_version,
        "inputs": {"train": "train", "test": "test"},
        "options": copy.deepcopy(LIBSVM_OPTIONS),
    }
    draft["tasks"] = [
        {
            "name": "default",
            "type": "classification",
            "splits": {
                "train": {
                    "features": "train_features",
                    "target": "train_response",
                },
                "test": {
                    "features": "test_features",
                    "target": "test_response",
                },
            },
        }
    ]

    result = dm_add.build(write_draft(tmp_path, draft), root=ROOT)

    expect = result.manifest["representation"]["expect"]
    assert [component["name"] for component in expect["components"]] == [
        "train_features",
        "train_response",
        "test_features",
        "test_response",
    ]
    assert expect["verification"][0]["digest"] == LIBSVM_SPLIT_DIGEST
    assert "train_features: sparse_matrix float64 rows=2 columns=4" in result.report
    assert "0:" in result.report


def test_build_rejects_stale_expectation(
    tmp_path: Path, local_server: tuple[str, ServerState]
) -> None:
    base_url, state = local_server
    state.bodies["/mixed.csv"] = FIXTURE.read_bytes()
    draft = delimited_draft(base_url)
    draft["representation"]["expect"] = {
        "components": [
            {"name": "wrong", "kind": "vector", "type": "int64", "length": 1}
        ],
        "verification": [
            {"canonical_form": 1, "algorithm": "sha256", "digest": "0" * 64}
        ],
    }

    with pytest.raises(ValueError, match=r"representation.expect does not match"):
        dm_add.build(write_draft(tmp_path, draft), root=ROOT)


def test_build_rejects_duplicate_yaml_keys(tmp_path: Path) -> None:
    path = tmp_path / "draft.yaml"
    path.write_text("schema_version: 1\nschema_version: 1\n", encoding="utf-8")

    with pytest.raises(ValueError, match="duplicate YAML mapping key"):
        dm_add.build(path, root=ROOT)


def test_build_rejects_metadata_only_artifact(
    tmp_path: Path, local_server: tuple[str, ServerState]
) -> None:
    base_url, _ = local_server
    draft = delimited_draft(base_url)
    draft["artifacts"][0]["distribution"] = "metadata-only"

    with pytest.raises(ValueError, match="metadata-only"):
        dm_add.build(write_draft(tmp_path, draft), root=ROOT)


def test_build_rejects_non_http_download(
    tmp_path: Path, local_server: tuple[str, ServerState]
) -> None:
    base_url, _ = local_server
    draft = delimited_draft(base_url)
    draft["artifacts"][0]["downloads"][0]["url"] = FIXTURE.as_uri()

    with pytest.raises(RetrievalError, match="unsupported retrieval URL scheme"):
        dm_add.build(write_draft(tmp_path, draft), root=ROOT)


def test_build_reports_decoder_and_manifest_semantic_errors(
    tmp_path: Path, local_server: tuple[str, ServerState]
) -> None:
    base_url, state = local_server
    state.bodies["/mixed.csv"] = FIXTURE.read_bytes()
    draft = delimited_draft(base_url)
    draft["tasks"][0]["target"] = "unknown"

    with pytest.raises(ValueError, match="task refers to unknown component"):
        dm_add.build(write_draft(tmp_path, draft), root=ROOT)

    draft = delimited_draft(base_url)
    draft["representation"]["decoder"] = "unknown"
    with pytest.raises(ValueError, match="dm-add supports"):
        dm_add.build(write_draft(tmp_path, draft), root=ROOT)


def test_cli_writes_yaml_and_summary_to_separate_streams(
    tmp_path: Path,
    local_server: tuple[str, ServerState],
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    base_url, state = local_server
    state.bodies["/mixed.csv"] = FIXTURE.read_bytes()
    draft_path = write_draft(tmp_path, delimited_draft(base_url))
    monkeypatch.setattr("sys.argv", ["dm-add", str(draft_path)])

    assert dm_add.main() == 0

    captured = capsys.readouterr()
    output = yaml.safe_load(captured.out)
    assert output["representation"]["expect"]["verification"][0]["digest"] == (
        EXPECTED_DIGEST
    )
    assert "measurement: vector" in captured.err


def test_cli_refuses_to_replace_output_without_force(
    tmp_path: Path,
    local_server: tuple[str, ServerState],
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    base_url, state = local_server
    state.bodies["/mixed.csv"] = FIXTURE.read_bytes()
    draft_path = write_draft(tmp_path, delimited_draft(base_url))
    output_path = tmp_path / "manifest.yaml"
    output_path.write_text("original\n", encoding="utf-8")
    monkeypatch.setattr(
        "sys.argv", ["dm-add", str(draft_path), "--output", str(output_path)]
    )

    assert dm_add.main() == 2
    assert output_path.read_text(encoding="utf-8") == "original\n"
    captured = capsys.readouterr()
    assert captured.out == ""
    assert "already exists" in captured.err
    assert state.requests == []


def test_cli_force_replaces_output_atomically(
    tmp_path: Path,
    local_server: tuple[str, ServerState],
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    base_url, state = local_server
    state.bodies["/mixed.csv"] = FIXTURE.read_bytes()
    draft_path = write_draft(tmp_path, delimited_draft(base_url))
    output_path = tmp_path / "manifest.yaml"
    output_path.write_text("original\n", encoding="utf-8")
    monkeypatch.setattr(
        "sys.argv",
        [
            "dm-add",
            str(draft_path),
            "--output",
            str(output_path),
            "--force",
        ],
    )

    assert dm_add.main() == 0
    assert yaml.safe_load(output_path.read_text(encoding="utf-8"))["name"] == "mixed"


@pytest.mark.parametrize(
    "fixture", ["named-splits", "row-range-splits", "sparse-row-range-splits", "hdf5"]
)
def test_author_manifest_from_shared_fixture(
    tmp_path: Path, local_server: tuple[str, ServerState], fixture: str
) -> None:
    import json

    corpus = ROOT / "tests/conformance"
    document = json.loads((corpus / f"{fixture}.json").read_bytes())
    case = document.get("cases", [document])[0]
    dataset = case["manifest"]
    expected = copy.deepcopy(dataset["representation"]["expect"])
    base_url, state = local_server
    for artifact in dataset["artifacts"]:
        route = f"/{artifact['name']}"
        state.bodies[route] = (
            corpus / case["artifact_paths"][artifact["name"]]
        ).read_bytes()
        artifact["downloads"] = [{"kind": "upstream", "url": base_url + route}]
        artifact.pop("size")
        artifact.pop("sha256")
    dataset["representation"].pop("expect")
    result = dm_add.build(write_draft(tmp_path, dataset))
    assert result.manifest["representation"]["expect"] == expected
    assert expected["components"][0]["name"] in result.report
    assert expected["components"][-1]["name"] in result.report


@pytest.mark.parametrize(
    "case_id", ["graph", "hif-undirected", "hif-directed", "ahorn"]
)
def test_build_graph_manifest(
    tmp_path: Path, local_server: tuple[str, ServerState], case_id: str
) -> None:
    corpus = ROOT / "tests/conformance"
    cases = json.loads((corpus / "graphs.json").read_bytes())["cases"]
    case = next(case for case in cases if case["id"] == case_id)
    draft = case["manifest"]
    expected = draft["representation"].pop("expect")
    base_url, state = local_server
    for artifact in draft["artifacts"]:
        name = artifact["name"]
        route = f"/{name}"
        state.bodies[route] = (corpus / case["artifact_paths"][name]).read_bytes()
        artifact["downloads"] = [{"kind": "upstream", "url": base_url + route}]
        del artifact["size"], artifact["sha256"]

    result = dm_add.build(write_draft(tmp_path, draft), root=ROOT)
    assert result.manifest["representation"]["expect"] == expected


@pytest.mark.parametrize(
    "fault", ["trailing", "overlap", "truncated", "corrupt", "directory", None]
)
def test_zip_authoring_uses_native_member_validation(
    tmp_path: Path, fault: str | None
) -> None:
    filename = b"legacy.csv"
    member = "tést.csv"
    utf8_path = b"\x01" + struct.pack("<I", zlib.crc32(filename)) + member.encode()
    info = zipfile.ZipInfo(filename.decode())
    info.extra = struct.pack("<HH", 0x7075, len(utf8_path)) + utf8_path
    info.create_system = 0
    if fault == "directory":
        info.external_attr = 0x11  # Directory and read-only, with no trailing slash.
    path = tmp_path / "archive.zip"
    with zipfile.ZipFile(path, "w") as archive:
        archive.writestr(info, b"1,2\n", compress_type=zipfile.ZIP_DEFLATED)
        if fault == "trailing":
            archive.writestr("second.csv", b"3,4\n")
    content = bytearray(path.read_bytes())
    if fault in ("trailing", "overlap", "truncated"):
        central = content.index(b"PK\x01\x02")
        size = struct.unpack_from("<I", content, central + 20)[0]
        if fault in ("trailing", "overlap"):
            size += 1
        else:
            size -= 1
        struct.pack_into("<I", content, central + 20, size)
        path.write_bytes(content)
    elif fault == "corrupt":
        filename_size, extra_size = struct.unpack_from("<HH", content, 26)
        content[30 + filename_size + extra_size] = 0xFF
        path.write_bytes(content)
    downloaded = SimpleNamespace(path=path)
    if fault is None:
        dm_add._check_compression(
            downloaded, "zip", "data", "https://example.invalid", member=member
        )
    else:
        with pytest.raises(ValueError, match="invalid ZIP member"):
            dm_add._check_compression(
                downloaded, "zip", "data", "https://example.invalid", member=member
            )


@pytest.mark.parametrize("prefix", [b"", b"archive prelude"])
def test_zip_authoring_reads_cp437_names_with_zip64_local_headers(
    tmp_path: Path, prefix: bytes
) -> None:
    path = tmp_path / "archive.zip"
    with (
        zipfile.ZipFile(path, "w") as archive,
        archive.open("resume.csv", "w", force_zip64=True) as member,
    ):
        member.write(b"1,2\n")
    # Replace the ASCII name with its legacy encoding in both ZIP headers.
    path.write_bytes(
        prefix + path.read_bytes().replace(b"resume.csv", b"r\x82sum\x82.csv")
    )
    dm_add._check_compression(
        SimpleNamespace(path=path),
        "zip",
        "data",
        "https://example.invalid",
        member="résumé.csv",
    )


@pytest.mark.parametrize("decoder", ["rds", "rdata"])
def test_build_derives_rds_manifest(
    tmp_path: Path, local_server: tuple[str, ServerState], decoder: str
) -> None:
    base_url, state = local_server
    corpus = ROOT / "tests" / "conformance"
    case = json.loads((corpus / f"{decoder}.json").read_bytes())["cases"][1]
    draft = case["manifest"]
    artifact = draft["artifacts"][0]
    contents = gzip.compress(
        (corpus / case["artifact_paths"][artifact["name"]]).read_bytes(), mtime=0
    )
    state.bodies["/arrays.rds"] = contents
    artifact.update(
        compression="gzip",
        downloads=[{"kind": "upstream", "url": f"{base_url}/arrays.rds"}],
    )
    del artifact["size"], artifact["sha256"]
    expected = draft["representation"].pop("expect")

    result = dm_add.build(write_draft(tmp_path, draft), root=ROOT)
    assert result.manifest["representation"]["expect"] == expected
    assert "row 0: 0:1 1:3 2:<missing>" in result.report
    assert "row 1: 0:2 1:4 2:6" in result.report
    assert (
        result.manifest["artifacts"][0]["sha256"]
        == hashlib.sha256(contents).hexdigest()
    )


def test_build_derives_parquet_manifest(
    tmp_path: Path, local_server: tuple[str, ServerState]
) -> None:
    base_url, state = local_server
    corpus = ROOT / "tests" / "conformance"
    case = json.loads((corpus / "parquet.json").read_bytes())
    draft = case["manifest"]
    artifact = draft["artifacts"][0]
    contents = (corpus / case["artifact_paths"][artifact["name"]]).read_bytes()
    state.bodies["/table.parquet"] = contents
    artifact["downloads"] = [{"kind": "upstream", "url": f"{base_url}/table.parquet"}]
    expected_artifact = {key: artifact.pop(key) for key in ("size", "sha256")}
    expected = draft["representation"].pop("expect")

    result = dm_add.build(write_draft(tmp_path, draft), root=ROOT)
    assert result.manifest["representation"]["expect"] == expected
    assert all(
        result.manifest["artifacts"][0][key] == value
        for key, value in expected_artifact.items()
    )


def test_build_derives_gzip_geo_table_manifest(
    tmp_path: Path, local_server: tuple[str, ServerState]
) -> None:
    base_url, state = local_server
    corpus = ROOT / "tests" / "conformance"
    case = json.loads((corpus / "geo-table.json").read_bytes())["cases"][0]
    draft = case["manifest"]
    artifact = draft["artifacts"][0]
    contents = gzip.compress((corpus / case["artifact_paths"]["data"]).read_bytes())
    state.bodies["/matrix.txt.gz"] = contents
    artifact["compression"] = "gzip"
    artifact["downloads"] = [{"kind": "upstream", "url": f"{base_url}/matrix.txt.gz"}]
    del artifact["size"], artifact["sha256"]
    expected = draft["representation"].pop("expect")

    result = dm_add.build(write_draft(tmp_path, draft), root=ROOT)
    assert result.manifest["representation"]["expect"] == expected
    assert (
        result.manifest["artifacts"][0]["sha256"]
        == hashlib.sha256(contents).hexdigest()
    )


def test_build_derives_npy_shapes_and_canonical_form_2(
    tmp_path: Path, local_server: tuple[str, ServerState]
) -> None:
    base_url, state = local_server
    corpus = ROOT / "tests" / "conformance"
    case = json.loads((corpus / "npy.json").read_bytes())["cases"][0]
    draft = case["manifest"]
    for artifact in draft["artifacts"]:
        path = case["artifact_paths"][artifact["name"]]
        state.bodies[f"/{path}"] = (corpus / path).read_bytes()
        artifact["downloads"] = [{"kind": "upstream", "url": f"{base_url}/{path}"}]
        del artifact["size"], artifact["sha256"]
    expected = draft["representation"].pop("expect")

    result = dm_add.build(write_draft(tmp_path, draft), root=ROOT)
    assert result.manifest["representation"]["expect"] == expected
    assert "noisy: dense_array uint8 shape=(2, 4, 5, 3)" in result.report


def test_tar_authoring_validates_the_selected_member() -> None:
    root = Path(__file__).resolve().parents[3] / "tests" / "conformance"
    for case in json.loads((root / "tar-members.json").read_bytes())["cases"]:
        artifact = case["manifest"]["artifacts"][0]
        downloaded = SimpleNamespace(path=root / case["artifact_paths"]["data"])
        dm_add._check_compression(
            downloaded,
            artifact["compression"],
            "data",
            "https://example.invalid",
            member=artifact["member"],
        )
        with pytest.raises(ValueError, match="member not found"):
            dm_add._check_compression(
                downloaded,
                artifact["compression"],
                "data",
                "https://example.invalid",
                member="missing",
            )
