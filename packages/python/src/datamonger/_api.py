"""Public retrieval API for the Python vertical proof."""

from __future__ import annotations

import json
from collections.abc import Iterator, Mapping, Sequence
from contextlib import ExitStack, contextmanager
from pathlib import Path
from typing import Any, Literal, overload

from datamonger import _native
from datamonger._cache import (
    _matches,
    _validate_object_identity,
    default_cache_root,
    verified_cache_lease,
    verified_download_lease,
)
from datamonger._canonical import canonical_sha256
from datamonger._citations import citation_metadata, citation_text, select_citations
from datamonger._decode import (
    decode_delimited_text,
    decode_geo_table,
    decode_parquet,
    decode_xlsx,
)
from datamonger._decode_libsvm import (
    decode_libsvm,
    decode_libsvm_multilabel,
    decode_libsvm_split,
    decode_sparse_arff,
    decode_svmlight_ranking,
)
from datamonger._decoder_options import delimited_options, libsvm_options
from datamonger._dense_text import decode_dense_text_splits
from datamonger._dense_text import input_roles as dense_text_input_roles
from datamonger._errors import (
    ArtifactIntegrityError,
    ArtifactSelectionError,
    ArtifactUnavailableError,
    DecodedIntegrityError,
    OfflineError,
    RetrievalError,
    RetrievalLocationsError,
    UnsupportedDecoderError,
    UnsupportedRegistryError,
)
from datamonger._graphs import GRAPH_DECODERS, decode_graph, validate_graph_options
from datamonger._models import (
    DataInfo,
    DatasetData,
    DecodedArrays,
    DecodedGraph,
    DecodedMultilabelSparseDataset,
    DecodedRankingSparseDataset,
    DecodedRds,
    DecodedSparseDataset,
    DecodedSparseDatasetSplit,
    DecodedSplits,
    DecodedTable,
    FetchInfo,
    FetchResult,
    LogicalComponent,
    LogicalDenseArray,
    LogicalDenseMatrix,
    LogicalSparseMatrix,
    LogicalValueComponent,
    Pathish,
    Registry,
)
from datamonger._npy import decode_hdf5, decode_npy
from datamonger._npy import input_roles as npy_input_roles
from datamonger._preprocessing import preprocessing_metadata
from datamonger._rds import decode_rds, validate_rds_options
from datamonger._registry import (
    load_registry,
    parse_dataset_reference,
    resolve_dataset,
)
from datamonger._selection import active_registry
from datamonger._sparse_labels import decode_sparse_labels
from datamonger._sparse_labels import input_roles as sparse_label_input_roles
from datamonger._sparse_labels import (
    validate_artifacts as validate_sparse_label_artifacts,
)
from datamonger._splits import (
    RowSplit,
    assemble_splits,
    decode_row_splits,
    row_split_recipe,
    split_recipes,
)
from datamonger._store import probe_store, selected_store, store_fallback
from datamonger._validate import (
    require_array,
    require_integer,
    require_mapping,
    require_string,
)

_BUNDLED_STORE = Path(__file__).with_name("_data")


def _object(value: object, field: str) -> Mapping[str, Any]:
    return require_mapping(value, field, UnsupportedRegistryError)


def _array(value: object, field: str) -> Sequence[object]:
    return require_array(value, field, UnsupportedRegistryError)


def _string(value: object, field: str) -> str:
    return require_string(value, field, UnsupportedRegistryError)


def _integer(value: object, field: str) -> int:
    integer = require_integer(value, field, UnsupportedRegistryError)
    if not 0 <= integer <= 2**53 - 1:
        raise UnsupportedRegistryError(f"{field} must be an exact JSON integer")
    return integer


def _load_registry(
    registry: Registry,
    cache_root: Path | None,
    *,
    offline: bool,
    store_root: Path | None = None,
) -> Mapping[str, Any]:
    if store_root is not None:
        return load_registry(
            registry, cache_root, offline=offline, store_root=store_root
        )
    if offline:
        return load_registry(registry, cache_root, offline=True)
    return load_registry(registry, cache_root)


def _artifacts(dataset: Mapping[str, Any]) -> list[Mapping[str, Any]]:
    return [
        _object(raw_artifact, "artifact")
        for raw_artifact in _array(dataset.get("artifacts"), "dataset.artifacts")
    ]


def _available_artifacts(artifacts: Sequence[Mapping[str, Any]]) -> str:
    return ", ".join(
        _string(artifact.get("name"), "artifact name") for artifact in artifacts
    )


def _select_artifact(
    dataset: Mapping[str, Any], artifact_name: str | None
) -> Mapping[str, Any]:
    artifacts = _artifacts(dataset)
    available = _available_artifacts(artifacts)
    if artifact_name is None:
        if len(artifacts) == 1:
            return artifacts[0]
        raise ArtifactSelectionError(
            f"artifact name is required; available artifacts: {available or '(none)'}"
        )
    for artifact in artifacts:
        if artifact.get("name") == artifact_name:
            return artifact
    raise ArtifactSelectionError(
        f"unknown artifact {artifact_name!r}; "
        f"available artifacts: {available or '(none)'}"
    )


def _artifacts_for_representation(
    dataset: Mapping[str, Any],
    representation: Mapping[str, Any],
    roles: Sequence[str],
) -> tuple[Mapping[str, Any], ...]:
    inputs = _object(representation.get("inputs"), "representation.inputs")
    if set(inputs) != set(roles):
        raise UnsupportedRegistryError(
            f"representation inputs must be exactly {list(roles)!r}"
        )
    artifacts = _artifacts(dataset)
    if dataset.get("schema_version") not in (11, 12, 13, 14, 15) and any(
        artifact.get("compression") == "zip" or "member" in artifact
        for artifact in artifacts
    ):
        raise UnsupportedDecoderError(
            "ZIP artifact compression requires manifest schema 11 or later"
        )
    if dataset.get("schema_version") not in (13, 14, 15) and any(
        artifact.get("compression") in ("xz", "tar.xz", "tar.bz2")
        for artifact in artifacts
    ):
        raise UnsupportedDecoderError(
            "XZ and TAR artifact compression require manifest schema 13"
        )
    selected: list[Mapping[str, Any]] = []
    for role in roles:
        artifact_name = _string(inputs.get(role), f"representation.inputs.{role}")
        for artifact in artifacts:
            if artifact.get("name") == artifact_name:
                selected.append(artifact)
                break
        else:
            raise UnsupportedRegistryError(
                f"representation input refers to unknown artifact {artifact_name!r}"
            )
    return tuple(selected)


def _libsvm_compression(artifact: Mapping[str, Any]) -> str:
    artifact_format = artifact.get("format")
    if artifact_format not in {"libsvm", "svmlight"}:
        raise UnsupportedDecoderError(
            "LIBSVM decoding requires a LIBSVM or SVMLight artifact"
        )
    return _artifact_compression(artifact)


def _artifact_compression(artifact: Mapping[str, Any]) -> str:
    compression = artifact.get("compression")
    member = artifact.get("member")
    if (
        compression in ("zip", "tar.xz", "tar.bz2")
        and isinstance(member, str)
        and member
        and "\0" not in member
    ):
        return str(compression) + ":" + member
    if (
        "member" not in artifact
        and isinstance(compression, str)
        and compression in ("none", "gzip", "bzip2", "xz")
    ):
        return compression
    raise UnsupportedDecoderError("invalid artifact compression or archive member")


@contextmanager
def _retrieve_artifact_lease(
    artifact: Mapping[str, Any],
    cache_root: Path | None,
    *,
    offline: bool,
    store_root: Path | None = None,
) -> Iterator[Path]:
    artifact_name = _string(artifact.get("name"), "artifact name")
    distribution = artifact.get("distribution")
    if distribution == "metadata-only":
        raise ArtifactUnavailableError(
            f"artifact {artifact_name!r} is metadata-only and cannot be retrieved"
        )
    if distribution not in {"mirror", "upstream-only"}:
        raise UnsupportedRegistryError(
            f"artifact {artifact_name!r} has unsupported distribution {distribution!r}"
        )
    downloads = _array(artifact.get("downloads"), "artifact.downloads")
    if not downloads:
        raise UnsupportedRegistryError("artifact declares no download locations")
    digest = _string(artifact.get("sha256"), "artifact SHA-256")
    size = _integer(artifact.get("size"), "artifact size")
    _validate_object_identity(digest, size, ArtifactIntegrityError)

    def verified(candidate: Path) -> Path | None:
        return candidate if _matches(candidate, digest, size) else None

    path, reason = probe_store(
        store_root,
        "artifacts",
        digest,
        verified,
    )
    if path is None:
        path, _ = probe_store(_BUNDLED_STORE, "artifacts", digest, verified)
    if path is not None:
        yield path
        return
    with ExitStack() as stack:
        with store_fallback(reason):
            path = stack.enter_context(
                _cache_artifact_lease(
                    downloads, cache_root, artifact_name, digest, size, offline=offline
                )
            )
        yield path


@contextmanager
def _cache_artifact_lease(
    downloads: Sequence[object],
    cache_root: Path | None,
    artifact_name: str,
    digest: str,
    size: int,
    *,
    offline: bool,
) -> Iterator[Path]:
    if cache_root is None:
        cache_root = default_cache_root()
    if offline:
        with verified_cache_lease(
            cache_root=cache_root,
            namespace="objects",
            digest=digest,
            size=size,
            integrity_error=ArtifactIntegrityError,
            unavailable_error=OfflineError,
            description=f"artifact {artifact_name!r}",
            progress_subject=artifact_name,
        ) as path:
            yield path
        return
    # Locations are tried in manifest order; a transport error or an integrity
    # mismatch moves on to the next location, and the final error must still
    # distinguish unavailability from an integrity failure.
    failures: list[str] = []
    integrity_failure = False
    for raw_download in downloads:
        download = _object(raw_download, "artifact download")
        if download.get("kind") not in {"mirror", "upstream"}:
            raise UnsupportedRegistryError("unsupported artifact download kind")
        url = _string(download.get("url"), "artifact download URL")
        stack = ExitStack()
        try:
            path = stack.enter_context(
                verified_download_lease(
                    cache_root=cache_root,
                    namespace="objects",
                    url=url,
                    digest=digest,
                    size=size,
                    integrity_error=ArtifactIntegrityError,
                    progress_subject=artifact_name,
                )
            )
        except RetrievalError as error:
            stack.close()
            integrity_failure |= isinstance(error, ArtifactIntegrityError)
            failures.append(f"{url}: {error}")
        else:
            with stack:
                yield path
            return
    failed = ArtifactIntegrityError if integrity_failure else RetrievalLocationsError
    raise failed(f"all retrieval locations failed: {'; '.join(failures)}")


def fetch_artifact(
    name: str,
    *,
    source: str | None = None,
    version: str | None = None,
    artifact: str | None = None,
    registry: Registry | None = None,
    cache_dir: Pathish | None = None,
    store_dir: Pathish | None = None,
    offline: bool = False,
) -> Path:
    """Resolve and retrieve one verified artifact without decoding it.

    Use ``source:name`` or ``source:name@version``. You can drop the
    ``datamonger:`` prefix for curated datasets. To supply ``source``
    separately, pass a bare name. Omit ``version`` when the reference
    includes it. An omitted version selects the registry default.

    ``artifact`` may be omitted only when the resolved dataset version declares
    exactly one artifact. An explicit registry overrides session and project
    selection. ``offline=True`` permits verified cache hits but performs no
    network requests.
    """

    source, name, version = parse_dataset_reference(
        name, source=source, version=version
    )
    cache_root = Path(cache_dir) if cache_dir is not None else None
    selected_registry = registry if registry is not None else active_registry()
    store_root = selected_store(store_dir)
    index = _load_registry(
        selected_registry, cache_root, offline=offline, store_root=store_root
    )
    dataset = resolve_dataset(index, source=source, name=name, version=version)
    selected_artifact = _select_artifact(dataset, artifact)
    with _retrieve_artifact_lease(
        selected_artifact, cache_root, offline=offline, store_root=store_root
    ) as path:
        return path


def _records(value: object, field: str) -> tuple[Mapping[str, Any], ...]:
    return tuple(dict(_object(record, field)) for record in _array(value, field))


def _optional_records(value: object, field: str) -> tuple[Mapping[str, Any], ...]:
    return () if value is None else _records(value, field)


def _data_info(
    dataset: Mapping[str, Any],
    *,
    registry: Registry,
) -> DataInfo:
    source = _string(dataset.get("source"), "dataset.source")
    name = _string(dataset.get("name"), "dataset.name")
    version = _string(dataset.get("version"), "dataset.version")
    representation = dict(
        _object(dataset.get("representation"), "dataset.representation")
    )
    expect = _object(representation.get("expect"), "representation.expect")
    citations, instructions = citation_metadata(dataset)
    return DataInfo(
        dataset_id=f"{source}:{name}@{version}",
        source=source,
        name=name,
        version=version,
        registry_release=registry.release,
        registry_index_sha256=registry.index_sha256,
        title=_string(dataset.get("title"), "dataset.title"),
        description=_string(dataset.get("description"), "dataset.description"),
        modality=_string(dataset.get("modality"), "dataset.modality"),
        provenance=dict(_object(dataset.get("provenance"), "dataset.provenance")),
        license=dict(_object(dataset.get("license"), "dataset.license")),
        artifacts=tuple(dict(artifact) for artifact in _artifacts(dataset)),
        representation=representation,
        expected_components=_records(
            expect.get("components"), "representation.expect.components"
        ),
        verification_records=_records(
            expect.get("verification"), "representation.expect.verification"
        ),
        related=_optional_records(dataset.get("related"), "dataset.related"),
        tasks=_optional_records(dataset.get("tasks"), "dataset.tasks"),
        citations=citations,
        citation_instructions=instructions,
        preprocessing=preprocessing_metadata(dataset),
    )


def data_info(
    name: str,
    *,
    source: str | None = None,
    version: str | None = None,
    registry: Registry | None = None,
    cache_dir: Pathish | None = None,
    store_dir: Pathish | None = None,
    offline: bool = False,
) -> DataInfo:
    """Return registry metadata for the version selected by fetch resolution.

    Use ``source:name`` or ``source:name@version``. You can drop the
    ``datamonger:`` prefix for curated datasets. To supply ``source``
    separately, pass a bare name. Omit ``version`` when the reference
    includes it. An omitted version selects the registry default.

    This operation retrieves only the selected registry index. An explicit
    registry overrides session and project selection, and ``offline=True``
    permits a bundled or verified cached index without network requests.
    """

    source, name, version = parse_dataset_reference(
        name, source=source, version=version
    )
    cache_root = Path(cache_dir) if cache_dir is not None else None
    selected_registry = registry if registry is not None else active_registry()
    store_root = selected_store(store_dir)
    index = _load_registry(
        selected_registry, cache_root, offline=offline, store_root=store_root
    )
    dataset = resolve_dataset(index, source=source, name=name, version=version)
    return _data_info(dataset, registry=selected_registry)


@overload
def cite_data(
    name: str,
    *,
    source: str | None = None,
    version: str | None = None,
    registry: Registry | None = None,
    cache_dir: Pathish | None = None,
    store_dir: Pathish | None = None,
    offline: bool = False,
    include_all: bool = False,
    format: Literal["text"] = "text",
) -> str: ...


@overload
def cite_data(
    name: str,
    *,
    source: str | None = None,
    version: str | None = None,
    registry: Registry | None = None,
    cache_dir: Pathish | None = None,
    store_dir: Pathish | None = None,
    offline: bool = False,
    include_all: bool = False,
    format: Literal["records"],
) -> tuple[Mapping[str, Any], ...]: ...


def cite_data(
    name: str,
    *,
    source: str | None = None,
    version: str | None = None,
    registry: Registry | None = None,
    cache_dir: Pathish | None = None,
    store_dir: Pathish | None = None,
    offline: bool = False,
    include_all: bool = False,
    format: Literal["text", "records"] = "text",
) -> str | tuple[Mapping[str, Any], ...]:
    """Return curated citations without retrieving dataset artifacts.

    Select references explicitly marked as recommended by upstream. If no
    recommendation flags are recorded, return all references and state that
    the recommendation is unknown in text output. ``include_all=True`` returns
    every reference. ``format="records"`` preserves roles, notes, and optional
    recommendation flags. Full metadata and upstream instructions are also
    available through ``data_info()`` and fetch results with ``return_info=True``.

    Registry selection, dataset references, and offline behavior match
    ``data_info()``. Formatting uses only curated text; it performs no DOI lookup.
    """
    if format not in {"text", "records"}:
        raise ValueError("format must be 'text' or 'records'")
    if not isinstance(include_all, bool):
        raise ValueError("include_all must be a boolean")
    info = data_info(
        name,
        source=source,
        version=version,
        registry=registry,
        cache_dir=cache_dir,
        store_dir=store_dir,
        offline=offline,
    )
    selected = select_citations(info.citations, include_all=include_all)
    if format == "records":
        return selected
    return citation_text(info.citations, selected, info.citation_instructions)


def list_data(
    *,
    registry: Registry | None = None,
    cache_dir: Pathish | None = None,
    store_dir: Pathish | None = None,
    offline: bool = False,
) -> tuple[DataInfo, ...]:
    """List every dataset version in the selected immutable registry release."""

    cache_root = Path(cache_dir) if cache_dir is not None else None
    selected_registry = registry if registry is not None else active_registry()
    store_root = selected_store(store_dir)
    index = _load_registry(
        selected_registry, cache_root, offline=offline, store_root=store_root
    )
    datasets = []
    for raw_dataset in _array(index.get("datasets"), "registry.datasets"):
        candidate = _object(raw_dataset, "registry dataset")
        source = _string(candidate.get("source"), "dataset.source")
        name = _string(candidate.get("name"), "dataset.name")
        version = _string(candidate.get("version"), "dataset.version")
        datasets.append(
            resolve_dataset(index, source=source, name=name, version=version)
        )
    return tuple(
        _data_info(dataset, registry=selected_registry) for dataset in datasets
    )


def _validate_components(
    components: Sequence[LogicalValueComponent], expected: Sequence[object]
) -> None:
    if len(components) != len(expected):
        raise DecodedIntegrityError(
            f"expected {len(expected)} components, decoded {len(components)}"
        )
    for component, raw_expectation in zip(components, expected, strict=True):
        expectation = _object(raw_expectation, "component expectation")
        if isinstance(component, LogicalComponent):
            if expectation.get("kind") != "vector":
                raise DecodedIntegrityError(
                    f"decoded component {component.name!r} has the wrong kind"
                )
            matches = (
                expectation.get("name") == component.name
                and expectation.get("type") == component.logical_type
                and expectation.get("length") == len(component.values)
            )
        elif isinstance(component, LogicalDenseArray):
            matches = (
                expectation.get("kind") == "dense_array"
                and expectation.get("name") == component.name
                and expectation.get("type") == component.logical_type
                and expectation.get("shape") == list(component.shape)
            )
        elif isinstance(component, LogicalDenseMatrix):
            matches = (
                expectation.get("kind") == "dense_matrix"
                and expectation.get("name") == component.name
                and expectation.get("type") == component.logical_type
                and expectation.get("rows") == component.rows
                and expectation.get("columns") == component.columns
            )
        elif isinstance(component, LogicalSparseMatrix):
            if expectation.get("kind") != "sparse_matrix":
                raise DecodedIntegrityError(
                    f"decoded component {component.name!r} has the wrong kind"
                )
            # Canonical form 1 has a single sparse element type, so the
            # normative manifests may omit "type" for sparse matrices.
            matches = (
                expectation.get("name") == component.name
                and expectation.get("type", component.logical_type)
                == component.logical_type
                and expectation.get("rows") == component.rows
                and expectation.get("columns") == component.columns
            )
        else:
            raise UnsupportedDecoderError("unsupported logical component")
        if not matches:
            raise DecodedIntegrityError(
                f"decoded component {component.name!r} does not match its expectation"
            )


def _verification_record(
    index: Mapping[str, Any],
    dataset: Mapping[str, Any],
    expect: Mapping[str, Any],
) -> Mapping[str, Any]:
    identity = {
        "source": _string(dataset.get("source"), "dataset.source"),
        "name": _string(dataset.get("name"), "dataset.name"),
        "version": _string(dataset.get("version"), "dataset.version"),
    }
    revoked: list[Mapping[str, Any]] = []
    for raw_erratum in _array(index.get("errata", ()), "registry.errata"):
        erratum = _object(raw_erratum, "registry erratum")
        if erratum.get("dataset") != identity:
            continue
        target = _object(erratum.get("target"), "erratum.target")
        if target.get("kind") == "verification":
            revoked.append(_object(erratum.get("original"), "erratum.original"))

    representation = _object(dataset.get("representation"), "representation")
    version = 2 if representation.get("decoder") in ("npy", "hdf5") else 1
    records = _array(expect.get("verification"), "representation.expect.verification")
    for raw_record in reversed(records):
        record = _object(raw_record, "verification record")
        if (
            type(record.get("canonical_form")) is int
            and record.get("canonical_form") == version
            and record.get("algorithm") == "sha256"
            and record not in revoked
        ):
            return record
    raise UnsupportedDecoderError("no supported decoded-verification record")


def _prepare_graph_representation(
    decoder: str, dataset: Mapping[str, Any], representation: Mapping[str, Any]
) -> tuple[str, tuple[Mapping[str, Any], ...], Mapping[str, Any], tuple[str, ...]]:
    decoder_version = representation.get("decoder_version")
    modality = "graph" if decoder == "graph-tables" else "hypergraph"
    if (
        dataset.get("schema_version") not in (8, 9, 10, 11, 12, 13, 14, 15)
        or dataset.get("modality") != modality
        or (type(decoder_version) is not int or decoder_version != 1)
    ):
        raise UnsupportedDecoderError("graph and HIF recipes require manifest schema 8")
    if decoder == "ahorn" and dataset.get("schema_version") not in (13, 14, 15):
        raise UnsupportedDecoderError("AHORN requires manifest schema 13")
    roles = ("nodes", "edges") if decoder == "graph-tables" else ("data",)
    artifacts = _artifacts_for_representation(dataset, representation, roles)
    options = validate_graph_options(decoder, representation.get("options"), artifacts)
    return (
        decoder,
        artifacts,
        options,
        tuple(_artifact_compression(artifact) for artifact in artifacts),
    )


def _prepare_representation(
    dataset: Mapping[str, Any], representation: Mapping[str, Any]
) -> tuple[str, tuple[Mapping[str, Any], ...], Mapping[str, Any], tuple[str, ...]]:
    decoder = representation.get("decoder")
    decoder_version = representation.get("decoder_version")
    schema_version = dataset.get("schema_version")
    if decoder == "sparse-arff":
        if (
            schema_version not in (14, 15)
            or type(decoder_version) is not int
            or decoder_version != 1
            or dataset.get("modality") != "tabular"
        ):
            raise UnsupportedDecoderError(
                "sparse ARFF version 1 requires a schema 14 tabular manifest"
            )
        artifacts = _artifacts_for_representation(dataset, representation, ("data",))
        if artifacts[0].get("format") != "sparse-arff":
            raise UnsupportedDecoderError("sparse ARFF requires a sparse ARFF artifact")
        options = require_mapping(
            representation.get("options"),
            "sparse ARFF options",
            UnsupportedDecoderError,
        )
        _native.validate_sparse_arff_options(json.dumps(dict(options)))
        return decoder, artifacts, options, (_artifact_compression(artifacts[0]),)
    if decoder in ("npy", "hdf5"):
        label = "NumPy" if decoder == "npy" else "HDF5"
        if (
            schema_version not in (13, 14, 15)
            or type(decoder_version) is not int
            or decoder_version != 1
            or dataset.get("modality") != "array"
        ):
            raise UnsupportedDecoderError(
                f"{label} version 1 requires a schema 13 array manifest"
            )
        options = require_mapping(
            representation.get("options"), f"{label} options", UnsupportedDecoderError
        )
        if decoder == "hdf5":
            _native.validate_hdf5_options(json.dumps(dict(options)))
            artifacts = _artifacts_for_representation(
                dataset, representation, ("data",)
            )
            if (
                artifacts[0].get("format") != "hdf5"
                or _artifact_compression(artifacts[0]) != "none"
            ):
                raise UnsupportedDecoderError("HDF5 requires a direct HDF5 artifact")
            return decoder, artifacts, options, ("none",)
        artifacts = _artifacts_for_representation(
            dataset, representation, npy_input_roles(options)
        )
        if any(artifact.get("format") != "npy" for artifact in artifacts):
            raise UnsupportedDecoderError("NumPy inputs require NPY artifacts")
        return decoder, artifacts, options, tuple(map(_artifact_compression, artifacts))
    if decoder == "geo-table":
        if (
            schema_version not in (13, 14, 15)
            or type(decoder_version) is not int
            or decoder_version != 1
            or dataset.get("modality") != "tabular"
        ):
            raise UnsupportedDecoderError(
                "GEO table version 1 requires a schema 13 tabular manifest"
            )
        artifacts = _artifacts_for_representation(dataset, representation, ("data",))
        compression = _artifact_compression(artifacts[0])
        if artifacts[0].get("format") != "geo-table" or compression not in (
            "none",
            "gzip",
        ):
            raise UnsupportedDecoderError(
                "GEO table requires a plain or gzip GEO table artifact"
            )
        options = require_mapping(
            representation.get("options"), "GEO table options", UnsupportedDecoderError
        )
        _native.validate_geo_table_options(json.dumps(dict(options)))
        return decoder, artifacts, options, (compression,)
    if decoder in ("xlsx", "parquet"):
        label = "XLSX" if decoder == "xlsx" else "Parquet"
        if (
            schema_version not in (13, 14, 15)
            or type(decoder_version) is not int
            or decoder_version != 1
            or dataset.get("modality") != "tabular"
        ):
            raise UnsupportedDecoderError(
                f"{label} version 1 requires a schema 13 tabular manifest"
            )
        artifacts = _artifacts_for_representation(dataset, representation, ("data",))
        if (
            artifacts[0].get("format") != decoder
            or _artifact_compression(artifacts[0]) != "none"
        ):
            artifact_kind = "workbook" if decoder == "xlsx" else "Parquet"
            raise UnsupportedDecoderError(
                f"{label} requires a direct {artifact_kind} artifact"
            )
        options = require_mapping(
            representation.get("options"), f"{label} options", UnsupportedDecoderError
        )
        validate = (
            _native.validate_xlsx_options
            if decoder == "xlsx"
            else _native.validate_parquet_options
        )
        validate(json.dumps(dict(options)))
        return decoder, artifacts, options, ("none",)
    if decoder in ("rds", "rdata"):
        if (
            schema_version not in (13, 14, 15)
            or type(decoder_version) is not int
            or decoder_version != 1
            or dataset.get("modality") != "tabular"
        ):
            raise UnsupportedDecoderError(
                f"{decoder} version 1 requires a compatible tabular manifest"
            )
        artifacts = _artifacts_for_representation(dataset, representation, ("data",))
        if artifacts[0].get("format") != decoder:
            raise UnsupportedDecoderError(
                f"{decoder} requires an artifact of the same format"
            )
        options = require_mapping(
            representation.get("options"), "RDS options", UnsupportedDecoderError
        )
        validate_rds_options(options, workspace=decoder == "rdata")
        return str(decoder), artifacts, options, (_artifact_compression(artifacts[0]),)
    if decoder == "dense-text-splits":
        if (
            schema_version != 15
            or dataset.get("modality") != "tabular"
            or type(decoder_version) is not int
            or decoder_version != 1
        ):
            raise UnsupportedDecoderError(
                "dense text splits require manifest schema 15 and decoder version 1"
            )
        options = require_mapping(
            representation.get("options"), "dense text options", UnsupportedDecoderError
        )
        artifacts = _artifacts_for_representation(
            dataset, representation, dense_text_input_roles(options)
        )
        if any(
            artifact.get("format") != "whitespace-integers" for artifact in artifacts
        ):
            raise UnsupportedDecoderError(
                "dense text inputs require whitespace-integers artifacts"
            )
        return decoder, artifacts, options, tuple(map(_artifact_compression, artifacts))
    if decoder == "sparse-label-join":
        if (
            schema_version not in (9, 10, 11, 12, 13, 14, 15)
            or dataset.get("modality") != "tabular"
            or type(decoder_version) is not int
            or decoder_version != 1
        ):
            raise UnsupportedDecoderError(
                "sparse label joins require manifest schema 9"
            )
        options = _object(representation.get("options"), "representation.options")
        roles = sparse_label_input_roles(options)
        artifacts = _artifacts_for_representation(dataset, representation, roles)
        validate_sparse_label_artifacts(artifacts)
        return (
            decoder,
            artifacts,
            options,
            tuple(_artifact_compression(artifact) for artifact in artifacts),
        )
    supported_versions: tuple[int, ...] = (1, 2)
    if decoder == "delimited-text":
        supported_versions = (1, 2, 3, 4)
    elif decoder in ("libsvm", "libsvm-split"):
        supported_versions = (1, 2, 3)
    if (
        type(decoder_version) is not int
        or decoder_version not in supported_versions
        or decoder
        not in {
            "delimited-text",
            "libsvm",
            "libsvm-split",
            "libsvm-multilabel",
            "svmlight-ranking",
        }
    ):
        raise UnsupportedDecoderError("unsupported decoder or version")

    if decoder_version == 2 and schema_version not in range(5, 16):
        raise UnsupportedDecoderError(
            "decoder version 2 requires manifest schema 5 or later"
        )

    if decoder_version == 3:
        if decoder == "delimited-text" and schema_version not in range(10, 16):
            raise UnsupportedDecoderError(
                "delimited-text version 3 requires manifest schema 10"
            )
        if decoder != "delimited-text" and schema_version not in (13, 14, 15):
            raise UnsupportedDecoderError("LIBSVM v3 requires manifest schema 13")

    if decoder_version == 4 and schema_version not in (13, 14, 15):
        raise UnsupportedDecoderError(
            "delimited-text version 4 requires manifest schema 13"
        )

    if decoder == "libsvm-multilabel" and (
        decoder_version != 1
        or schema_version not in (6, 7, 8, 9, 10, 11, 12, 13, 14, 15)
    ):
        raise UnsupportedDecoderError(
            "multilabel LIBSVM version 1 requires manifest schema 6"
        )

    if decoder == "svmlight-ranking" and (
        decoder_version != 1 or schema_version not in (7, 8, 9, 10, 11, 12, 13, 14, 15)
    ):
        raise UnsupportedDecoderError(
            "SVMLight ranking version 1 requires manifest schema 7"
        )

    roles = ("train", "test") if decoder == "libsvm-split" else ("data",)
    artifacts = _artifacts_for_representation(dataset, representation, roles)
    options = _object(representation.get("options"), "representation.options")
    compressions: tuple[str, ...]
    if decoder == "delimited-text":
        artifact = artifacts[0]
        artifact_format = artifact.get("format")
        if decoder_version == 4 and artifact_format != "tsv":
            raise UnsupportedDecoderError(
                "delimited-text version 4 requires a TSV artifact"
            )
        if artifact_format not in {"csv", "tsv"}:
            raise UnsupportedDecoderError(
                "delimited-text requires a CSV or TSV artifact"
            )
        delimiters: tuple[str, ...] = (",",) if artifact_format == "csv" else ("\t",)
        if artifact_format == "csv" and decoder_version >= 2:
            delimiters = (",", ";")
        if options.get("delimiter") not in delimiters:
            raise UnsupportedDecoderError("artifact format and delimiter disagree")
        compressions = (_artifact_compression(artifact),)
    else:
        compressions = tuple(_libsvm_compression(artifact) for artifact in artifacts)
    return str(decoder), tuple(artifacts), options, compressions


def _prepare_row_splits(
    dataset: Mapping[str, Any], representation: Mapping[str, Any]
) -> tuple[
    tuple[str, tuple[Mapping[str, Any], ...], Mapping[str, Any], tuple[str, ...]],
    int,
    tuple[RowSplit, ...],
]:
    recipe, ranges = row_split_recipe(representation, dataset.get("schema_version"))
    setup = _prepare_representation(dataset, recipe)
    version = _integer(recipe["decoder_version"], "decoder version")
    if setup[0] == "libsvm":
        libsvm_options(setup[2], version)
    else:
        delimited_options(setup[2], version)
    return setup, version, ranges


def _decode_leaf(
    decoder: str,
    paths: Sequence[Path],
    options: Mapping[str, Any],
    compressions: Sequence[str],
    decoder_version: int = 1,
    *,
    compute_digest: bool = False,
) -> (
    DecodedTable
    | DecodedRds
    | DecodedArrays
    | DecodedSparseDataset
    | DecodedSparseDatasetSplit
    | DecodedMultilabelSparseDataset
    | DecodedRankingSparseDataset
):
    if decoder == "npy":
        return decode_npy(paths, options, compressions, compute_digest=compute_digest)
    if decoder == "hdf5":
        return decode_hdf5(paths[0], options, compute_digest=compute_digest)
    if decoder == "xlsx":
        return decode_xlsx(paths[0], options)
    if decoder == "geo-table":
        return decode_geo_table(paths[0], options, compressions[0])
    if decoder == "parquet":
        return decode_parquet(paths[0], options)
    if decoder in ("rds", "rdata"):
        return decode_rds(
            paths[0], compressions[0], options, workspace=decoder == "rdata"
        )
    if decoder == "delimited-text":
        return decode_delimited_text(
            paths[0],
            options,
            compression=compressions[0],
            decoder_version=decoder_version,
        )
    if decoder == "svmlight-ranking":
        return decode_svmlight_ranking(
            paths[0],
            options,
            compression=compressions[0],
            compute_digest=compute_digest,
        )
    if decoder == "sparse-arff":
        return decode_sparse_arff(
            paths[0], options, compressions[0], compute_digest=compute_digest
        )
    if decoder == "libsvm-multilabel":
        return decode_libsvm_multilabel(
            paths[0],
            options,
            compression=compressions[0],
            compute_digest=compute_digest,
        )
    if decoder == "libsvm":
        return decode_libsvm(
            paths[0],
            options,
            compression=compressions[0],
            decoder_version=decoder_version,
            compute_digest=compute_digest,
        )
    return decode_libsvm_split(
        paths[0],
        paths[1],
        options,
        train_compression=compressions[0],
        test_compression=compressions[1],
        decoder_version=decoder_version,
        compute_digest=compute_digest,
    )


@overload
def fetch_data(
    name: str,
    *,
    source: str | None = None,
    version: str | None = None,
    registry: Registry | None = None,
    cache_dir: Pathish | None = None,
    store_dir: Pathish | None = None,
    offline: bool = False,
    verify_decoded: bool = True,
    return_info: Literal[False] = False,
) -> DatasetData: ...


@overload
def fetch_data(
    name: str,
    *,
    source: str | None = None,
    version: str | None = None,
    registry: Registry | None = None,
    cache_dir: Pathish | None = None,
    store_dir: Pathish | None = None,
    offline: bool = False,
    verify_decoded: bool = True,
    return_info: Literal[True],
) -> FetchResult: ...


@overload
def fetch_data(
    name: str,
    *,
    source: str | None = None,
    version: str | None = None,
    registry: Registry | None = None,
    cache_dir: Pathish | None = None,
    store_dir: Pathish | None = None,
    offline: bool = False,
    verify_decoded: bool = True,
    return_info: bool,
) -> DatasetData | FetchResult: ...


def fetch_data(
    name: str,
    *,
    source: str | None = None,
    version: str | None = None,
    registry: Registry | None = None,
    cache_dir: Pathish | None = None,
    store_dir: Pathish | None = None,
    offline: bool = False,
    verify_decoded: bool = True,
    return_info: bool = False,
) -> DatasetData | FetchResult:
    """Resolve, retrieve, verify, and decode one registered dataset.

    Use ``source:name`` or ``source:name@version``. You can drop the
    ``datamonger:`` prefix for curated datasets. To supply ``source``
    separately, pass a bare name. Omit ``version`` when the reference
    includes it. An omitted version selects the registry default.

    An explicit registry overrides session and project selection. ``offline=True``
    uses only local inputs. An explicit ``store_dir`` or ``DATAMONGER_STORE``
    selects a portable artifact store to check before the private cache.

    Graph recipes return a :class:`GraphDataset` or :class:`HypergraphDataset`
    with native pandas tables for topology and attributes. NumPy and HDF5
    recipes return a dictionary of named NumPy arrays with their declared axes.
    """

    source, name, version = parse_dataset_reference(
        name, source=source, version=version
    )
    cache_root = Path(cache_dir) if cache_dir is not None else None
    selected_registry = registry if registry is not None else active_registry()
    store_root = selected_store(store_dir)
    index = _load_registry(
        selected_registry, cache_root, offline=offline, store_root=store_root
    )
    dataset = resolve_dataset(index, source=source, name=name, version=version)
    resolved_version = _string(dataset.get("version"), "dataset.version")
    citations, instructions = citation_metadata(dataset)
    preprocessing = preprocessing_metadata(dataset)
    representation = _object(dataset.get("representation"), "dataset.representation")
    recipes: tuple[Mapping[str, Any], ...] = ()
    setups: tuple[
        tuple[str, tuple[Mapping[str, Any], ...], Mapping[str, Any], tuple[str, ...]],
        ...,
    ]
    ranges: tuple[RowSplit, ...] = ()
    row_source_version = 0
    decoder = representation.get("decoder")
    if decoder == "named-splits" and representation.get("decoder_version") in (2, 3):
        setup, row_source_version, ranges = _prepare_row_splits(dataset, representation)
        setups = (setup,)
    elif decoder == "named-splits":
        if dataset.get("schema_version") not in range(4, 16):
            raise UnsupportedDecoderError("named-splits requires manifest schema 4")
        recipes = split_recipes(representation)
        inputs = _object(representation.get("inputs"), "representation.inputs")
        setups = tuple(
            _prepare_representation(
                dataset,
                {
                    "decoder": recipe["decoder"],
                    "decoder_version": recipe["decoder_version"],
                    "options": recipe["options"],
                    "inputs": {"data": inputs[recipe["name"]]},
                },
            )
            for recipe in recipes
        )
    elif decoder in GRAPH_DECODERS:
        setups = (_prepare_graph_representation(decoder, dataset, representation),)
    else:
        setups = (_prepare_representation(dataset, representation),)
    artifacts = tuple(artifact for setup in setups for artifact in setup[1])
    with ExitStack() as stack:
        children: list[
            DecodedTable
            | DecodedSparseDataset
            | DecodedSparseDatasetSplit
            | DecodedMultilabelSparseDataset
            | DecodedRankingSparseDataset
            | DecodedGraph
            | DecodedRds
            | DecodedArrays
            | DecodedSplits
        ] = []
        for child_index, (decoder, child_artifacts, options, compressions) in enumerate(
            setups
        ):
            paths = tuple(
                stack.enter_context(
                    _retrieve_artifact_lease(
                        artifact, cache_root, offline=offline, store_root=store_root
                    )
                )
                for artifact in child_artifacts
            )
            if ranges:
                children.append(
                    decode_row_splits(
                        paths[0],
                        options,
                        compressions[0],
                        row_source_version,
                        ranges,
                        decoder=decoder,
                    )
                )
                continue
            if decoder == "dense-text-splits":
                children.append(decode_dense_text_splits(paths, options, compressions))
                continue
            if decoder == "sparse-label-join":
                children.append(decode_sparse_labels(paths, options, compressions))
                continue
            if decoder in GRAPH_DECODERS:
                children.append(decode_graph(decoder, paths, options, compressions))
                continue
            children.append(
                _decode_leaf(
                    decoder,
                    paths,
                    options,
                    compressions,
                    (recipes[child_index] if recipes else representation)[
                        "decoder_version"
                    ],
                    # Named splits qualify component names after leaf decoding.
                    compute_digest=verify_decoded and not recipes,
                )
            )
        decoded: (
            DecodedTable
            | DecodedSparseDataset
            | DecodedMultilabelSparseDataset
            | DecodedRankingSparseDataset
            | DecodedSparseDatasetSplit
            | DecodedSplits
            | DecodedGraph
            | DecodedRds
            | DecodedArrays
        )
        if recipes:
            single_children = []
            for child in children:
                assert isinstance(
                    child,
                    (
                        DecodedTable,
                        DecodedSparseDataset,
                        DecodedMultilabelSparseDataset,
                        DecodedRankingSparseDataset,
                    ),
                )
                single_children.append(child)
            decoded = assemble_splits(recipes, single_children)
        else:
            decoded = children[0]
    canonical_form: int | None = None
    canonical_digest: str | None = None
    verification: Literal["artifact", "decoded"] = "artifact"
    if verify_decoded:
        expect = _object(representation.get("expect"), "representation.expect")
        _validate_components(
            decoded.components,
            _array(expect.get("components"), "representation.expect.components"),
        )
        record = _verification_record(index, dataset, expect)
        canonical_form = _integer(record.get("canonical_form"), "canonical form")
        expected_digest = _string(record.get("digest"), "canonical digest")
        if isinstance(
            decoded,
            (
                DecodedArrays,
                DecodedSparseDataset,
                DecodedSparseDatasetSplit,
                DecodedMultilabelSparseDataset,
                DecodedRankingSparseDataset,
            ),
        ):
            canonical_digest = decoded.canonical_digest
        if canonical_digest is None:
            canonical_digest = canonical_sha256(
                decoded.components, version=canonical_form
            )
        if canonical_digest != expected_digest:
            raise DecodedIntegrityError(
                f"decoded SHA-256 mismatch: expected {expected_digest}, "
                f"received {canonical_digest}"
            )
        verification = "decoded"

    dataset_id = f"{source}:{name}@{resolved_version}"
    info = FetchInfo(
        dataset_id=dataset_id,
        registry_release=selected_registry.release,
        registry_index_sha256=selected_registry.index_sha256,
        artifact_digests={
            _string(artifact.get("name"), "artifact name"): _string(
                artifact.get("sha256"), "artifact SHA-256"
            )
            for artifact in artifacts
        },
        verification=verification,
        canonical_form=canonical_form,
        canonical_digest=canonical_digest,
        citations=citations,
        citation_instructions=instructions,
        preprocessing=preprocessing,
    )
    if return_info:
        return FetchResult(data=decoded.data, info=info)
    return decoded.data
