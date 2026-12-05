"""Build named NumPy arrays from verified artifacts."""

import json
from collections.abc import Mapping, Sequence
from pathlib import Path

import numpy as np

from datamonger import _native
from datamonger._models import (
    DecodedArrays,
    LogicalComponent,
    LogicalDenseArray,
    LogicalDenseMatrix,
)
from datamonger.errors import DecodeError


def input_roles(options: Mapping[str, object]) -> list[str]:
    return _native.npy_input_roles(json.dumps(dict(options)))


def decode_npy(
    paths: Sequence[Path],
    options: Mapping[str, object],
    compressions: Sequence[str],
    *,
    compute_digest: bool,
) -> DecodedArrays:
    components, digest = _native.decode_npy_v1(
        paths, compressions, json.dumps(dict(options)), compute_digest
    )
    return _decoded_arrays(components, digest)


def decode_hdf5(
    path: Path,
    options: Mapping[str, object],
    *,
    compute_digest: bool,
) -> DecodedArrays:
    components, digest = _native.decode_hdf5_v1(
        path, json.dumps(dict(options)), compute_digest
    )
    return _decoded_arrays(components, digest)


def _decoded_arrays(
    components: Sequence[LogicalComponent | LogicalDenseArray | LogicalDenseMatrix],
    digest: str | None,
) -> DecodedArrays:
    data = {}
    for component in components:
        values = np.asarray(component.values)
        try:
            if isinstance(component, LogicalDenseArray):
                values = values.reshape(component.shape)
            elif isinstance(component, LogicalDenseMatrix):
                values = values.reshape(component.rows, component.columns)
        except (OverflowError, ValueError) as error:
            raise DecodeError(
                "NumPy cannot represent the decoded array shape"
            ) from error
        data[component.name] = values
    return DecodedArrays(data, tuple(components), digest)
