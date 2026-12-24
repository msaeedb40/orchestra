#!/usr/bin/env bash
set -euo pipefail

LISTEN_ADDR="${ORCHESTRA_OBSERVE_LISTEN_ADDR:-0.0.0.0:9102}"
TLS_ENABLED="${ORCHESTRA_OBSERVE_TLS_ENABLED:-true}"
TLS_CERT="${ORCHESTRA_TLS_CERT:-/etc/orchestra/tls/tls.crt}"
TLS_KEY="${ORCHESTRA_TLS_KEY:-/etc/orchestra/tls/tls.key}"
BACKEND_ADDR="${ORCHESTRA_OBSERVE_BACKEND_ADDR:-127.0.0.1:9103}"


if [[ "${TLS_ENABLED}" != "true" ]]; then
  exec /usr/local/bin/orchestra-observe
fi

# Generate a self-signed certificate if none are mounted.
if [[ ! -f "${TLS_CERT}" || ! -f "${TLS_KEY}" ]]; then
  mkdir -p "$(dirname "${TLS_CERT}")" "$(dirname "${TLS_KEY}")"
  openssl req -x509 -nodes -newkey rsa:4096 -days 365 \
    -keyout "${TLS_KEY}" \
    -out "${TLS_CERT}" \
    -subj "/CN=orchestra-observe" \
    -addext "subjectAltName=DNS:localhost,DNS:orchestra-observe,DNS:orchestra-backend,DNS:prometheus,DNS:alertmanager,DNS:observe.orchestra.local,IP:127.0.0.1"
  chmod 600 "${TLS_KEY}"
fi

TLS_PORT="${LISTEN_ADDR##*:}"
BACKEND_HOST="${BACKEND_ADDR%:*}"
BACKEND_PORT="${BACKEND_ADDR##*:}"

# Run both processes without `exec` so traps clean up both on SIGTERM/SIGINT
# and the container exits if either process crashes.
ORCHESTRA_OBSERVE_LISTEN_ADDR="${BACKEND_ADDR}" /usr/local/bin/orchestra-observe &
OBSERVE_PID=$!

socat \
  "OPENSSL-LISTEN:${TLS_PORT},bind=0.0.0.0,reuseaddr,fork,cert=${TLS_CERT},key=${TLS_KEY},verify=0" \
  "TCP:${BACKEND_HOST}:${BACKEND_PORT}" &
SOCAT_PID=$!

cleanup() {
  kill "${SOCAT_PID}" "${OBSERVE_PID}" 2>/dev/null || true
  wait "${SOCAT_PID}" "${OBSERVE_PID}" 2>/dev/null || true
}
trap cleanup EXIT INT TERM

wait -n "${OBSERVE_PID}" "${SOCAT_PID}"
