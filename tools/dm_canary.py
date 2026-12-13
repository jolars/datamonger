"""Re-fetch and decode every dataset in an immutable registry release."""

from __future__ import annotations

import argparse
import json
import sys
import tempfile
from collections.abc import Mapping, Sequence
from dataclasses import dataclass
from pathlib import Path
from typing import Any, Literal, cast
from urllib.error import HTTPError

import dm_index
from dm_http import HostPacer

from datamonger._api import (
    _decode_leaf,
    _prepare_graph_representation,
    _prepare_representation,
    _prepare_row_splits,
    _validate_components,
    _verification_record,
)
from datamonger._cache import DownloadedFile, download_unverified
from datamonger._canonical import canonical_sha256
from datamonger._dense_text import decode_dense_text_splits
from datamonger._errors import (
    DatamongerError,
    DecodedIntegrityError,
    RegistryIntegrityError,
    UnsupportedDecoderError,
    UnsupportedRegistryError,
)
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
    Registry,
)
from datamonger._registry import validate_registry_selector
from datamonger._sparse_labels import decode_sparse_labels
from datamonger._splits import assemble_splits, decode_row_splits, split_recipes

ROOT = Path(__file__).resolve().parents[1]

CheckKind = Literal["registry", "location", "dataset"]
FailureKind = Literal["availability", "verification"]
VERIFICATION_FAILED = 10
AVAILABILITY_FAILED = 11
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


@dataclass(frozen=True)
class CanaryCheck:
    """The outcome of one registry, location, or decoded-data check."""

    kind: CheckKind
    message: str
    dataset_id: str | None = None
    artifact_name: str | None = None
    url: str | None = None
    failure: FailureKind | None = None

    @property
    def ok(self) -> bool:
        return self.failure is None

    def label(self) -> str:
        """Render the check target as a compact Markdown label."""

        if self.kind == "registry":
            return "registry index"
        if self.kind == "dataset":
            return f"dataset `{self.dataset_id}`"
        return (
            f"dataset `{self.dataset_id}`, artifact `{self.artifact_name}`, "
            f"location <{self.url}>"
        )


@dataclass(frozen=True)
class CanaryResult:
    """All checks from one uncached canary run."""

    release: str
    checks: tuple[CanaryCheck, ...]
    implementation: str = "Python reference client"

    @property
    def ok(self) -> bool:
        """Return whether every check passed."""

        return all(check.ok for check in self.checks)

    @property
    def exit_code(self) -> int:
        if any(check.failure == "verification" for check in self.checks):
            return VERIFICATION_FAILED
        return 0 if self.ok else AVAILABILITY_FAILED

    def render_markdown(self) -> str:
        """Render a report suitable for a terminal or GitHub issue."""

        passed = sum(check.ok for check in self.checks)
        failed = len(self.checks) - passed
        status = "PASSED" if self.ok else "FAILED"
        lines = [
            f"# Datamonger canary: {status}",
            "",
            f"- Release: `{self.release}`",
            f"- Implementation: {self.implementation}",
            f"- Checks: {passed} passed, {failed} failed",
        ]
        failures = [check for check in self.checks if not check.ok]
        if failures:
            lines.extend(("", "## Failures", ""))
            lines.extend(
                f"- {check.failure} · {check.label()}: {check.message}"
                for check in failures
            )
        lines.extend(("", "## Checks", ""))
        lines.extend(
            f"- {'PASS' if check.ok else 'FAIL'} — {check.label()}: {check.message}"
            for check in self.checks
        )
        return "\n".join(lines) + "\n"


def _mapping(value: object, field: str) -> Mapping[str, Any]:
    if not isinstance(value, Mapping) or not all(isinstance(key, str) for key in value):
        raise UnsupportedRegistryError(f"{field} must be an object with string keys")
    return cast(Mapping[str, Any], value)


def _sequence(value: object, field: str) -> Sequence[object]:
    if isinstance(value, (str, bytes)) or not isinstance(value, Sequence):
        raise UnsupportedRegistryError(f"{field} must be an array")
    return value


def _string(value: object, field: str) -> str:
    if not isinstance(value, str) or not value:
        raise UnsupportedRegistryError(f"{field} must be a nonempty string")
    return value


def _integer(value: object, field: str) -> int:
    if (
        isinstance(value, bool)
        or not isinstance(value, int)
        or value < 0
        or value > 2**53 - 1
    ):
        raise UnsupportedRegistryError(
            f"{field} must be a nonnegative exact JSON integer"
        )
    return value


def _read_selector(path: Path) -> Registry:
    try:
        value = json.loads(path.read_bytes())
    except (OSError, UnicodeDecodeError, json.JSONDecodeError) as error:
        raise ValueError(f"cannot read registry selector {path}: {error}") from error
    selector = _mapping(value, "registry selector")
    expected_fields = {"schema_version", "release", "index_sha256", "index_url"}
    if set(selector) != expected_fields:
        raise ValueError(
            "registry selector must contain exactly schema_version, release, "
            "index_sha256, and index_url"
        )
    registry = Registry(
        release=cast(str, selector["release"]),
        index_sha256=cast(str, selector["index_sha256"]),
        index_url=cast(str, selector["index_url"]),
        schema_version=selector["schema_version"],
    )
    validate_registry_selector(registry)
    return registry


def _read_index(path: Path, registry: Registry, root: Path) -> Mapping[str, Any]:
    try:
        value = json.loads(path.read_bytes())
    except (OSError, UnicodeDecodeError, json.JSONDecodeError) as error:
        raise UnsupportedRegistryError(
            f"verified registry index is invalid JSON: {error}"
        ) from error
    index = _mapping(value, "registry index")
    required = {"schema_version", "release", "defaults", "datasets"}
    allowed = required | {"errata"}
    if not required <= set(index) or not set(index) <= allowed:
        raise UnsupportedRegistryError(
            "registry index has missing or unsupported top-level fields"
        )
    index_schema = index.get("schema_version")
    if type(index_schema) is not int or not 1 <= index_schema <= 15:
        raise UnsupportedRegistryError(f"unsupported registry schema {index_schema!r}")
    if index.get("release") != registry.release:
        raise UnsupportedRegistryError(
            f"selected release {registry.release!r} does not match embedded release "
            f"{index.get('release')!r}"
        )
    _sequence(index.get("defaults"), "registry defaults")
    _sequence(index.get("errata", ()), "registry errata")
    identities: set[tuple[str, str, str]] = set()
    for raw_dataset in _sequence(index.get("datasets"), "registry datasets"):
        dataset = _mapping(raw_dataset, "registry dataset")
        schema = dataset.get("schema_version")
        if type(schema) is not int or not 1 <= schema <= index_schema:
            raise UnsupportedRegistryError(
                "manifest schema is incompatible with the index"
            )
        dm_index.validate_manifest(dataset, root=root)
        identity = _identity(dataset)
        if identity in identities:
            raise UnsupportedRegistryError(
                f"registry contains duplicate dataset {_dataset_id(dataset)}"
            )
        identities.add(identity)
    return index


def _identity(dataset: Mapping[str, Any]) -> tuple[str, str, str]:
    return (
        _string(dataset.get("source"), "dataset.source"),
        _string(dataset.get("name"), "dataset.name"),
        _string(dataset.get("version"), "dataset.version"),
    )


def _dataset_id(dataset: Mapping[str, Any]) -> str:
    source, name, version = _identity(dataset)
    return f"{source}:{name}@{version}"


def _detected_compression(path: Path) -> str:
    with path.open("rb") as source:
        prefix = source.read(4)
    if prefix.startswith(b"\x1f\x8b"):
        return "gzip"
    if len(prefix) == 4 and prefix[:3] == b"BZh" and prefix[3:4] in b"123456789":
        return "bzip2"
    return "none"


def _artifact_mismatch(
    downloaded: DownloadedFile,
    artifact: Mapping[str, Any],
    url: str,
) -> str | None:
    name = _string(artifact.get("name"), "artifact name")
    compression = _string(artifact.get("compression"), "artifact compression")
    actual_compression = _detected_compression(downloaded.path)
    if (
        compression == "gzip"
        and actual_compression == "none"
        and downloaded.content_coding in {"gzip", "x-gzip"}
    ):
        return (
            f"HTTP Content-Encoding removed declared gzip compression from {url}; "
            f"artifact {name!r} has the compressed-artifact compression hazard"
        )
    expected_size = _integer(artifact.get("size"), "artifact size")
    if downloaded.size != expected_size:
        return f"size mismatch: expected {expected_size}, received {downloaded.size}"
    expected_digest = _string(artifact.get("sha256"), "artifact SHA-256")
    if downloaded.sha256 != expected_digest:
        return (
            f"SHA-256 mismatch: expected {expected_digest}, "
            f"received {downloaded.sha256}"
        )
    return None


def _artifact_records(
    dataset: Mapping[str, Any],
) -> tuple[Mapping[str, Any], ...]:
    return tuple(
        _mapping(raw_artifact, "dataset artifact")
        for raw_artifact in _sequence(dataset.get("artifacts"), "dataset artifacts")
    )


def _decode_dataset(
    index: Mapping[str, Any],
    dataset: Mapping[str, Any],
    artifact_paths: Mapping[str, Path],
) -> str:
    representation = _mapping(dataset.get("representation"), "dataset representation")
    decoder = representation.get("decoder")
    decoded: Decoded
    if decoder == "named-splits" and representation.get("decoder_version") in (2, 3):
        (leaf, artifacts, options, compressions), version, ranges = _prepare_row_splits(
            dataset, representation
        )
        try:
            path = artifact_paths[artifacts[0]["name"]]
        except KeyError as error:
            raise DecodedIntegrityError(
                "no verified bytes for split artifact"
            ) from error
        decoded = decode_row_splits(
            path, options, compressions[0], version, ranges, decoder=leaf
        )
    elif decoder == "named-splits":
        if dataset.get("schema_version") not in range(4, 16):
            raise UnsupportedDecoderError("named-splits requires manifest schema 4")
        recipes = split_recipes(representation)
        children = []
        for recipe in recipes:
            child_decoder, child_artifacts, options, compressions = (
                _prepare_representation(
                    dataset,
                    {
                        "decoder": recipe["decoder"],
                        "decoder_version": recipe["decoder_version"],
                        "inputs": {"data": representation["inputs"][recipe["name"]]},
                        "options": recipe["options"],
                    },
                )
            )
            try:
                paths = [
                    artifact_paths[artifact["name"]] for artifact in child_artifacts
                ]
            except KeyError as error:
                raise DecodedIntegrityError(
                    "no verified bytes for split artifact"
                ) from error
            child = _decode_leaf(
                child_decoder, paths, options, compressions, recipe["decoder_version"]
            )
            assert isinstance(
                child,
                (
                    DecodedTable,
                    DecodedSparseDataset,
                    DecodedMultilabelSparseDataset,
                    DecodedRankingSparseDataset,
                ),
            )
            children.append(child)
        decoded = assemble_splits(recipes, children)
    else:
        is_graph = decoder in GRAPH_DECODERS
        if is_graph:
            decoder, artifacts, options, compressions = _prepare_graph_representation(
                cast(str, decoder), dataset, representation
            )
        else:
            decoder, artifacts, options, compressions = _prepare_representation(
                dataset, representation
            )
        try:
            paths = [artifact_paths[artifact["name"]] for artifact in artifacts]
        except KeyError as error:
            raise DecodedIntegrityError(
                "no location supplied verified bytes for artifact"
            ) from error
        if decoder == "sparse-label-join":
            decoded = decode_sparse_labels(paths, options, compressions)
        elif decoder == "dense-text-splits":
            decoded = decode_dense_text_splits(paths, options, compressions)
        elif is_graph:
            decoded = decode_graph(decoder, paths, options, compressions)
        else:
            decoded = _decode_leaf(
                decoder,
                paths,
                options,
                compressions,
                representation["decoder_version"],
                compute_digest=decoder == "npy",
            )
    expect = _mapping(representation.get("expect"), "representation expectation")
    _validate_components(
        decoded.components,
        _sequence(expect.get("components"), "expected components"),
    )
    record = _verification_record(index, dataset, expect)
    expected_digest = _string(record.get("digest"), "canonical digest")
    actual_digest = (
        decoded.canonical_digest
        if isinstance(decoded, DecodedArrays)
        else canonical_sha256(decoded.components)
    )
    if actual_digest is None or actual_digest != expected_digest:
        raise DecodedIntegrityError(
            f"decoded SHA-256 mismatch: expected {expected_digest}, "
            f"received {actual_digest}"
        )
    return actual_digest


def _registry_failure(
    registry: Registry, message: str, failure: FailureKind
) -> CanaryResult:
    return CanaryResult(
        release=registry.release,
        checks=(CanaryCheck(kind="registry", message=message, failure=failure),),
    )


def _download_location(
    url: str, directory: Path, pacer: HostPacer
) -> DownloadedFile | str:
    if not pacer.wait(url):
        return "request deferred because the host is in cooldown"
    try:
        return download_unverified(directory=directory, url=url)
    except (DatamongerError, OSError, ValueError) as error:
        cause = error.__cause__ if isinstance(error, DatamongerError) else error
        if isinstance(cause, HTTPError) and cause.headers is not None:
            pacer.observe(cause.geturl(), cause.code, cause.headers)
        return str(error)


def check(selector_path: Path, *, root: Path | None = None) -> CanaryResult:
    """Run uncached location and decoded-data checks for one release selector."""

    source_root = (root or ROOT).resolve()
    registry = _read_selector(selector_path)
    checks: list[CanaryCheck] = []
    pacer = HostPacer()
    with tempfile.TemporaryDirectory(prefix="dm-canary-") as temporary:
        directory = Path(temporary)
        downloaded_index = _download_location(registry.index_url, directory, pacer)
        if isinstance(downloaded_index, str):
            return _registry_failure(registry, downloaded_index, "availability")
        if downloaded_index.sha256 != registry.index_sha256:
            integrity_error = RegistryIntegrityError(
                "registry index SHA-256 mismatch: "
                f"expected {registry.index_sha256}, "
                f"received {downloaded_index.sha256}"
            )
            return _registry_failure(registry, str(integrity_error), "verification")
        try:
            index = _read_index(downloaded_index.path, registry, source_root)
        except (DatamongerError, OSError, ValueError) as error:
            return _registry_failure(registry, str(error), "verification")
        checks.append(
            CanaryCheck(
                kind="registry",
                message=f"verified SHA-256 {registry.index_sha256}",
            )
        )

        downloads_by_url: dict[str, DownloadedFile | str] = {}
        for raw_dataset in _sequence(index.get("datasets"), "registry datasets"):
            dataset = _mapping(raw_dataset, "registry dataset")
            dataset_id = _dataset_id(dataset)
            verified_paths: dict[str, Path] = {}
            for artifact in _artifact_records(dataset):
                artifact_name = _string(artifact.get("name"), "artifact name")
                downloads = _sequence(
                    artifact.get("downloads"), "artifact download locations"
                )
                for raw_download in downloads:
                    download = _mapping(raw_download, "artifact download")
                    url = _string(download.get("url"), "artifact download URL")
                    if url not in downloads_by_url:
                        downloads_by_url[url] = _download_location(
                            url, directory, pacer
                        )
                    downloaded = downloads_by_url[url]
                    if isinstance(downloaded, str):
                        checks.append(
                            CanaryCheck(
                                kind="location",
                                message=downloaded,
                                dataset_id=dataset_id,
                                artifact_name=artifact_name,
                                url=url,
                                failure="availability",
                            )
                        )
                        continue
                    mismatch = _artifact_mismatch(downloaded, artifact, url)
                    if mismatch is not None:
                        checks.append(
                            CanaryCheck(
                                kind="location",
                                message=mismatch,
                                dataset_id=dataset_id,
                                artifact_name=artifact_name,
                                url=url,
                                failure="verification",
                            )
                        )
                        continue
                    verified_paths.setdefault(artifact_name, downloaded.path)
                    checks.append(
                        CanaryCheck(
                            kind="location",
                            message=(
                                f"served {downloaded.size} registered bytes with "
                                f"SHA-256 {downloaded.sha256}"
                            ),
                            dataset_id=dataset_id,
                            artifact_name=artifact_name,
                            url=url,
                        )
                    )
            representation = _mapping(
                dataset.get("representation"), "dataset representation"
            )
            inputs = _mapping(representation.get("inputs"), "representation inputs")
            if not set(inputs.values()).issubset(verified_paths):
                continue
            try:
                canonical_digest = _decode_dataset(index, dataset, verified_paths)
            except (DatamongerError, OSError, ValueError) as error:
                checks.append(
                    CanaryCheck(
                        kind="dataset",
                        message=str(error),
                        dataset_id=dataset_id,
                        failure="verification",
                    )
                )
            else:
                checks.append(
                    CanaryCheck(
                        kind="dataset",
                        message=f"verified canonical SHA-256 {canonical_digest}",
                        dataset_id=dataset_id,
                    )
                )
    return CanaryResult(release=registry.release, checks=tuple(checks))


def main() -> int:
    """Run the upstream-verification command-line interface."""

    parser = argparse.ArgumentParser(prog="dm-canary")
    parser.add_argument("selector", type=Path, help="strong registry selector JSON")
    arguments = parser.parse_args()
    try:
        result = check(arguments.selector)
    except (DatamongerError, OSError, ValueError) as error:
        print(f"dm-canary: {error}", file=sys.stderr)
        return 2
    sys.stdout.write(result.render_markdown())
    return result.exit_code


if __name__ == "__main__":
    raise SystemExit(main())
