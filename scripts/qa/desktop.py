"""Render Rune, change an assay, restart and restore it from the desktop UI."""

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

from PIL import Image, ImageSequence

# Channel 0 normally repeats the same mask on every ROI and frame. Give only
# Pos1 / ROI 2 / frame 1 an asymmetric pattern to detect stale or flipped images.
FRAME = bytes(range(20, 245 + 1, 15))


def mark_frame(workspace):
    path = workspace / "roi/Pos1/Roi2.tif"
    with Image.open(path) as stack:
        pages = [page.copy() for page in ImageSequence.Iterator(stack)]
    if len(pages) != 6 or pages[2].size != (4, 4):
        raise RuntimeError("Expected three frames and two channels in TCZYX order")
    pages[2] = Image.frombytes("L", (4, 4), FRAME)
    pages[0].save(path, save_all=True, append_images=pages[1:])


def check_canvas(image, elements):
    canvas = [e for e in elements if e.get("key") == "annotate-canvas"]
    if len(canvas) != 1:
        raise RuntimeError("Expected one annotation canvas")
    x, y, w, h = canvas[0]["rect"]
    if min(w, h) < 4 or min(x, y) < 0 or x + w > image.width or y + h > image.height:
        raise RuntimeError("Annotation canvas is outside the screenshot")
    # Rune uses nearest-neighbour scaling. Sample inside each source pixel.
    rgba = image.convert("RGBA")
    for i, expected in enumerate(FRAME):
        u = int(x + (i % 4 + 0.5) * w / 4)
        v = int(y + (i // 4 + 0.5) * h / 4)
        pixel = rgba.getpixel((u, v))
        if pixel[3] != 255 or any(abs(c - expected) > 1 for c in pixel[:3]):
            raise RuntimeError(
                f"ROI 2 frame 1 pixel {i}: expected {expected}, got {pixel}"
            )


def render(binary, home, workspace, output, step, actions):
    script = output / f"{step}-actions.json"
    script.write_text(json.dumps(actions))
    tree = output / f"{step}.json"
    snap = output / f"{step}.png"
    env = os.environ.copy()
    for key in ("DISPLAY", "WAYLAND_DISPLAY", "LISCA_WORKSPACE"):
        env.pop(key, None)
    env.update(
        HOME=str(home),
        XDG_CONFIG_HOME=str(home / "config"),
        XDG_DATA_HOME=str(home / "data"),
        XDG_STATE_HOME=str(home / "state"),
        XDG_CACHE_HOME=str(home / "cache"),
        XDG_RUNTIME_DIR=str(home),
        LISCA_WORKSPACE=str(workspace),
    )
    # Prefer Mesa software Vulkan on Linux, including on hosts with GPUs.
    if not (env.get("VK_ICD_FILENAMES") or env.get("VK_DRIVER_FILES")):
        driver = next(Path("/usr/share/vulkan/icd.d").glob("lvp_icd*.json"), None)
        if driver:
            env["VK_DRIVER_FILES"] = str(driver)
    subprocess.run(
        [
            binary,
            "--script",
            script,
            "--tree",
            tree,
            "--snap",
            snap,
            "--at",
            str(actions[-1]["t"] + 0.6),
            "--scale",
            "1",
        ],
        env=env,
        cwd=home,
        check=True,
        timeout=60,
    )
    elements = json.loads(tree.read_text())["elements"]
    with Image.open(snap) as image:
        if image.format != "PNG" or image.width < 600 or image.height < 400:
            raise RuntimeError(f"{step}: unexpected render size or format")
        if step == "navigate":
            check_canvas(image, elements)
        # Require actual contrast in the central panel, independent of theme.
        panel = image.crop((image.width // 3, 0, image.width * 2 // 3, image.height))
        low, high = panel.convert("L").getextrema()
        if high - low < 30:
            raise RuntimeError(f"{step}: empty desktop render")

    return elements


def check_metadata(elements, workspace, step):
    fields = {e["key"]: e.get("text") for e in elements if "key" in e}
    if (
        fields.get("metadata-name") != "Transfection (fixture)"
        or fields.get("metadata-source") != str(workspace / "source")
        or fields.get("metadata-sample-0-name") != "Mock (fixture)"
        or "metadata-save" not in fields
    ):
        raise RuntimeError(f"{step}: desktop did not load fixture metadata")


def main(binary):
    with tempfile.TemporaryDirectory(prefix="lisca-desktop-") as tmp:
        home = Path(tmp).resolve()
        workspace = home / "QA workspace"
        output = Path(os.getenv("LISCA_QA_ARTIFACTS") or home).resolve()
        output.mkdir(parents=True, exist_ok=True)
        output = Path(tempfile.mkdtemp(prefix="desktop-", dir=output))
        print(f"Desktop diagnostics: {output}", flush=True)
        subprocess.run(
            [
                "bun",
                "--no-install",
                "packages/fixtures/src/cli.ts",
                "--assay",
                "transfection",
                "--stage",
                "cropped",
                "--out",
                workspace,
            ],
            check=True,
            timeout=60,
        )
        assay = workspace / "assay.json"
        expected = json.loads(assay.read_text())
        if expected["analysis"]["skipSegment"] is not False:
            raise RuntimeError("Expected segmentation enabled before the test")
        actions = [
            {"t": 0.1, "type": "click", "key": "nav-metadata"},
            {"t": 0.4, "type": "click", "key": "metadata-skip-segment"},
            {"t": 0.6, "type": "click", "key": "metadata-save"},
        ]
        # The second toggle only restores the original if startup read the first save.
        for step, skip in (("save", True), ("restart-and-restore", False)):
            elements = render(binary, home, workspace, output, step, actions)
            check_metadata(elements, workspace, step)
            expected["analysis"]["skipSegment"] = skip
            if json.loads(assay.read_text()) != expected:
                raise RuntimeError(f"{step}: incorrect saved assay or unrelated edits")
        print("QA-DESKTOP-01 PASS  Desktop UI save, restart and restore")

        mark_frame(workspace)
        # A cropped workspace has no plots. Follow its recovery action to a
        # concrete ROI and frame, without editing the saved assay.
        actions = [
            {"t": 0.1, "type": "click", "key": "nav-analysis"},
            {"t": 0.5, "type": "click", "key": "stage-go-annotate"},
            {"t": 0.9, "type": "click", "key": "annotate-roi-next"},
            {"t": 1.3, "type": "click", "key": "annotate-time-next"},
        ]
        elements = render(binary, home, workspace, output, "navigate", actions)
        texts = {e.get("text") for e in elements}
        if (
            not {"ROI 2 · CHANNEL 0", "4 × 4 PX", "1 (2/3)"}.issubset(texts)
            or json.loads(assay.read_text()) != expected
        ):
            raise RuntimeError("Unexpected ROI, channel, frame, size or saved assay")
        print("QA-DESKTOP-02 PASS  Analysis to Annotate, ROI and frame navigation")


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve())
