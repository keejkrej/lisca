"""Fresh transfection acquisition through the real Docker UI, without seeded state."""

import csv
import json
import math
import re
import shutil
import subprocess
from collections import Counter
from urllib.parse import parse_qs, urlsplit

from fixtures import ROOT, SOURCE, image_name
from playwright.sync_api import expect

WORKSPACE = "/root/workspace/QA results"
FRAMES = range(0, 61, 6)


def stage_images(container, folder):
    # Only the raw 2-channel TIFFs enter this source directory. No assay, grid,
    # boxes, mask, results or other state from the legacy workspace replay.
    position = folder / "Pos67"
    position.mkdir(parents=True)
    for channel in (0, 1):
        for frame in FRAMES:
            name = image_name(channel, frame)
            shutil.copyfile(SOURCE / "Pos67" / name, position / name)
    subprocess.run(
        ["docker", "cp", str(folder), f"{container}:/root/source/"], check=True
    )


def button(page, name):
    return page.get_by_role("button", name=name, exact=True)


def post(page, label, endpoint):
    with page.expect_response(
        lambda res: (
            res.url.endswith("/api/" + endpoint) and res.request.method == "POST"
        )
    ) as event:
        button(page, label).click()
    response = event.value
    if not response.ok:
        raise AssertionError(f"{endpoint}: {response.status} {response.text()[:300]}")
    return response.request.post_data_json


def configure(page):
    page.goto("/assay")
    button(page, "Skip").click()
    button(page, "New").click()
    page.locator('input[name="assay-name"]').fill("Fresh transfection")
    button(page, "Source. Browse").click()
    page.get_by_role("menuitem", name="Folder Image sequence").click()
    button(page, "source").click()
    button(page, "acquisition").click()
    expect(button(page, "Pos67")).to_be_visible()
    button(page, "Select folder").click()
    expect(page.get_by_role("status")).to_contain_text("Detected image naming pattern.")
    expect(page.locator('[name="subfolder-template"]')).to_have_value("Pos{p}")
    expect(page.locator('[name="filename-template"]')).to_have_value(
        "img_channel{c}_position{p}_time{t}_z{z}"
    )
    button(page, "Open").click()
    expect(page.get_by_role("checkbox", name="Pos67", exact=True)).to_have_count(2)
    button(page, "Output folder. Browse").click()
    button(page, "workspace").click()
    button(page, "Create new folder").click()
    page.get_by_role("textbox", name="Folder name").fill("QA results")
    button(page, "Create").click()
    button(page, "QA results").click()
    expect(page.get_by_role("dialog")).to_contain_text(WORKSPACE)
    button(page, "Select folder").click()

    button(page, "Remove sample").last.click()
    page.locator('[name="segmentation-channel"]').fill("0")
    page.locator('[name="signal-channel"]').fill("1")
    page.locator('[name="sample-name-sample:0"]').fill("control")
    page.get_by_role("checkbox", name="Pos67", exact=True).check()
    post(page, "Save assay.json", "assay")
    expect(page.get_by_role("link", name="Align")).to_have_attribute(
        "href", re.compile(r"workspace=")
    )


def align_and_crop(page):
    page.get_by_role("link", name="Align").click()
    expect(page.get_by_role("main")).to_contain_text("Position 67 (1/1)")
    expect(page.get_by_role("main")).to_contain_text("Frame loaded.")
    button(page, "Expert mode").click()
    # Use the known Pos67 square grid, rounded to the visible controls' steps.
    # This field is too sparse for a reliable automatic grid estimate.
    for name, value in (
        ("spacing-x", "160"),
        ("spacing-y", "160"),
        ("pattern-width", "128"),
        ("pattern-height", "128"),
        ("offset-x", "45"),
        ("offset-y", "32"),
    ):
        page.locator(f'input[name="{name}"]').fill(value)
    rotation = page.get_by_role("slider", name="Grid rotation")
    for _ in range(13):
        rotation.press("ArrowLeft")
    expect(rotation).to_have_value("-1.3")
    button(page, "Edge exclude").click()
    grid = post(page, "Save", "align/save")
    if (
        grid["pos"] != 67
        or not grid["alignState"]["excludedPatterns"]
        or len(grid["csv"].splitlines()) != 149
    ):
        raise AssertionError("Expected 148 saved regions after excluding edge spots")
    expect(page.get_by_role("main")).to_contain_text("· Saved")
    button(page, "Crop").click()
    crop = post(page, "Start crop", "crop/start")
    if (
        crop["positions"] != [67]
        or crop["source"]["path"] != "/root/source/acquisition"
        or crop["workspacePath"] != WORKSPACE
        or crop["overwrite"]
    ):
        raise AssertionError("Crop used the wrong acquisition, workspace or positions")
    expect(page.get_by_test_id("align-crop-progress")).to_contain_text(
        "completed: 1/1 positions", timeout=120000
    )


def annotate_and_analyze(page):
    page.get_by_role("link", name="Annotate").click()
    expect(page.get_by_role("main")).to_contain_text("ROI 0 · Channel 0")
    button(page, "Edit labels").click()
    page.get_by_role("textbox", name="Label 1 name").fill("QA label")
    post(page, "Save", "annotate/labels")
    button(page, "QA label").click()
    post(page, "Save annotation", "annotate/annotation")
    page.reload()
    expect(button(page, "QA label")).to_have_attribute("aria-pressed", "true")
    return post(page, "Analyze", "analysis/start")["requestId"]


def results(page, run, expected_display):
    plot = page.get_by_role("img", name="Intensity traces (control)", exact=True)
    expect(plot).to_be_visible(timeout=120000)
    plot.evaluate("img => img.decode()")
    src = urlsplit(plot.evaluate("img => img.currentSrc"))
    if (
        src.netloc != urlsplit(page.url).netloc
        or src.path != "/api/files"
        or parse_qs(src.query)
        != {
            "workspace": [WORKSPACE],
            "run": [run],
            "path": [f"{WORKSPACE}/results/control/traces.png"],
        }
    ):
        raise AssertionError("Wrong displayed sample, workspace or analysis run")

    def table(name):
        response = page.request.get(
            "/api/files",
            params={
                "workspace": WORKSPACE,
                "run": run,
                "path": f"{WORKSPACE}/analysis/Pos67/{name}.csv",
                "inspect": "trace",
            },
            fail_on_status_code=True,
        )
        return list(csv.DictReader(response.text().splitlines()))

    traces = table("ch1")
    if Counter((int(r["roi"]), int(r["t"])) for r in traces) != {
        (i, t): 1 for i in range(148) for t in FRAMES
    }:
        raise AssertionError("Expected every source frame exactly once per region")
    for row in traces:
        value = float(row["corrected"])
        expected = float(row["sum"]) - int(row["area"]) * float(row["background"])
        if not math.isfinite(value) or value != expected:
            raise AssertionError(f"Bad corrected signal at {row['roi']}, {row['t']}")
    fits = table("fit")
    if (
        Counter(int(r["roi"]) for r in fits) != Counter(range(148))
        or {r["success"] for r in fits} != {"true", "false"}
        or not all(
            math.isfinite(float(r["onset_time"]))
            for r in fits
            if r["success"] == "true"
        )
    ):
        raise AssertionError("Missing or invalid per-region fit results")

    with page.expect_download(timeout=60000) as downloaded:
        button(page, "Save PDF").click()
    pdf = downloaded.value.path().read_bytes()
    if (
        downloaded.value.suggested_filename != "results.pdf"
        or not pdf.startswith(b"%PDF-")
        or not pdf.rstrip().endswith(b"%%EOF")
        or len(re.findall(rb"/Type\s*/Page\b", pdf)) < 2
        or b"/Image" not in pdf
    ):
        raise AssertionError("Expected a multi-page results PDF with images")

    button(page, "Inspect sample traces").first.click()
    page.get_by_role("textbox", name="Position").fill("67")
    expect(page.get_by_role("link", name="Open frame 0 in Annotate")).to_be_visible()
    button(page, "Next frame").click()
    expect(page.get_by_role("definition")).to_have_text(expected_display)
    page.get_by_role("link", name="Open frame 6 in Annotate").click()
    expect(page.get_by_role("main")).to_contain_text("ROI 0 · Channel 1")
    expect(page.get_by_role("slider", name="Frame")).to_have_value("1")
    expect(page.get_by_text("6 (2/11)", exact=True)).to_be_visible()


def fresh_tiff(page):
    # Independent baseline for the inspector at Pos67, ROI 0, frame 6.
    try:
        reading = json.loads((ROOT / "tiff.json").read_text())["web_frame_6"]
        expected_display = [
            f"{reading[key]:,d}" for key in ("corrected", "area", "background", "sum")
        ]
    except (OSError, KeyError, TypeError, ValueError) as error:
        raise ValueError(
            f"Missing or invalid web_frame_6 in {ROOT / 'tiff.json'}"
        ) from error
    configure(page)
    align_and_crop(page)
    run = annotate_and_analyze(page)
    results(page, run, expected_display)
    print("QA-DOCKER-02 PASS")
