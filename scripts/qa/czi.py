"""Replay a private, single-plane Zeiss acquisition through LNP binding."""

import csv
import hashlib
import json
import math
import os
import shutil
import subprocess
import tempfile
import xml.etree.ElementTree as ET
import zipfile
from pathlib import Path
from uuid import UUID

import numpy as np
import tifffile
from PIL import Image

ROOT = Path(os.getenv("LISCA_FIXTURE_ROOT", "~/data/lisca_fixture")).expanduser()
CARGO = ["cargo", "run", "--locked", "--offline", "-p", "lisca", "--bin"]
# Manual test windows in a static overview, not biological labels or a time series.
WINDOWS = [(1449, 1306), (1172, 1166), (371, 367), (406, 1466)]
SIDE = 64


def prepare(work, fixture):
    source = work / "input.czi"
    shutil.copyfile(ROOT / "overview.czi", source)
    source.chmod(0o400)
    if hashlib.sha256(source.read_bytes()).hexdigest() != fixture["sha256"]:
        raise ValueError("Wrong or damaged CZI acquisition")
    assay = {
        "type": "lnp-binding",
        "name": "CZICheck",
        "data": {"type": "czi", "path": str(source)},
        "workspace": {"path": str(work)},
        # Required by the app. Only t=0 exists, so no interval is inferred.
        "interval": {"value": 1, "unit": "minute"},
        "samples": [{"name": "static", "positions": "0"}],
        "analysis": {
            "channels": {"segmentation": 0, "signal": [0]},
            "minGradient": 10000,
            "boxSize": 7,
        },
    }
    (work / "assay.json").write_text(json.dumps(assay))
    (work / "bbox").mkdir()
    with (work / "bbox/Pos0.csv").open("w") as file:
        writer = csv.writer(file)
        writer.writerow(["roi", "x", "y", "w", "h"])
        for roi, (x, y) in enumerate(WINDOWS):
            writer.writerow([roi, x, y, SIDE, SIDE])


def verify_crop(work, fixture):
    # Independent oracle for this exact file only. Its single uncompressed
    # ZISRAWSUBBLOCK contains contiguous little-endian Gray16 pixels.
    pixels = np.memmap(
        work / "input.czi",
        dtype="<u2",
        mode="r",
        offset=fixture["pixel_offset"],
        shape=(2048, 2048),
    )
    if hashlib.sha256(pixels).hexdigest() != fixture["pixel_sha256"]:
        raise ValueError("Unexpected CZI payload layout")
    folder = work / "roi/Pos0"
    index = json.loads((folder / "index.json").read_text())
    expected = {
        "axisOrder": "TCZYX",
        "position": 0,
        "channelCount": 1,
        "timeCount": 1,
        "timeIndices": [0],
        "zCount": 1,
    }
    if any(index[k] != v for k, v in expected.items()):
        raise ValueError("Unexpected scene or axes for static CZI")
    if [r["roi"] for r in index["rois"]] != list(range(len(WINDOWS))):
        raise ValueError("Unexpected CZI crop inventory")
    for roi, (x, y) in enumerate(WINDOWS):
        crop = tifffile.imread(folder / f"Roi{roi}.tif")
        if crop.dtype != np.uint16 or not np.array_equal(
            crop, pixels[y : y + SIDE, x : x + SIDE]
        ):
            raise ValueError(f"CZI pixels changed at ROI {roi}")


def verify_results(work, fixture):
    manifest = work / ".lisca-analysis-results.json"
    if manifest.is_symlink() or not manifest.is_file():
        raise ValueError("Expected a regular CZI publication manifest")
    publication = json.loads(manifest.read_text())
    generation = publication["generation"]
    plots = {
        f"results/static/binding{signal}_traces{summary}{scale}.png"
        for signal in ("", "_intensity")
        for summary in ("", "_summary")
        for scale in ("", "_shared_y")
    }
    tables = {
        "analysis/Pos0/" + name
        for name in ("spots.csv", "binding.csv", "binding_summary.csv")
    }
    if (
        os.path.lexists(work / ".lisca-analysis-incomplete")
        or not isinstance(generation, str)
        or str(UUID(generation)) != generation
        or publication["samples"] != {"static": [0]}
        or publication["sample_names"] != {"static": "static"}
        or sorted(publication["files"]) != sorted(plots | tables)
        or any((work / name).stat().st_size == 0 for name in tables)
    ):
        raise ValueError("Missing or misdirected CZI publication")
    # PNG checks cover renderability only. Check values in CSV and XLSX below.
    for plot in plots:
        with Image.open(work / plot) as image:
            if image.format != "PNG" or min(image.size) < 100:
                raise ValueError(f"Invalid CZI trace plot: {plot}")
            low, high = image.convert("L").getextrema()
            if high - low < 32:
                raise ValueError(f"Blank CZI trace plot: {plot}")
    with (work / "analysis/Pos0/spots.csv").open() as file:
        spots = list(csv.DictReader(file))
    intensities = [[] for _ in WINDOWS]
    localizations = []
    for spot in spots:
        roi = int(spot["roi"])
        if (
            roi not in range(len(WINDOWS))
            or int(spot["t"]) != 0
            or not all(0 <= float(spot[k]) < SIDE for k in ("x", "y"))
        ):
            raise ValueError("Spot outside its source region")
        intensities[roi].append(float(spot["intensity"]))
        localizations.append((roi, float(spot["x"]), float(spot["y"])))
    counts = [len(values) for values in intensities]
    if counts != fixture["counts"] or not all(counts):
        raise ValueError(f"CZI localization counts changed: {counts}")
    # Compare every subpixel fit regardless of the order of the CSV rows.
    np.testing.assert_allclose(
        sorted(localizations), fixture["localizations"], rtol=0, atol=1e-4
    )
    rows = []
    for roi, values in enumerate(intensities):
        total = math.fsum(values)
        if not math.isclose(total, fixture["intensity_sums"][roi], rel_tol=1e-6):
            raise ValueError(f"CZI intensity changed at ROI {roi}")
        rows.append([roi, 0, 0, len(values), total, len(values)])
    with (work / "analysis/Pos0/binding.csv").open() as file:
        reader = csv.reader(file)
        if next(reader) != [
            "roi",
            "t",
            "minutes",
            "spot_count",
            "intensity_sum",
            "cumulative_count",
        ]:
            raise ValueError("Unexpected CZI binding columns")
        np.testing.assert_allclose(np.array(list(reader), float), rows, rtol=1e-10)
    with (work / "analysis/Pos0/binding_summary.csv").open() as file:
        reader = csv.reader(file)
        if next(reader) != [
            "roi",
            "frames",
            "spots_mean",
            "intensity_mean",
            "cumulative_last",
        ]:
            raise ValueError("Unexpected CZI binding summary columns")
        # For a single time point the mean and final count equal the frame values.
        expected = [
            [roi, 1, count, total, last] for roi, _, _, count, total, last in rows
        ]
        np.testing.assert_allclose(np.array(list(reader), float), expected, rtol=1e-10)
    with zipfile.ZipFile(work / "results/static/binding.xlsx") as book:
        sheet = ET.fromstring(book.read("xl/worksheets/sheet1.xml"))
        cells = [
            [float(v.text) for v in row.findall("{*}c/{*}v")]
            for row in sheet.findall(".//{*}row")[1:]
        ]
        np.testing.assert_allclose(cells, [[0, *r] for r in rows], rtol=1e-10)
    return {
        "frames": 1,
        "crop_pages": len(rows),
        "rois": len(rows),
        "spots": len(spots),
    }


def main():
    fixture = json.loads((ROOT / "czi.json").read_text())
    with tempfile.TemporaryDirectory(prefix="lisca-czi-") as directory:
        work = Path(directory)
        prepare(work, fixture)
        subprocess.run([*CARGO, "lisca-crop", "--", "--workspace", work], check=True)
        verify_crop(work, fixture)
        subprocess.run([*CARGO, "lisca-analyze", "--", "lnp-binding", work], check=True)
        metrics = verify_results(work, fixture)
    if dest := os.environ.get("LISCA_QA_ARTIFACTS"):
        (Path(dest) / "czi.json").write_text(json.dumps(metrics, indent=2) + "\n")
    print("QA-CZI-01 PASS", json.dumps(metrics))


if __name__ == "__main__":
    main()
