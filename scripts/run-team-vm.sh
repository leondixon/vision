#!/usr/bin/env bash
# Run clankers-backend as an always-on Personal AI Team "Cloud Brain" over Tailscale.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"

# Bind to Tailscale IP automatically if available, otherwise 0.0.0.0.
if [[ -z "${CLANKERS_BIND:-}" ]]; then
  if command -v tailscale >/dev/null 2>&1; then
    TS_IP="$(tailscale ip -4 2>/dev/null | head -n 1 || true)"
    if [[ -n "${TS_IP}" ]]; then
      export CLANKERS_BIND="${TS_IP}"
    else
      export CLANKERS_BIND="0.0.0.0"
    fi
  else
    export CLANKERS_BIND="0.0.0.0"
  fi
fi

export CLANKERS_PORT="${CLANKERS_PORT:-47821}"
export CLANKERS_DATA_DIR="${CLANKERS_DATA_DIR:-${HOME}/.local/share/clankers-team-vm}"
export CLANKERS_ALLOW_REMOTE_ORIGINS="${CLANKERS_ALLOW_REMOTE_ORIGINS:-1}"

TOKEN_SOURCE=""
if [[ -z "${CLANKERS_AUTH_TOKEN:-}" ]]; then
  TOKEN_FILE="${CLANKERS_DATA_DIR}/auth_token"
  mkdir -p "${CLANKERS_DATA_DIR}"
  if [[ -f "${TOKEN_FILE}" ]]; then
    CLANKERS_AUTH_TOKEN="$(tr -d '\r\n' < "${TOKEN_FILE}")"
  else
    CLANKERS_AUTH_TOKEN="$(openssl rand -hex 24 2>/dev/null || head -c 24 /dev/urandom | od -An -tx1 | tr -d ' \n')"
    printf '%s\n' "${CLANKERS_AUTH_TOKEN}" > "${TOKEN_FILE}"
    chmod 600 "${TOKEN_FILE}"
  fi
  export CLANKERS_AUTH_TOKEN
  TOKEN_SOURCE="file: ${TOKEN_FILE} (run: cat \"${TOKEN_FILE}\")"
else
  TOKEN_SOURCE="configured via CLANKERS_AUTH_TOKEN"
fi

BIN="${CLANKERS_BACKEND_BIN:-${REPO_ROOT}/backend/target/release/clankers-backend}"
if [[ ! -x "${BIN}" ]]; then
  echo "[clankers-team-vm] Building release binary..."
  (cd "${REPO_ROOT}/backend" && cargo build --release --bin clankers-backend)
fi

echo "================================================================"
echo " Clankers Personal AI Team — Cloud Brain VM"
echo "----------------------------------------------------------------"
echo " Bind address : http://${CLANKERS_BIND}:${CLANKERS_PORT}"
echo " Data dir     : ${CLANKERS_DATA_DIR}"
echo " Auth token   : ${TOKEN_SOURCE}"
echo " Linear key   : $([[ -n "${LINEAR_API_KEY:-}" ]] && echo "configured" || echo "not set (optional)")"
echo " LLM key      : $([[ -n "${GEMINI_API_KEY:-}" ]] && echo "Gemini" || ([[ -n "${ANTHROPIC_API_KEY:-}" ]] && echo "Anthropic" || echo "deterministic fallback"))"
echo "================================================================"

exec "${BIN}"
