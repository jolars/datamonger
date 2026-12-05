# SPDX-License-Identifier: MIT
"""Convert Microsoft's Waving Trees archive to portable NumPy arrays."""

import argparse
import hashlib
import json
import re
import shutil
from pathlib import Path
from zipfile import ZipFile

import numpy as np
from numpy.lib.format import write_array
from PIL import Image

from datamonger import _native

HERE = Path(__file__).resolve().parent
SOURCES = {
    "WavingTrees.zip": (
        14579274,
        "8aa9f11c3f761293703a4d3d90d1bd207ea4c6ad3e90346e153e725544875e92",
    ),
    "wallflower.docx": (
        46794,
        "3d8c17eb3cd9528312c556dab2c33c687297c0fc7f433485d331330c0ea57201",
    ),
}


def sha256(path: Path) -> str:
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def read_rgb(archive: ZipFile, name: str) -> np.ndarray:
    with archive.open(name) as stream, Image.open(stream) as image:
        if image.format != "BMP" or image.mode != "RGB" or image.size != (160, 120):
            raise ValueError(f"Unexpected image format, mode, or size in {name}")
        return np.array(image)


def prepare(source_dir: Path, output: Path) -> None:
    if output.is_relative_to(HERE.parents[2]):
        raise ValueError("Keep generated files outside the checkout")
    for name, (size, digest) in SOURCES.items():
        path = source_dir / name
        if path.stat().st_size != size or sha256(path) != digest:
            raise ValueError(f"Unexpected source bytes in {path}")

    with ZipFile(source_dir / "WavingTrees.zip") as archive:
        frame_ids = sorted(
            int(match[1])
            for name in archive.namelist()
            if (match := re.fullmatch(r"b(\d{5})\.bmp", name))
        )
        if frame_ids != list(range(287)):
            raise ValueError("Expected one image for each frame ID from 0 to 286")
        (mask_name,) = [
            name
            for name in archive.namelist()
            if re.fullmatch(r"hand_segmented_\d{5}\.BMP", name)
        ]
        evaluation_id = int(mask_name.removesuffix(".BMP").rsplit("_", 1)[1])
        if evaluation_id not in frame_ids:
            raise ValueError("The mask has no matching frame")
        arrays = {
            "frames": np.stack(
                [read_rgb(archive, f"b{frame_id:05}.bmp") for frame_id in frame_ids]
            ),
            "frame_ids": np.asarray(frame_ids, dtype="<i8"),
            "evaluation_mask": read_rgb(archive, mask_name),
            "evaluation_frame_id": np.asarray([evaluation_id], dtype="<i8"),
        }
        source_notes = archive.read("script.txt")

    output.mkdir()
    paths = [output / f"{role}.npy" for role in arrays]
    for path, array in zip(paths, arrays.values(), strict=True):
        with path.open("wb") as stream:
            write_array(stream, array, version=(1, 0), allow_pickle=False)

    _, digest = _native.decode_npy_v1(
        paths, ["none"] * len(paths), json.dumps({"components": list(arrays)}), True
    )
    if digest is None:
        raise ValueError("Native decoder returned no canonical digest")

    (output / "script.txt").write_bytes(source_notes)
    shutil.copyfile(source_dir / "wallflower.docx", output / "MICROSOFT-LICENSE.docx")
    shutil.copyfile(HERE / "DATASET.md", output / "README.md")
    print(f"Canonical SHA-256 {digest}")
    for path in paths:
        print(f"{sha256(path)}  {path.name}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source_dir", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    prepare(args.source_dir, args.output.resolve())
