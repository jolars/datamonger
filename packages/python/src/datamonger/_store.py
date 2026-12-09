"""Read exact, verified objects from the portable artifact store."""

import os
import stat
from collections.abc import Callable, Iterator
from contextlib import contextmanager
from pathlib import Path
from typing import Literal, TypeVar

from datamonger._errors import CacheError, DatamongerError
from datamonger._models import Pathish

_Object = TypeVar("_Object")


def selected_store(store_dir: Pathish | None) -> Path | None:
    if store_dir is None:
        store_dir = os.environ.get("DATAMONGER_STORE") or None
    if store_dir is None:
        return None
    if store_dir == "":
        raise CacheError("store_dir must name a directory")
    try:
        root = Path(store_dir).expanduser().absolute()
        if not stat.S_ISDIR(os.stat(os.path.join(root, ".")).st_mode):
            raise NotADirectoryError(root)
    except (OSError, RuntimeError, ValueError) as error:
        raise CacheError(
            f"cannot access artifact store {store_dir}: {error}"
        ) from error
    return root


def probe_store(
    root: Path | None,
    namespace: Literal["indexes", "artifacts"],
    digest: str,
    verify: Callable[[Path], _Object | None],
) -> tuple[_Object | None, str | None]:
    if root is None:
        return None, None
    path = root / "store-v1" / namespace / "sha256" / digest
    try:
        if not stat.S_ISREG(path.lstat().st_mode):
            return None, f"expected a regular file for store object {path}"
        result = verify(path)
    except FileNotFoundError:
        return None, f"store object {path} is missing"
    except (OSError, CacheError) as error:
        return None, f"cannot read store object {path}: {error}"
    if result is None:
        return None, f"store object {path} failed size or SHA-256 verification"
    return result, None


@contextmanager
def store_fallback(reason: str | None) -> Iterator[None]:
    try:
        yield
    except DatamongerError as error:
        if reason is not None:
            error.args = (f"{error}\n{reason}",)
        raise
