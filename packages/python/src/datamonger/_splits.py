"""Named split assembly using the existing single-artifact decoders."""

from __future__ import annotations

from collections.abc import Mapping, Sequence
from copy import copy
from dataclasses import dataclass, replace
from typing import Any

from datamonger._decode import _make_dataframe, decode_delimited_components
from datamonger._decode_libsvm import _sparse_dataset, decode_libsvm_components
from datamonger._errors import DecodeError, UnsupportedDecoderError
from datamonger._models import (
    DatasetSplits,
    DecodedMultilabelSparseDataset,
    DecodedRankingSparseDataset,
    DecodedSparseDataset,
    DecodedSplits,
    DecodedTable,
    Pathish,
)


def component_name(split: str, component: str) -> str:
    """Escape each path segment so arbitrary provider names remain distinct."""
    return "/".join(s.replace("~", "~0").replace("/", "~1") for s in (split, component))


def split_recipes(representation: Mapping[str, Any]) -> tuple[Mapping[str, Any], ...]:
    """Validate the assembly before any artifact retrieval."""
    fail = UnsupportedDecoderError
    if (
        type(representation.get("decoder_version")) is not int
        or representation["decoder_version"] != 1
    ):
        raise fail("unsupported named-splits version")
    options = representation.get("options")
    inputs = representation.get("inputs")
    if not isinstance(options, Mapping) or set(options) != {"splits"}:
        raise fail("named-splits options must contain exactly splits")
    splits = options["splits"]
    if not isinstance(splits, list) or not splits:
        raise fail("splits must be a nonempty array")
    names: set[str] = set()
    for split in splits:
        if not isinstance(split, Mapping) or set(split) != {
            "name",
            "decoder",
            "decoder_version",
            "options",
        }:
            raise fail("invalid split recipe fields")
        name = split["name"]
        if not isinstance(name, str) or not name or name in names:
            raise fail("split names must be nonempty and unique")
        names.add(name)
        if (
            split["decoder"]
            not in ("delimited-text", "libsvm", "libsvm-multilabel", "svmlight-ranking")
            or type(split["decoder_version"]) is not int
            or split["decoder_version"]
            not in ((1, 2, 3, 4) if split["decoder"] == "delimited-text" else (1, 2, 3))
            or not isinstance(split["options"], Mapping)
        ):
            raise fail("unsupported split decoder recipe")
    if not isinstance(inputs, Mapping) or set(inputs) != names:
        raise fail("input names must match the declared split names")
    return tuple(splits)


def assemble_splits(
    recipes: Sequence[Mapping[str, Any]],
    decoded: Sequence[
        DecodedTable
        | DecodedSparseDataset
        | DecodedMultilabelSparseDataset
        | DecodedRankingSparseDataset
    ],
) -> DecodedSplits:
    pairs = tuple(zip(recipes, decoded, strict=True))
    return DecodedSplits(
        data=DatasetSplits({recipe["name"]: child.data for recipe, child in pairs}),
        components=tuple(
            replace(component, name=component_name(recipe["name"], component.name))
            for recipe, child in pairs
            for component in child.components
        ),
    )


@dataclass(frozen=True)
class RowSplit:
    name: str
    start: int
    stop: int


def row_split_recipe(
    representation: Mapping[str, Any], schema_version: object
) -> tuple[Mapping[str, Any], tuple[RowSplit, ...]]:
    fail = UnsupportedDecoderError
    version = representation.get("decoder_version")
    if type(version) is not int:
        raise fail("invalid named-splits version")
    if version == 2 and schema_version in (12, 13, 14, 15):
        role, decoder = "table", "delimited-text"
    elif version == 3 and schema_version == 15:
        role, decoder = "sparse", "libsvm"
    else:
        raise fail(
            f"unsupported named-splits version {version} for this manifest schema"
        )
    options = representation.get("options")
    if not isinstance(options, Mapping) or set(options) != {role, "splits"}:
        raise fail(f"named-splits version {version} requires {role} and splits options")
    recipe = options[role]
    if (
        not isinstance(recipe, Mapping)
        or set(recipe) != {"decoder", "decoder_version", "options"}
        or recipe["decoder"] != decoder
    ):
        raise fail(f"named-splits version {version} requires a {decoder} recipe")
    splits = options["splits"]
    if not isinstance(splits, list) or not splits:
        raise fail("splits must be a nonempty array")
    names: set[str] = set()
    ranges = []
    for split in splits:
        if not isinstance(split, Mapping) or set(split) != {"name", "start", "stop"}:
            raise fail("invalid row range fields")
        name, start, stop = split["name"], split["start"], split["stop"]
        if not isinstance(name, str) or not name or name in names:
            raise fail("split names must be nonempty and unique")
        if (
            not all(
                type(bound) in (int, float)
                and 0 <= bound <= 2**53 - 1
                and bound == int(bound)
                for bound in (start, stop)
            )
            or start > stop
        ):
            raise fail(f"invalid row range for split {name!r}")
        names.add(name)
        ranges.append(RowSplit(name, int(start), int(stop)))
    return {**recipe, "inputs": representation.get("inputs")}, tuple(ranges)


def decode_row_splits(
    path: Pathish,
    options: Mapping[str, object],
    compression: str,
    decoder_version: int,
    ranges: Sequence[RowSplit],
    *,
    decoder: str,
) -> DecodedSplits:
    if decoder == "libsvm":
        (matrix, response, *metadata), _ = decode_libsvm_components(
            path, options, compression, decoder_version
        )
        columns = (response, *metadata)
    else:
        matrix = None
        columns = decode_delimited_components(
            path, options, compression, decoder_version
        )
    row_count = len(columns[0].valid)
    for split in ranges:
        if split.stop > row_count:
            raise DecodeError(
                f"row range for split {split.name!r} exceeds {row_count} rows"
            )
    children: list[DecodedTable | DecodedSparseDataset] = []
    for split in ranges:
        rows = slice(split.start, split.stop)
        components = tuple(
            replace(column, values=column.values[rows], valid=column.valid[rows])
            for column in columns
        )
        if matrix is None:
            children.append(DecodedTable(_make_dataframe(components), components))
            continue
        first = int(matrix.row_offsets[split.start])
        last = int(matrix.row_offsets[split.stop])
        features = replace(
            matrix,
            rows=split.stop - split.start,
            row_offsets=matrix.row_offsets[split.start : split.stop + 1] - first,
            column_indices=matrix.column_indices[first:last].copy(),
            values=matrix.values[first:last].copy(),
        )
        target = replace(components[0], values=copy(components[0].values))
        if metadata:
            bookkeeping = replace(components[1], values=copy(components[1].values))
            children.append(
                DecodedSparseDataset(
                    _sparse_dataset(features, target, bookkeeping),
                    (features, target, bookkeeping),
                )
            )
        else:
            children.append(
                DecodedSparseDataset(
                    _sparse_dataset(features, target), (features, target)
                )
            )
    return assemble_splits([{"name": split.name} for split in ranges], children)
