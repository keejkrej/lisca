"""Private acquisition regression. Never point a LiSCA process at the archive."""

import argparse
import csv
import hashlib
import json
import os
import shutil
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(os.environ.get("LISCA_FIXTURE_ROOT", "~/data/lisca_fixture")).expanduser()
SOURCE = ROOT / "raw/transfection"


# Baseline 24eb624d, CPU Otsu. Hash decoded mask bytes in ROI then time order.
# Review segmentation changes against the images before updating these values.
MASK_DIGEST = {
    3: "6d10c7bc8b72b9ec7a24a51c38b468a7360ca49e2f15959866b19959e922c609",
    31: "15972c595e13a8164df6576f689d895c28f5c21e546efc97e1b951a4c73a27a3",
}


def image_name(channel, frame):
    return f"img_channel{channel:03}_position067_time{frame:09}_z000.tif"


def prepare(work, runtime, frames):
    work.mkdir(parents=True, exist_ok=True)
    if any(work.iterdir()) or not runtime.is_absolute():
        raise ValueError("Require empty destination and absolute runtime path")
    assay = json.loads((SOURCE / "assay.json").read_text())
    assay["data"]["path"] = assay["workspace"]["path"] = str(runtime)
    assay["samples"] = [{"name": "a", "positions": "67"}]
    assay["analysis"]["skipSegment"] = False
    (work / "assay.json").write_text(json.dumps(assay, indent=2))
    for folder, name in (("align", "Pos67.json"), ("bbox", "Pos67.csv")):
        (work / folder).mkdir()
        shutil.copyfile(SOURCE / folder / name, work / folder / name)
    (work / "Pos67").mkdir()
    for channel in (0, 1):
        for frame in frames:
            name = image_name(channel, frame)
            shutil.copyfile(SOURCE / "Pos67" / name, work / "Pos67" / name)


def verify(work, frames):
    # The Docker setup path only needs the standard library.
    import numpy as np
    import tifffile

    index = json.loads((work / "roi/Pos67/index.json").read_text())
    if index["timeIndices"] != list(frames) or index["axisOrder"] != "TCZYX":
        raise ValueError("Crop lost sparse frame numbers or changed axis order")
    with (SOURCE / "bbox/Pos67.csv").open() as file:
        boxes = list(csv.DictReader(file))
    if [int(box["roi"]) for box in boxes] != list(range(56)):
        raise ValueError("Expected 56 distinct Pos67 regions")
    rows = {}
    with (work / "analysis/Pos67/ch1.csv").open() as file:
        for row in csv.DictReader(file):
            key = int(row["roi"]), int(row["t"])
            if key in rows:
                raise ValueError(f"Duplicate measurement {key}")
            rows[key] = tuple(
                float(row[k]) for k in ("area", "background", "sum", "corrected")
            )

    # Compare against original planes, independent of the app's TIFF/page reader.
    planes = {
        (t, c): tifffile.memmap(SOURCE / "Pos67" / image_name(c, t), mode="r")
        for t in frames
        for c in (0, 1)
    }
    digest = hashlib.sha256()
    for box in boxes:
        roi, x, y, w, h = (int(box[k]) for k in ("roi", "x", "y", "w", "h"))
        crop = tifffile.imread(work / f"roi/Pos67/Roi{roi}.tif")
        masks = tifffile.imread(work / f"mask/Pos67/Roi{roi}.tif")
        if crop.shape != (2 * len(frames), h, w) or crop.dtype != np.uint16:
            raise ValueError(f"Unexpected crop geometry or precision for ROI {roi}")
        if masks.shape != (len(frames), h, w) or not np.isin(masks, [0, 1]).all():
            raise ValueError(f"Invalid mask for ROI {roi}")
        digest.update(masks.tobytes())
        for i, t in enumerate(frames):
            for c in (0, 1):
                source = planes[t, c][y : y + h, x : x + w]
                if not np.array_equal(crop[2 * i + c], source):
                    raise ValueError(f"Wrong pixels at ROI {roi}, frame {t}, ch{c}")
            signal = planes[t, 1][y : y + h, x : x + w]
            mask = masks[i].astype(bool)
            area = int(mask.sum())
            background = float(np.median(signal[~mask]))
            total = int(signal[mask].sum())
            expected = (area, background, total, total - area * background)
            actual = rows.pop((roi, t), None)
            if actual != expected:
                raise ValueError(f"ROI {roi}, frame {t}: {actual} != {expected}")
    if digest.hexdigest() != MASK_DIGEST[len(frames)]:
        raise ValueError(f"Pos67 segmentation changed: {digest.hexdigest()}")
    if rows:
        raise ValueError(f"Unexpected measurements: {len(rows)}")
    return {
        "frames": len(frames),
        "rois": len(boxes),
        "crop_pages": 2 * len(boxes) * len(frames),
        "measurements": len(boxes) * len(frames),
    }


def run_regression(frames, full):
    if full:
        manifest = json.loads((ROOT / "manifest.json").read_text())
        files = {
            str(p.relative_to(ROOT)) for p in (ROOT / "raw").rglob("*") if p.is_file()
        }
        listed = {line[66:] for line in (ROOT / "SHA256SUMS").read_text().splitlines()}
        if len(files) != manifest["files"] or listed != files | {
            "manifest.json",
            "sources.json",
        }:
            raise ValueError("Archive inventory no longer matches the checksum list")
        subprocess.run(
            ["sha256sum", "--quiet", "--strict", "-c", "SHA256SUMS"],
            cwd=ROOT,
            check=True,
        )
    cargo = ["cargo", "run", "--locked", "--offline", "-p", "lisca", "--bin"]
    with tempfile.TemporaryDirectory(prefix="lisca-qa-") as directory:
        work = Path(directory).resolve()
        prepare(work, work, frames)
        subprocess.run(
            [*cargo, "lisca-crop", "--", "--workspace", work, "--workers", "4"],
            check=True,
        )
        for stage in ("segment", "traces"):
            subprocess.run([*cargo, "lisca-analyze", "--", stage, work], check=True)
        metrics = verify(work, frames)
    metrics["archive_verified"] = full

    if dest := os.environ.get("LISCA_QA_ARTIFACTS"):
        Path(dest).mkdir(parents=True, exist_ok=True)
        (Path(dest) / "fixtures.json").write_text(json.dumps(metrics, indent=2) + "\n")

    print("QA-PRIVATE-01 PASS", json.dumps(metrics))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--full", action="store_true")
    parser.add_argument("--prepare", type=Path)
    parser.add_argument("--runtime-path", type=Path)
    args = parser.parse_args()
    frames = range(0, 181 if args.full else 13, 6)
    if args.prepare:
        prepare(args.prepare, args.runtime_path or args.prepare.resolve(), frames)
        return
    if args.runtime_path:
        parser.error("--runtime-path requires --prepare")
    run_regression(frames, args.full)


if __name__ == "__main__":
    main()
