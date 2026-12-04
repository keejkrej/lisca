#!/bin/sh
set -eu

PUBLIC_PORT="${PUBLIC_PORT:-18767}"
export PUBLIC_PORT

envsubst '${PUBLIC_PORT} ${PORT}' < /etc/nginx/templates/default.conf.template > /etc/nginx/conf.d/default.conf

/usr/local/bin/lisca-server &
server_pid=$!

cleanup() {
  kill "$server_pid" 2>/dev/null || true
  wait "$server_pid" 2>/dev/null || true
}

trap cleanup INT TERM

exec nginx -g 'daemon off;'
