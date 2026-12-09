"""Verified content-addressed cache publication and object leases."""

from __future__ import annotations

import hashlib
import http.client
import os
import re
import tempfile
import urllib.error
import urllib.request
import zlib
from collections.abc import Callable, Iterator, Sequence
from contextlib import contextmanager, suppress
from dataclasses import dataclass
from pathlib import Path
from typing import BinaryIO
from urllib.parse import urlsplit

import portalocker
from platformdirs import user_cache_path

from datamonger._errors import CacheError, DatamongerError, RetrievalError
from datamonger._progress import transfer_progress

_CHUNK_SIZE = 1024 * 1024
_SHA256 = re.compile(r"[0-9a-f]{64}\Z")
_HTTP_TOKEN = re.compile(r"[!#$%&'*+.^_`|~0-9A-Za-z-]+\Z")
_NAMESPACES = {"objects", "registries"}


@dataclass(frozen=True)
class DownloadedFile:
    """One URL response after HTTP content codings have been removed."""

    path: Path
    size: int
    sha256: str
    content_coding: str | None


def _is_http_url(url: str) -> bool:
    if not url.startswith(("http://", "https://")):
        return False
    try:
        return bool(urlsplit(url).netloc)
    except ValueError:
        return False


def default_cache_root() -> Path:
    """Return the Python client's private application cache root."""

    return user_cache_path("datamonger") / "python"


def _lease_path(
    cache_root: Path, namespace: str, digest: str, *, publication: bool = False
) -> Path:
    if namespace not in _NAMESPACES:
        raise CacheError(f"unsupported cache namespace {namespace!r}")
    if _SHA256.fullmatch(digest) is None:
        raise CacheError(f"invalid cache lease SHA-256 digest {digest!r}")
    suffix = ".publish.lock" if publication else ".lock"
    return cache_root / ".leases" / namespace / "sha256" / f"{digest}{suffix}"


@contextmanager
def _lease(path: Path, *, exclusive: bool, blocking: bool) -> Iterator[bool]:
    try:
        path.parent.mkdir(parents=True, exist_ok=True)
        lease_file: BinaryIO = path.open("a+b")
    except OSError as error:
        raise CacheError(f"cannot open cache lease {path}: {error}") from error

    flags = (
        portalocker.LockFlags.EXCLUSIVE if exclusive else portalocker.LockFlags.SHARED
    )
    if not blocking:
        flags |= portalocker.LockFlags.NON_BLOCKING
    acquired = False
    try:
        try:
            portalocker.lock(lease_file, flags)
            acquired = True
        except portalocker.AlreadyLocked:
            if blocking:
                raise CacheError(f"cannot acquire cache lease {path}") from None
        except (OSError, portalocker.LockException) as error:
            raise CacheError(f"cannot acquire cache lease {path}: {error}") from error
        yield acquired
    finally:
        try:
            if acquired:
                portalocker.unlock(lease_file)
        except (OSError, portalocker.LockException) as error:
            raise CacheError(f"cannot release cache lease {path}: {error}") from error
        finally:
            lease_file.close()


@contextmanager
def _publisher_lease(cache_root: Path, namespace: str, digest: str) -> Iterator[None]:
    """Hold the shared side of an object's lease while publishing it."""

    with _lease(
        _lease_path(cache_root, namespace, digest),
        exclusive=False,
        blocking=True,
    ) as acquired:
        if not acquired:  # pragma: no cover - blocking acquisition cannot skip.
            raise CacheError("cache publisher lease was unexpectedly skipped")
        yield


@contextmanager
def _reader_lease(cache_root: Path, namespace: str, digest: str) -> Iterator[None]:
    """Hold the shared side of an object's lease while reading it."""

    with _lease(
        _lease_path(cache_root, namespace, digest),
        exclusive=False,
        blocking=True,
    ) as acquired:
        if not acquired:  # pragma: no cover - blocking acquisition cannot skip.
            raise CacheError("cache reader lease was unexpectedly skipped")
        yield


@contextmanager
def _cleaner_lease(cache_root: Path, namespace: str, digest: str) -> Iterator[bool]:
    """Try to hold the exclusive side of an object's lease without waiting."""

    with _lease(
        _lease_path(cache_root, namespace, digest),
        exclusive=True,
        blocking=False,
    ) as acquired:
        yield acquired


@contextmanager
def _publication_lock(cache_root: Path, namespace: str, digest: str) -> Iterator[None]:
    """Serialize the short validation and atomic-commit phases."""

    with _lease(
        _lease_path(cache_root, namespace, digest, publication=True),
        exclusive=True,
        blocking=True,
    ) as acquired:
        if not acquired:  # pragma: no cover - blocking acquisition cannot skip.
            raise CacheError("cache publication lock was unexpectedly skipped")
        yield


def _matches(
    path: Path, digest: str, size: int | None, *, subject: str | None = None
) -> bool:
    label = f"Checking cache for {subject}" if subject is not None else None
    try:
        with path.open("rb") as source, transfer_progress(label, size) as update:
            if update is None:
                actual = hashlib.file_digest(source, "sha256")
                count = source.tell()
            else:
                actual = hashlib.sha256()
                count = 0
                while chunk := source.read(_CHUNK_SIZE):
                    actual.update(chunk)
                    count += len(chunk)
                    update(count)
    except OSError as error:
        raise CacheError(f"cannot read cached object {path}: {error}") from error
    return actual.hexdigest() == digest and (size is None or count == size)


def _content_decoder(
    headers: Sequence[str],
    url: str,
    retrieval_error: Callable[[str], DatamongerError],
) -> tuple[zlib._Decompress | None, str | None]:
    """Return the declared non-identity coding and its decompressor, if any."""

    if not headers:
        return None, None
    header = ", ".join(headers)
    codings = [coding.strip() for value in headers for coding in value.split(",")]
    if any(_HTTP_TOKEN.fullmatch(coding) is None for coding in codings):
        raise retrieval_error(f"malformed HTTP content coding {header!r} from {url}")
    non_identity = [
        coding.lower() for coding in codings if coding.lower() != "identity"
    ]
    if len(non_identity) > 1:
        raise retrieval_error(f"multiple HTTP content codings {header!r} from {url}")
    if not non_identity:
        return None, None
    # The artifact is defined as the content after the declared codings are
    # removed. We undo gzip because CDNs apply it despite Accept-Encoding:
    # identity; anything else stays unsupported rather than guessed at.
    if non_identity[0] in {"gzip", "x-gzip"}:
        return zlib.decompressobj(16 + zlib.MAX_WBITS), non_identity[0]
    raise retrieval_error(f"unsupported HTTP content coding {header!r} from {url}")


def _content_length(
    headers: Sequence[str],
    url: str,
    retrieval_error: Callable[[str], DatamongerError],
) -> int | None:
    """Validate and return the response's encoded content length."""

    if not headers:
        return None
    values = [value.strip() for header in headers for value in header.split(",")]
    if any(not value.isascii() or not value.isdecimal() for value in values):
        raise retrieval_error(f"malformed HTTP Content-Length from {url}")
    lengths = {int(value) for value in values}
    if len(lengths) != 1:
        raise retrieval_error(f"conflicting HTTP Content-Length values from {url}")
    return lengths.pop()


def _has_transfer_coding(
    headers: Sequence[str],
    url: str,
    retrieval_error: Callable[[str], DatamongerError],
) -> bool:
    """Validate transfer coding handled by the HTTP stack."""

    if not headers:
        return False
    codings = [
        coding.strip().lower() for value in headers for coding in value.split(",")
    ]
    if codings != ["chunked"]:
        header = ", ".join(headers)
        raise retrieval_error(f"unsupported HTTP transfer coding {header!r} from {url}")
    return True


def _unlink(path: Path) -> None:
    try:
        path.unlink(missing_ok=True)
    except OSError as error:
        raise CacheError(
            f"cannot discard invalid cache object {path}: {error}"
        ) from error


def _validate_download(
    *,
    cache_root: Path,
    namespace: str,
    url: str,
    digest: str,
    size: int | None,
    integrity_error: Callable[[str], DatamongerError],
    retrieval_error: Callable[[str], DatamongerError] = RetrievalError,
) -> Path:
    target = _validate_cache_target(
        cache_root=cache_root,
        namespace=namespace,
        digest=digest,
        size=size,
        integrity_error=integrity_error,
    )
    if not _is_http_url(url):
        raise retrieval_error(f"unsupported retrieval URL scheme for {url!r}")
    return target


def _validate_cache_target(
    *,
    cache_root: Path,
    namespace: str,
    digest: str,
    size: int | None,
    integrity_error: Callable[[str], DatamongerError],
) -> Path:
    if namespace not in _NAMESPACES:
        raise CacheError(f"unsupported cache namespace {namespace!r}")
    _validate_object_identity(digest, size, integrity_error)
    return cache_root / namespace / "sha256" / digest


def _validate_object_identity(
    digest: str,
    size: int | None,
    integrity_error: Callable[[str], DatamongerError],
) -> None:
    if _SHA256.fullmatch(digest) is None:
        raise integrity_error(f"invalid expected SHA-256 digest {digest!r}")
    if size is not None and size < 0:
        raise integrity_error(f"invalid expected size {size}")


def _ensure_cached(
    *,
    cache_root: Path,
    namespace: str,
    target: Path,
    url: str,
    digest: str,
    size: int | None,
    integrity_error: Callable[[str], DatamongerError],
    retrieval_error: Callable[[str], DatamongerError],
    progress_subject: str | None = None,
) -> Path:
    try:
        target.parent.mkdir(parents=True, exist_ok=True)
    except OSError as error:
        raise CacheError(
            f"cannot create cache directory {target.parent}: {error}"
        ) from error

    # Publishers may download concurrently, but serializing the short check and
    # commit phases avoids replacing a complete object that another publisher
    # has just made available.
    with _publication_lock(cache_root, namespace, digest):
        if target.exists():
            if _matches(target, digest, size, subject=progress_subject):
                return target
            _unlink(target)

    downloaded: DownloadedFile | None = None
    try:
        downloaded = _download_to_temporary(
            directory=target.parent,
            url=url,
            size=size,
            integrity_error=integrity_error,
            retrieval_error=retrieval_error,
            progress_subject=progress_subject,
        )
        if size is not None and downloaded.size != size:
            raise integrity_error(
                f"size mismatch for {url}: expected {size}, received {downloaded.size}"
            )
        if downloaded.sha256 != digest:
            message = (
                f"SHA-256 mismatch for {url}: expected {digest}, "
                f"received {downloaded.sha256}"
            )
            raise integrity_error(message)

        with _publication_lock(cache_root, namespace, digest):
            if target.exists() and _matches(target, digest, size):
                _unlink(downloaded.path)
                downloaded = None
            else:
                if target.exists():
                    _unlink(target)
                os.replace(downloaded.path, target)
                downloaded = None
        return target
    except DatamongerError:
        raise
    except OSError as error:
        raise retrieval_error(f"cannot retrieve {url}: {error}") from error
    finally:
        if downloaded is not None:
            with suppress(OSError):
                downloaded.path.unlink(missing_ok=True)


def _download_to_temporary(
    *,
    directory: Path,
    url: str,
    size: int | None,
    integrity_error: Callable[[str], DatamongerError],
    retrieval_error: Callable[[str], DatamongerError],
    progress_subject: str | None = None,
) -> DownloadedFile:
    """Download exact artifact bytes to a temporary file in ``directory``."""

    label = f"Downloading {progress_subject}" if progress_subject is not None else None
    temporary_path: Path | None = None
    try:
        request = urllib.request.Request(
            url, headers={"Accept-Encoding": "identity", "User-Agent": "datamonger"}
        )
        with urllib.request.urlopen(request, timeout=30) as response:
            final_url = response.geturl()
            if not _is_http_url(final_url):
                raise retrieval_error(
                    f"retrieval redirected to an unsupported URL {final_url!r}"
                )
            decoder, content_coding = _content_decoder(
                response.headers.get_all("Content-Encoding", []), url, retrieval_error
            )
            has_transfer_coding = _has_transfer_coding(
                response.headers.get_all("Transfer-Encoding", []),
                url,
                retrieval_error,
            )
            encoded_size = None
            if not has_transfer_coding:
                encoded_size = _content_length(
                    response.headers.get_all("Content-Length", []),
                    url,
                    retrieval_error,
                )
            total = (
                size
                if size is not None
                else (encoded_size if decoder is None else None)
            )
            with (
                transfer_progress(label, total) as update_progress,
                tempfile.NamedTemporaryFile(
                    mode="wb", dir=directory, prefix=".download-", delete=False
                ) as temporary,
            ):
                temporary_path = Path(temporary.name)
                actual = hashlib.sha256()
                count = 0
                encoded_count = 0

                # Hash and size-check the decoded stream: the artifact is the
                # content after HTTP content codings are removed.
                def emit(data: bytes) -> None:
                    nonlocal count
                    temporary.write(data)
                    actual.update(data)
                    count += len(data)
                    if size is not None and count > size:
                        raise integrity_error(
                            f"size mismatch for {url}: expected {size}, "
                            f"received more than {size}"
                        )
                    if update_progress is not None:
                        update_progress(count)

                while chunk := response.read(_CHUNK_SIZE):
                    encoded_count += len(chunk)
                    if decoder is None:
                        emit(chunk)
                        continue
                    compressed = chunk
                    while compressed:
                        emit(decoder.decompress(compressed, _CHUNK_SIZE))
                        if decoder.unused_data:
                            raise retrieval_error(f"data after gzip stream from {url}")
                        compressed = decoder.unconsumed_tail
                if decoder is not None:
                    emit(decoder.flush())
                    if not decoder.eof:
                        raise retrieval_error(f"truncated gzip content from {url}")
                    if decoder.unused_data:
                        raise retrieval_error(f"data after gzip stream from {url}")
                if encoded_size is not None and encoded_count != encoded_size:
                    raise retrieval_error(
                        f"truncated HTTP content from {url}: expected "
                        f"{encoded_size} bytes, received {encoded_count}"
                    )
                temporary.flush()
                os.fsync(temporary.fileno())
        result = DownloadedFile(
            path=temporary_path,
            size=count,
            sha256=actual.hexdigest(),
            content_coding=content_coding,
        )
        temporary_path = None
        return result
    except DatamongerError:
        raise
    except (
        OSError,
        urllib.error.URLError,
        http.client.HTTPException,
        zlib.error,
    ) as error:
        raise retrieval_error(f"cannot retrieve {url}: {error}") from error
    finally:
        if temporary_path is not None:
            with suppress(OSError):
                temporary_path.unlink(missing_ok=True)


def download_unverified(
    *,
    directory: Path,
    url: str,
    retrieval_error: Callable[[str], DatamongerError] = RetrievalError,
) -> DownloadedFile:
    """Download a URL without a predeclared digest for authoring inspection."""

    if not _is_http_url(url):
        raise retrieval_error(f"unsupported retrieval URL scheme for {url!r}")
    try:
        directory.mkdir(parents=True, exist_ok=True)
    except OSError as error:
        raise CacheError(
            f"cannot create download directory {directory}: {error}"
        ) from error
    return _download_to_temporary(
        directory=directory,
        url=url,
        size=None,
        integrity_error=retrieval_error,
        retrieval_error=retrieval_error,
    )


@contextmanager
def verified_download_lease(
    *,
    cache_root: Path,
    namespace: str,
    url: str,
    digest: str,
    size: int | None,
    integrity_error: Callable[[str], DatamongerError],
    retrieval_error: Callable[[str], DatamongerError] = RetrievalError,
    progress_subject: str | None = None,
) -> Iterator[Path]:
    """Yield a verified path while retaining its reader lease."""

    target = _validate_download(
        cache_root=cache_root,
        namespace=namespace,
        url=url,
        digest=digest,
        size=size,
        integrity_error=integrity_error,
        retrieval_error=retrieval_error,
    )
    with _publisher_lease(cache_root, namespace, digest):
        path = _ensure_cached(
            cache_root=cache_root,
            namespace=namespace,
            target=target,
            url=url,
            digest=digest,
            size=size,
            integrity_error=integrity_error,
            retrieval_error=retrieval_error,
            progress_subject=progress_subject,
        )
        with _reader_lease(cache_root, namespace, digest):
            yield path


@contextmanager
def verified_cache_lease(
    *,
    cache_root: Path,
    namespace: str,
    digest: str,
    size: int | None,
    integrity_error: Callable[[str], DatamongerError],
    unavailable_error: Callable[[str], DatamongerError],
    description: str,
    progress_subject: str | None = None,
) -> Iterator[Path]:
    """Yield a verified cached object without attempting network access."""

    target = _validate_cache_target(
        cache_root=cache_root,
        namespace=namespace,
        digest=digest,
        size=size,
        integrity_error=integrity_error,
    )
    with _reader_lease(cache_root, namespace, digest):
        if not target.is_file() or not _matches(
            target, digest, size, subject=progress_subject
        ):
            raise unavailable_error(
                f"verified {description} {digest} is unavailable while offline"
            )
        yield target


def verified_download(
    *,
    cache_root: Path,
    namespace: str,
    url: str,
    digest: str,
    size: int | None,
    integrity_error: Callable[[str], DatamongerError],
    retrieval_error: Callable[[str], DatamongerError] = RetrievalError,
) -> Path:
    """Return a verified cached URL response, downloading it when absent."""

    with verified_download_lease(
        cache_root=cache_root,
        namespace=namespace,
        url=url,
        digest=digest,
        size=size,
        integrity_error=integrity_error,
        retrieval_error=retrieval_error,
    ) as path:
        return path
