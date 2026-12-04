#!/bin/sh
set -eu

PUBLIC_PORT="${PUBLIC_PORT:-18767}"
FULLSTACK_PORT="${FULLSTACK_PORT:-18867}"
export PUBLIC_PORT FULLSTACK_PORT LISCA_FULLSTACK_PORT

envsubst '${PUBLIC_PORT} ${FULLSTACK_PORT}' \
  < /etc/nginx/templates/default.conf.template \
  > /etc/nginx/conf.d/default.conf

bun /app/apps/server/src/fullstack/main.ts &
bun_pid=$!

cleanup() {
  kill "$bun_pid" 2>/dev/null || true
  wait "$bun_pid" 2>/dev/null || true
}
trap cleanup INT TERM

# The host builds the client bundle before it listens. Do not expose nginx
# until Bun answers, so a first page load never races the bundle.
attempt=0
until bun -e '
  const response = await fetch("http://127.0.0.1:" + process.env.FULLSTACK_PORT + "/assay");
  process.exit(response.ok || response.status === 404 ? 0 : 1);
' >/dev/null 2>&1; do
  attempt=$((attempt + 1))
  if [ "$attempt" -ge 120 ]; then
    echo "LiSCA fullstack host did not answer on 127.0.0.1:${FULLSTACK_PORT}" >&2
    exit 1
  fi
  sleep 0.5
done

exec nginx -g 'daemon off;'
