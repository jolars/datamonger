"""Probe the download locations for the website's bundled dataset catalog."""

from __future__ import annotations

import argparse
import json
import subprocess
from collections.abc import Iterable, Iterator, Mapping, Sequence
from datetime import UTC, datetime, timedelta
from http.client import HTTPException
from itertools import chain
from typing import Any, Literal, NamedTuple, TypedDict
from urllib.error import HTTPError
from urllib.parse import urlsplit
from urllib.request import Request, urlopen

from dm_catalog import DEFAULT_SELECTOR, ROOT, load_snapshot
from dm_http import HostPacer

LocationStatus = Literal["reachable", "missing", "unknown"]
DatasetStatus = Literal[
    "reachable", "degraded", "unavailable", "unknown", "metadata-only"
]


class Observation(TypedDict):
    checked_at: str
    datasets: dict[str, DatasetStatus]


class Counts(TypedDict):
    reachable: int
    unavailable: int
    unknown: int


class AvailabilitySummary(TypedDict):
    first_checked_on: str
    all_time: Counts
    last_30_days: Counts


class ProbeFailure(TypedDict):
    http_status: int | None
    reason: str


class ProbeResult(NamedTuple):
    status: LocationStatus
    failures: list[ProbeFailure]


def probe(url: str, pacer: HostPacer) -> ProbeResult:
    """Request one byte and close the response even if the server ignores Range."""
    failures: list[ProbeFailure] = []
    if urlsplit(url).scheme not in {"https", "http"}:
        failures.append({"http_status": None, "reason": "unsupported URL scheme"})
        return ProbeResult("unknown", failures)
    request = Request(
        url,
        headers={
            "Range": "bytes=0-0",
            "Accept-Encoding": "identity",
            "User-Agent": "datamonger-availability (+https://datamonger.dev)",
        },
    )
    for _ in range(2):
        if not pacer.wait(url):
            failures.append({"http_status": None, "reason": "host cooldown in effect"})
            break
        try:
            with urlopen(request, timeout=8) as response:
                final_url = response.geturl()
                pacer.observe(final_url, response.status, response.headers)
                if (
                    response.status in {200, 206}
                    and urlsplit(final_url).scheme in {"https", "http"}
                    and response.headers.get_content_type() != "text/html"
                    and response.read(1)
                ):
                    return ProbeResult("reachable", failures)
                failures.append(
                    {
                        "http_status": response.status,
                        "reason": "response did not provide an artifact byte",
                    }
                )
                break
        except HTTPError as error:
            with error:
                if error.headers is not None:
                    pacer.observe(error.geturl(), error.code, error.headers)
                failures.append(
                    {"http_status": error.code, "reason": str(error.reason)}
                )
                if error.code in {404, 410}:
                    return ProbeResult("missing", failures)
                if error.code not in {408, 429} and not 500 <= error.code < 600:
                    break
        except (OSError, HTTPException, ValueError) as error:
            failures.append({"http_status": None, "reason": str(error)})
    return ProbeResult("unknown", failures)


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
) -> tuple[dict[str, DatasetStatus], dict[str, list[ProbeFailure]]]:
    """Probe each distinct URL and keep diagnostics for failed attempts."""
    urls = dict.fromkeys(
        download["url"]
        for dataset in datasets
        for artifact in dataset["artifacts"]
        for download in artifact["downloads"]
    )
    pacer = HostPacer()
    locations = {url: probe(url, pacer) for url in urls}
    statuses = {url: result.status for url, result in locations.items()}
    datasets_by_status = {
        f"{dataset['source']}:{dataset['name']}@{dataset['version']}": dataset_status(
            dataset["artifacts"], statuses
        )
        for dataset in datasets
    }
    failures = {
        url: result.failures for url, result in locations.items() if result.failures
    }
    return datasets_by_status, failures


def historical_reports(ref: str) -> Iterator[Observation]:
    """Read each previously published observation from the report branch."""
    commits = subprocess.check_output(
        ["git", "log", "--format=%H", ref, "--", "availability.json"],
        cwd=ROOT,
        text=True,
    )
    for commit in commits.splitlines():
        yield json.loads(
            subprocess.check_output(
                ["git", "show", f"{commit}:availability.json"], cwd=ROOT
            )
        )


def summarize_history(
    current: Observation, history: Iterable[Observation]
) -> dict[str, AvailabilitySummary]:
    """Count observations for the same dataset version across registry releases."""
    end = datetime.fromisoformat(current["checked_at"])
    cutoff = end - timedelta(days=30)
    summaries: dict[str, AvailabilitySummary] = {
        dataset: {
            "first_checked_on": end.date().isoformat(),
            "all_time": {"reachable": 0, "unavailable": 0, "unknown": 0},
            "last_30_days": {"reachable": 0, "unavailable": 0, "unknown": 0},
        }
        for dataset, status in current["datasets"].items()
        if status != "metadata-only"
    }

    for report in chain((current,), history):
        checked_at = datetime.fromisoformat(report["checked_at"]).astimezone(UTC)
        if checked_at > end:
            continue
        checked_on = checked_at.date().isoformat()
        for dataset, status in report["datasets"].items():
            if status == "metadata-only" or dataset not in summaries:
                continue
            summary = summaries[dataset]
            summary["first_checked_on"] = min(summary["first_checked_on"], checked_on)
            outcome = "reachable" if status == "degraded" else status
            summary["all_time"][outcome] += 1
            if checked_at >= cutoff:
                summary["last_30_days"][outcome] += 1

    return summaries


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--history-ref", help="Git ref with previous availability reports"
    )
    args = parser.parse_args()
    selector, index = load_snapshot(ROOT, DEFAULT_SELECTOR)
    checked_at = datetime.now(UTC).isoformat(timespec="seconds")
    datasets, location_failures = check_datasets(index["datasets"])
    current: Observation = {"checked_at": checked_at, "datasets": datasets}
    previous = historical_reports(args.history_ref) if args.history_ref else ()
    print(
        json.dumps(
            {
                "schema_version": 1,
                "registry_release": selector["release"],
                "index_sha256": selector["index_sha256"],
                **current,
                "location_failures": location_failures,
                "history": summarize_history(current, previous),
            },
            sort_keys=True,
        )
    )


if __name__ == "__main__":
    main()
