"""Match the operator workflow to executed checks, including negative paths."""

import argparse
import json
import os
import subprocess
import sys
import tempfile
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
REQUIRED = {
    "QA-OPEN-01",
    "QA-META-01",
    "QA-META-02",
    "QA-META-03",
    "QA-ALIGN-01",
    "QA-CROP-01",
    "QA-CROP-02",
    "QA-ANNOTATE-01",
    "QA-ANALYZE-01",
    "QA-ANALYZE-02",
    "QA-ANALYZE-03",
    "QA-EXCLUDE-01",
    "QA-EXCLUDE-02",
    "QA-TRACE-01",
    "QA-EXPORT-01",
    "QA-JOURNEY-01",
    "QA-DESKTOP-01",
    "QA-DESKTOP-02",
    "QA-DESKTOP-03",
    "QA-DOCKER-01",
    "QA-DOCKER-02",
    "QA-PRIVATE-01",
}
ACQUISITIONS = {
    "nd2": {"QA-ND2-01", "QA-ND2-02"},
    "czi": {"QA-CZI-01"},
}


def contract(suite="smoke"):
    rows = []
    for line in (ROOT / "docs/agents/workflow.md").read_text().splitlines():
        if line.startswith("| QA-"):
            key, action, runner, title = map(str.strip, line.strip("|").split("|"))
            if not action or not title:
                raise ValueError(f"{key} lacks an action or assertion")
            rows.append((key, runner, title))
    registered = REQUIRED.union(*ACQUISITIONS.values())
    if Counter(row[0] for row in rows) != Counter(sorted(registered)):
        raise ValueError("Missing, duplicate or unregistered workflow IDs")
    if len({row[1:] for row in rows}) != len(rows):
        raise ValueError("Each workflow row needs its own assertion")
    enabled = ACQUISITIONS.get(suite, REQUIRED)
    return [row for row in rows if row[0] in enabled]


def verify(rows, web, logs):
    passed = Counter(
        case["title"]
        for suite in web["testResults"]
        for case in suite["assertionResults"]
        if case["status"] == "passed"
    )
    failed = []
    for key, runner, title in rows:
        if runner == "web":
            ok = passed[title] == 1
        elif runner == "rune":
            ok = f"test tests::{title} ... ok" in logs["desktop"].splitlines()
        else:
            ok = title == key and any(
                line.split()[:2] == [key, "PASS"] for line in logs[runner].splitlines()
            )
        print("PASS" if ok else "FAIL", key, runner, title)
        if not ok:
            failed.append(key)
    return not failed


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("suite", choices=["smoke", "full", *ACQUISITIONS])
    suite = parser.parse_args().suite
    rows = contract(suite)
    logs = {}
    if "LISCA_QA_ARTIFACTS" not in os.environ:
        sys.exit("Run scripts/qa/run smoke to produce fresh stage evidence.")
    artifacts = Path(os.environ["LISCA_QA_ARTIFACTS"])
    for stage in ("desktop", "docker", "fixtures", *ACQUISITIONS):
        path = artifacts / f"{stage}.log"
        logs[stage] = path.read_text(errors="replace") if path.exists() else ""
    if suite in ACQUISITIONS:
        return 0 if verify(rows, {"testResults": []}, logs) else 1
    with tempfile.TemporaryDirectory() as tmp:
        report = Path(tmp) / "web.json"
        result = subprocess.run(
            [
                "pnpm",
                "--filter",
                "@lisca/web-app",
                "run",
                "test",
                "--reporter=json",
                f"--outputFile={report}",
            ],
            cwd=ROOT,
            check=False,
        )
        web = json.loads(report.read_text()) if report.exists() else {"testResults": []}
        passed = verify(rows, web, logs)
        return 0 if passed and result.returncode == 0 else 1


if __name__ == "__main__":
    sys.exit(main())
