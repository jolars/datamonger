"""Validate Python representation recipes before passing them to the core."""

from __future__ import annotations

from collections.abc import Mapping, Sequence
from typing import Literal, cast

from datamonger._errors import UnsupportedDecoderError
from datamonger._models import LogicalType
from datamonger._validate import require_array

LabelType = Literal["float64", "int64"]

_QUOTE = '"'
_SUPPORTED_DELIMITERS = {",", ";", "\t"}
_REQUIRED_DELIMITED_OPTIONS = {
    "encoding",
    "delimiter",
    "header",
    "quote",
    "escape",
    "row_order",
    "columns",
}


def _require_sequence(value: object, field: str) -> Sequence[object]:
    return require_array(value, field, UnsupportedDecoderError)


def _parse_columns(
    options: Mapping[str, object],
) -> tuple[tuple[str, LogicalType], ...]:
    raw_columns = _require_sequence(options.get("columns"), "columns")
    columns: list[tuple[str, LogicalType]] = []
    for raw in raw_columns:
        if not isinstance(raw, Mapping):
            raise UnsupportedDecoderError("each column must be an object")
        name = raw.get("name")
        logical_type = raw.get("type")
        if (
            not isinstance(name, str)
            or not name
            or not isinstance(logical_type, str)
            or logical_type
            not in {
                "float64",
                "int64",
                "string",
                "bool",
            }
        ):
            raise UnsupportedDecoderError("column name or logical type is invalid")
        columns.append((name, cast(LogicalType, logical_type)))
    if not columns or len({name for name, _ in columns}) != len(columns):
        raise UnsupportedDecoderError("column names must be nonempty and unique")
    return tuple(columns)


def delimited_options(
    options: Mapping[str, object],
    decoder_version: int = 1,
) -> tuple[tuple[tuple[str, LogicalType], ...], frozenset[str], str, tuple[bool, int]]:
    if type(decoder_version) is not int or decoder_version not in (1, 2, 3, 4):
        raise UnsupportedDecoderError("unsupported delimited-text version")
    allowed = _REQUIRED_DELIMITED_OPTIONS | {"missing_values"}
    if decoder_version >= 3:
        allowed.add("skip_lines")
    unknown = set(options) - allowed
    if unknown:
        raise UnsupportedDecoderError(f"unsupported decoder options: {sorted(unknown)}")
    missing = _REQUIRED_DELIMITED_OPTIONS - set(options)
    if missing:
        raise UnsupportedDecoderError(f"missing decoder options: {sorted(missing)}")
    expected = {
        "encoding": "utf-8",
        "quote": None if decoder_version == 4 else _QUOTE,
        "escape": "none" if decoder_version == 4 else "double",
        "row_order": "source",
    }
    for key, value in expected.items():
        if options[key] != value:
            raise UnsupportedDecoderError(f"unsupported {key}: {options[key]!r}")
    header = options["header"]
    if not isinstance(header, bool) or (decoder_version < 3 and not header):
        raise UnsupportedDecoderError(f"unsupported header: {header!r}")
    skip_lines = options.get("skip_lines", 0)
    if type(skip_lines) is not int or not 0 <= skip_lines <= 2**32 - 1:
        raise UnsupportedDecoderError("skip_lines must be an unsigned 32-bit integer")
    delimiter = options["delimiter"]
    supported_delimiters = {"\t"} if decoder_version == 4 else _SUPPORTED_DELIMITERS
    if not isinstance(delimiter, str) or delimiter not in supported_delimiters:
        raise UnsupportedDecoderError(f"unsupported delimiter: {delimiter!r}")

    missing_values = _require_sequence(
        options.get("missing_values", []), "missing_values"
    )
    if not all(isinstance(value, str) for value in missing_values):
        raise UnsupportedDecoderError("missing values must be strings")
    typed_missing_values = cast(Sequence[str], missing_values)
    if len(set(typed_missing_values)) != len(typed_missing_values):
        raise UnsupportedDecoderError("missing values must be unique")
    return (
        _parse_columns(options),
        frozenset(typed_missing_values),
        delimiter,
        (header, skip_lines),
    )


_MAX_EXACT_JSON_INTEGER = 2**53 - 1
_LIBSVM_OPTIONS = {
    "index_base",
    "feature_count",
    "duplicate_features",
    "label_type",
    "row_order",
    "target_name",
}


def libsvm_options(
    options: Mapping[str, object], decoder_version: int = 1
) -> tuple[int, LabelType, str, bool]:
    sector = "layout" in options
    if sector and (decoder_version != 3 or options["layout"] != "sector"):
        raise UnsupportedDecoderError("layout must be 'sector' with LIBSVM v3")
    unknown = set(options) - _LIBSVM_OPTIONS - {"layout"}
    if unknown:
        raise UnsupportedDecoderError(f"unsupported decoder options: {sorted(unknown)}")
    missing = _LIBSVM_OPTIONS - set(options)
    if missing:
        raise UnsupportedDecoderError(f"missing decoder options: {sorted(missing)}")

    expected = {
        "index_base": 0 if sector else 1,
        "duplicate_features": "error",
        "row_order": "source",
    }
    for key, value in expected.items():
        if options[key] != value:
            raise UnsupportedDecoderError(f"unsupported {key}: {options[key]!r}")

    feature_count = options["feature_count"]
    if (
        isinstance(feature_count, bool)
        or not isinstance(feature_count, int)
        or feature_count <= 0
        or feature_count > _MAX_EXACT_JSON_INTEGER
    ):
        raise UnsupportedDecoderError(
            "feature_count must be a positive integer in the exact JSON range"
        )

    label_type = options["label_type"]
    if label_type not in {"float64", "int64"}:
        raise UnsupportedDecoderError(f"unsupported label_type: {label_type!r}")

    target_name = options["target_name"]
    if not isinstance(target_name, str) or not target_name or target_name == "features":
        raise UnsupportedDecoderError(
            "target_name must be nonempty and distinct from 'features'"
        )
    if sector and target_name == "metadata":
        raise UnsupportedDecoderError("target_name must be distinct from 'metadata'")
    return feature_count, label_type, target_name, sector


def libsvm_multilabel_options(
    options: Mapping[str, object],
) -> tuple[int, int, int, str]:
    required = (_LIBSVM_OPTIONS - {"label_type"}) | {"label_count", "label_index_base"}
    if set(options) != required or type(options["index_base"]) is not int:
        raise UnsupportedDecoderError("invalid multilabel LIBSVM option fields")
    label_count = options["label_count"]
    base = options["label_index_base"]
    if type(label_count) is not int or not 1 <= label_count <= _MAX_EXACT_JSON_INTEGER:
        raise UnsupportedDecoderError("invalid label_count")
    if type(base) is not int or base not in (0, 1):
        raise UnsupportedDecoderError("invalid label_index_base")
    scalar_options = {k: v for k, v in options.items() if k in _LIBSVM_OPTIONS}
    scalar_options["label_type"] = "int64"
    feature_count, _, target_name, _ = libsvm_options(scalar_options)
    return feature_count, label_count, base, target_name
