"""Verify a published LargeST deposit and generate its Datamonger manifests."""

from __future__ import annotations

import argparse
import hashlib
import json
from datetime import UTC, datetime
from pathlib import Path
from typing import Any
from urllib.request import Request, urlopen

import yaml
from prepare import (
    AUTHORS,
    PAPER,
    ROLES,
    ROOT,
    UPSTREAM,
    YEARS,
    artifact_paths,
    write_json,
)

LICENSE = "CC-BY-NC-4.0"
LICENSE_URL = "https://creativecommons.org/licenses/by-nc/4.0/"
REVIEWER = "Codex (automated source and deposit verification)"
CURATION = "curation/liu2023-california/1"


def verify_file(url: str, expected: dict[str, Any]) -> None:
    request = Request(
        url, headers={"Accept-Encoding": "identity", "User-Agent": "datamonger"}
    )
    digest = hashlib.sha256()
    size = 0
    with urlopen(request, timeout=60) as response:
        while chunk := response.read(1024 * 1024):
            digest.update(chunk)
            size += len(chunk)
    if {"size": size, "sha256": digest.hexdigest()} != expected:
        raise ValueError(f"{url} differs from the verified staged artifact")


def make_manifest(
    year: int,
    names: dict[str, Path],
    report: dict[str, Any],
    doi: str,
    api: str,
    date: str,
) -> dict[str, Any]:
    return {
        "schema_version": 13,
        "source": "datamonger",
        "name": f"liu2023-california-{year}",
        "version": "1",
        "title": f"LargeST California traffic flow, {year}",
        "description": (
            f"Raw five-minute California traffic-flow observations for {year} "
            "with PeMS sensor IDs and the shared LargeST road-network adjacency matrix."
        ),
        "modality": "array",
        "provenance": {
            "provider": "Datamonger; derived from LargeST",
            "upstream_name": "The LargeST Benchmark Dataset",
            "upstream_version": "1",
            "landing_page": UPSTREAM,
            "retrieved_at": date,
            "authors": AUTHORS,
            "citations": [
                {"citation": f"Liu et al. (2023). LargeST. {PAPER}", "role": "paper"},
                {
                    "citation": f"LargeST California NumPy edition, version 1. {doi}",
                    "role": "dataset",
                },
            ],
        },
        "license": {
            "status": "known",
            "identifier": LICENSE,
            "url": LICENSE_URL,
            "evidence": (
                f"LargeST paper section 4.3 licenses the benchmark under CC BY-NC 4.0. "
                f"The deposit preserves those terms. See {CURATION}/RIGHTS.md."
            ),
            "reviewed_by": REVIEWER,
            "reviewed_at": date,
        },
        "preprocessing": {
            "upstream": {
                "status": "documented",
                "evidence": [PAPER],
                "steps": [
                    {
                        "kind": "graph-construction",
                        "description": (
                            "Construct a weighted adjacency matrix from road-network "
                            "distances between PeMS sensors."
                        ),
                    },
                ],
            },
            "datamonger": {
                "status": "documented",
                "evidence": [f"{CURATION}/DATASET.md", f"{CURATION}/prepare.py"],
                "steps": [
                    {
                        "kind": "format-conversion",
                        "description": (
                            "Match observation columns to adjacency positions "
                            "by PeMS ID and write NumPy arrays."
                        ),
                    }
                ],
            },
        },
        "artifacts": [
            {
                "name": role,
                "format": "npy",
                "compression": "gzip",
                "distribution": "mirror",
                **report["artifacts"][path.name],
                "downloads": [
                    {"kind": "mirror", "url": f"{api}/files/{path.name}/content"}
                ],
            }
            for role, path in names.items()
        ],
        "representation": {
            "decoder": "npy",
            "decoder_version": 1,
            "inputs": {role: role for role in ROLES},
            "options": {"components": list(ROLES)},
            "expect": report["years"][str(year)],
        },
    }


def generate(staging: Path, record_id: int, output: Path) -> None:
    from dm_index import validate_manifest

    if output.exists() or output.is_relative_to(ROOT):
        raise ValueError("Choose a new manifest output directory outside the checkout")
    report = json.loads((staging / "verification.json").read_text(encoding="utf-8"))
    names_by_year = {year: artifact_paths(year, staging) for year in YEARS}
    names = {path.name for paths in names_by_year.values() for path in paths.values()}
    if names != set(report["artifacts"]) or set(report["years"]) != {
        str(y) for y in YEARS
    }:
        raise ValueError("The verification report must cover all five years")
    api = f"https://zenodo.org/api/records/{record_id}"
    with urlopen(
        Request(api, headers={"Accept": "application/json"}), timeout=60
    ) as response:
        record = json.load(response)
    if record.get("doi") != f"10.5281/zenodo.{record_id}":
        raise ValueError("Use the numeric record ID for the deposit version DOI")
    metadata = record["metadata"]
    license_ids = [entry.get("id", "") for entry in metadata.get("rights", [])]
    license_ids.append(metadata.get("license", {}).get("id", ""))
    if LICENSE.lower() not in {identifier.lower() for identifier in license_ids}:
        raise ValueError(f"Published Zenodo record must declare {LICENSE}")
    doi = f"https://doi.org/{record['doi']}"
    date = datetime.now(UTC).date().isoformat()
    manifests = [
        make_manifest(year, paths, report, doi, api, date)
        for year, paths in names_by_year.items()
    ]
    for manifest in manifests:
        validate_manifest(manifest, root=ROOT)
    for name in sorted(names):
        print(f"Verifying anonymous download of {name}", flush=True)
        verify_file(f"{api}/files/{name}/content", report["artifacts"][name])
    output.mkdir()
    for manifest in manifests:
        path = output / f"{manifest['name']}-1.yaml"
        path.write_text(yaml.safe_dump(manifest, sort_keys=False), encoding="utf-8")
    write_json(
        output / "zenodo-record.json",
        {
            "id": record_id,
            "doi": record["doi"],
            "url": f"https://zenodo.org/records/{record_id}",
            "verified_at": date,
            "verified_by": REVIEWER,
            "files": report["artifacts"],
        },
    )


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("staging", type=Path)
    parser.add_argument("record_id", type=int)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    generate(args.staging, args.record_id, args.output.resolve())


if __name__ == "__main__":
    main()
