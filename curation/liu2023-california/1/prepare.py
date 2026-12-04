# SPDX-License-Identifier: MIT
"""Stage the raw LargeST California years as verified NumPy artifacts."""

from __future__ import annotations

import argparse
import csv
import gzip
import hashlib
import json
import shutil
import sys
import tempfile
import zipfile
from collections.abc import Iterator
from contextlib import contextmanager
from pathlib import Path
from typing import IO, Any
from urllib.request import Request, urlopen

import numpy as np
from numpy.lib.format import read_array_header_1_0, read_magic, write_array_header_1_0

from datamonger import _native

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
sys.path.insert(0, str(ROOT / "tools"))

from dm_add import _expectation  # noqa: E402

YEARS = range(2017, 2022)
SENSORS = 8600
BATCH_ROWS = 256
UPSTREAM = "https://www.kaggle.com/datasets/liuxu77/largest"
PAPER = "https://doi.org/10.48550/arXiv.2306.08259"
AUTHORS = [
    "Liu, Xu",
    "Xia, Yutong",
    "Liang, Yuxuan",
    "Hu, Junfeng",
    "Wang, Yiwei",
    "Bai, Lei",
    "Huang, Chao",
    "Liu, Zhenguang",
    "Hooi, Bryan",
    "Zimmermann, Roger",
]
ROLES = ("sensor_ids", "timestamps", "observations", "adjacency")


def write_json(path: Path, value: Any) -> None:
    path.write_text(json.dumps(value, indent=2) + "\n", encoding="utf-8")


def fingerprint(path: Path) -> dict[str, int | str]:
    with path.open("rb") as stream:
        return {
            "size": path.stat().st_size,
            "sha256": hashlib.file_digest(stream, "sha256").hexdigest(),
        }


def retrieve(name: str, scratch: Path, pins: dict[str, Any]) -> Path:
    pin = pins[name]
    path = scratch / name
    request = Request(
        pin["url"], headers={"User-Agent": "datamonger", "Accept-Encoding": "identity"}
    )
    print(f"Downloading {name}", flush=True)
    with urlopen(request, timeout=60) as response, path.open("xb") as target:
        shutil.copyfileobj(response, target, length=1024 * 1024)
    if fingerprint(path) != {"size": pin["size"], "sha256": pin["sha256"]}:
        raise ValueError(f"{name} differs from the pinned upstream bytes")
    return path


@contextmanager
def gzip_output(path: Path) -> Iterator[IO[bytes]]:
    from isal.igzip import IGzipFile

    with (
        path.open("xb") as output,
        IGzipFile(
            filename="", mode="wb", fileobj=output, mtime=0, compresslevel=2
        ) as stream,
    ):
        yield stream


def sensor_axis(path: Path) -> list[str]:
    with path.open(newline="", encoding="utf-8") as file:
        rows = list(csv.DictReader(file))
    by_position = sorted((int(row["ID2"]), row["ID"]) for row in rows)
    positions = [position for position, _ in by_position]
    ids = [sensor for _, sensor in by_position]
    if positions != list(range(SENSORS)) or len(set(ids)) != SENSORS:
        raise ValueError(
            "CSV sensor IDs and adjacency positions must be unique and complete"
        )
    if any(str(int(sensor)) != sensor for sensor in ids):
        raise ValueError("CSV sensor IDs must round-trip through integers")
    return ids


def write_array(path: Path, data: np.ndarray[Any, Any]) -> None:
    with gzip_output(path) as output:
        np.save(output, data, allow_pickle=False)


def prepare_adjacency(path: Path, output: Path, count: int) -> None:
    with zipfile.ZipFile(path) as archive, archive.open("ca_rn_adj.npy") as source:
        if read_magic(source) != (1, 0):
            raise ValueError("Unexpected adjacency NPY version")
        shape, fortran, dtype = read_array_header_1_0(source)
        if shape != (count, count) or fortran or dtype.str != "<f8":
            raise ValueError("Unexpected adjacency layout")
        with gzip_output(output) as target:
            write_array_header_1_0(
                target, {"shape": shape, "fortran_order": False, "descr": dtype.str}
            )
            for start in range(0, count, BATCH_ROWS):
                size = min(BATCH_ROWS, count - start) * count * dtype.itemsize
                data = source.read(size)
                if (
                    len(data) != size
                    or not np.isfinite(np.frombuffer(data, dtype)).all()
                ):
                    raise ValueError(
                        "Adjacency must contain a complete matrix of finite weights"
                    )
                target.write(data)
            if source.read(1):
                raise ValueError("Unexpected trailing adjacency bytes")


def prepare_observations(
    hdf: Path, observations: Path, timestamps: Path, ids: list[str], rows: int
) -> None:
    import h5py

    dims = (rows, len(ids))
    with h5py.File(hdf, "r") as source:
        group = source["t"]
        columns = list(group["axis0"].asstr()[:])
        block_columns = list(group["block0_items"].asstr()[:])
        index = group["axis1"]
        block = group["block0_values"]
        if (
            group.attrs["pandas_type"] != b"frame"
            or group.attrs["nblocks"] != 1
            or sorted(columns) != sorted(ids)
            or sorted(block_columns) != sorted(ids)
            or index.shape != (rows,)
            or index.dtype.kind != "i"
            or index.dtype.itemsize != 8
            or index.attrs["kind"] != b"datetime64"
            or block.shape != dims
            or block.dtype.kind != "f"
            or block.dtype.itemsize != 8
        ):
            raise ValueError("Unexpected pandas frame layout or sensor coverage")
        order = {sensor: position for position, sensor in enumerate(block_columns)}
        positions = [order[sensor] for sensor in ids]
        index_values = np.asarray(index[:], dtype="<i8")
        if np.any(index_values == np.iinfo(np.int64).min) or np.any(
            index_values[1:] <= index_values[:-1]
        ):
            raise ValueError("Timestamps must be present and strictly increasing")
        write_array(timestamps, index_values)
        with gzip_output(observations) as target:
            write_array_header_1_0(
                target, {"shape": dims, "fortran_order": False, "descr": "<f8"}
            )
            for start in range(0, rows, BATCH_ROWS):
                batch = np.asarray(block[start : start + BATCH_ROWS, :], dtype="<f8")
                if np.isinf(batch).any():
                    raise ValueError("Traffic observations cannot contain infinity")
                target.write(batch[:, positions].tobytes(order="C"))

        with gzip.open(observations, "rb") as converted:
            if read_magic(converted) != (1, 0) or read_array_header_1_0(converted) != (
                dims,
                False,
                np.dtype("<f8"),
            ):
                raise ValueError("Converted observation header differs from the source")
            for start in range(0, rows, BATCH_ROWS):
                expected = block[start : start + BATCH_ROWS, :][:, positions]
                actual = np.frombuffer(converted.read(expected.size * 8), "<f8")
                np.testing.assert_array_equal(actual.reshape(expected.shape), expected)
            if converted.read(1):
                raise ValueError("Unexpected trailing observation bytes")
        with gzip.open(timestamps, "rb") as converted:
            np.testing.assert_array_equal(
                np.load(converted, allow_pickle=False), index_values
            )


def artifact_paths(year: int, output: Path) -> dict[str, Path]:
    return {
        "sensor_ids": output / "sensor_ids.npy.gz",
        "timestamps": output / f"timestamps-{year}.npy.gz",
        "observations": output / f"observations-{year}.npy.gz",
        "adjacency": output / "adjacency.npy.gz",
    }


def verify_year(paths: dict[str, Path]) -> dict[str, Any]:
    components, digest = _native.decode_npy_v1(
        list(paths.values()),
        ["gzip"] * len(paths),
        json.dumps({"components": ROLES}),
        True,
    )
    if digest is None:
        raise ValueError("Missing canonical digest from native decoder")
    return _expectation(tuple(components), version=2, digest=digest)


def prepare(output: Path, scratch_root: Path, years: list[int]) -> None:
    if output.is_relative_to(ROOT) or scratch_root.is_relative_to(ROOT):
        raise ValueError(
            "Keep generated files and scratch storage outside the checkout"
        )
    pins = json.loads((HERE / "sources.json").read_text(encoding="utf-8"))
    output.mkdir()
    with tempfile.TemporaryDirectory(prefix="largest-", dir=scratch_root) as directory:
        scratch = Path(directory)
        shared = artifact_paths(years[0], output)
        ids = sensor_axis(retrieve("ca_meta.csv", scratch, pins))
        write_array(shared["sensor_ids"], np.asarray(ids, dtype="<i8"))
        prepare_adjacency(
            retrieve("ca_rn_adj.npy", scratch, pins), shared["adjacency"], len(ids)
        )
        reports = {}
        for year in sorted(years, key=lambda year: (year != 2019, year)):
            paths = artifact_paths(year, output)
            member = f"ca_his_raw_{year}.h5"
            with tempfile.TemporaryDirectory(dir=scratch) as annual_directory:
                annual = Path(annual_directory)
                archive_path = retrieve(member, annual, pins)
                hdf = annual / "observations.h5"
                with (
                    zipfile.ZipFile(archive_path) as archive,
                    archive.open(member) as source,
                    hdf.open("xb") as target,
                ):
                    shutil.copyfileobj(source, target, length=1024 * 1024)
                archive_path.unlink()
                print(f"Converting and checking {year}", flush=True)
                prepare_observations(
                    hdf,
                    paths["observations"],
                    paths["timestamps"],
                    ids,
                    105408 if year == 2020 else 105120,
                )
            reports[year] = verify_year(paths)

    artifacts = sorted(output.glob("*.npy.gz"))
    write_json(
        output / "verification.json",
        {
            "artifacts": {path.name: fingerprint(path) for path in artifacts},
            "years": reports,
        },
    )
    for name in ("sources.json", "prepare.py"):
        shutil.copyfile(HERE / name, output / name)
    shutil.copyfile(HERE / "DATASET.md", output / "README.md")
    shutil.copyfile(ROOT / "LICENSE", output / "LICENSE-code.txt")
    if years == list(YEARS):
        write_json(
            output / "deposit.json",
            {
                "metadata": {
                    "title": (
                        "LargeST California traffic flow, 2017-2021 "
                        "(Datamonger NumPy edition)"
                    ),
                    "description": (
                        "Five years of California traffic flow from LargeST, "
                        "with sensor IDs and weights in aligned NumPy arrays. "
                        "The arrays preserve missing observations."
                    ),
                    "upload_type": "dataset",
                    "access_right": "open",
                    "license": "cc-by-nc-4.0",
                    "version": "1",
                    "creators": [{"name": name} for name in AUTHORS],
                    "related_identifiers": [
                        {
                            "identifier": PAPER,
                            "relation": "isSupplementTo",
                            "resource_type": "publication",
                        },
                        {
                            "identifier": UPSTREAM,
                            "relation": "isDerivedFrom",
                            "resource_type": "dataset",
                        },
                    ],
                },
                "files": [path.name for path in artifacts]
                + [
                    "README.md",
                    "prepare.py",
                    "LICENSE-code.txt",
                    "sources.json",
                    "verification.json",
                ],
            },
        )


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--scratch", type=Path, required=True)
    parser.add_argument(
        "--year", type=int, choices=YEARS, help="Stage a single year for review."
    )
    args = parser.parse_args()
    prepare(
        args.output.resolve(),
        args.scratch.resolve(),
        [args.year] if args.year else list(YEARS),
    )


if __name__ == "__main__":
    main()
