"""Private transfection regression from a real ND2 to exported analysis."""

import csv
import hashlib
import json
import os
import subprocess
import tempfile
from pathlib import Path
from uuid import UUID

import numpy as np
import tifffile
from openpyxl import load_workbook
from PIL import Image

FRAMES = range(0, 181, 15)
INTERVAL_MIN = 10
ROIS = range(144)
# Independent, archived TIFF export. Hash decoded T,C,Y,X pixels, not paths.
REFERENCE = "75f597886c0e74c880ea6034e94da9b9873daf2764f9bf88a97d13153dde1bac"


# Pin the selected masks and fit status per ROI, not optimizer float roundoff.
MASKS = "a1af3d32169e8e21137bd3c2f8771d5781b3543deac852959401b3312e11a577"
STATUS = "a4092d62e8b00cdb7a354c6f6644156d94ab4cf097152837f27a2b074e44795c"


def inputs():
    root = Path(os.getenv("LISCA_FIXTURE_ROOT", "~/data/lisca_fixture")).expanduser()
    manifest = root / "nd2.json"
    cfg = json.loads(manifest.read_text())
    source = os.getenv("LISCA_QA_ND2") or cfg.get("source")
    reference = os.getenv("LISCA_QA_ND2_REFERENCE") or cfg.get("reference")
    if not source or not reference:
        raise ValueError(
            f"Configure source and reference in {manifest} or QA environment"
        )
    source = Path(source).expanduser().resolve(strict=True)
    if source.suffix.lower() != ".nd2" or source.stat().st_size != 381938274304:
        raise ValueError("Expected the reference ND2 recording")
    return (
        source,
        Path(reference).expanduser().resolve(strict=True),
        cfg["fit_baseline"],
    )


def reference_planes(reference):
    planes = {}
    digest = hashlib.sha256()
    for t in FRAMES:
        for c in (0, 1):
            name = f"img_channel{c:03}_position001_time{t:09}_z000.tif"
            plane = tifffile.imread(reference / name)
            if plane.dtype != np.uint16 or plane.shape != (2044, 2048):
                raise ValueError(f"Unexpected reference geometry for {name}")
            digest.update(plane.tobytes())
            planes[t, c] = plane
    if digest.hexdigest() != REFERENCE:
        raise ValueError("Unexpected archival TIFF content")
    return planes


def run_pipeline(work, source):
    assay = {
        "type": "transfection",
        "name": "nd2-test",
        "data": {"type": "nd2", "path": str(source)},
        "workspace": {"path": str(work)},
        "positionIndexVersion": 1,
        "interval": {"value": INTERVAL_MIN, "unit": "minute"},
        "samples": [{"name": "raw", "positions": "1"}],
        "analysis": {
            "skipSegment": False,
            "channels": {"segmentation": 0, "signal": [1]},
        },
    }
    (work / "assay.json").write_text(json.dumps(assay))
    cargo = ["--locked", "--offline", "-p", "lisca"]
    # Late fluorescence provides contrast for alignment. All detected sites
    # are kept for regression, independent of the manuscript's curated set.
    detection = json.loads(
        subprocess.check_output(
            [
                "cargo",
                "run",
                *cargo,
                "--bin",
                "lisca-align",
                "--",
                "--workspace",
                work,
                "--pos",
                "1",
                "--time",
                "180",
                "--channel",
                "1",
                "--min-spacing",
                "160",
                "--max-spacing",
                "175",
                "--pattern",
                "128",
                "--shape",
                "rect",
                "--apply",
            ]
        )
    )
    if (
        not detection["saved"]
        or detection["confidence"] < 0.85
        or detection["count"] != len(ROIS)
    ):
        raise ValueError("Unexpected ND2 alignment")
    subprocess.run(
        [
            "cargo",
            "test",
            *cargo,
            "--test",
            "qa_nd2",
            "--",
            "--ignored",
            "--exact",
            "native_nd2_crop",
        ],
        env={**os.environ, "LISCA_QA_ND2": str(source), "LISCA_QA_ND2_WORK": str(work)},
        check=True,
    )
    subprocess.run(
        ["cargo", "run", *cargo, "--bin", "lisca-analyze", "--", "pipeline", work],
        check=True,
    )


def table(path, *keys):
    rows = {}
    with path.open() as f:
        for row in csv.DictReader(f):
            key = tuple(int(row[k]) for k in keys)
            if key in rows:
                raise ValueError(f"Duplicate row {key} in {path.name}")
            rows[key] = row
    return rows


def verify_export(work, csv_name, workbook):
    # Compare every exported row with the position table, including rejected fits.
    book = load_workbook(work / f"results/raw/{workbook}.xlsx", read_only=True)
    try:
        exported = book.active.values
        with (work / f"analysis/Pos1/{csv_name}.csv").open() as f:
            rows = csv.reader(f)
            if next(exported) != ("pos", *next(rows)):
                raise ValueError(f"{workbook} column names or order changed")
            for n, (row, cells) in enumerate(zip(rows, exported, strict=True), 2):
                expected = tuple(
                    v if v in ("true", "false") else float(v) if v else None
                    for v in row
                )
                if cells != (1, *expected):
                    raise ValueError(f"{workbook} disagrees with analysis on row {n}")
    finally:
        book.close()


def verify_publication(work, fits):
    if os.path.lexists(work / ".lisca-analysis-incomplete"):
        raise ValueError("Incomplete analysis cannot be inspected")
    published = json.loads((work / ".lisca-analysis-results.json").read_text())
    # Publication lists inspector inputs (tables and plots). Workbooks are
    # separate exports, checked directly against the published tables below.
    required = {
        "analysis/Pos1/ch1.csv",
        "analysis/Pos1/auc.csv",
        "analysis/Pos1/fit.csv",
        "results/auc.png",
        "results/baseline_intensity.png",
        "results/expression_rate.png",
        "results/mrna_lifetime.png",
        "results/onset_time.png",
        "results/protein_lifetime.png",
        "results/raw/area.png",
        "results/raw/area_shared_y.png",
        "results/raw/expression_rate_vs_mrna_lifetime.png",
        "results/raw/expression_rate_vs_onset_time.png",
        "results/raw/traces.png",
        "results/raw/traces_fit.png",
        "results/raw/traces_fit_shared_y.png",
        "results/raw/traces_shared_y.png",
        "results/raw/traces_summary.png",
        "results/raw/traces_summary_shared_y.png",
    }
    on_disk = {
        str(path.relative_to(work))
        for path in [
            *(work / "analysis").rglob("*.csv"),
            *(work / "results").rglob("*.png"),
        ]
        if path.is_file()
    }
    if (
        not UUID(published["generation"]).int
        or published["samples"] != {"raw": [1]}
        or published["sample_names"] != {"raw": "raw"}
        or sorted(required) != sorted(published["files"])
        or on_disk != required
    ):
        raise ValueError("Wrong published sample or incomplete result inventory")
    # This assay uses the default model without protein degradation. The
    # sidecar writes a placeholder for this parameter (zero means unmeasured).
    # Its hidden axes can also suppress the placeholder text on Linux.
    if not fits or any(
        row["protein_lifetime"] != ("0" if row["success"] == "true" else "")
        for row in fits.values()
    ):
        raise ValueError("Expected unmeasured protein half-life for the default model")
    for name in sorted(required):
        if name.endswith(".png"):
            with Image.open(work / name) as image:
                image.load()
                if image.format != "PNG" or min(image.size) < 100:
                    raise ValueError(f"Invalid {name} plot")
                if name == "results/protein_lifetime.png":
                    if image.size != (700, 600):
                        raise ValueError("Invalid protein half-life placeholder size")
                elif np.asarray(image.convert("L")).std() < 1:
                    raise ValueError(f"Blank {name} plot")


def verify(work, planes, baseline):
    index = json.loads((work / "roi/Pos1/index.json").read_text())
    if (
        index["timeIndices"] != list(FRAMES)
        or index["axisOrder"] != "TCZYX"
        or index["position"] != 1
        or index["channelCount"] != 2
        or index["timeCount"] != len(FRAMES)
        or index["zCount"] != 1
        or [r["roi"] for r in index["rois"]] != list(ROIS)
    ):
        raise ValueError("Unexpected frame, position or channel mapping")
    analysis = work / "analysis/Pos1"
    boxes = table(work / "bbox/Pos1.csv", "roi")
    traces = table(analysis / "ch1.csv", "roi", "t")
    auc = table(analysis / "auc.csv", "roi")
    fits = table(analysis / "fit.csv", "roi")
    if (
        boxes.keys() != auc.keys()
        or boxes.keys() != fits.keys()
        or len(boxes) != len(ROIS)
    ):
        raise ValueError("Expected AUC and fit entries for every detected ROI")
    verify_publication(work, fits)
    masks_digest = hashlib.sha256()
    for roi in ROIS:
        box = boxes[roi,]
        x, y, w, h = (int(box[k]) for k in ("x", "y", "w", "h"))
        crop = tifffile.imread(work / f"roi/Pos1/Roi{roi}.tif")
        masks = tifffile.imread(work / f"mask/Pos1/Roi{roi}.tif")
        if crop.shape != (2 * len(FRAMES), h, w) or crop.dtype != np.uint16:
            raise ValueError(f"Incorrect crop geometry or precision at ROI {roi}")
        if masks.shape != (len(FRAMES), h, w) or not np.isin(masks, [0, 1]).all():
            raise ValueError(f"Invalid mask at ROI {roi}")
        masks_digest.update(masks.tobytes())
        corrected = []
        for i, t in enumerate(FRAMES):
            for c in (0, 1):
                source = planes[t, c][y : y + h, x : x + w]
                if not np.array_equal(crop[2 * i + c], source):
                    raise ValueError(
                        f"Wrong ND2 pixels at ROI {roi}, frame {t}, channel {c}"
                    )
            signal = planes[t, 1][y : y + h, x : x + w]
            selected = masks[i].astype(bool)
            area = int(selected.sum())
            background = float(np.median(signal[~selected]))
            total = int(signal[selected].sum())
            corrected.append(total - area * background)
            row = traces.pop((roi, t))
            actual = tuple(
                float(row[k]) for k in ("area", "background", "sum", "corrected")
            )
            if actual != (area, background, total, corrected[-1]):
                raise ValueError(f"Incorrect measurement for ROI {roi}, frame {t}")
        expected_auc = np.trapezoid(corrected, x=np.array(FRAMES) * INTERVAL_MIN)
        if float(auc[roi,]["auc"]) != expected_auc:
            raise ValueError(f"Incorrect integrated signal for ROI {roi}")
    if traces or masks_digest.hexdigest() != MASKS:
        raise ValueError("Unexpected additional measurements or segmentation change")
    status = bytes(fits[roi,]["success"] == "true" for roi in ROIS)
    accepted = [r for r in fits.values() if r["success"] == "true"]
    rejected = [r for r in fits.values() if r["success"] == "false"]
    if (
        hashlib.sha256(status).hexdigest() != STATUS
        or baseline["fit_status_sha256"] != STATUS
        or not accepted
        or not rejected
        or len(accepted) + len(rejected) != len(ROIS)
        or not any(float(r["auc"]) > 0 for r in auc.values())
    ):
        raise ValueError("Unexpected fit status or absent signal")
    for row in accepted:
        if not (
            0 <= float(row["onset_time"]) <= FRAMES[-1] * INTERVAL_MIN
            and 0 < float(row["mrna_lifetime"]) < np.inf
            and 0 < float(row["expression_rate"]) < np.inf
        ):
            raise ValueError("Invalid successful fit")
    # Separate run from archived TIFFs, via the standard folder crop CLI.
    # Check representative kinetic parameters without requiring bitwise fits.
    representatives = baseline["representatives"]
    if len(representatives) != 3:
        raise ValueError("Require three representative fits in nd2.json")
    for key, expected in representatives.items():
        roi = int(key)
        if str(roi) != key or roi not in ROIS or fits[roi,]["success"] != "true":
            raise ValueError("Invalid representative fit in nd2.json")
        for field in ("onset_time", "expression_rate", "mrna_lifetime"):
            if not np.isclose(
                float(fits[roi,][field]), expected[field], rtol=1e-5, atol=1e-6
            ):
                raise ValueError(
                    f"{field} drift for ROI {roi} relative to TIFF baseline"
                )
    for name in ("traces", "auc", "fit"):
        verify_export(work, "ch1" if name == "traces" else name, name)
    return {
        "reference_sha256": REFERENCE,
        "fit_status_sha256": STATUS,
        "position": 1,
        "frames": len(FRAMES),
        "rois": len(ROIS),
        "crop_pages": 2 * len(ROIS) * len(FRAMES),
        "measurements": len(ROIS) * len(FRAMES),
        "accepted_fits": len(accepted),
        "rejected_fits": len(rejected),
    }


def main():
    source, reference, baseline = inputs()
    planes = reference_planes(reference)
    with tempfile.TemporaryDirectory(prefix="lisca-qa-nd2-") as directory:
        work = Path(directory).resolve()
        run_pipeline(work, source)
        metrics = verify(work, planes, baseline)
    if dest := os.environ.get("LISCA_QA_ARTIFACTS"):
        (Path(dest) / "nd2.json").write_text(json.dumps(metrics, indent=2) + "\n")
    print("QA-ND2-01 PASS", json.dumps(metrics))


if __name__ == "__main__":
    main()
