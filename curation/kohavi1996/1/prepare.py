"""Prepare the original UCI Adult train and test splits for deposit."""

import argparse
import csv
import gzip
import hashlib
import io
import json
import shutil
import tempfile
from pathlib import Path
from urllib.request import urlopen
from zipfile import ZipFile

SOURCE_URL = "https://archive.ics.uci.edu/static/public/2/adult.zip"
SOURCE_SIZE = 620237
SOURCE_SHA256 = "7537312dd56c2b98035880805ce99e68183a30ee468aa5329d6df0fbb3cc21bb"
SPLITS = {"train": ("adult.data", 32561), "test": ("adult.test", 16281)}
COLUMNS = (
    "age",
    "workclass",
    "fnlwgt",
    "education",
    "education-num",
    "marital-status",
    "occupation",
    "relationship",
    "race",
    "sex",
    "capital-gain",
    "capital-loss",
    "hours-per-week",
    "native-country",
    "income",
)


def write_split(bundle: ZipFile, split: str, output: Path) -> None:
    member, expected_rows = SPLITS[split]
    with (
        bundle.open(member) as source_bytes,
        io.TextIOWrapper(source_bytes, encoding="ascii", newline="") as source,
        output.open("wb") as target,
        gzip.GzipFile(
            filename="", fileobj=target, mode="wb", mtime=0, compresslevel=6
        ) as compressed,
        io.TextIOWrapper(compressed, encoding="ascii", newline="") as table,
    ):
        if (
            split == "test"
            and source.readline().rstrip("\r\n") != "|1x3 Cross validator"
        ):
            raise ValueError(f"{member} has an unexpected preamble")
        reader = csv.reader(source, skipinitialspace=True, strict=True)
        writer = csv.writer(table, lineterminator="\n")
        writer.writerow(COLUMNS)
        rows = 0
        for fields in reader:
            if not fields:
                continue
            if len(fields) != len(COLUMNS):
                raise ValueError(
                    f"{member}:{reader.line_num} has an invalid field count"
                )
            label = fields[-1]
            if split == "test":
                if not label.endswith("."):
                    raise ValueError(f"{member}:{reader.line_num} has an invalid label")
                label = label[:-1]
            if label not in {">50K", "<=50K"}:
                raise ValueError(f"{member}:{reader.line_num} has an invalid label")
            fields[-1] = label
            writer.writerow(fields)
            rows += 1
        if rows != expected_rows:
            raise ValueError(f"{member} has {rows} rows, expected {expected_rows}")


def prepare(archive: Path, output: Path) -> None:
    with archive.open("rb") as source:
        digest = hashlib.file_digest(source, "sha256").hexdigest()
    if archive.stat().st_size != SOURCE_SIZE or digest != SOURCE_SHA256:
        raise ValueError("UCI archive size or SHA-256 does not match the pinned source")

    output.mkdir()
    with ZipFile(archive) as bundle:
        for split in SPLITS:
            write_split(bundle, split, output / f"{split}.csv.gz")
    shutil.copyfile(Path(__file__).with_name("DATASET.md"), output / "README.md")
    plan = {
        "metadata": {
            "title": "Adult: original UCI train and test splits",
            "upload_type": "dataset",
            "version": "1",
            "creators": [{"name": "Becker, Barry"}, {"name": "Kohavi, Ronny"}],
            "description": (
                "The original UCI Adult census income data in two headered CSV "
                "files. Datamonger preserved all 48,842 records, including rows "
                "with missing values, in the original order and train and test "
                "splits. The CSV files have column headers, consistent spacing "
                "and income label punctuation, and gzip compression."
            ),
            "access_right": "open",
            "license": "cc-by-4.0",
            "related_identifiers": [
                {
                    "identifier": "10.24432/C5XW20",
                    "relation": "isDerivedFrom",
                    "scheme": "doi",
                }
            ],
        },
        "files": ["train.csv.gz", "test.csv.gz", "README.md"],
    }
    (output / "deposit.json").write_text(
        json.dumps(plan, indent=2) + "\n", encoding="utf-8"
    )


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "output", type=Path, help="new directory outside the repository"
    )
    parser.add_argument("--archive", type=Path, help="use an existing UCI download")
    args = parser.parse_args()
    if args.archive is not None:
        prepare(args.archive, args.output)
        return
    with tempfile.TemporaryDirectory(prefix="adult-source-") as directory:
        archive = Path(directory) / "adult.zip"
        with (
            urlopen(SOURCE_URL, timeout=120) as source,
            archive.open("wb") as target,
        ):
            shutil.copyfileobj(source, target)
        prepare(archive, args.output)


if __name__ == "__main__":
    main()
