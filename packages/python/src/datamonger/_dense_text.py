"""Assemble dense feature matrices with optional row-aligned labels."""

import json
from collections.abc import Mapping, Sequence
from pathlib import Path
from typing import Any

import numpy as np

from datamonger import _native
from datamonger._errors import UnsupportedDecoderError
from datamonger._models import (
    DatasetSplits,
    DecodedSplits,
    DenseDataset,
    LogicalComponent,
    LogicalDenseMatrix,
)
from datamonger._splits import component_name


def input_roles(options: Mapping[str, Any]) -> tuple[str, ...]:
    if (
        set(options) != {"feature_count", "splits"}
        or type(options["feature_count"]) is not int
        or not 1 <= options["feature_count"] < 2**53
    ):
        raise UnsupportedDecoderError("invalid dense text splits options")
    splits = options["splits"]
    if not isinstance(splits, list) or not splits:
        raise UnsupportedDecoderError("dense text splits require ordered splits")
    names: set[str] = set()
    roles = []
    for split in splits:
        if (
            not isinstance(split, Mapping)
            or set(split) != {"name", "labeled"}
            or not isinstance(split["name"], str)
            or not split["name"]
            or "\x00" in split["name"]
            or split["name"] in names
            or type(split["labeled"]) is not bool
        ):
            raise UnsupportedDecoderError("invalid dense text split")
        name = split["name"]
        names.add(name)
        roles.append(component_name(name, "features"))
        if split["labeled"]:
            roles.append(component_name(name, "response"))
    return tuple(roles)


def decode_dense_text_splits(
    paths: Sequence[Path], options: Mapping[str, Any], compressions: Sequence[str]
) -> DecodedSplits:
    components = tuple(
        _native.decode_dense_text_splits(
            list(zip(paths, compressions, strict=True)), json.dumps(dict(options))
        )
    )
    ordered = iter(components)
    splits = {}
    for split in options["splits"]:
        features = next(ordered)
        assert isinstance(features, LogicalDenseMatrix)
        assert isinstance(features.values, np.ndarray)
        response = None
        if split["labeled"]:
            labels = next(ordered)
            assert isinstance(labels, LogicalComponent)
            assert isinstance(labels.values, np.ndarray)
            response = labels.values
        splits[split["name"]] = DenseDataset(
            features.values.reshape(features.rows, features.columns), response
        )
    return DecodedSplits(DatasetSplits(splits), components)
