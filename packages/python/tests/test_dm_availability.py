from __future__ import annotations

import importlib.util
import sys
from email.message import Message
from io import BytesIO
from pathlib import Path
from unittest.mock import MagicMock
from urllib.error import HTTPError

import pytest

TOOLS = Path(__file__).resolve().parents[3] / "tools"
if str(TOOLS) not in sys.path:
    sys.path.insert(0, str(TOOLS))
SPEC = importlib.util.spec_from_file_location(
    "dm_availability", TOOLS / "dm_availability.py"
)
assert SPEC is not None and SPEC.loader is not None
dm_availability = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(dm_availability)


@pytest.mark.parametrize(
    ("artifacts", "expected"),
    [
        ([["reachable"], ["reachable"]], "reachable"),
        ([["missing", "reachable"], ["reachable"]], "degraded"),
        ([["missing", "missing"], ["reachable"]], "unavailable"),
        ([["missing", "unknown"], ["reachable"]], "unknown"),
        ([[]], "metadata-only"),
    ],
)
def test_availability_requires_a_location_for_each_artifact(
    artifacts: list[list[str]], expected: str
) -> None:
    locations = {
        f"https://example.org/{index}/{number}": status
        for index, artifact in enumerate(artifacts)
        for number, status in enumerate(artifact)
    }
    records = [
        {
            "distribution": "upstream-only" if artifact else "metadata-only",
            "downloads": [
                {"url": f"https://example.org/{index}/{number}"}
                for number in range(len(artifact))
            ],
        }
        for index, artifact in enumerate(artifacts)
    ]
    assert dm_availability.dataset_status(records, locations) == expected


def test_probe_limits_response_reads_and_retries_transient_errors(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    url = "https://example.org/data"
    response = MagicMock()
    response.status = 200
    response.headers = Message()
    response.geturl.return_value = url
    response.read.return_value = b"x"
    response.__enter__.return_value = response
    headers = Message()
    headers["Retry-After"] = "60"
    opener = MagicMock(
        side_effect=[HTTPError(url, 429, "rate limited", headers, BytesIO()), response]
    )
    sleep = MagicMock()
    monkeypatch.setattr(dm_availability, "urlopen", opener)
    monkeypatch.setattr("dm_http.time.sleep", sleep)
    monkeypatch.setattr("dm_http.time.monotonic", lambda: 10.0)

    result = dm_availability.probe(url, dm_availability.HostPacer())
    assert result.status == "reachable"
    assert result.failures == [{"http_status": 429, "reason": "rate limited"}]
    assert opener.call_args.args[0].get_header("Range") == "bytes=0-0"
    assert opener.call_args.args[0].get_header("User-agent") == (
        "datamonger-availability (+https://datamonger.dev)"
    )
    response.read.assert_called_once_with(1)
    response.__exit__.assert_called_once()
    sleep.assert_called_once_with(60)


def test_probe_reports_missing_files_without_retry(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    url = "https://example.org/missing"
    opener = MagicMock(side_effect=HTTPError(url, 404, "missing", Message(), BytesIO()))
    monkeypatch.setattr(dm_availability, "urlopen", opener)

    assert dm_availability.probe(url, dm_availability.HostPacer()) == (
        "missing",
        [{"http_status": 404, "reason": "missing"}],
    )
    opener.assert_called_once()


def test_report_reuses_shared_locations(monkeypatch: pytest.MonkeyPatch) -> None:
    url = "https://example.org/data"
    failures = [{"http_status": 403, "reason": "forbidden"}]
    probe = MagicMock(return_value=dm_availability.ProbeResult("unknown", failures))
    monkeypatch.setattr(dm_availability, "probe", probe)
    datasets = [
        {
            "source": "fixture",
            "name": "repeated",
            "version": version,
            "artifacts": [
                {"distribution": "upstream-only", "downloads": [{"url": url}]}
            ],
        }
        for version in ("1", "2")
    ]

    assert dm_availability.check_datasets(datasets) == (
        {"fixture:repeated@1": "unknown", "fixture:repeated@2": "unknown"},
        {url: failures},
    )
    probe.assert_called_once()
    assert probe.call_args.args[0] == url


def test_history_counts_each_version_across_registry_releases() -> None:
    current = {
        "checked_at": "2026-04-01T04:00:00+00:00",
        "datasets": {
            "fixture:data@2": "unknown",
            "fixture:metadata@1": "metadata-only",
        },
        "index_sha256": "current",
    }
    previous = [
        {
            "checked_at": "2026-03-02T03:59:59+00:00",
            "datasets": {
                "fixture:data@1": "reachable",
                "fixture:data@2": "unavailable",
            },
        },
        {
            "checked_at": "2026-03-02T04:00:00+00:00",
            "datasets": {
                "fixture:data@2": "degraded",
                "fixture:metadata@1": "reachable",
            },
            "index_sha256": "previous",
        },
        {
            "checked_at": "2026-03-15T04:00:00+00:00",
            "datasets": {"fixture:data@2": "metadata-only"},
        },
    ]

    assert dm_availability.summarize_history(current, previous) == {
        "fixture:data@2": {
            "first_checked_on": "2026-03-02",
            "all_time": {"reachable": 1, "unavailable": 1, "unknown": 1},
            "last_30_days": {"reachable": 1, "unavailable": 0, "unknown": 1},
        }
    }


def test_long_cooldown_defers_other_urls_on_the_same_host(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    url = "https://zenodo.org/one"
    headers = Message()
    headers["Retry-After"] = "Thu, 10 Dec 2026 10:05:00 GMT"
    opener = MagicMock(
        side_effect=HTTPError(url, 429, "rate limited", headers, BytesIO())
    )
    monkeypatch.setattr(dm_availability, "urlopen", opener)
    monkeypatch.setattr("dm_http.time.time", lambda: 1796896800.0)
    monkeypatch.setattr("dm_http.time.monotonic", lambda: 10.0)

    pacer = dm_availability.HostPacer()
    first = dm_availability.probe(url, pacer)
    second = dm_availability.probe("https://zenodo.org/two", pacer)

    assert first.failures[0]["http_status"] == 429
    assert second.failures == [
        {"http_status": None, "reason": "host cooldown in effect"}
    ]
    assert pacer.wait("https://another.example/one")
    opener.assert_called_once()
