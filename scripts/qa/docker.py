"""Exercise the shipping nginx → Bun → native path, including real browser writes."""

import csv
import json
import subprocess
import sys
import time
from collections import Counter
from pathlib import Path
from urllib.parse import parse_qs, urlencode, urlsplit

from playwright.sync_api import Error, expect, sync_playwright
from web_import import fresh_tiff, stage_images


def require(condition, message):
    if not condition:
        raise AssertionError(message)


def ready(api):
    deadline = time.monotonic() + 90
    while time.monotonic() < deadline:
        try:
            if api.get("/assay", timeout=3000).ok:
                return
        except Error:
            pass  # nginx only binds after the host has built its client.
        time.sleep(0.5)
    raise TimeoutError("Container did not serve /assay within 90s")


def job(api, stage, workspace, **args):
    request = f"{stage}-{Path(workspace).name}"
    api.post(
        f"/api/{stage}/start",
        data={"workspacePath": workspace, "requestId": request, **args},
        fail_on_status_code=True,
    )
    deadline = time.monotonic() + 120
    while time.monotonic() < deadline:
        progress = api.get(
            f"/api/{stage}/progress",
            params={"requestId": request},
            fail_on_status_code=True,
        ).json()
        if progress["status"] == "completed":
            if not any(
                t["mutating"] and t["status"] in ("queued", "running")
                for t in api.get("/api/tasks").json()
            ):
                return request
        elif progress["status"] in ("error", "cancelled"):
            raise RuntimeError(f"{request}: {progress.get('error')}")
        time.sleep(0.2)
    raise TimeoutError(request)


def exercise(page, folder):
    api = page.request
    assay = json.loads((folder / "assay.json").read_text())
    workspace = assay["workspace"]["path"]
    query = urlencode({"workspace": workspace})
    page.goto(f"/metadata?{query}")
    name = page.locator('input[name="assay-name"]')
    expect(name).to_have_value(assay["name"])
    updated = f"QA {folder.name}"
    name.fill(updated)
    with page.expect_response(
        lambda res: res.url.endswith("/api/assay") and res.request.method == "POST"
    ) as save:
        page.get_by_role("button", name="Save assay.json").click()
    require(save.value.ok, f"Save failed: {save.value.status}")
    page.reload()
    expect(name).to_have_value(updated)
    data = api.get(f"/api/assay?{query}", fail_on_status_code=True).json()
    require(data["valid"] and data["summary"]["name"] == updated, "Save lost")
    # Legacy workspaces are normalized on save. Preserve supported options
    # (including the mask-area cutoff, which the editor does not expose).
    saved = json.loads(data["json"])
    expected_analysis = {
        key: value
        for key, value in assay["analysis"].items()
        if key not in {"maxOnsetMinutes", "segmentationMode"}
    }
    require(
        saved["analysis"] == expected_analysis, "Analysis settings changed on rename"
    )
    require(saved["data"] == assay["data"], "Image source changed on rename")
    require(saved["workspace"] == assay["workspace"], "Workspace changed on rename")
    source = assay["data"]
    positions = [1, 2] if folder.name == "public" else [67]
    job(
        api,
        "crop",
        workspace,
        source={
            "kind": "folder",
            "path": source["path"],
            "subfolderTemplate": source["template"]["subfolder"],
            "filenameTemplate": source["template"]["filename"],
        },
        positions=positions,
        overwrite=False,
    )
    run = job(api, "analysis", workspace)
    for pos in positions:
        params = {
            "workspace": workspace,
            "path": f"{workspace}/analysis/Pos{pos}/ch1.csv",
            "run": run,
            "inspect": "trace",
        }
        trace = api.get("/api/files", params=params, fail_on_status_code=True)
        rows = list(csv.DictReader(trace.text().splitlines()))
        expected = range(1, 3) if folder.name == "public" else range(56)
        times = [0, 1, 2] if folder.name == "public" else [0, 6, 12]
        require(
            Counter((int(row["roi"]), int(row["t"])) for row in rows)
            == {(roi, t): 1 for roi in expected for t in times},
            f"Pos{pos} missing or duplicate measurements ({len(rows)} rows)",
        )
        stale = api.get("/api/files", params={**params, "run": "stale"})
        require(stale.status == 409, "Stale result request was not rejected")
    page.goto(f"/analysis?{query}")
    plot = page.locator('img[src*="/api/files"]').first
    expect(plot).to_be_visible(timeout=15000)
    src = urlsplit(plot.evaluate("img => img.currentSrc || img.src"))
    params = parse_qs(src.query)
    require(
        src.netloc == urlsplit(page.url).netloc
        and src.path == "/api/files"
        and params.get("workspace") == [workspace]
        and params.get("run") == [run],
        "Displayed plot belongs to a different workspace or run",
    )
    plot.evaluate("img => img.decode()")
    require(plot.evaluate("img => img.naturalWidth > 0"), "Empty plot")
    print(f"PASS Docker {folder.name}: save/reload, crop, traces, stale run, plot")


def main():
    container, url, root = sys.argv[1:]
    public = Path(root) / "public" / "assay.json"
    assay = json.loads(public.read_text())
    assay["analysis"]["maxMaskArea"] = 100.5
    # Include background around the synthetic 4x4 foreground for AUC correction.
    for box in (public.parent / "bbox").glob("*.csv"):
        box.write_text("roi,x,y,w,h\n1,0,0,8,8\n2,8,0,8,8\n")
    assay["workspace"]["path"] = "/root/workspace/public"
    assay["data"]["path"] = "/root/workspace/public/source"
    public.write_text(json.dumps(assay))
    subprocess.run(
        ["docker", "cp", f"{root}/.", f"{container}:/root/workspace/"], check=True
    )
    private = (Path(root) / "private").exists()
    if private:
        stage_images(container, Path(root).parent / "acquisition")
    with sync_playwright() as playwright:
        browser = playwright.chromium.launch()
        try:
            page = browser.new_page(
                base_url=url, viewport={"width": 1440, "height": 900}
            )
            errors = []
            page.on("pageerror", lambda error: errors.append(str(error)))
            ready(page.request)
            if private:
                fresh_tiff(page)
            for folder in sorted(Path(root).iterdir()):
                exercise(page, folder)
            require(not errors, f"Uncaught browser errors: {errors}")
            print("QA-DOCKER-01 PASS")
        finally:
            browser.close()


if __name__ == "__main__":
    main()
