from __future__ import annotations

import json
import unittest
from pathlib import Path

BUNDLE = Path(__file__).resolve().parents[1]
SCRIPTS = BUNDLE / "scripts"
REPO = BUNDLE.parent


def _read(name: str) -> str:
    return (SCRIPTS / name).read_text(encoding="utf-8")


class TestNotebooksBundle(unittest.TestCase):
    def test_jupyter_hub_registers_lisca_kernel_and_does_not_start_server(self) -> None:
        text = _read("jupyter-hub.sh")
        self.assertIn("python -m ipykernel install", text)
        self.assertIn("--name lisca", text)
        self.assertIn('--display-name "Lisca"', text)
        self.assertNotIn("jupyter notebook", text)
        self.assertNotIn("jupyterhub-singleuser", text)
        self.assertNotIn("jupyter lab", text)
        self.assertIn("ln -sfn", text)
        self.assertIn("already exists as a directory", text)

    def test_jupyter_hub_ps1_registers_lisca_kernel_and_does_not_start_server(self) -> None:
        text = _read("jupyter-hub.ps1")
        self.assertIn("ipykernel install", text)
        self.assertIn("--name lisca", text)
        self.assertIn('--display-name "Lisca"', text)
        self.assertNotIn("jupyter notebook", text)
        self.assertNotIn("jupyterhub-singleuser", text)
        self.assertIn("SymbolicLink", text)
        self.assertIn("already exists as a directory", text)

    def test_jupyter_notebook_starts_local_server(self) -> None:
        text = _read("jupyter-notebook.sh")
        self.assertIn("jupyter notebook", text)
        self.assertNotIn("ipykernel install", text)
        self.assertIn("UV_PYTHON_INSTALL_DIR", text)
        self.assertIn(".uv/python", text)

    def test_install_lives_at_bundle_root(self) -> None:
        self.assertTrue((BUNDLE / "install.sh").is_file())
        self.assertTrue((BUNDLE / "install.ps1").is_file())
        self.assertTrue((BUNDLE / "update.sh").is_file())
        self.assertTrue((BUNDLE / "update.ps1").is_file())
        self.assertFalse((SCRIPTS / "install.sh").exists())
        self.assertFalse((SCRIPTS / "install.ps1").exists())
        self.assertFalse((SCRIPTS / "update.sh").exists())
        self.assertFalse((SCRIPTS / "update.ps1").exists())
        install_sh = (BUNDLE / "install.sh").read_text(encoding="utf-8")
        install_ps1 = (BUNDLE / "install.ps1").read_text(encoding="utf-8")
        self.assertIn("vendored under vendor/", install_sh)
        for text in (install_sh, install_ps1):
            self.assertIn("UV_PYTHON_INSTALL_DIR", text)
            self.assertIn("UV_CACHE_DIR", text)
            self.assertIn("UV_TOOL_DIR", text)
            self.assertIn("UV_PYTHON_BIN_DIR", text)
        self.assertIn("$UV_DIR/python", install_sh)
        self.assertIn("PyPI", install_sh)
        self.assertIn("vendored under vendor/", install_ps1)
        self.assertIn("PyPI", install_ps1)

    def test_pyproject_uses_vendor_path_sources_not_git(self) -> None:
        text = (BUNDLE / "pyproject.toml").read_text(encoding="utf-8")
        self.assertIn('name = "lisca-notebooks"', text)
        self.assertIn("lisca[crop]", text)
        self.assertIn('path = "vendor/lisca"', text)
        self.assertIn('path = "vendor/transfection"', text)
        self.assertIn("transfection", text)
        self.assertIn("package = false", text)
        self.assertIn('version = "0.1.4"', text)
        self.assertNotIn("apps/", text)
        self.assertNotIn("git =", text)
        self.assertNotIn("git+", text)
        self.assertNotIn("github.com/keejkrej", text)
        self.assertNotIn("subdirectory", text)
        python_pkg = (REPO / "python" / "pyproject.toml").read_text(encoding="utf-8")
        self.assertIn('name = "lisca"', python_pkg)
        self.assertNotEqual(text, python_pkg)

    def test_lockfile_has_no_git_sources(self) -> None:
        lock = (BUNDLE / "uv.lock").read_text(encoding="utf-8")
        self.assertNotIn("git+", lock)
        self.assertNotIn("github.com/keejkrej", lock)
        self.assertIn("vendor/lisca", lock)
        self.assertIn("vendor/transfection", lock)
        self.assertIn('name = "lisca-notebooks"', lock)
        self.assertIn('version = "0.1.4"', lock)

    def test_bundle_has_no_pyama_dependency(self) -> None:
        forbidden = ("pyama", "PYAMA", "Pyama")
        scanned = [
            BUNDLE / "pyproject.toml",
            BUNDLE / "uv.lock",
            BUNDLE / "README.md",
            BUNDLE / "notebooks" / "crop.ipynb",
            BUNDLE / "notebooks" / "analyze.ipynb",
            BUNDLE / "notebooks" / "results.ipynb",
        ]
        for path in scanned:
            text = path.read_text(encoding="utf-8")
            for token in forbidden:
                if token == "pyama" and path.name == "README.md":
                    self.assertIn("Do not use a deprecated `pyama*` package", text)
                    self.assertEqual(text.lower().count("pyama"), 1)
                    continue
                self.assertNotIn(token, text, f"{token} in {path}")
        for path in (REPO / "python" / "src").rglob("*.py"):
            text = path.read_text(encoding="utf-8")
            for token in forbidden:
                self.assertNotIn(token, text, f"{token} in {path}")

    def test_readme_tells_users_not_to_clone_and_vendors_packages(self) -> None:
        readme = (BUNDLE / "README.md").read_text(encoding="utf-8")
        self.assertIn("notebooks-v", readme)
        self.assertIn("get-notebooks.sh", readme)
        self.assertIn("./lisca-notebooks", readme)
        self.assertIn("PWD only", readme)
        self.assertIn("git clone --branch notebooks", readme)
        self.assertIn("Do **not** clone `main`", readme)
        self.assertIn("bash update.sh", readme)
        self.assertIn("git pull --ff-only", (BUNDLE / "update.sh").read_text(encoding="utf-8"))
        self.assertIn("crop.backup-", readme)
        self.assertIn("crop_exp1.ipynb", readme)
        self.assertIn("leaves them in place", readme)
        self.assertIn("discarded, not backed up", readme)
        self.assertNotIn("*.bak-", readme)
        self.assertNotIn(".local/notebooks-backup", readme)
        self.assertNotIn("notebooks-backup", readme)
        self.assertIn("bash scripts/jupyter-notebook.sh", readme)
        self.assertIn("bash scripts/jupyter-hub.sh", readme)
        self.assertIn("Config", readme)
        self.assertIn("lisca[crop]", readme)
        self.assertIn("transfection", readme)
        self.assertIn("vendor/lisca", readme)
        self.assertIn("vendor/transfection", readme)
        self.assertIn("PyPI", readme)
        self.assertIn("export artifact", readme)
        self.assertIn("Nobody hand-edits", readme)
        self.assertIn("does not pull `main`", readme)
        self.assertIn("does not use system git", readme)
        self.assertNotIn("system git if present", readme)
        self.assertNotIn("Airgapped", readme)

    def test_update_pulls_notebooks_branch_not_release_zip(self) -> None:
        sh = (BUNDLE / "update.sh").read_text(encoding="utf-8")
        ps1 = (BUNDLE / "update.ps1").read_text(encoding="utf-8")
        pack = (REPO / "scripts" / "pack-notebooks.sh").read_text(encoding="utf-8")
        for text in (sh, ps1):
            self.assertIn("git pull --ff-only", text)
            self.assertIn("reset --hard origin/notebooks", text)
            self.assertIn(".backup-", text)
            self.assertIn("branch notebooks", text)
            self.assertIn("sync --python 3.12 --extra notebook", text)
            self.assertIn("checkout -f -B notebooks origin/notebooks", text)
            self.assertIn(".venv/", text)
            self.assertIn(".uv/", text)
            self.assertIn(".tools/", text)
            self.assertIn("UV_PYTHON_INSTALL_DIR", text)
            self.assertIn("notebooks/*.backup-*.ipynb", text)
            self.assertIn("notebooks/*.ipynb", text)
            self.assertIn("clean -fd", text)
            self.assertNotIn("*.bak-*", text)
            self.assertNotIn(".bak-", text)
            self.assertNotIn("Working tree is dirty. Stash", text)
            self.assertNotIn("stash pop", text)
            self.assertNotIn("git stash", text)
            self.assertNotIn(".local/", text)
            self.assertNotIn("notebooks-backup", text)
            self.assertNotIn("api.github.com/repos/keejkrej/lisca/releases", text)
            self.assertNotIn("mktemp", text)
            self.assertNotIn("GetTempPath", text)
            self.assertNotIn("Using system git", text)
            self.assertNotIn("command -v git", text)
            self.assertNotIn("Get-Command git", text)
        self.assertIn(".tools/git", sh)
        self.assertIn("ensure_portable_git", sh)
        self.assertIn("baulk/git-minimal", sh)
        self.assertIn("MinGit-2.55.0.5-64-bit.zip", ps1)
        self.assertIn("Install-PortableGit", ps1)
        self.assertIn(".tools/", pack)
        self.assertIn("notebooks/*.backup-*.ipynb", pack)
        self.assertNotIn("*.bak-*", pack)
        publish = (REPO / "scripts" / "publish-notebooks-branch.sh").read_text(
            encoding="utf-8"
        )
        self.assertIn("HEAD:refs/heads/notebooks", publish)
        self.assertIn("--dry-run", publish)
        self.assertIn(".tools/", publish)
        self.assertIn("notebooks/*.backup-*.ipynb", publish)
        self.assertNotIn("*.bak-*", publish)
        release = (REPO / ".github" / "workflows" / "release-jupyternotebook.yml").read_text(
            encoding="utf-8"
        )
        self.assertIn("name: release-jupyternotebook", release)
        self.assertIn("workflow_dispatch", release)
        self.assertIn("publish-notebooks-branch.sh --tag", release)
        self.assertIn("ref: main", release)
        self.assertIn("tag_name: notebooks-v", release)

    def test_update_backup_sidecar_and_gitignore_pattern(self) -> None:
        import os
        import subprocess
        import tempfile

        sh = (BUNDLE / "update.sh").read_text(encoding="utf-8")
        ps1 = (BUNDLE / "update.ps1").read_text(encoding="utf-8")
        self.assertIn('dest="${stem}.backup-${ts}.ipynb"', sh)
        self.assertIn("date -u +%Y%m%dT%H%M%SZ", sh)
        self.assertIn(".backup-$Timestamp.ipynb", ps1)
        self.assertIn("yyyyMMdd'T'HHmmss'Z'", ps1)
        self.assertIn('"$status" == "??"', sh)
        self.assertIn('$status -eq "??"', ps1)
        self.assertIn("fetch origin notebooks", sh)
        self.assertIn("fetch origin notebooks", ps1)
        self.assertIn("clean -fd", sh)
        self.assertIn("clean -fd", ps1)
        self.assertIn("notebooks/*.ipynb", sh)
        self.assertIn("notebooks/*.ipynb", ps1)
        self.assertIn("notebooks/*.backup-*.ipynb", sh)
        self.assertIn("notebooks/*.backup-*.ipynb", ps1)
        self.assertNotIn("*.bak-*", sh)
        self.assertNotIn("*.bak-*", ps1)

        start = sh.index("porcelain_path() {")
        end = sh.index("\nsync_env() {")
        helpers = sh[start:end]
        self.assertIn('dest="${stem}.backup-${ts}.ipynb"', helpers)
        self.assertIn("clean_untracked_keep_env", helpers)
        self.assertIn("is_additive_notebook", helpers)

        ts = "20260901T130000Z"
        env = os.environ.copy()
        env.update(
            {
                "GIT_AUTHOR_NAME": "lisca-test",
                "GIT_AUTHOR_EMAIL": "lisca-test@example.com",
                "GIT_COMMITTER_NAME": "lisca-test",
                "GIT_COMMITTER_EMAIL": "lisca-test@example.com",
            }
        )
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            nb_dir = root / "notebooks"
            nb_dir.mkdir()
            src = nb_dir / "crop.ipynb"
            src.write_text("template-config\n", encoding="utf-8")
            readme = root / "README.md"
            readme.write_text("export-readme\n", encoding="utf-8")
            (root / ".gitignore").write_text(
                "notebooks/*.backup-*.ipynb\n", encoding="utf-8"
            )
            subprocess.run(["git", "init", "-q"], cwd=root, check=True, env=env)
            subprocess.run(
                ["git", "config", "user.email", "lisca-test@example.com"],
                cwd=root,
                check=True,
                env=env,
            )
            subprocess.run(
                ["git", "config", "user.name", "lisca-test"],
                cwd=root,
                check=True,
                env=env,
            )
            subprocess.run(
                ["git", "add", ".gitignore", "README.md", "notebooks/crop.ipynb"],
                cwd=root,
                check=True,
                env=env,
            )
            subprocess.run(
                ["git", "commit", "-qm", "template"],
                cwd=root,
                check=True,
                env=env,
            )
            copy = nb_dir / "crop_exp1.ipynb"
            copy.write_text("experiment-copy\n", encoding="utf-8")
            additive_script = (
                "set -euo pipefail\n"
                f'ROOT="{root}"\n'
                'run_git() { git "$@"; }\n'
                + helpers
                + "if working_tree_is_dirty; then echo DIRTY; else echo CLEAN; fi\n"
                + f'backup_dirty_notebooks "{ts}"\n'
            )
            additive = subprocess.run(
                ["bash", "-c", additive_script],
                check=True,
                env=env,
                capture_output=True,
                text=True,
            )
            self.assertIn("CLEAN", additive.stdout)
            self.assertTrue(copy.is_file())
            self.assertEqual(copy.read_text(encoding="utf-8"), "experiment-copy\n")
            self.assertFalse((nb_dir / f"crop.backup-{ts}.ipynb").exists())
            self.assertFalse((nb_dir / f"crop_exp1.backup-{ts}.ipynb").exists())
            self.assertFalse(Path(f"{src}.bak-{ts}").exists())

            src.write_text("user-config\n", encoding="utf-8")
            readme.write_text("local-readme\n", encoding="utf-8")
            extra = root / "extra.txt"
            extra.write_text("scratch\n", encoding="utf-8")
            script = (
                "set -euo pipefail\n"
                f'ROOT="{root}"\n'
                'run_git() { git "$@"; }\n'
                + helpers
                + "if working_tree_is_dirty; then echo DIRTY; else echo CLEAN; fi\n"
                + f'backup_dirty_notebooks "{ts}"\n'
                + 'run_git -C "$ROOT" reset --hard HEAD\n'
                + "clean_untracked_keep_env\n"
            )
            dirty = subprocess.run(
                ["bash", "-c", script],
                check=True,
                env=env,
                capture_output=True,
                text=True,
            )
            self.assertIn("DIRTY", dirty.stdout)
            bak = nb_dir / f"crop.backup-{ts}.ipynb"
            self.assertTrue(bak.is_file())
            self.assertEqual(bak.name, "crop.backup-20260901T130000Z.ipynb")
            self.assertEqual(bak.suffix, ".ipynb")
            self.assertEqual(bak.parent, src.parent)
            self.assertEqual(bak.read_text(encoding="utf-8"), "user-config\n")
            self.assertTrue(copy.is_file())
            self.assertEqual(copy.read_text(encoding="utf-8"), "experiment-copy\n")
            self.assertFalse((nb_dir / f"crop_exp1.backup-{ts}.ipynb").exists())
            self.assertFalse(Path(f"{src}.bak-{ts}").exists())
            self.assertFalse(Path(f"{readme}.bak-{ts}").exists())
            self.assertFalse((root / f"README.backup-{ts}.ipynb").exists())
            self.assertEqual(src.read_text(encoding="utf-8"), "template-config\n")
            self.assertEqual(readme.read_text(encoding="utf-8"), "export-readme\n")
            self.assertFalse(extra.exists())
            ignored = subprocess.run(
                [
                    "git",
                    "check-ignore",
                    "-q",
                    "notebooks/crop.backup-20260901T130000Z.ipynb",
                ],
                cwd=root,
            )
            self.assertEqual(ignored.returncode, 0)
            template = subprocess.run(
                ["git", "check-ignore", "-q", "notebooks/crop.ipynb"],
                cwd=root,
            )
            self.assertNotEqual(template.returncode, 0)
            copy_ignored = subprocess.run(
                ["git", "check-ignore", "-q", "notebooks/crop_exp1.ipynb"],
                cwd=root,
            )
            self.assertNotEqual(copy_ignored.returncode, 0)
            porcelain = subprocess.run(
                ["git", "status", "--porcelain"],
                cwd=root,
                check=True,
                capture_output=True,
                text=True,
            )
            self.assertEqual(
                porcelain.stdout.strip(), "?? notebooks/crop_exp1.ipynb"
            )

    def test_get_notebooks_always_clones_with_portable_git(self) -> None:
        sh = (REPO / "scripts" / "get-notebooks.sh").read_text(encoding="utf-8")
        ps1 = (REPO / "scripts" / "get-notebooks.ps1").read_text(encoding="utf-8")
        for text in (sh, ps1):
            self.assertIn("clone --branch notebooks --single-branch --depth 1", text)
            self.assertIn(".tools/git", text)
            self.assertIn("keejkrej/lisca/main/scripts/get-notebooks", text)
            self.assertNotIn("api.github.com/repos/keejkrej/lisca/releases", text)
            self.assertNotIn("Airgapped", text)
            self.assertNotIn("Using system git", text)
            self.assertNotIn("command -v git", text)
            self.assertNotIn("Get-Command git", text)
        self.assertIn("ensure_portable_git", sh)
        self.assertIn("baulk/git-minimal", sh)
        self.assertIn("MinGit-2.55.0.5-64-bit.zip", ps1)
        self.assertIn("Install-PortableGit", ps1)
        self.assertIn('$PWD/', sh)
        self.assertIn("lisca-notebooks", sh)
        self.assertIn(".portable-git", sh)
        self.assertIn(".portable-git", ps1)
        self.assertNotIn("LISCA_NOTEBOOKS_DIR", sh)
        self.assertNotIn("LISCA_NOTEBOOKS_DIR", ps1)
        self.assertNotIn(".local/share", sh)
        self.assertNotIn("Library/Application Support", sh)
        self.assertNotIn("mktemp", sh)
        self.assertNotIn("GetTempPath", ps1)

    def test_vendor_readme_explains_sync_not_commit(self) -> None:
        readme = (BUNDLE / "vendor" / "README.md").read_text(encoding="utf-8")
        self.assertIn("sync-notebooks-vendor.sh", readme)
        self.assertIn("Do not commit", readme)
        self.assertIn("PyPI", readme)

    def test_vendor_sync_rewrites_transfection_lisca_git_to_path(self) -> None:
        text = (REPO / "scripts" / "sync-notebooks-vendor.sh").read_text(encoding="utf-8")
        self.assertIn('lisca = { path = "../lisca" }', text)
        self.assertIn("strips any git/GitHub lisca source", text)

    def test_copied_notebooks_keep_config_cells(self) -> None:
        crop = (BUNDLE / "notebooks" / "crop.ipynb").read_text(encoding="utf-8")
        analyze = (BUNDLE / "notebooks" / "analyze.ipynb").read_text(encoding="utf-8")
        results = (BUNDLE / "notebooks" / "results.ipynb").read_text(encoding="utf-8")
        self.assertIn("load_assay_positions", crop)
        self.assertIn("discover_bbox_positions", crop)
        self.assertIn("from lisca.services import crop", crop)
        self.assertIn("TIFF folder", crop)
        self.assertNotIn("SIGNAL_CHANNEL", analyze)
        self.assertIn("segment.run_segment", analyze)
        self.assertIn("variation_radius=2", analyze)
        self.assertIn("gaussian_sigma=1.0", analyze)
        self.assertIn("skip_segment=config.skip_segment", analyze)
        self.assertNotIn("SAMPLES", analyze)
        self.assertNotIn(r'skipSegment\"] = True', analyze)
        self.assertIn("plot_auc", results)
        self.assertIn("plot_fit", results)
        self.assertIn("plot_traces", results)
        self.assertIn("from transfection.services import", results)
        self.assertNotIn("SIGNAL_CHANNEL", results)
        self.assertNotIn("SAMPLES", results)
        self.assertIn("publish_sample_traces_xlsx", results)
        self.assertIn("publish_sample_tables_xlsx", results)
        self.assertIn("without re-running Tables", results)
        nb = json.loads(results)
        code_cells = [
            "".join(cell.get("source", []))
            for cell in nb["cells"]
            if cell.get("cell_type") == "code"
        ]
        self.assertEqual(len(code_cells), 3)
        config, tables, plots = code_cells
        self.assertIn("WORKSPACE", config)
        self.assertIn("load_assay_positions", config)
        self.assertIn("interval_minutes = config.interval_minutes", config)
        self.assertNotIn("SAMPLES", config)
        self.assertNotIn('payload["samples"]', config)
        self.assertNotIn("slideChannel", config)
        self.assertNotIn('payload["interval"]', config)
        self.assertNotIn("maxOnsetMinutes", config)
        self.assertNotIn("analysis.channels", config)
        self.assertNotIn("xlsx", config.lower())
        self.assertIn("publish_sample_traces_xlsx", tables)
        self.assertIn("publish_sample_tables_xlsx", tables)
        self.assertIn('"auc"', tables)
        self.assertIn('"fit"', tables)
        self.assertNotIn(".png", tables)
        self.assertNotIn("plot_traces", tables)
        self.assertIn("plot_traces", plots)
        self.assertIn("plot_auc", plots)
        self.assertIn("plot_fit", plots)
        self.assertNotIn("xlsx", plots.lower())
        self.assertNotIn("publish_sample", plots)

    def test_notebooks_follow_the_lisca_assay(self) -> None:
        crop = (BUNDLE / "notebooks" / "crop.ipynb").read_text(encoding="utf-8")
        analyze = (BUNDLE / "notebooks" / "analyze.ipynb").read_text(encoding="utf-8")
        results = (BUNDLE / "notebooks" / "results.ipynb").read_text(encoding="utf-8")
        readme = (BUNDLE / "README.md").read_text(encoding="utf-8")
        self.assertIn("Align in LiSCA", crop)
        self.assertIn("Otsu", analyze)
        self.assertIn("does not name samples", results)
        self.assertIn("assay.json", readme)
        self.assertIn("Skip segmentation", readme)
        for name, text in (
            ("crop", crop),
            ("analyze", analyze),
            ("results", results),
            ("README", readme),
        ):
            self.assertNotIn("Studio", text, f"Studio in {name}")
            self.assertNotIn("Aligner", text, f"Aligner in {name}")
            self.assertNotIn("Annotator", text, f"Annotator in {name}")


if __name__ == "__main__":
    unittest.main()
