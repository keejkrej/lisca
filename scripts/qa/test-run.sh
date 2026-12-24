#!/usr/bin/env bash
# Exercise suite selection and failure reporting without running product checks.
set -euo pipefail
cd "$(dirname "$0")/../.."
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
export XDG_STATE_HOME="$tmp/state" XDG_CONFIG_HOME="$tmp/config"
export LISCA_FIXTURE_ROOT="$tmp/data"
unset LISCA_QA_ND2 LISCA_QA_ND2_REFERENCE
mkdir -p "$tmp/source/docs/agents" "$tmp/source/scripts/qa" "$tmp/bin" "$tmp/data"
cp scripts/qa/{run,report.py} "$tmp/source/scripts/qa/"
cp scripts/qa/workflow.py "$tmp/workflow.py"
cp docs/agents/workflow.md "$tmp/source/docs/agents/"
cat > "$tmp/bin/uv" <<'STUB'
#!/usr/bin/env bash
echo "$@"
case "${!#}" in
  scripts/qa/nd2.py) echo 'QA-ND2-01 PASS'; echo '{"frames":13}' > "$LISCA_QA_ARTIFACTS/nd2.json" ;;
  scripts/qa/czi.py) echo 'QA-CZI-01 PASS'; echo '{"frames":1}' > "$LISCA_QA_ARTIFACTS/czi.json" ;;
esac
STUB
printf '#!/usr/bin/env bash\nexit 0\n' > "$tmp/bin/cargo"
cat > "$tmp/bin/pnpm" <<'STUB'
#!/usr/bin/env bash
if [[ $* == 'run native:build' ]]; then
  echo 'generated' > packages/native/binding.d.ts
fi
STUB
chmod +x "$tmp/bin/"*
export PATH="$tmp/bin:$PATH"
echo 'original' > "$tmp/data/SHA256SUMS"
echo '{}' > "$tmp/data/tiff.json"
cd "$tmp/source"
git init -q
mkdir -p packages/native
binding=packages/native/binding.d.ts
echo 'generated' > "$binding"
echo 'exit 0' > scripts/qa/desktop.sh
echo 'exit 0' > scripts/qa/docker.sh
echo 'print("PASS QA-TEST-01")' > scripts/qa/workflow.py
git add .
git -c user.name=QA -c user.email=qa@localhost commit -qm baseline

if scripts/qa/run invalid; then exit 1; else [[ $? == 2 ]]; fi
state=$XDG_STATE_HOME/lisca-qa
report=$state/latest-smoke/report.json
scripts/qa/run smoke
cp "$report" "$tmp/pass.json"
scripts/qa/run smoke
python3 scripts/qa/report.py compare "$tmp/pass.json" "$report"
# Two reports without an archive fingerprint must never compare as identical.
mv "$tmp/data/SHA256SUMS" "$tmp/checksums"
scripts/qa/run smoke
if python3 scripts/qa/report.py compare "$report" "$report"; then exit 1; fi
mv "$tmp/checksums" "$tmp/data/SHA256SUMS"
echo '{"baseline":"changed"}' > "$tmp/data/tiff.json"
scripts/qa/run smoke
if python3 scripts/qa/report.py compare "$tmp/pass.json" "$report"; then exit 1; fi
scripts/qa/run full
python3 - "$state" <<'PY'
import json
import sys
from pathlib import Path
for suite in ("smoke", "full"):
    folder = Path(sys.argv[1]) / f"latest-{suite}"
    data = json.loads((folder / "report.json").read_text())
    if data["suite"] != suite or data["status"] != "pass":
        raise SystemExit(f"Wrong suite or status for {suite}")
    full = suite == "full"
    if ("--full" in (folder / "fixtures.log").read_text().split()) != full:
        raise SystemExit(f"Wrong fixture selection for {suite}")
    expected = {"fixtures", "desktop", "docker", "workflow"}
    if full:
        expected.update(("format", "build", "native-build", "bindings", "native-smoke", "fullstack", "checks", "rust"))
    if set(data["stages"]) != expected:
        raise SystemExit(f"Wrong stages for {suite}")
PY

# The real native build replaces this file. Keep staged and unstaged edits.
for kind in unstaged staged; do
  echo "$kind" > "$binding"
  if [[ $kind == staged ]]; then git add "$binding"; fi
  if scripts/qa/run full; then exit 1; else [[ $? == 1 ]]; fi
  grep -q 'Refusing to overwrite local changes' "$state/latest-full/native-build.log"
  grep -qx "$kind" "$binding"
done

# A local change must affect the result without a commit or a remote.
echo 'exit 17' > scripts/qa/desktop.sh
if scripts/qa/run smoke; then exit 1; else [[ $? == 1 ]]; fi
python3 - "$report" <<'PY'
import json
import sys
from pathlib import Path
data = json.loads(Path(sys.argv[1]).read_text())
if not (data["source"]["dirty"] and data["status"] == "fail"
        and data["stages"]["desktop"]["exit"] == 17
        and data["stages"]["docker"]["status"] == "pass"
        and data["scenarios"] == {"QA-TEST-01": "pass"}):
    raise SystemExit("Local failure or subsequent stage not reported correctly")
PY
if python3 scripts/qa/report.py compare "$tmp/pass.json" "$report"; then exit 1; fi
# Use the actual workflow verifier for the isolated file-format suites.
cp "$tmp/workflow.py" scripts/qa/workflow.py
echo '[[ $1 == nd2 ]] && echo "QA-ND2-02 PASS"' > scripts/qa/desktop.sh
echo 'exit 1' > scripts/qa/docker.sh
echo '{"source":"/a.nd2","reference":"/refs","baseline":"fit-A"}' > "$tmp/data/nd2.json"
scripts/qa/run nd2
scripts/qa/run czi
python3 - "$state" <<'PY'
import json
import sys
from pathlib import Path
for suite, expected, frames in [
    ("nd2", {"QA-ND2-01", "QA-ND2-02"}, 13),
    ("czi", {"QA-CZI-01"}, 1),
]:
    data = json.loads((Path(sys.argv[1]) / f"latest-{suite}" / "report.json").read_text())
    if data["scenarios"] != dict.fromkeys(expected, "pass") or data["measurements"]["frames"] != frames:
        raise SystemExit(f"Wrong acquisition evidence for {suite}")
PY
# Path overrides must change identity without bypassing the fit baseline.
nd2_report=$state/latest-nd2/report.json
cp "$nd2_report" "$tmp/nd2.json"
for override in LISCA_QA_ND2=/b.nd2 LISCA_QA_ND2_REFERENCE=/other; do
  env "$override" scripts/qa/run nd2
  if python3 scripts/qa/report.py compare "$tmp/nd2.json" "$nd2_report"; then exit 1; fi
done
echo '{"source":"/a.nd2","reference":"/refs","baseline":"fit-B"}' > "$tmp/data/nd2.json"
scripts/qa/run nd2
if python3 scripts/qa/report.py compare "$tmp/nd2.json" "$nd2_report"; then exit 1; fi
# Even a successful desktop exit must fail without the matching ND2 evidence.
echo 'exit 0' > scripts/qa/desktop.sh
if scripts/qa/run nd2; then exit 1; else [[ $? == 1 ]]; fi
grep -q 'FAIL QA-ND2-02' "$state/latest-nd2/workflow.log"
echo 'QA runner self-test passed'
