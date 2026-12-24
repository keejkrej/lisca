#!/usr/bin/env bash
# Build the shipping image. Only disposable copies enter its anonymous volumes.
set -euo pipefail
cd "$(dirname "$0")/../.."
if [[ $# -gt 1 || ($# -eq 1 && $1 != --private) ]]; then
  echo "Usage: $0 [--private]" >&2
  exit 2
fi
if [[ $# -eq 1 ]]; then
  # Contexts can change during a build. Pin all commands (including docker cp)
  # to the same local daemon before preparing any private input.
  if [[ -n ${DOCKER_HOST:-} ]]; then
    echo "Private QA requires an unset DOCKER_HOST and a local Docker context" >&2
    exit 2
  fi
  endpoint=$(docker context inspect --format '{{.Endpoints.docker.Host}}')
  if [[ $endpoint != unix:///* || ! -S ${endpoint#unix://} ]]; then
    echo "Private QA requires a local Docker Unix socket" >&2
    exit 2
  fi
  unset DOCKER_CONTEXT BUILDX_BUILDER
  export DOCKER_HOST="$endpoint"
fi
tmp=$(mktemp -d)
container=
cleanup() {
  local status=$?
  if [[ -n "$container" ]]; then
    if ((status)); then docker logs --tail 40 "$container" >&2 || true; fi
    docker rm -fv "$container" >/dev/null || status=1
  fi
  rm -rf -- "$tmp"
  exit "$status"
}
trap cleanup EXIT
trap 'exit 130' INT TERM
mkdir "$tmp/workspace"
pnpm run fixture:workspace -- --assay transfection --stage aligned --out "$tmp/workspace/public"
if [[ $# -eq 1 ]]; then
  python3 scripts/qa/fixtures.py --prepare "$tmp/workspace/private" --runtime-path /root/workspace/private
fi
docker build --iidfile "$tmp/image" -f docker/Dockerfile .
container=$(docker run --detach --publish 127.0.0.1::18767 "$(cat "$tmp/image")")
port=$(docker port "$container" 18767/tcp)
[[ "$port" = 127.0.0.1:* ]]
python3 scripts/qa/docker.py "$container" "http://$port" "$tmp/workspace"
