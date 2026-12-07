#!/usr/bin/env python3
"""
Clankers Unified Remote Computer Agent
======================================
Zero-external-dependency Python 3 HTTP daemon that runs identically on either:
  - A shared GCP Ubuntu VM (with optional idle auto-sleep via --auto-sleep-mins 30 --sleep-cmd "sudo poweroff")
  - The user's home MacBook over LAN or Tailscale (with --auto-sleep-mins 0)

Endpoints:
  GET  /health                     (unauthenticated)
  GET  /files?bot_id=<id>          (Authorization: Bearer <token>)
  GET  /file?bot_id=<id>&path=<p>  (Authorization: Bearer <token>)
  POST /exec                       (Authorization: Bearer <token>)
"""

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
        raise ValueError("Invalid bot_id: must match [A-Za-z0-9._-] and not be '.' or '..'")
    return bot_id


def ensure_bot_workspace(root: Path, bot_id: str) -> Path:
    safe_id = validate_bot_id(bot_id)
    root_resolved = root.resolve()
    root_resolved.mkdir(parents=True, exist_ok=True)
    ws = (root_resolved / safe_id).resolve()
    try:
        ws.relative_to(root_resolved)
    except ValueError as exc:
        raise ValueError("Workspace escapes root directory") from exc
    ws.mkdir(parents=True, exist_ok=True)
    return ws


def collect_workspace_entries(
    root: Path, current: Path, depth: int, entries: List[Dict[str, Any]]
) -> None:
    if depth > MAX_LIST_DEPTH or len(entries) >= MAX_FILE_ENTRIES:
        return

    try:
        raw_items = list(current.iterdir())
    except OSError:
        return

    level_entries: List[Tuple[Dict[str, Any], Path]] = []
    for item in raw_items:
        name = item.name
        if name in SKIP_NAMES:
            continue
        try:
            if item.is_symlink():
                continue
            stat = item.stat()
        except OSError:
            continue
        is_dir = item.is_dir()
        size = 0 if is_dir else int(stat.st_size)
        try:
            rel_name = item.relative_to(root).as_posix()
        except ValueError:
            rel_name = name
        level_entries.append(
            (
                {
                    "name": rel_name,
                    "path": rel_name,
                    "is_dir": is_dir,
                    "size": size,
                },
                item,
            )
        )

    level_entries.sort(key=lambda pair: (not pair[0]["is_dir"], pair[0]["name"].lower(), pair[0]["name"]))

    for entry, path in level_entries:
        if len(entries) >= MAX_FILE_ENTRIES:
            break
        entries.append(entry)
        if entry["is_dir"] and depth < MAX_LIST_DEPTH and len(entries) < MAX_FILE_ENTRIES:
            collect_workspace_entries(root, path, depth + 1, entries)


def list_workspace_files(ws: Path) -> List[Dict[str, Any]]:
    if not ws.is_dir():
        return []
    entries: List[Dict[str, Any]] = []
    collect_workspace_entries(ws, ws, 1, entries)
    return entries[:MAX_FILE_ENTRIES]


def read_workspace_file(ws: Path, rel_path: str) -> Tuple[str, str, bool]:
    rel_trimmed = (rel_path or "").strip()
    if not rel_trimmed:
        raise ValueError("File path cannot be empty")
    if rel_trimmed.startswith(("/", "~", "\\")):
        raise ValueError("Only relative paths inside the bot workspace are allowed")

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
            if self._active_execs > 0:
                return False
            return (time.monotonic() - self._last_activity) >= (self.auto_sleep_mins * 60)

    def check_token(self, auth_header: Optional[str]) -> bool:
        if not auth_header:
            return False
        parts = auth_header.split(None, 1)
        if len(parts) != 2 or parts[0].lower() != "bearer":
            return False
        return hmac.compare_digest(parts[1].strip(), self.token)


def make_handler(state: AgentState):
    class ClankersAgentHandler(BaseHTTPRequestHandler):
        protocol_version = "HTTP/1.1"

        def log_message(self, fmt: str, *args: Any) -> None:
            sys.stderr.write(f"[clankers-agent] {self.address_string()} - {fmt % args}\n")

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
                entries = list_workspace_files(ws)
                self._send_json(
                    HTTPStatus.OK,
                    {
                        "bot_id": bot_id,
                        "working_dir": str(ws),
                        "files": entries,
                    },
                )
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
                except OSError as exc:
                    self._send_json(HTTPStatus.INTERNAL_SERVER_ERROR, {"error": str(exc)})
                    return
                state.touch()
                self._send_json(
                    HTTPStatus.OK,
                    {
                        "path": canonical_rel,
                        "content": content,
                        "truncated": truncated,
                    },
                )
                return

            self._send_json(HTTPStatus.NOT_FOUND, {"error": "Not found"})

        def do_POST(self) -> None:
            parsed = urlparse(self.path)
            path = parsed.path.rstrip("/") or "/"

            if not self._require_auth():
                return

            if path != "/exec":
                self._send_json(HTTPStatus.NOT_FOUND, {"error": "Not found"})
                return

            try:
                content_len = int(self.headers.get("Content-Length", "0"))
            except ValueError:
                self._send_json(HTTPStatus.BAD_REQUEST, {"error": "Invalid Content-Length"})
                return
            if content_len <= 0 or content_len > 1024 * 1024:
                self._send_json(HTTPStatus.BAD_REQUEST, {"error": "Request body must be between 1B and 1MB"})
                return

            try:
                raw = self.rfile.read(content_len)
                body = json.loads(raw.decode("utf-8"))
            except Exception as exc:
                self._send_json(HTTPStatus.BAD_REQUEST, {"error": f"Invalid JSON: {exc}"})
                return

            if not isinstance(body, dict):
                self._send_json(HTTPStatus.BAD_REQUEST, {"error": "JSON body must be an object"})
                return

            bot_id = str(body.get("bot_id") or "").strip()
            command = str(body.get("command") or "").strip()
            if not command:
                self._send_json(HTTPStatus.BAD_REQUEST, {"error": "Command cannot be empty"})
                return

            raw_timeout = body.get("timeout_secs", DEFAULT_TIMEOUT_SECS)
            try:
                timeout_secs = int(raw_timeout)
            except (TypeError, ValueError):
                timeout_secs = DEFAULT_TIMEOUT_SECS
            timeout_secs = max(1, min(MAX_TIMEOUT_SECS, timeout_secs))

            try:
                ws = ensure_bot_workspace(state.root, bot_id)
            except ValueError as exc:
                self._send_json(HTTPStatus.BAD_REQUEST, {"error": str(exc)})
                return

            state.begin_exec()
            try:
                proc = subprocess.run(
                    ["/bin/sh", "-c", command],
                    cwd=str(ws),
                    stdout=subprocess.PIPE,
                    stderr=subprocess.PIPE,
                    timeout=timeout_secs,
                )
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
                timeout_msg = f"Command timed out after {timeout_secs} seconds"
                if stderr_text:
                    stderr_text = f"{stderr_text}\n{timeout_msg}"
                else:
                    stderr_text = timeout_msg
                self._send_json(
                    HTTPStatus.OK,
                    {
                        "ok": False,
                        "exit_code": None,
                        "stdout": truncate_bytes(out),
                        "stderr": stderr_text,
                        "working_dir": str(ws),
                    },
                )
            except OSError as exc:
                self._send_json(
                    HTTPStatus.INTERNAL_SERVER_ERROR,
                    {"error": f"Failed to execute command: {exc}"},
                )
            finally:
                state.end_exec()

    return ClankersAgentHandler


def start_idle_watchdog(state: AgentState, stop_event: threading.Event) -> Optional[threading.Thread]:
    if state.auto_sleep_mins <= 0:
        return None

    def _watch() -> None:
        while not stop_event.wait(15.0):
            if state.should_sleep():
                sys.stderr.write(
                    f"[clankers-agent] Idle for >= {state.auto_sleep_mins}m; running sleep command: {state.sleep_cmd}\n"
                )
                sys.stderr.flush()
                try:
                    subprocess.run(["/bin/sh", "-c", state.sleep_cmd], check=False)
                except Exception as exc:
                    sys.stderr.write(f"[clankers-agent] Sleep command failed: {exc}\n")
                return

    thread = threading.Thread(target=_watch, name="idle-watchdog", daemon=True)
    thread.start()
    return thread


def parse_args(argv: Optional[List[str]] = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(description="Clankers Unified Remote Computer Agent")
    parser.add_argument("--host", default=os.environ.get("CLANKERS_AGENT_HOST", "0.0.0.0"))
    parser.add_argument("--port", type=int, default=int(os.environ.get("CLANKERS_AGENT_PORT", "8787")))
    parser.add_argument("--token", default=os.environ.get("CLANKERS_AGENT_TOKEN", ""))
    parser.add_argument(
        "--root",
        default=os.environ.get("CLANKERS_WORKSPACE_ROOT", "~/clankers-workspaces"),
        help="Root directory holding per-bot workspace folders",
    )
    parser.add_argument(
        "--auto-sleep-mins",
        type=int,
        default=int(os.environ.get("CLANKERS_AUTO_SLEEP_MINS", "0")),
        help="Idle minutes before executing --sleep-cmd (0 = disabled, recommended for Home Mac)",
    )
    parser.add_argument(
        "--sleep-cmd",
        default=os.environ.get("CLANKERS_SLEEP_CMD", "sudo poweroff"),
        help="Shell command to execute when idle auto-sleep triggers",
    )
    return parser.parse_args(argv)


def main() -> None:
    args = parse_args()
    token = (args.token or "").strip()
    if not token:
        token = secrets.token_urlsafe(24)
        print(f"[clankers-agent] Generated bearer token: {token}", flush=True)

    state = AgentState(
        root=Path(args.root),
        token=token,
        auto_sleep_mins=args.auto_sleep_mins,
        sleep_cmd=args.sleep_cmd,
    )

    server = ThreadingHTTPServer((args.host, args.port), make_handler(state))
    stop_event = threading.Event()
    start_idle_watchdog(state, stop_event)

    print(
        f"[clankers-agent] Listening on http://{args.host}:{args.port} "
        f"(root={state.root}, auto_sleep_mins={state.auto_sleep_mins}, "
        f"playwright={state.playwright_available})",
        flush=True,
    )

    try:
        server.serve_forever()
    except KeyboardInterrupt:
        print("\n[clankers-agent] Shutting down...", flush=True)
    finally:
        stop_event.set()
        server.server_close()


if __name__ == "__main__":
    main()
