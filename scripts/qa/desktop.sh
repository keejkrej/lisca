#!/usr/bin/env bash
# "smoke" runs just the synthetic executable-level round trip.
set -euo pipefail
cd "$(dirname "$0")/../.."

private_journey() {
  export LISCA_FIXTURE_ROOT="${LISCA_FIXTURE_ROOT:-$HOME/data/lisca_fixture}"
  # Cargo can return success for a stale filter matching zero tests.
  local test="tests::acquisition::$1" result
  result=$(cargo test --locked -p lisca-rune --lib "$test" -- --ignored --exact --show-output) || {
    printf '%s\n' "$result" >&2
    return 1
  }
  printf '%s\n' "$result"
  grep -Fxq "test $test ... ok" <<< "$result"
}

case "${1:-all}" in
  all)
    cargo test --locked -p lisca-rune
    private_journey new_tiff_folder_through_pdf
    ;;
  nd2) private_journey new_nd2_file_through_align; exit ;;
  smoke) ;;
  *) echo "Usage: $0 [all|smoke|nd2]" >&2; exit 2 ;;
esac
cargo build --locked -p lisca-rune --bin lisca-rune
target=$(cargo metadata --locked --format-version 1 --no-deps | python3 -c 'import json,sys; print(json.load(sys.stdin)["target_directory"])')
exec python3 -B scripts/qa/desktop.py "$target/debug/lisca-rune"
