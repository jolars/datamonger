"""Draft validated dataset manifests from retrieved and decoded artifacts."""

from __future__ import annotations

import argparse
import bz2
import copy
import gzip
import os
import sys
import tempfile
from collections.abc import Mapping, Sequence
from dataclasses import dataclass
from datetime import UTC, date, datetime
from pathlib import Path
from typing import Any, Protocol, cast

import dm_index
import numpy as np
import yaml

from datamonger import _native
from datamonger._api import (
    _artifact_compression,
    _decode_leaf,
    _prepare_graph_representation,
    _prepare_representation,
    _prepare_row_splits,
)
from datamonger._cache import DownloadedFile, download_unverified
from datamonger._canonical import canonical_sha256
from datamonger._dense_text import decode_dense_text_splits
from datamonger._dense_text import input_roles as dense_text_input_roles
from datamonger._errors import DatamongerError
from datamonger._graphs import GRAPH_DECODERS, decode_graph
from datamonger._models import (
    DecodedArrays,
    DecodedGraph,
    DecodedMultilabelSparseDataset,
    DecodedRankingSparseDataset,
    DecodedRds,
    DecodedSparseDataset,
    DecodedSparseDatasetSplit,
    DecodedSplits,
    DecodedTable,
    LogicalComponent,
    LogicalDenseArray,
    LogicalDenseMatrix,
    LogicalSparseMatrix,
    LogicalValueComponent,
)
from datamonger._npy import input_roles as npy_input_roles
from datamonger._sparse_labels import decode_sparse_labels
from datamonger._sparse_labels import input_roles as sparse_label_input_roles
from datamonger._splits import assemble_splits, decode_row_splits, split_recipes

ROOT = Path(__file__).resolve().parents[1]
_DERIVED_ARTIFACT_FIELDS = ("size", "sha256")

_SUPPORTED_DECODERS = {
    "delimited-text",
    "libsvm",
    "libsvm-split",
    "libsvm-multilabel",
    "svmlight-ranking",
    "named-splits",
    *GRAPH_DECODERS,
    "sparse-label-join",
    "dense-text-splits",
    "sparse-arff",
    "rds",
    "rdata",
    "xlsx",
    "parquet",
    "geo-table",
    "npy",
    "hdf5",
}
_SAMPLE_ROWS = 3
_SPARSE_SAMPLE_VALUES = 8
_SCALAR_LIMIT = 80

Decoded = (
    DecodedTable
    | DecodedMultilabelSparseDataset
    | DecodedRankingSparseDataset
    | DecodedSparseDataset
    | DecodedSparseDatasetSplit
    | DecodedSplits
    | DecodedGraph
    | DecodedRds
    | DecodedArrays
)


class _BinaryReader(Protocol):
    def read(self, size: int = -1) -> bytes: ...


@dataclass(frozen=True)
class AuthoringResult:
    """A completed manifest and its bounded human-review report."""

    manifest: dict[str, Any]
    report: str


def _mapping(value: object, field: str) -> dict[str, Any]:
    if not isinstance(value, dict) or not all(isinstance(key, str) for key in value):
        raise ValueError(f"{field} must be an object with string keys")
    return cast(dict[str, Any], value)


def _sequence(value: object, field: str) -> list[Any]:
    if not isinstance(value, list):
        raise ValueError(f"{field} must be an array")
    return value


def _string(value: object, field: str) -> str:
    if not isinstance(value, str) or not value:
        raise ValueError(f"{field} must be a nonempty string")
    return value


def _require_fields(record: Mapping[str, Any], fields: set[str], label: str) -> None:
    missing = fields - set(record)
    if missing:
        raise ValueError(f"{label} is missing required fields: {sorted(missing)}")


def _prepare_draft(source: Mapping[str, Any], retrieved_at: date) -> dict[str, Any]:
    manifest = copy.deepcopy(dict(source))
    _require_fields(
        manifest,
        {
            "schema_version",
            "source",
            "name",
            "version",
            "title",
            "description",
            "modality",
            "provenance",
            "license",
            "artifacts",
            "representation",
        },
        "manifest draft",
    )

    provenance = _mapping(manifest["provenance"], "provenance")
    if "retrieved_at" not in provenance:
        provenance["retrieved_at"] = retrieved_at.isoformat()

    artifacts = _sequence(manifest["artifacts"], "artifacts")
    if not artifacts:
        raise ValueError("artifacts must contain at least one artifact")
    names: set[str] = set()
    for index, raw_artifact in enumerate(artifacts):
        artifact = _mapping(raw_artifact, f"artifacts[{index}]")
        _require_fields(
            artifact,
            {"name", "format", "compression", "distribution", "downloads"},
            f"artifacts[{index}]",
        )
        name = _string(artifact["name"], f"artifacts[{index}].name")
        if name in names:
            raise ValueError(f"artifact names must be unique: {name!r}")
        names.add(name)
        compression = _string(artifact["compression"], f"artifact {name} compression")
        _artifact_compression(artifact)
        if compression == "zip" and manifest["schema_version"] not in range(11, 16):
            raise ValueError("ZIP artifacts require manifest schema 11 or later")
        if compression in ("xz", "tar.xz", "tar.bz2") and manifest[
            "schema_version"
        ] not in (13, 14, 15):
            raise ValueError("XZ and TAR artifacts require manifest schema 13")
        if artifact["distribution"] == "metadata-only":
            raise ValueError(f"artifact {name} is metadata-only and cannot be authored")
        downloads = _sequence(artifact["downloads"], f"artifact {name} downloads")
        if not downloads:
            raise ValueError(
                f"artifact {name} must have at least one download location"
            )
        for download_index, raw_download in enumerate(downloads):
            download = _mapping(
                raw_download, f"artifact {name} downloads[{download_index}]"
            )
            _string(download.get("url"), f"artifact {name} download URL")

    representation = _mapping(manifest["representation"], "representation")
    _require_fields(
        representation,
        {"decoder", "decoder_version", "inputs", "options"},
        "representation",
    )
    decoder = _string(representation["decoder"], "representation.decoder")
    supported_versions: tuple[int, ...] = (1, 2)
    if decoder == "delimited-text":
        supported_versions = (1, 2, 3, 4)
    elif decoder in ("npy", "hdf5", "sparse-arff", "dense-text-splits"):
        supported_versions = (1,)
    elif decoder in ("libsvm", "libsvm-split", "named-splits"):
        supported_versions = (1, 2, 3)
    if (
        decoder not in _SUPPORTED_DECODERS
        or type(representation["decoder_version"]) is not int
        or representation["decoder_version"] not in supported_versions
        or (
            decoder
            in {
                "libsvm-multilabel",
                "svmlight-ranking",
                *GRAPH_DECODERS,
                "sparse-label-join",
                "rds",
                "rdata",
                "xlsx",
                "parquet",
                "geo-table",
            }
            and representation["decoder_version"] != 1
        )
    ):
        raise ValueError(
            "dm-add supports delimited-text versions 1 through 4, libsvm and "
            "libsvm-split versions 1 through 3, named-splits versions 1 through 3, "
            "and version 1 of "
            "libsvm-multilabel, svmlight-ranking, graph-tables, hif, ahorn, "
            "sparse-label-join, rds, rdata, xlsx, parquet, geo-table, npy, hdf5, "
            "sparse-arff, and dense-text-splits"
        )
    inputs = _mapping(representation["inputs"], "representation.inputs")
    roles = {"train", "test"} if decoder == "libsvm-split" else {"data"}
    if decoder == "named-splits" and representation["decoder_version"] in (2, 3):
        _prepare_row_splits(manifest, representation)
    elif decoder == "named-splits":
        if manifest["schema_version"] not in range(4, 16):
            raise ValueError("named-splits requires manifest schema 4")
        roles = {split["name"] for split in split_recipes(representation)}
    if decoder == "sparse-label-join":
        roles = set(
            sparse_label_input_roles(
                _mapping(representation["options"], "representation.options")
            )
        )
    if decoder == "dense-text-splits":
        roles = set(dense_text_input_roles(representation["options"]))
    if decoder == "npy":
        roles = set(
            npy_input_roles(
                _mapping(representation["options"], "representation.options")
            )
        )
    if decoder == "graph-tables":
        roles = {"nodes", "edges"}
    if set(inputs) != roles:
        raise ValueError(f"representation inputs must be exactly {sorted(roles)}")
    for role, raw_artifact_name in inputs.items():
        artifact_name = _string(raw_artifact_name, f"representation.inputs.{role}")
        if artifact_name not in names:
            raise ValueError(
                f"representation input {role!r} refers to unknown artifact "
                f"{artifact_name!r}"
            )
    _mapping(representation["options"], "representation.options")
    if decoder in {
        "rds",
        "rdata",
        "xlsx",
        "parquet",
        "geo-table",
        "npy",
        "hdf5",
        "sparse-arff",
        "dense-text-splits",
    }:
        _prepare_representation(manifest, representation)
    if decoder == "ahorn":
        _prepare_graph_representation(decoder, manifest, representation)
    return manifest


def _detected_compression(path: Path) -> str:
    with path.open("rb") as source:
        prefix = source.read(6)
    if prefix.startswith(b"\x1f\x8b"):
        return "gzip"
    if len(prefix) >= 4 and prefix[:3] == b"BZh" and prefix[3:4] in b"123456789":
        return "bzip2"
    if prefix == b"\xfd7zXZ\x00":
        return "xz"
    return "none"


def _consume(source: _BinaryReader) -> None:
    while source.read(1024 * 1024):
        pass


def _validate_file_compression(
    path: Path, compression: str, artifact_name: str
) -> None:
    try:
        if compression == "gzip":
            with gzip.open(path, "rb") as source:
                _consume(source)
        elif compression == "bzip2":
            with bz2.open(path, "rb") as source:
                _consume(source)
        elif compression == "xz":
            _native.validate_xz_artifact(path)
    except (DatamongerError, EOFError, OSError) as error:
        raise ValueError(
            f"artifact {artifact_name} contains invalid {compression} data: {error}"
        ) from error


def _check_compression(
    downloaded: DownloadedFile,
    declared: str,
    artifact_name: str,
    url: str,
    *,
    member: str | None = None,
) -> None:
    if declared in ("zip", "tar.xz", "tar.bz2"):
        assert member is not None
        try:
            if declared == "zip":
                _native.validate_zip_member(downloaded.path, member)
            else:
                _native.validate_tar_member(downloaded.path, declared, member)
        except DatamongerError as error:
            raise ValueError(
                f"invalid {declared.upper()} member {member!r} "
                f"in artifact {artifact_name}: {error}"
            ) from error
        return
    actual = _detected_compression(downloaded.path)
    if actual != declared:
        if (
            declared == "gzip"
            and actual == "none"
            and downloaded.content_coding in {"gzip", "x-gzip"}
        ):
            raise ValueError(
                f"artifact {artifact_name} from {url} declares gzip compression, "
                f"but HTTP Content-Encoding removed it; this is a compressed-artifact "
                "compression hazard"
            )
        raise ValueError(
            f"artifact {artifact_name} declares compression {declared!r}, "
            f"but {url} is actually {actual}"
        )
    _validate_file_compression(downloaded.path, declared, artifact_name)


def _matching_derived(record: Mapping[str, Any], field: str, expected: object) -> None:
    if field not in record:
        return
    actual = record[field]
    if type(actual) is not type(expected) or actual != expected:
        name = _string(record.get("name"), "artifact name")
        raise ValueError(
            f"artifact {name} {field} does not match the retrieved bytes: "
            f"expected {actual!r}, received {expected!r}"
        )


def _with_artifact_derivatives(
    artifact: Mapping[str, Any], downloaded: DownloadedFile
) -> dict[str, Any]:
    _matching_derived(artifact, "size", downloaded.size)
    _matching_derived(artifact, "sha256", downloaded.sha256)
    result: dict[str, Any] = {}
    for key, value in artifact.items():
        if key in _DERIVED_ARTIFACT_FIELDS:
            continue
        result[key] = value
        if key == "compression":
            result["size"] = downloaded.size
            result["sha256"] = downloaded.sha256
    return result


def _retrieve_artifacts(
    manifest: dict[str, Any], directory: Path
) -> dict[str, DownloadedFile]:
    selected: dict[str, DownloadedFile] = {}
    completed_artifacts: list[dict[str, Any]] = []
    for raw_artifact in _sequence(manifest["artifacts"], "artifacts"):
        artifact = _mapping(raw_artifact, "artifact")
        name = _string(artifact["name"], "artifact.name")
        declared = _string(artifact["compression"], f"artifact {name} compression")
        first: DownloadedFile | None = None
        for raw_download in _sequence(
            artifact["downloads"], f"artifact {name} downloads"
        ):
            download = _mapping(raw_download, f"artifact {name} download")
            url = _string(download.get("url"), f"artifact {name} download URL")
            current = download_unverified(directory=directory, url=url)
            _check_compression(
                current, declared, name, url, member=artifact.get("member")
            )
            if first is None:
                first = current
            elif (current.size, current.sha256) != (first.size, first.sha256):
                raise ValueError(
                    f"artifact {name} from {url} does not match the other locations"
                )
        if first is None:  # pragma: no cover - draft validation rejects this first.
            raise ValueError(f"artifact {name} has no download locations")
        selected[name] = first
        completed_artifacts.append(_with_artifact_derivatives(artifact, first))
    manifest["artifacts"] = completed_artifacts
    return selected


def _decode(
    manifest: Mapping[str, Any], artifacts: Mapping[str, DownloadedFile]
) -> Decoded:
    representation = _mapping(manifest["representation"], "representation")
    decoder = _string(representation["decoder"], "representation.decoder")

    if decoder in ("sparse-label-join", "dense-text-splits"):
        _, selected, options, compressions = _prepare_representation(
            manifest, representation
        )
        paths = [artifacts[artifact["name"]].path for artifact in selected]
        if decoder == "dense-text-splits":
            return decode_dense_text_splits(paths, options, compressions)
        return decode_sparse_labels(paths, options, compressions)
    if decoder in GRAPH_DECODERS:
        decoder, selected, options, compressions = _prepare_graph_representation(
            decoder, manifest, representation
        )
        paths = [artifacts[artifact["name"]].path for artifact in selected]
        return decode_graph(decoder, paths, options, compressions)

    def decode(
        recipe: Mapping[str, Any],
    ) -> (
        DecodedTable
        | DecodedRds
        | DecodedArrays
        | DecodedSparseDataset
        | DecodedSparseDatasetSplit
        | DecodedMultilabelSparseDataset
        | DecodedRankingSparseDataset
    ):
        leaf, selected, leaf_options, compressions = _prepare_representation(
            manifest, recipe
        )
        return _decode_leaf(
            leaf,
            [artifacts[artifact["name"]].path for artifact in selected],
            leaf_options,
            compressions,
            recipe["decoder_version"],
            compute_digest=leaf in ("npy", "hdf5"),
        )

    if decoder == "named-splits" and representation["decoder_version"] in (2, 3):
        (leaf, selected, options, compressions), version, ranges = _prepare_row_splits(
            manifest, representation
        )
        return decode_row_splits(
            artifacts[selected[0]["name"]].path,
            options,
            compressions[0],
            version,
            ranges,
            decoder=leaf,
        )
    if decoder == "named-splits":
        recipes = split_recipes(representation)
        children = []
        for recipe in recipes:
            child = decode(
                {
                    **recipe,
                    "inputs": {"data": representation["inputs"][recipe["name"]]},
                },
            )
            assert not isinstance(
                child, (DecodedSparseDatasetSplit, DecodedRds, DecodedArrays)
            )
            children.append(child)
        return assemble_splits(recipes, children)
    return decode(representation)


def _component_record(component: LogicalValueComponent) -> dict[str, Any]:
    if isinstance(component, LogicalComponent):
        return {
            "name": component.name,
            "kind": "vector",
            "type": component.logical_type,
            "length": len(component.values),
        }
    if isinstance(component, LogicalDenseArray):
        return {
            "name": component.name,
            "kind": "dense_array",
            "type": component.logical_type,
            "shape": list(component.shape),
        }
    if isinstance(component, LogicalSparseMatrix):
        kind = "sparse_matrix"
    elif isinstance(component, LogicalDenseMatrix):
        kind = "dense_matrix"
    else:  # pragma: no cover - the type union is exhaustive.
        raise TypeError(f"unsupported logical component {type(component).__name__}")
    return {
        "name": component.name,
        "kind": kind,
        "type": component.logical_type,
        "rows": component.rows,
        "columns": component.columns,
    }


def _expectation(
    components: Sequence[LogicalValueComponent],
    *,
    version: int = 1,
    digest: str | None = None,
) -> dict[str, Any]:
    return {
        "components": [_component_record(component) for component in components],
        "verification": [
            {
                "canonical_form": version,
                "algorithm": "sha256",
                "digest": digest or canonical_sha256(components, version=version),
            }
        ],
    }


def _scalar(value: object) -> str:
    if isinstance(value, np.generic):
        value = value.item()
    rendered = repr(value)
    if len(rendered) > _SCALAR_LIMIT:
        return rendered[: _SCALAR_LIMIT - 3] + "..."
    return rendered


def _sample_indices(length: int) -> tuple[int, ...]:
    return tuple(
        sorted(
            set(range(min(_SAMPLE_ROWS, length)))
            | set(range(max(0, length - _SAMPLE_ROWS), length))
        )
    )


def _component_report(component: LogicalValueComponent) -> list[str]:
    record = _component_record(component)
    if isinstance(component, LogicalComponent):
        lines = [
            f"  {component.name}: vector {component.logical_type} "
            f"length={record['length']}"
        ]
        samples = []
        for index in _sample_indices(len(component.values)):
            value = (
                _scalar(component.values[index])
                if component.valid[index]
                else "<missing>"
            )
            samples.append(f"{index}={value}")
        lines.append(f"    samples: {', '.join(samples) if samples else '(empty)'}")
        return lines

    if isinstance(component, LogicalDenseArray):
        return [
            f"  {component.name}: dense_array {component.logical_type} "
            f"shape={component.shape}"
        ]

    lines = [
        f"  {component.name}: {record['kind']} {component.logical_type} "
        f"rows={component.rows} columns={component.columns}"
    ]
    if isinstance(component, LogicalSparseMatrix):
        for row in _sample_indices(component.rows):
            start = int(component.row_offsets[row])
            end = int(component.row_offsets[row + 1])
            pairs = [
                f"{int(component.column_indices[index])}:{_scalar(component.values[index])}"
                for index in range(start, min(end, start + _SPARSE_SAMPLE_VALUES))
            ]
            if end - start > _SPARSE_SAMPLE_VALUES:
                pairs.append("...")
            lines.append(f"    row {row}: {' '.join(pairs) if pairs else '(empty)'}")
    else:
        for row in _sample_indices(component.rows):
            pairs = []
            for column in _sample_indices(component.columns):
                index = row * component.columns + column
                value = (
                    _scalar(component.values[index])
                    if component.valid[index]
                    else "<missing>"
                )
                pairs.append(f"{column}:{value}")
            lines.append(f"    row {row}: {' '.join(pairs) if pairs else '(empty)'}")
    return lines


def _report(
    manifest: Mapping[str, Any], components: Sequence[LogicalValueComponent]
) -> str:
    lines = ["Artifacts:"]
    for raw_artifact in _sequence(manifest["artifacts"], "artifacts"):
        artifact = _mapping(raw_artifact, "artifact")
        lines.append(
            f"  {artifact['name']}: size={artifact['size']} "
            f"sha256={artifact['sha256']} compression={artifact['compression']} "
            f"locations={len(_sequence(artifact['downloads'], 'artifact downloads'))}"
        )
    lines.append("Components:")
    for component in components:
        lines.extend(_component_report(component))
    return "\n".join(lines)


def build(
    draft_path: Path,
    *,
    root: Path | None = None,
    retrieved_at: date | None = None,
) -> AuthoringResult:
    """Complete, decode, and validate one partial manifest draft."""

    source_root = (root or ROOT).resolve()
    draft = dm_index.load_yaml(draft_path)
    retrieval_date = retrieved_at or datetime.now(UTC).date()
    manifest = _prepare_draft(draft, retrieval_date)
    with tempfile.TemporaryDirectory(prefix="dm-add-") as temporary:
        artifacts = _retrieve_artifacts(manifest, Path(temporary))
        decoded = _decode(manifest, artifacts)
        expect = (
            _expectation(decoded.components, version=2, digest=decoded.canonical_digest)
            if isinstance(decoded, DecodedArrays)
            else _expectation(decoded.components)
        )
        representation = _mapping(manifest["representation"], "representation")
        if "expect" in representation and representation["expect"] != expect:
            raise ValueError(
                "representation.expect does not match the decoded components and digest"
            )
        representation["expect"] = expect
        dm_index.validate_manifest(manifest, root=source_root)
        report = _report(manifest, decoded.components)
    return AuthoringResult(manifest=manifest, report=report)


def _yaml_bytes(manifest: Mapping[str, Any]) -> bytes:
    rendered = yaml.dump(
        dict(manifest),
        Dumper=getattr(yaml, "CSafeDumper", yaml.SafeDumper),
        allow_unicode=True,
        sort_keys=False,
        width=88,
    )
    return rendered.encode("utf-8")


def _write_atomic(path: Path, contents: bytes, *, force: bool) -> None:
    path = path.resolve()
    path.parent.mkdir(parents=True, exist_ok=True)
    temporary_path: Path | None = None
    try:
        with tempfile.NamedTemporaryFile(
            mode="wb", dir=path.parent, prefix=f".{path.name}.", delete=False
        ) as temporary:
            temporary_path = Path(temporary.name)
            temporary.write(contents)
            temporary.flush()
            os.fsync(temporary.fileno())
        if force:
            os.replace(temporary_path, path)
        else:
            try:
                os.link(temporary_path, path)
            except FileExistsError:
                raise ValueError(f"output path already exists: {path}") from None
            temporary_path.unlink()
        temporary_path = None
    finally:
        if temporary_path is not None:
            temporary_path.unlink(missing_ok=True)


def main() -> int:
    """Run the manifest-authoring command-line interface."""

    parser = argparse.ArgumentParser(prog="dm-add")
    parser.add_argument("draft", type=Path)
    parser.add_argument("-o", "--output", type=Path)
    parser.add_argument(
        "--force", action="store_true", help="replace an existing output file"
    )
    arguments = parser.parse_args()
    if arguments.force and arguments.output is None:
        parser.error("--force requires --output")

    try:
        if (
            arguments.output is not None
            and arguments.output.exists()
            and not arguments.force
        ):
            raise ValueError(
                f"output path already exists: {arguments.output.resolve()}"
            )
        result = build(arguments.draft)
        contents = _yaml_bytes(result.manifest)
        if arguments.output is None:
            sys.stdout.buffer.write(contents)
        else:
            _write_atomic(arguments.output, contents, force=arguments.force)
        print(result.report, file=sys.stderr)
    except (DatamongerError, OSError, ValueError) as error:
        print(f"dm-add: {error}", file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
