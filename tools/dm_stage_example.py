"""Stage the offline Seeds example for a client distribution build."""

from __future__ import annotations

import argparse
import gzip
import hashlib
import json
import re
import sys
import time
from pathlib import Path
from urllib.error import HTTPError, URLError
from urllib.request import Request, urlopen

ROOT = Path(__file__).resolve().parents[1]
STORES = {
    "cli": Path("packages/cli/assets"),
    "python": Path("packages/python/src/datamonger/_data"),
    "r": Path("packages/r/inst/extdata"),
}
SEEDS_ID = ("datamonger", "charytanowicz2010", "1")
ATTRIBUTION = Path("curation/charytanowicz2010/1/DATASET.md")


def stage(root: Path, client: str, source: Path | None = None) -> Path | None:
    """Use the client's registry to verify and stage the exact artifact bytes."""
    store = root / STORES[client]
    if client == "r":
        index_bytes = gzip.decompress((store / "index.json.gz").read_bytes())
    else:
        index_bytes = (store / "index.json").read_bytes()
    datasets = json.loads(index_bytes)["datasets"]
    seeds = next(
        (
            dataset
            for dataset in datasets
            if (dataset["source"], dataset["name"], dataset["version"]) == SEEDS_ID
        ),
        None,
    )
    if seeds is None:
        return None

    (artifact,) = seeds["artifacts"]
    size = artifact["size"]
    digest = artifact["sha256"]
    if not isinstance(digest, str) or not re.fullmatch(r"[0-9a-f]{64}", digest):
        raise ValueError("invalid Seeds artifact SHA-256")
    if type(size) is not int or size < 1:
        raise ValueError("invalid Seeds artifact size")
    if source is None:
        url = next(
            download["url"]
            for download in artifact["downloads"]
            if download["kind"] == "mirror"
        )
        if not url.startswith("https://"):
            raise ValueError("Seeds mirror must use HTTPS")
        request = Request(
            url,
            headers={
                "Accept-Encoding": "identity",
                "User-Agent": "datamonger-stage-example (+https://datamonger.dev)",
            },
        )
        for delay in (2, 4, 0):
            try:
                with urlopen(request, timeout=60) as response:
                    if not response.geturl().startswith("https://"):
                        raise ValueError("Seeds mirror redirected away from HTTPS")
                    contents = response.read(size + 1)
                break
            except (URLError, TimeoutError, ConnectionError) as error:
                if not delay or (
                    isinstance(error, HTTPError) and not 500 <= error.code < 600
                ):
                    raise
                time.sleep(delay)
    else:
        contents = source.read_bytes()
    if len(contents) != size or hashlib.sha256(contents).hexdigest() != digest:
        raise ValueError("Seeds artifact does not match the bundled registry")

    documentation = (root / ATTRIBUTION).read_bytes()
    if client == "r":
        # Keep paths within the portable R source tarball limit.
        path = store / "objects" / digest
        notice = path.parent / "ATTRIBUTION.md"
    else:
        path = store / "store-v1" / "artifacts" / "sha256" / digest
        notice = store / "store-v1" / "ATTRIBUTION.md"
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(contents)
    notice.write_bytes(documentation)
    return path


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("client", choices=STORES)
    parser.add_argument("--root", type=Path, default=ROOT)
    parser.add_argument("--source", type=Path, help="Use a local seeds.csv.gz")
    args = parser.parse_args()
    try:
        path = stage(args.root, args.client, args.source)
    except (OSError, KeyError, StopIteration, ValueError) as error:
        print(f"dm-stage-example: {error}", file=sys.stderr)
        return 2
    if path is not None:
        print(f"Staged offline Seeds artifact at {path}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
