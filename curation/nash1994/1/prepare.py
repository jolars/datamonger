"""Package UCI Abalone using the benchmark split documented in abalone.names."""

import argparse
import csv
import hashlib
import json
import shutil
from pathlib import Path
from urllib.request import urlopen

SOURCE = (
    "https://archive.ics.uci.edu/ml/machine-learning-databases/abalone/abalone.data"
)
LANDING_PAGE = "https://archive.ics.uci.edu/dataset/1/abalone"
SOURCE_SIZE = 191873
SOURCE_SHA256 = "de37cdcdcaaa50c309d514f248f7c2302a5f1f88c168905eba23fe2fbc78449f"
HEADER = (
    "Sex,Length,Diameter,Height,Whole_weight,Shucked_weight,"
    "Viscera_weight,Shell_weight,Rings\n"
)
TRAIN_ROWS = 3133
TOTAL_ROWS = 4177


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--source", type=Path, help="Reuse a copy of abalone.data")
    args = parser.parse_args()
    if args.source is None:
        with urlopen(SOURCE, timeout=30) as response:
            source = response.read()
    else:
        source = args.source.read_bytes()
    digest = hashlib.sha256(source).hexdigest()
    if len(source) != SOURCE_SIZE or digest != SOURCE_SHA256:
        raise ValueError("Unexpected abalone.data size or SHA-256")

    rows = source.splitlines(keepends=True)
    records = list(csv.reader(source.decode("ascii").splitlines()))
    if len(rows) != TOTAL_ROWS or any(
        len(record) != 9 or not all(record) for record in records
    ):
        raise ValueError("Unexpected Abalone shape or missing values")

    args.output.mkdir()
    for name, partition in (("train", rows[:TRAIN_ROWS]), ("test", rows[TRAIN_ROWS:])):
        (args.output / f"{name}.csv").write_bytes(
            HEADER.encode("ascii") + b"".join(partition)
        )
    shutil.copyfile(Path(__file__).with_name("DATASET.md"), args.output / "README.md")
    metadata = {
        "title": "Abalone: UCI data with the original benchmark split",
        "upload_type": "dataset",
        "description": (
            "Datamonger packaging of UCI Abalone. The training and test files "
            "preserve all 4,177 records, their order, and their values, with "
            "the 3,133/1,044 partition documented in the UCI source notes. "
            f'Source: <a href="{LANDING_PAGE}">UCI Abalone</a>.'
        ),
        "creators": [
            {"name": name}
            for name in (
                "Nash, Warwick",
                "Sellers, Tracy",
                "Talbot, Simon",
                "Cawthorn, Andrew",
                "Ford, Wes",
            )
        ],
        "access_right": "open",
        "license": "cc-by-4.0",
        "version": "1",
        "related_identifiers": [
            {
                "identifier": "10.24432/C55C7W",
                "relation": "isDerivedFrom",
                "scheme": "doi",
            }
        ],
    }
    plan = {"metadata": metadata, "files": ["train.csv", "test.csv", "README.md"]}
    (args.output / "deposit.json").write_text(
        json.dumps(plan, indent=2) + "\n", encoding="utf-8"
    )


if __name__ == "__main__":
    main()
