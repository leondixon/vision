# Running Clankers' Personal AI Team on a Cloud VM (Tailscale)

Clankers uses a **"Cloud Brain + Local Hands"** model:

- **Cloud Brain (Linux VM):** Runs `clankers-backend` 24/7 on a small VM connected to your Tailscale tailnet. Your AI team personas (Maya PM, Devon Tech Lead, Sora QA, plus custom personas) run scheduled checks against Linear and past chat outcomes even when your laptop is asleep.
- **Local Hands (Mac/Desktop):** Clankers on your laptop connects its Team rail to your VM URL over Tailscale, while clicking **Start Chat** always launches a local coding session against your local repositories. When chats start or finish, Clankers syncs compact chat outcomes back to the Cloud Brain.

---

## 1. Prerequisites on the VM

- Linux VM (Ubuntu/Debian, 1 vCPU / 1 GB RAM is plenty)
- [Tailscale](https://tailscale.com) installed and authenticated (`tailscale up`)
- Rust toolchain (`curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh`)
- Optional API keys for richer proactive triage:
  - `LINEAR_API_KEY` — lets personas read your live Linear queue
  - `GEMINI_API_KEY` or `ANTHROPIC_API_KEY` — enables lightweight LLM synthesis (if omitted, personas fall back cleanly to deterministic context-aware triage)

---

## 2. Quick Start

Clone the repo on your VM and run the helper script:

```bash
export LINEAR_API_KEY="lin_api_..."         # optional
export GEMINI_API_KEY="AIza..."             # optional (or ANTHROPIC_API_KEY)
./scripts/run-team-vm.sh
```

What `scripts/run-team-vm.sh` does:
1. Detects your Tailscale IPv4 address (`tailscale ip -4`) and sets `CLANKERS_BIND` (falls back to `0.0.0.0`).
2. Generates and persists a Bearer auth token at `~/.local/share/clankers-team-vm/auth_token` (or uses `CLANKERS_AUTH_TOKEN` if you provide one).
3. Sets `CLANKERS_ALLOW_REMOTE_ORIGINS=1` so the Clankers desktop/web client on your laptop can call `/api/team/*` and `/api/ws` with Bearer auth.
4. Builds `clankers-backend` in release mode if needed and starts it on port `47821`.

---

## 3. Connect Clankers Desktop to Your VM

1. Open **Settings → Cloud Brain (Team VM)** in Clankers (or click the **Local / Cloud VM** status pill in the Team panel header).
2. Switch mode to **Remote Cloud VM**.
3. Enter:
   - **VM Backend URL:** `http://<vm-tailscale-ip>:47821` (or `http://<vm-magicdns-name>:47821`)
   - **Auth Token:** read it securely on the VM with `cat ~/.local/share/clankers-team-vm/auth_token` (the launcher intentionally does not print the secret to stdout/logs)
4. Click **Test Connection**, then **Save & Connect**.

---

## 4. Environment Variables Reference

| Variable | Default | Purpose |
| --- | --- | --- |
| `CLANKERS_BIND` | `127.0.0.1` | Bind IP (set to your Tailscale IPv4 from `tailscale ip -4`). Non-loopback binds **require** `CLANKERS_AUTH_TOKEN` — the server refuses to start otherwise. |
| `CLANKERS_PORT` | `47821` | HTTP & WebSocket listen port |
| `CLANKERS_AUTH_TOKEN` | _(empty)_ | Required Bearer token for non-loopback binds (`Authorization: Bearer ...` and `/api/ws?token=...`) |
| `CLANKERS_DATA_DIR` | OS data dir | SQLite database & state directory |
| `CLANKERS_ALLOW_REMOTE_ORIGINS` | `0` | Set to `1` to allow CORS from remote/desktop/tailscale origins |
| `CLANKERS_CORS_ORIGINS` | _(empty)_ | Comma-separated extra origins (or `*`) when not using `CLANKERS_ALLOW_REMOTE_ORIGINS` |
| `LINEAR_API_KEY` | _(empty)_ | Linear GraphQL API key for live issue triage |
| `GEMINI_API_KEY` | _(empty)_ | Optional Gemini API key (`CLANKERS_TEAM_GEMINI_MODEL` defaults to `gemini-2.5-flash`) |
| `ANTHROPIC_API_KEY` | _(empty)_ | Optional Anthropic API key (`CLANKERS_TEAM_ANTHROPIC_MODEL` defaults to `claude-haiku-5-5`) |

---

## 5. Keeping It Running with systemd

Find your VM's Tailscale IPv4 address first:

```bash
tailscale ip -4
```

Create `/etc/systemd/system/clankers-team.service` (replace `100.x.y.z` with your Tailscale IPv4 — avoid `0.0.0.0` so the backend is only reachable over your tailnet):

```ini
[Unit]
Description=Clankers Personal AI Team (Cloud Brain)
After=network-online.target tailscaled.service
Wants=network-online.target

[Service]
Type=simple
User=ubuntu
WorkingDirectory=/home/ubuntu/clankers
Environment=CLANKERS_BIND=100.x.y.z
Environment=CLANKERS_PORT=47821
Environment=CLANKERS_ALLOW_REMOTE_ORIGINS=1
Environment=CLANKERS_DATA_DIR=/home/ubuntu/.local/share/clankers-team-vm
EnvironmentFile=/home/ubuntu/.config/clankers-team.env
ExecStart=/home/ubuntu/clankers/backend/target/release/clankers-backend
Restart=on-failure
RestartSec=5

[Install]
WantedBy=multi-user.target
```

> Note: `EnvironmentFile` intentionally has **no** leading `-` so systemd fails fast if the secrets file is missing, and `clankers-backend` also refuses to start on any non-loopback IP without `CLANKERS_AUTH_TOKEN`.

Put your secrets in `/home/ubuntu/.config/clankers-team.env` (`chmod 600`):

```env
CLANKERS_AUTH_TOKEN=replace-with-random-hex
LINEAR_API_KEY=lin_api_...
GEMINI_API_KEY=AIza...
```

Then enable and start the service:

```bash
sudo systemctl daemon-reload
sudo systemctl enable --now clankers-team
sudo journalctl -u clankers-team -f
```

---

## 6. Known Limitations

- **Loopback agent URLs with `CLANKERS_BIND=<tailscale-ip>`:** When `CLANKERS_BIND` is set to a single non-loopback IP (such as your Tailscale IPv4 address), `clankers-backend` does not bind `127.0.0.1`. Local agent runtimes (`acp` and `cursor` personas) and workspace automation scripts (`bin/trigger` / `.clankers/env`) default to `CLANKERS_API_URL=http://127.0.0.1:<port>`, so local CLI callbacks from those agents/pollers will fail to connect on a Tailscale-only bind (this matches existing ACP chat behavior). If you run `acp`/`cursor` personas or local pollers on the VM itself, bind to `0.0.0.0` (with a firewall restricting port `47821` to the `tailscale0` interface) or run lightweight `llm` personas on the Cloud Brain VM and agentic personas locally.
