"""Named split assembly using the existing single-artifact decoders."""

from __future__ import annotations

from collections.abc import Mapping, Sequence
from dataclasses import dataclass, replace
from typing import Any

from datamonger._decode import _make_dataframe, decode_delimited_components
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
    if (
        schema_version not in (12, 13, 14, 15)
        or type(representation.get("decoder_version")) is not int
    ):
        raise fail("named-splits version 2 requires manifest schema 12")
    options = representation.get("options")
    if not isinstance(options, Mapping) or set(options) != {"table", "splits"}:
        raise fail("named-splits version 2 requires table and splits options")
    table = options["table"]
    if (
        not isinstance(table, Mapping)
        or set(table) != {"decoder", "decoder_version", "options"}
        or table["decoder"] != "delimited-text"
    ):
        raise fail("named-splits version 2 requires a delimited-text table recipe")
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
    return {**table, "inputs": representation.get("inputs")}, tuple(ranges)


def decode_row_splits(
    path: Pathish,
    options: Mapping[str, object],
    compression: str,
    decoder_version: int,
    ranges: Sequence[RowSplit],
) -> DecodedSplits:
    columns = decode_delimited_components(path, options, compression, decoder_version)
    row_count = len(columns[0].valid)
    for split in ranges:
        if split.stop > row_count:
            raise DecodeError(
                f"row range for split {split.name!r} exceeds {row_count} rows"
            )
    children = []
    for split in ranges:
        rows = slice(split.start, split.stop)
        components = tuple(
            replace(column, values=column.values[rows], valid=column.valid[rows])
            for column in columns
        )
        children.append(DecodedTable(_make_dataframe(components), components))
    return assemble_splits([{"name": split.name} for split in ranges], children)
