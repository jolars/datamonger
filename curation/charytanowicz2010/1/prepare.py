"""Prepare the UCI Seeds CSV and its offline store for deposit."""

import argparse
import csv
import gzip
import hashlib
import io
import json
import shutil
import tarfile
from collections import Counter
from pathlib import Path
from urllib.request import urlopen

SOURCE = (
    "https://archive.ics.uci.edu/ml/machine-learning-databases/00236/seeds_dataset.txt"
)
SOURCE_SIZE = 9300
SOURCE_SHA256 = "1f3f83c0d8485ae9148061389d19628607e3f5660e3d6f40ec9102fb398bb12f"
COLUMNS = (
    "area",
    "perimeter",
    "compactness",
    "kernel_length",
    "kernel_width",
    "asymmetry_coefficient",
    "kernel_groove_length",
    "variety_code",
)
AUTHORS = (
    "Charytanowicz, Małgorzata",
    "Niewczas, Jerzy",
    "Kulczycki, Piotr",
    "Kowalski, Piotr",
    "Łukasik, Szymon",
)


def prepare(source: bytes, output: Path) -> None:
    if (
        len(source) != SOURCE_SIZE
        or hashlib.sha256(source).hexdigest() != SOURCE_SHA256
    ):
        raise ValueError("unexpected UCI Seeds source size or SHA-256")
    rows = [line.split() for line in source.decode("ascii").splitlines()]
    if any(len(row) != len(COLUMNS) for row in rows) or Counter(
        row[-1] for row in rows
    ) != {"1": 70, "2": 70, "3": 70}:
        raise ValueError("unexpected UCI Seeds dimensions or variety counts")

    output.mkdir()
    csv_path = output / "seeds.csv.gz"
    with (
        csv_path.open("wb") as compressed,
        gzip.GzipFile(fileobj=compressed, filename="", mode="wb", mtime=0) as data,
        io.TextIOWrapper(data, encoding="ascii", newline="") as stream,
    ):
        writer = csv.writer(stream, lineterminator="\n")
        writer.writerow(COLUMNS)
        writer.writerows(rows)

    documentation = output / "README.md"
    shutil.copyfile(Path(__file__).with_name("DATASET.md"), documentation)
    contents = csv_path.read_bytes()
    digest = hashlib.sha256(contents).hexdigest()
    # Julia's package manager installs the same object as a non-lazy artifact.
    with (
        (output / "offline-store.tar.gz").open("wb") as compressed,
        gzip.GzipFile(fileobj=compressed, filename="", mode="wb", mtime=0) as data,
        tarfile.open(fileobj=data, mode="w|") as archive,
    ):
        for name, payload in (
            ("ATTRIBUTION.md", documentation.read_bytes()),
            (f"store-v1/artifacts/sha256/{digest}", contents),
        ):
            entry = tarfile.TarInfo(name)
            entry.size = len(payload)
            archive.addfile(entry, io.BytesIO(payload))

    metadata = {
        "title": "Seeds: UCI wheat kernel measurements in CSV",
        "upload_type": "dataset",
        "description": (
            'CSV conversion of <a href="https://doi.org/10.24432/C5H30K">'
            "UCI Seeds</a>. "
            "All 210 records retain the original measurements, codes, and row order."
        ),
        "creators": [{"name": author} for author in AUTHORS],
        "access_right": "open",
        "license": "cc-by-4.0",
        "version": "1",
        "related_identifiers": [
            {
                "identifier": "10.24432/C5H30K",
                "relation": "isDerivedFrom",
                "scheme": "doi",
            },
            {
                "identifier": "10.1007/978-3-642-13105-9_2",
                "relation": "references",
                "scheme": "doi",
            },
        ],
    }
    plan = {
        "metadata": metadata,
        "files": ["seeds.csv.gz", "offline-store.tar.gz", "README.md"],
    }
    (output / "deposit.json").write_text(
        json.dumps(plan, ensure_ascii=False, indent=2) + "\n", encoding="utf-8"
    )


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--source", type=Path, help="Use a local seeds_dataset.txt")
    args = parser.parse_args()
    if args.source is None:
        with urlopen(SOURCE, timeout=30) as response:
            source = response.read(SOURCE_SIZE + 1)
    else:
        source = args.source.read_bytes()
    prepare(source, args.output)


if __name__ == "__main__":
    main()
