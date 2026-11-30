"""Prepare the original UCI Year Prediction MSD train and test tables."""

import argparse
import gzip
import hashlib
import json
import shutil
import tempfile
from itertools import islice
from pathlib import Path
from urllib.request import urlopen
from zipfile import ZipFile

SOURCE_URL = "https://archive.ics.uci.edu/static/public/203/yearpredictionmsd.zip"
SOURCE_SIZE = 211011981
SOURCE_SHA256 = "06f801af323bb7798e800583acce4ea1ed2697ac12c23f4424aea0a7a3d09e11"
SPLITS = {"train": 463715, "test": 51630}
COLUMNS = (
    ["year"]
    + [f"timbre_mean_{index:02d}" for index in range(1, 13)]
    + [f"timbre_covariance_{index:02d}" for index in range(1, 79)]
)


def prepare(archive: Path, output: Path) -> None:
    with archive.open("rb") as source:
        digest = hashlib.file_digest(source, "sha256").hexdigest()
    if archive.stat().st_size != SOURCE_SIZE or digest != SOURCE_SHA256:
        raise ValueError("UCI archive size or SHA-256 does not match the pinned source")

    output.mkdir()
    header = (",".join(COLUMNS) + "\n").encode("ascii")
    with (
        ZipFile(archive) as bundle,
        bundle.open("YearPredictionMSD.txt") as source,
    ):
        for split, expected_rows in SPLITS.items():
            name = f"{split}.csv.gz"
            with (
                (output / name).open("wb") as raw,
                gzip.GzipFile(
                    filename="", fileobj=raw, mode="wb", mtime=0, compresslevel=6
                ) as table,
            ):
                table.write(header)
                rows = 0
                for record in islice(source, expected_rows):
                    table.write(record)
                    rows += 1
            if rows != expected_rows:
                raise ValueError(f"{split} has {rows} rows, expected {expected_rows}")
        if source.read(1):
            raise ValueError("UCI table contains extra rows")

    shutil.copyfile(Path(__file__).with_name("DATASET.md"), output / "README.md")
    (output / "deposit.json").write_text(
        json.dumps(
            {
                "metadata": {
                    "title": "Year Prediction MSD: original UCI train and test split",
                    "upload_type": "dataset",
                    "version": "1",
                    "creators": [{"name": "Bertin-Mahieux, Thierry"}],
                    "description": (
                        "The original UCI Year Prediction MSD measurements in two "
                        "headered CSV files. The files preserve all original values, "
                        "row order, and the predefined artist-disjoint train and "
                        "test split. Datamonger prepared this representation."
                    ),
                    "access_right": "open",
                    "license": "cc-by-4.0",
                    "related_identifiers": [
                        {
                            "identifier": "10.24432/C50K61",
                            "relation": "isDerivedFrom",
                            "scheme": "doi",
                        }
                    ],
                },
                "files": ["train.csv.gz", "test.csv.gz", "README.md"],
            },
            indent=2,
        )
        + "\n",
        encoding="utf-8",
    )


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "output", type=Path, help="new directory outside the repository"
    )
    parser.add_argument("--archive", type=Path, help="use an existing UCI download")
    args = parser.parse_args()
    if args.archive:
        prepare(args.archive, args.output)
    else:
        with tempfile.TemporaryDirectory(prefix="yearpredictionmsd-") as directory:
            archive = Path(directory) / "source.zip"
            with (
                urlopen(SOURCE_URL, timeout=120) as source,
                archive.open("wb") as target,
            ):
                shutil.copyfileobj(source, target)
            prepare(archive, args.output)


if __name__ == "__main__":
    main()
