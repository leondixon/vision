#!/usr/bin/env bash
# ==============================================================================
# Clankers Shared GCP VM Startup Script (Ubuntu 22.04 / 24.04)
# ==============================================================================
# Bootstraps a single shared Ubuntu GCP VM running clankers_computer_agent.py
# as a systemd service on port 8787 with idle auto-sleep (default 30 mins).
#
# Usage with gcloud:
#   gcloud compute instances create clankers-cloud-vm \
#     --zone=us-central1-a \
#     --machine-type=e2-standard-2 \
#     --image-family=ubuntu-2404-lts-amd64 \
#     --image-project=ubuntu-os-cloud \
#     --tags=clankers-agent \
#     --metadata=clankers-token=<TOKEN>,clankers-auto-sleep-mins=30 \
#     --metadata-from-file=startup-script=scripts/gcp_vm_startup.sh
# ==============================================================================
set -euo pipefail

read_metadata() {
  local key="$1"
  local default_val="${2:-}"
  local val=""
  val=$(curl -fsS --max-time 2 -H "Metadata-Flavor: Google" \
    "http://metadata.google.internal/computeMetadata/v1/instance/attributes/${key}" 2>/dev/null || true)
  if [[ -n "$val" ]]; then
    printf '%s' "$val"
  else
    printf '%s' "$default_val"
  fi
}

AGENT_TOKEN="${CLANKERS_AGENT_TOKEN:-$(read_metadata "clankers-token" "")}"
AGENT_PORT="${CLANKERS_AGENT_PORT:-$(read_metadata "clankers-port" "8787")}"
AUTO_SLEEP_MINS="${CLANKERS_AUTO_SLEEP_MINS:-$(read_metadata "clankers-auto-sleep-mins" "30")}"
INSTALL_PLAYWRIGHT="${CLANKERS_INSTALL_PLAYWRIGHT:-$(read_metadata "clankers-install-playwright" "0")}"
WORKSPACE_ROOT="/var/lib/clankers/workspaces"
INSTALL_DIR="/opt/clankers"

if [[ -z "$AGENT_TOKEN" ]]; then
  if [[ -f "${INSTALL_DIR}/agent.token" ]]; then
    AGENT_TOKEN="$(cat "${INSTALL_DIR}/agent.token")"
  else
    AGENT_TOKEN="$(python3 -c 'import secrets; print(secrets.token_urlsafe(24))' 2>/dev/null || openssl rand -hex 24)"
  fi
fi

export DEBIAN_FRONTEND=noninteractive
apt-get update -y
apt-get install -y --no-install-recommends python3 python3-pip python3-venv curl git ca-certificates

if [[ "$INSTALL_PLAYWRIGHT" == "1" ]]; then
  echo "[clankers-startup] Installing Playwright + Chromium..."
  python3 -m pip install --break-system-packages playwright || python3 -m pip install playwright || true
  python3 -m playwright install --with-deps chromium || true
fi

mkdir -p "$INSTALL_DIR" "$WORKSPACE_ROOT"
printf '%s' "$AGENT_TOKEN" > "${INSTALL_DIR}/agent.token"
chmod 600 "${INSTALL_DIR}/agent.token"

cat <<'PYEOF' > "${INSTALL_DIR}/clankers_computer_agent.py"
#!/usr/bin/env python3
from __future__ import annotations

import argparse
import hmac
import importlib.util
import json
import os
import platform
import re
import secrets
import shutil
import socket
import subprocess
import sys
import threading
import time
from http import HTTPStatus
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from typing import Any, Dict, List, Optional, Tuple
from urllib.parse import parse_qs, urlparse

MAX_OUTPUT_BYTES = 32 * 1024
MAX_READ_FILE_BYTES = 128 * 1024
MAX_FILE_ENTRIES = 150
MAX_LIST_DEPTH = 2
DEFAULT_TIMEOUT_SECS = 120
MAX_TIMEOUT_SECS = 1800
SKIP_NAMES = {".git", "node_modules", "target", ".DS_Store", ".svelte-kit", "dist"}
BOT_ID_RE = re.compile(r"^[A-Za-z0-9._-]{1,128}$")


def detect_playwright() -> bool:
    try:
        if importlib.util.find_spec("playwright") is not None:
            return True
    except Exception:
        pass
    return shutil.which("playwright") is not None


def truncate_bytes(data: bytes, limit: int = MAX_OUTPUT_BYTES) -> str:
    if len(data) <= limit:
        return data.decode("utf-8", errors="replace")
    head_len = (limit * 3) // 8
    tail_len = limit - head_len
    omitted = len(data) - head_len - tail_len
    head = data[:head_len].decode("utf-8", errors="replace")
    tail = data[-tail_len:].decode("utf-8", errors="replace") if tail_len > 0 else ""
    return f"{head}\n... [{omitted} bytes omitted from middle] ...\n{tail}"


def validate_bot_id(raw: Optional[str]) -> str:
    bot_id = (raw or "").strip()
    if not bot_id or bot_id in {".", ".."} or not BOT_ID_RE.match(bot_id):
        raise ValueError("Invalid bot_id")
    return bot_id


def ensure_bot_workspace(root: Path, bot_id: str) -> Path:
    safe_id = validate_bot_id(bot_id)
    root_resolved = root.resolve()
    root_resolved.mkdir(parents=True, exist_ok=True)
    ws = (root_resolved / safe_id).resolve()
    ws.relative_to(root_resolved)
    ws.mkdir(parents=True, exist_ok=True)
    return ws


def collect_workspace_entries(root: Path, current: Path, depth: int, entries: List[Dict[str, Any]]) -> None:
    if depth > MAX_LIST_DEPTH or len(entries) >= MAX_FILE_ENTRIES:
        return
    try:
        raw_items = list(current.iterdir())
    except OSError:
        return
    level_entries: List[Tuple[Dict[str, Any], Path]] = []
    for item in raw_items:
        if item.name in SKIP_NAMES:
            continue
        try:
            if item.is_symlink():
                continue
            stat = item.stat()
        except OSError:
            continue
        is_dir = item.is_dir()
        rel_name = item.relative_to(root).as_posix()
        level_entries.append(
            ({"name": rel_name, "path": rel_name, "is_dir": is_dir, "size": 0 if is_dir else int(stat.st_size)}, item)
        )
    level_entries.sort(key=lambda pair: (not pair[0]["is_dir"], pair[0]["name"].lower(), pair[0]["name"]))
    for entry, path in level_entries:
        if len(entries) >= MAX_FILE_ENTRIES:
            break
        entries.append(entry)
        if entry["is_dir"] and depth < MAX_LIST_DEPTH and len(entries) < MAX_FILE_ENTRIES:
            collect_workspace_entries(root, path, depth + 1, entries)


def read_workspace_file(ws: Path, rel_path: str) -> Tuple[str, str, bool]:
    rel_trimmed = (rel_path or "").strip()
    if not rel_trimmed or rel_trimmed.startswith(("/", "~", "\\")):
        raise ValueError("Only relative paths inside workspace are allowed")
    rel = Path(rel_trimmed)
    if rel.is_absolute() or ".." in rel.parts:
        raise ValueError("Path traversal outside workspace is not allowed")
    ws_resolved = ws.resolve()
    candidate = (ws_resolved / rel).resolve()
    try:
        canonical_rel = candidate.relative_to(ws_resolved).as_posix()
    except ValueError as exc:
        raise PermissionError("Resolved path escapes workspace directory") from exc
    if not candidate.exists():
        raise FileNotFoundError(f"File not found: {rel_trimmed}")
    if not candidate.is_file():
        raise ValueError(f"Path is not a regular file: {rel_trimmed}")
    with candidate.open("rb") as fh:
        data = fh.read(MAX_READ_FILE_BYTES + 1)
    truncated = len(data) > MAX_READ_FILE_BYTES
    if truncated:
        data = data[:MAX_READ_FILE_BYTES]
    return canonical_rel, data.decode("utf-8", errors="replace"), truncated


class AgentState:
    def __init__(self, root: Path, token: str, auto_sleep_mins: int, sleep_cmd: str) -> None:
        self.root = root.expanduser().resolve()
        self.root.mkdir(parents=True, exist_ok=True)
        self.token = token
        self.auto_sleep_mins = max(0, int(auto_sleep_mins))
        self.sleep_cmd = sleep_cmd
        self.started_at = time.monotonic()
        self._lock = threading.Lock()
        self._last_activity = self.started_at
        self._active_execs = 0
        self.playwright_available = detect_playwright()
        self.host = socket.gethostname()
        self.platform_name = f"{platform.system()} {platform.machine()}"

    def touch(self) -> None:
        with self._lock:
            self._last_activity = time.monotonic()

    def begin_exec(self) -> None:
        with self._lock:
            self._active_execs += 1
            self._last_activity = time.monotonic()

    def end_exec(self) -> None:
        with self._lock:
            self._active_execs = max(0, self._active_execs - 1)
            self._last_activity = time.monotonic()

    def uptime_secs(self) -> int:
        return int(max(0.0, time.monotonic() - self.started_at))

    def idle_secs(self) -> int:
        with self._lock:
            if self._active_execs > 0:
                return 0
            return int(max(0.0, time.monotonic() - self._last_activity))

    def should_sleep(self) -> bool:
        if self.auto_sleep_mins <= 0:
            return False
        with self._lock:
            return self._active_execs == 0 and (time.monotonic() - self._last_activity) >= (self.auto_sleep_mins * 60)

    def check_token(self, auth_header: Optional[str]) -> bool:
        if not auth_header:
            return False
        parts = auth_header.split(None, 1)
        return len(parts) == 2 and parts[0].lower() == "bearer" and hmac.compare_digest(parts[1].strip(), self.token)


def make_handler(state: AgentState):
    class Handler(BaseHTTPRequestHandler):
        protocol_version = "HTTP/1.1"

        def _send_json(self, status: int, payload: Dict[str, Any]) -> None:
            body = json.dumps(payload).encode("utf-8")
            self.send_response(status)
            self.send_header("Content-Type", "application/json; charset=utf-8")
            self.send_header("Content-Length", str(len(body)))
            self.send_header("Cache-Control", "no-store")
            self.end_headers()
            self.wfile.write(body)

        def _require_auth(self) -> bool:
            if not state.check_token(self.headers.get("Authorization")):
                self._send_json(HTTPStatus.UNAUTHORIZED, {"error": "Unauthorized"})
                return False
            return True

        def do_GET(self) -> None:
            parsed = urlparse(self.path)
            path = parsed.path.rstrip("/") or "/"
            qs = parse_qs(parsed.query)
            if path == "/health":
                self._send_json(
                    HTTPStatus.OK,
                    {
                        "ok": True,
                        "host": state.host,
                        "platform": state.platform_name,
                        "uptime_secs": state.uptime_secs(),
                        "idle_secs": state.idle_secs(),
                        "playwright_available": state.playwright_available,
                        "auto_sleep_mins": state.auto_sleep_mins,
                    },
                )
                return
            if not self._require_auth():
                return
            if path == "/files":
                bot_id = (qs.get("bot_id") or [""])[0]
                try:
                    ws = ensure_bot_workspace(state.root, bot_id)
                except ValueError as exc:
                    self._send_json(HTTPStatus.BAD_REQUEST, {"error": str(exc)})
                    return
                state.touch()
                entries: List[Dict[str, Any]] = []
                collect_workspace_entries(ws, ws, 1, entries)
                self._send_json(HTTPStatus.OK, {"bot_id": bot_id, "working_dir": str(ws), "files": entries[:MAX_FILE_ENTRIES]})
                return
            if path == "/file":
                bot_id = (qs.get("bot_id") or [""])[0]
                rel_path = (qs.get("path") or [""])[0]
                try:
                    ws = ensure_bot_workspace(state.root, bot_id)
                    canonical_rel, content, truncated = read_workspace_file(ws, rel_path)
                except FileNotFoundError as exc:
                    self._send_json(HTTPStatus.NOT_FOUND, {"error": str(exc)})
                    return
                except PermissionError as exc:
                    self._send_json(HTTPStatus.FORBIDDEN, {"error": str(exc)})
                    return
                except ValueError as exc:
                    self._send_json(HTTPStatus.BAD_REQUEST, {"error": str(exc)})
                    return
                state.touch()
                self._send_json(HTTPStatus.OK, {"path": canonical_rel, "content": content, "truncated": truncated})
                return
            self._send_json(HTTPStatus.NOT_FOUND, {"error": "Not found"})

        def do_POST(self) -> None:
            parsed = urlparse(self.path)
            if not self._require_auth():
                return
            if (parsed.path.rstrip("/") or "/") != "/exec":
                self._send_json(HTTPStatus.NOT_FOUND, {"error": "Not found"})
                return
            try:
                body = json.loads(self.rfile.read(int(self.headers.get("Content-Length", "0"))).decode("utf-8"))
            except Exception as exc:
                self._send_json(HTTPStatus.BAD_REQUEST, {"error": f"Invalid JSON: {exc}"})
                return
            bot_id = str(body.get("bot_id") or "").strip()
            command = str(body.get("command") or "").strip()
            if not command:
                self._send_json(HTTPStatus.BAD_REQUEST, {"error": "Command cannot be empty"})
                return
            timeout_secs = max(1, min(MAX_TIMEOUT_SECS, int(body.get("timeout_secs") or DEFAULT_TIMEOUT_SECS)))
            try:
                ws = ensure_bot_workspace(state.root, bot_id)
            except ValueError as exc:
                self._send_json(HTTPStatus.BAD_REQUEST, {"error": str(exc)})
                return
            state.begin_exec()
            try:
                proc = subprocess.run(["/bin/sh", "-c", command], cwd=str(ws), stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=timeout_secs)
                self._send_json(
                    HTTPStatus.OK,
                    {
                        "ok": proc.returncode == 0,
                        "exit_code": proc.returncode,
                        "stdout": truncate_bytes(proc.stdout),
                        "stderr": truncate_bytes(proc.stderr),
                        "working_dir": str(ws),
                    },
                )
            except subprocess.TimeoutExpired as exc:
                out = exc.stdout if isinstance(exc.stdout, bytes) else (exc.stdout or "").encode("utf-8")
                err = exc.stderr if isinstance(exc.stderr, bytes) else (exc.stderr or "").encode("utf-8")
                stderr_text = truncate_bytes(err)
                msg = f"Command timed out after {timeout_secs} seconds"
                self._send_json(
                    HTTPStatus.OK,
                    {"ok": False, "exit_code": None, "stdout": truncate_bytes(out), "stderr": f"{stderr_text}\n{msg}".strip(), "working_dir": str(ws)},
                )
            finally:
                state.end_exec()

    return Handler


def main() -> None:
    p = argparse.ArgumentParser()
    p.add_argument("--host", default="0.0.0.0")
    p.add_argument("--port", type=int, default=8787)
    p.add_argument("--token", default=os.environ.get("CLANKERS_AGENT_TOKEN", ""))
    p.add_argument("--root", default="/var/lib/clankers/workspaces")
    p.add_argument("--auto-sleep-mins", type=int, default=30)
    p.add_argument("--sleep-cmd", default="sudo poweroff")
    args = p.parse_args()
    token = args.token.strip() or secrets.token_urlsafe(24)
    state = AgentState(Path(args.root), token, args.auto_sleep_mins, args.sleep_cmd)
    server = ThreadingHTTPServer((args.host, args.port), make_handler(state))
    stop_event = threading.Event()
    if state.auto_sleep_mins > 0:
        def _watch() -> None:
            while not stop_event.wait(15.0):
                if state.should_sleep():
                    subprocess.run(["/bin/sh", "-c", state.sleep_cmd], check=False)
                    return
        threading.Thread(target=_watch, daemon=True).start()
    try:
        server.serve_forever()
    finally:
        stop_event.set()
        server.server_close()


if __name__ == "__main__":
    main()
PYEOF

chmod +x "${INSTALL_DIR}/clankers_computer_agent.py"

cat <<EOF > /etc/systemd/system/clankers-computer-agent.service
[Unit]
Description=Clankers Unified Remote Computer Agent
After=network-online.target
Wants=network-online.target

[Service]
Type=simple
Environment="CLANKERS_AGENT_TOKEN=${AGENT_TOKEN}"
ExecStart=/usr/bin/python3 ${INSTALL_DIR}/clankers_computer_agent.py --host 0.0.0.0 --port ${AGENT_PORT} --root ${WORKSPACE_ROOT} --auto-sleep-mins ${AUTO_SLEEP_MINS} --sleep-cmd "sudo poweroff"
Restart=on-failure
RestartSec=3

[Install]
WantedBy=multi-user.target
EOF

systemctl daemon-reload
systemctl enable clankers-computer-agent.service
systemctl restart clankers-computer-agent.service

echo "[clankers-startup] Clankers remote computer agent started on port ${AGENT_PORT} (auto-sleep: ${AUTO_SLEEP_MINS}m)."
