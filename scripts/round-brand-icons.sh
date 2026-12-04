#!/usr/bin/env bash
# Wrapper. App icons are generated from the LiSCA SVG.
set -euo pipefail
exec "$(cd "$(dirname "$0")" && pwd)/generate-app-icons.sh"
