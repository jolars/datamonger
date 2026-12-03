"""RDS manifest options and native fetch results."""

import json
from collections.abc import Mapping
from pathlib import Path
from typing import cast

import numpy as np

from datamonger import _native
from datamonger._decode import _make_dataframe
from datamonger._models import (
    DecodedRds,
    LogicalComponent,
    LogicalDenseMatrix,
    RdsArrays,
)


def validate_rds_options(options: Mapping[str, object]) -> None:
    _native.validate_rds_options(json.dumps(dict(options)))


def decode_rds(
    path: Path, compression: str, options: Mapping[str, object]
) -> DecodedRds:
    components = tuple(
        _native.decode_rds_v1(path, compression, json.dumps(dict(options)))
    )
    if options["layout"] == "table":
        return DecodedRds(
            _make_dataframe(cast(tuple[LogicalComponent, ...], components)), components
        )
    arrays: RdsArrays = {}
    for component in components:
        values = (
            np.asarray(component.values, dtype=object)
            if component.logical_type == "string"
            else np.asarray(component.values)
        )
        valid = component.valid
        if isinstance(component, LogicalDenseMatrix):
            values = values.reshape(component.rows, component.columns)
            valid = valid.reshape(component.rows, component.columns)
        arrays[component.name] = (
            values if valid.all() else np.ma.array(values, mask=~valid)
        )
    return DecodedRds(arrays, components)
