"""Run independent checks, retain local diagnostics, and compare stable outcomes."""

import argparse
import hashlib
import json
import os
import subprocess
import sys
import time
from pathlib import Path


def git(*args):
    return subprocess.check_output(["git", *args], text=True).strip()


def fixture_fingerprint(root, suite):
    name = f"{suite}.json" if suite in ("nd2", "czi") else "SHA256SUMS"
    path = root / name
    if not path.is_file():
        return None
    data = path.read_bytes()
    if suite in ("smoke", "full"):
        baseline = root / "tiff.json"
        if not baseline.is_file():
            return None
        data += b"\0" + baseline.read_bytes()
    if suite == "nd2":
        # Hash the effective paths and all pinned baselines without disclosing
        # lab paths. Leave invalid manifests to the stage for a logged failure.
        try:
            config = json.loads(data)
        except (ValueError, UnicodeError):
            config = None
        if isinstance(config, dict):
            for key, env in (
                ("source", "LISCA_QA_ND2"),
                ("reference", "LISCA_QA_ND2_REFERENCE"),
            ):
                if override := os.getenv(env):
                    config[key] = override
            data = json.dumps(config, sort_keys=True).encode()
    return hashlib.sha256(data).hexdigest()


def run(suite):
    out = Path(os.environ["LISCA_QA_ARTIFACTS"])
    root = Path(os.getenv("LISCA_FIXTURE_ROOT", "~/data/lisca_fixture")).expanduser()
    full = suite == "full"
    acquisition = suite in ("nd2", "czi")
    dataset = suite if acquisition else "fixtures"
    stages = {}
    report = {
        "schema": 1,
        "suite": suite,
        "source": {
            "commit": git("rev-parse", "HEAD"),
            "dirty": bool(git("status", "--porcelain")),
        },
        "fixtures": fixture_fingerprint(root, suite),
        "stages": stages,
        "run": {"directory": str(out), "started": time.time()},
        "status": "running",
    }

    def save():
        tmp = out / "report.tmp"
        tmp.write_text(json.dumps(report, indent=2) + "\n")
        tmp.replace(out / "report.json")

    def record(name, code):
        stages[name] = {
            "status": "pass" if code == 0 else "fail",
            "exit": code,
            "log": f"{name}.log",
        }
        print(name, stages[name]["status"], code)
        save()
        return code == 0

    def stage(name, minutes, *command):
        print(f"Starting {name}")
        with (out / f"{name}.log").open("wb") as log:
            result = subprocess.run(
                ["timeout", "--kill-after=30s", f"{minutes}m", *command],
                check=False,
                stdout=log,
                stderr=subprocess.STDOUT,
            )
        return record(name, result.returncode)

    binding = "packages/native/binding.d.ts"

    def build_native():
        # The addon build replaces the tracked declaration. Protect both the
        # index and the working tree when testing a developer checkout.
        if git("status", "--porcelain", "--", binding):
            (out / "native-build.log").write_text(
                f"Refusing to overwrite local changes in {binding}. "
                "Run full QA in a checkout with a clean declaration.\n"
            )
            return record("native-build", 1)
        return stage("native-build", 60, "pnpm", "run", "native:build")

    save()
    stage(
        dataset,
        90 if acquisition else 40,
        "uv",
        "run",
        "--offline",
        "--no-project",
        "--with",
        "numpy==2.5.5",
        "--with",
        "tifffile==2026.12.12",
        *(["--with", "pillow==13.0.0"] if acquisition else []),
        *(["--with", "openpyxl==3.1.5"] if suite == "nd2" else []),
        "python",
        f"scripts/qa/{dataset}.py",
        *(["--full"] if full else []),
    )
    if suite == "nd2":
        stage("desktop", 45, "bash", "scripts/qa/desktop.sh", "nd2")
    elif not acquisition:
        stage("desktop", 45, "bash", "scripts/qa/desktop.sh")
        stage("docker", 90, "bash", "scripts/qa/docker.sh", "--private")
    stage("workflow", 45, "python3", "scripts/qa/workflow.py", suite)
    if full:
        stage("format", 10, "pnpm", "run", "fmt:check")
        stage("build", 10, "pnpm", "run", "build")
        if build_native():
            stage(
                "bindings",
                1,
                "git",
                "diff",
                "--exit-code",
                "HEAD",
                "--",
                binding,
            )
            stage("native-smoke", 10, "pnpm", "run", "native:smoke")
            stage(
                "fullstack",
                30,
                "env",
                "LISCA_REQUIRE_NATIVE=1",
                "pnpm",
                "run",
                "test:fullstack",
            )
        else:
            for name in ("bindings", "native-smoke", "fullstack"):
                stages[name] = {"status": "skipped", "reason": "native-build"}
        stage("checks", 60, "pnpm", "run", "check")
        stage("rust", 60, "cargo", "test", "--locked", "--workspace")
    workflow = out / "workflow.log"
    if workflow.exists():
        report["scenarios"] = {
            line.split()[1]: line.split()[0].lower()
            for line in workflow.read_text(errors="replace").splitlines()
            if line.startswith(("PASS QA-", "FAIL QA-"))
        }
    metrics = out / f"{dataset}.json"
    if metrics.exists():
        report["measurements"] = json.loads(metrics.read_text())
    ok = all(s["status"] == "pass" for s in stages.values())
    report["status"] = "pass" if ok else "fail"
    report["run"]["finished"] = time.time()
    save()
    return 0 if ok else 1


def compare(before, after):
    left, right = (json.loads(Path(p).read_text()) for p in (before, after))
    changed = [
        k
        for k in (
            "schema",
            "suite",
            "fixtures",
            "status",
            "stages",
            "scenarios",
            "measurements",
        )
        if left.get(k) != right.get(k) or (k == "fixtures" and not left.get(k))
    ]
    print(json.dumps({"changed": changed, "source": [left["source"], right["source"]]}))
    return int(bool(changed) or left["status"] != "pass")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="action", required=True)
    diff = commands.add_parser("compare")
    diff.add_argument("before")
    diff.add_argument("after")
    commands.add_parser("run").add_argument(
        "suite", choices=["smoke", "full", "nd2", "czi"]
    )
    args = parser.parse_args()
    if args.action == "compare":
        sys.exit(compare(args.before, args.after))
    sys.exit(run(args.suite))
