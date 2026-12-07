# SPDX-License-Identifier: MIT
"""Convert the SIDD-CC sRGB test split to NumPy and verify the arrays."""

import argparse
import csv
import hashlib
import shutil
from pathlib import Path

import numpy as np
from numpy.lib.format import write_array
from scipy.io import loadmat

from datamonger._npy import decode_npy

HERE = Path(__file__).resolve().parent
SOURCES = {
    "BenchmarkGtBlocksSrgb.mat": (
        182452424,
        "4b1ab53aa9b8321ec51cde6d0da149d64ae4d3a994bebd09b0a28d12707c90a5",
    ),
    "BenchmarkNoisyBlocksSrgb.mat": (
        182452424,
        "ec401b6d41109c2be1b02e7345766bf2b9673db791b670184efe963b2d0f01a0",
    ),
    "BenchmarkBlocks32.mat": (
        294,
        "a18dcea9fd1448c7bb86ec11299f1eeef229ab38c5cdf4b0da91ca1c6bf6ccc4",
    ),
    "test_scenes_info.txt": (
        660,
        "cccedc4d3fc3858aefe07daec5bf1960e807ef3573070dca0ed2553c7e08863f",
    ),
}
IMAGE_SHAPE = (29, 32, 256, 256, 3)


def sha256(path: Path) -> str:
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def read_scenes(path: Path) -> tuple[np.ndarray, np.ndarray]:
    with path.open(encoding="utf-8", newline="") as stream:
        rows = list(csv.DictReader(stream, delimiter="\t"))
    scene_ids = np.asarray([int(row["scene_id"]) for row in rows], dtype="<i8")
    if len(scene_ids) != IMAGE_SHAPE[0] or len(set(scene_ids)) != len(scene_ids):
        raise ValueError("Expected 29 distinct capture instance IDs in test order")
    frame_shapes = np.asarray(
        [[int(axis) for axis in row["shape"].split("x")] for row in rows],
        dtype="<i8",
    )
    return scene_ids, frame_shapes


def prepare(source_dir: Path, output: Path) -> None:
    if output.is_relative_to(HERE.parents[2]):
        raise ValueError("Keep generated files outside the checkout")
    for name, (size, digest) in SOURCES.items():
        path = source_dir / name
        if path.stat().st_size != size or sha256(path) != digest:
            raise ValueError(f"Unexpected source bytes in {path}")

    scene_info = source_dir / "test_scenes_info.txt"
    scene_ids, frame_shapes = read_scenes(scene_info)
    blocks = loadmat(source_dir / "BenchmarkBlocks32.mat")["BenchmarkBlocks32"]
    if blocks.shape != (32, 4) or blocks.dtype != np.uint16:
        raise ValueError("Expected 32 rows of unsigned 16-bit block coordinates")
    blocks = blocks.astype("<i8")
    if (
        np.any(blocks[:, :2] < 1)
        or np.any(blocks[:, 2:] != IMAGE_SHAPE[2:4])
        or np.any(blocks[:, :2] - 1 + blocks[:, 2:] > frame_shapes.min(axis=0))
    ):
        raise ValueError("Expected 1-based 256 x 256 blocks within every source image")

    noisy = loadmat(source_dir / "BenchmarkNoisyBlocksSrgb.mat")["data"]
    reference = loadmat(source_dir / "BenchmarkGtBlocksSrgb.mat")["data"]
    arrays = {
        "noisy": noisy,
        "reference": reference,
        "scene_ids": scene_ids,
        "block_coordinates": blocks,
    }
    for role in ("noisy", "reference"):
        if arrays[role].shape != IMAGE_SHAPE or arrays[role].dtype != np.uint8:
            raise ValueError(f"Unexpected shape or pixel type for {role}")

    output.mkdir()
    paths = [output / f"{role}.npy" for role in arrays]
    for path, array in zip(paths, arrays.values(), strict=True):
        with path.open("wb") as stream:
            write_array(stream, array, version=(1, 0), allow_pickle=False)

    decoded = decode_npy(
        paths, {"components": list(arrays)}, ["none"] * len(paths), compute_digest=True
    )
    for role, expected in arrays.items():
        np.testing.assert_array_equal(decoded.data[role], expected, strict=True)
    if decoded.canonical_digest is None:
        raise ValueError("Native decoder returned no canonical digest")

    shutil.copyfile(scene_info, output / scene_info.name)
    shutil.copyfile(HERE / "DATASET.md", output / "README.md")
    shutil.copyfile(HERE / "LICENSE.txt", output / "LICENSE.txt")
    print(f"Canonical SHA-256 {decoded.canonical_digest}")
    for path in [
        *paths,
        output / scene_info.name,
        output / "README.md",
        output / "LICENSE.txt",
    ]:
        print(f"{sha256(path)}  {path.name}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source_dir", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    prepare(args.source_dir, args.output.resolve())
