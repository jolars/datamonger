"""Probe the download locations for the website's bundled dataset catalog."""

from __future__ import annotations

import json
import time
from collections.abc import Mapping, Sequence
from datetime import UTC, datetime
from http.client import HTTPException
from typing import Any, Literal
from urllib.error import HTTPError
from urllib.parse import urlsplit
from urllib.request import Request, urlopen

from dm_catalog import DEFAULT_SELECTOR, ROOT, load_snapshot

LocationStatus = Literal["reachable", "missing", "unknown"]
DatasetStatus = Literal[
    "reachable", "degraded", "unavailable", "unknown", "metadata-only"
]


def probe(url: str) -> LocationStatus:
    """Request one byte and close the response even if the server ignores Range."""
    if urlsplit(url).scheme not in {"https", "http"}:
        return "unknown"
    request = Request(
        url, headers={"Range": "bytes=0-0", "Accept-Encoding": "identity"}
    )
    for attempt in range(2):
        delay = 1
        try:
            with urlopen(request, timeout=8) as response:
                if (
                    response.status in {200, 206}
                    and urlsplit(response.geturl()).scheme in {"https", "http"}
                    and response.headers.get_content_type() != "text/html"
                    and response.read(1)
                ):
                    return "reachable"
                return "unknown"
        except HTTPError as error:
            with error:
                if error.code in {404, 410}:
                    return "missing"
                if error.code not in {408, 429} and not 500 <= error.code < 600:
                    return "unknown"
                retry_after = error.headers.get("Retry-After")
                if retry_after is not None:
                    if (
                        len(retry_after) > 2
                        or not retry_after.isascii()
                        or not retry_after.isdecimal()
                    ):
                        return "unknown"
                    delay = max(delay, int(retry_after))
                    if delay > 15:
                        return "unknown"
        except (OSError, HTTPException, ValueError):
            pass
        if attempt == 0:
            time.sleep(delay)
    return "unknown"


def dataset_status(
    artifacts: Sequence[Mapping[str, Any]], locations: Mapping[str, LocationStatus]
) -> DatasetStatus:
    """Require a reachable location for every registered artifact."""
    if any(artifact["distribution"] == "metadata-only" for artifact in artifacts):
        return "metadata-only"
    statuses = [
        [locations[download["url"]] for download in artifact["downloads"]]
        for artifact in artifacts
    ]
    if any(
        status and all(value == "missing" for value in status) for status in statuses
    ):
        return "unavailable"
    if any("reachable" not in status for status in statuses):
        return "unknown"
    if any(value != "reachable" for status in statuses for value in status):
        return "degraded"
    return "reachable"


def check_datasets(
    datasets: Sequence[Mapping[str, Any]],
) -> dict[str, DatasetStatus]:
    """Probe each distinct URL once per report, with requests spaced apart."""
    urls = dict.fromkeys(
        download["url"]
        for dataset in datasets
        for artifact in dataset["artifacts"]
        for download in artifact["downloads"]
    )
    locations = {}
    for index, url in enumerate(urls):
        if index:
            time.sleep(1)
        locations[url] = probe(url)
    return {
        f"{dataset['source']}:{dataset['name']}@{dataset['version']}": dataset_status(
            dataset["artifacts"], locations
        )
        for dataset in datasets
    }


def main() -> None:
    selector, index = load_snapshot(ROOT, DEFAULT_SELECTOR)
    checked_at = datetime.now(UTC).isoformat(timespec="seconds")
    print(
        json.dumps(
            {
                "schema_version": 1,
                "registry_release": selector["release"],
                "index_sha256": selector["index_sha256"],
                "checked_at": checked_at,
                "datasets": check_datasets(index["datasets"]),
            },
            sort_keys=True,
        )
    )


if __name__ == "__main__":
    main()
