from collections.abc import Sequence
from pathlib import Path

from datamonger._models import (
    LogicalComponent,
    LogicalDenseArray,
    LogicalDenseMatrix,
    LogicalValueComponent,
)

def decode_delimited(
    path: Path,
    columns: Sequence[tuple[str, str]],
    missing_values: Sequence[str],
    delimiter: str,
    compression: str,
    layout: tuple[bool, int],
    literal_tabs: bool = False,
) -> list[LogicalValueComponent]: ...
def decode_libsvm(
    train: tuple[Path, str],
    test: tuple[Path, str] | None,
    recipe: tuple[int, str, str, bool],
    decoder_version: int,
    compute_digest: bool,
) -> tuple[list[LogicalValueComponent], str | None]: ...
def validate_tar_member(path: Path, compression: str, member: str) -> None: ...
def validate_zip_member(path: Path, member: str) -> None: ...
def validate_xz_artifact(path: Path) -> None: ...
def canonical_bytes(
    components: Sequence[LogicalValueComponent], version: int = 1
) -> bytes: ...
def canonical_sha256(
    components: Sequence[LogicalValueComponent], version: int = 1
) -> str: ...
def decode_libsvm_multilabel(
    path: Path, coding: str, recipe: tuple[int, int, int, str], compute_digest: bool
) -> tuple[list[LogicalValueComponent], str | None]: ...
def decode_svmlight_ranking(
    path: Path, coding: str, recipe: tuple[int, int, str, str], compute_digest: bool
) -> tuple[list[LogicalValueComponent], str | None]: ...
def assemble_graph(
    directed: bool,
    nodes: tuple[LogicalComponent, ...],
    edges: tuple[LogicalComponent, ...],
) -> list[LogicalComponent]: ...
def decode_hif(
    path: Path,
    compression: str,
    recipe: tuple[
        bool,
        str,
        str,
        tuple[list[tuple[str, str]], bool],
        tuple[list[tuple[str, str]], bool],
        tuple[list[tuple[str, str]], bool],
    ],
) -> list[LogicalComponent]: ...
def decode_ahorn_v1(
    path: Path,
    compression: str,
    node_id: str,
    nodes: tuple[list[tuple[str, str]], bool],
    hyperedges: tuple[list[tuple[str, str]], bool],
) -> list[LogicalComponent]: ...
def decode_dense_text_splits(
    inputs: list[tuple[Path, str]], options: str
) -> list[LogicalValueComponent]: ...
def decode_sparse_label_join(
    inputs: Sequence[tuple[Path, str]],
    train_shards: int,
    feature_count: int,
    label_count: int,
) -> list[LogicalValueComponent]: ...
def validate_rds_options(options: str) -> None: ...
def decode_rds_v1(
    path: Path,
    compression: str,
    options: str,
) -> list[LogicalComponent | LogicalDenseMatrix]: ...
def validate_rdata_options(options: str) -> None: ...
def decode_rdata_v1(
    path: Path,
    compression: str,
    options: str,
) -> list[LogicalComponent | LogicalDenseMatrix]: ...
def validate_xlsx_options(options: str) -> None: ...
def decode_xlsx_v1(path: Path, options: str) -> list[LogicalComponent]: ...
def validate_geo_table_options(options: str) -> None: ...
def decode_geo_table_v1(
    path: Path, compression: str, options: str
) -> list[LogicalComponent]: ...
def validate_parquet_options(options: str) -> None: ...
def decode_parquet_v1(path: Path, options: str) -> list[LogicalComponent]: ...
def validate_sparse_arff_options(options: str) -> None: ...
def decode_sparse_arff_v1(
    path: Path, compression: str, options: str, compute_digest: bool
) -> tuple[list[LogicalValueComponent], str | None]: ...
def npy_input_roles(options: str) -> list[str]: ...
def validate_hdf5_options(options: str) -> None: ...
def decode_hdf5_v1(
    path: Path, options: str, compute_digest: bool
) -> tuple[
    list[LogicalComponent | LogicalDenseMatrix | LogicalDenseArray], str | None
]: ...
def decode_npy_v1(
    paths: Sequence[Path],
    compressions: Sequence[str],
    options: str,
    compute_digest: bool,
) -> tuple[
    list[LogicalComponent | LogicalDenseMatrix | LogicalDenseArray], str | None
]: ...
