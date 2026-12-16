# Clankers Swarm Backend API & WebSocket Contract

Multi-provider headless agent swarms are built directly into `clankers-backend` (`http://127.0.0.1:47821`) and the bundled `clankers` CLI (`clankers swarm ...`).

- **Claude lanes** run via local `claude -p` using your **Claude subscription** (with Claude Design / Artifact tools, hooks, and live 5h/7d `rate_limit_event` tracking).
- **Gemini 4 lanes** run via local `agy -p` (Neon / Hydrogen / Carbon / Orchestrator + live `agy models` & `agy usage` quota pools, plus `agy:claude-*` overflow).
- **Cursor / Grok lanes** run via local `agent -p` (`cursor:grok`).
- **Mock lanes** (`--backend mock --model mock-fast`) run zero-token deterministic turns for tests & UI prototyping.
- Swarms persist in SQLite WAL under `<CLANKERS_DATA_DIR>/swarms/<swarm_id>/swarm.db`.

---

## 1. Real-Time Push Over Existing `/api/ws`

Your Svelte UI does **not** need a second WebSocket connection. Every swarm event broadcasts over Clankers' existing `/api/ws` `EventHub` as:

```json
{
  "type": "swarm:event",
  "payload": {
    "swarm_id": "a1b2c3d4",
    "event": {
      "type": "board_post",
      "message": { ... }
    }
  }
}
```

### `event.type` variants
- `title_updated`: `{ title }`
- `plan_updated`: `{ plan, overview }`
- `board_post`: `{ message }` (parsed `mentions[]`, `channel_mentions[]`, `seq_refs[]`, `is_done`, `is_stall`, `screenshots[]`)
- `member_added`: `{ member }`
- `member_state`: `{ name, state ("working"|"waiting"|"stopped"|"killed"), last_error, quota_exhausted }`
- `member_activity`: `{ name, activity: { kind, detail, updated_at } }` (live tool calls / reasoning from `stream-json`)
- `member_model_changed`: `{ name, backend, model, effort, reason }`
- `member_usage`: `{ name, usage: { input_tokens, output_tokens, cache_read_tokens, thinking_tokens, cost_usd, turns } }`
- `channel_created` / `channel_updated`: `{ channel }`
- `stall_alert`: `{ seq, target, reason }`
- `quota_warning`: `{ member, pool, detail }`
- `swarm_status`: `{ status ("live"|"done"|"stopped") }`
- `live_status_updated`: `{ live_status: { text, updated_at } | null }`

### Sending a board message over `/api/ws`
```json
{
  "type": "swarm:post",
  "payload": {
    "swarm_id": "a1b2c3d4",
    "author": "coordinator",
    "channel": "main",
    "text": "@verifier check #4"
  }
}
```

*(Per-swarm SSE is also available at `GET /api/swarms/{id}/events`.)*

---

## 2. REST Endpoints Mapped to the 4 Swarm UI Tabs

### Swarm List & Lifecycle
- `GET /api/swarms` — `SwarmMeta[]` (newest first: `id`, `title`, `repo_root`, `chat_id`, `status`, `head_seq`, `active_members`, `created_at`, `updated_at`)
- `POST /api/swarms` — `{ title?, id?, repo_root?, chat_id?, stall_secs? }`
- `GET /api/swarms/{id}` — complete `SwarmSnapshot` (`meta`, `overview`, `plan`, `members`, `channels`, `board`, `graph`) to hydrate all 4 tabs in one request
- `PUT /api/swarms/{id}/title` — `{ title, caller? }`
- `PUT /api/swarms/{id}/status` — `{ text, caller? }` (sets or clears top-level live coordinator status)
- `POST /api/swarms/{id}/stop` — stops all running worker process groups and marks swarm `stopped`
- `DELETE /api/swarms/{id}` — stops and removes swarm data
- `GET /api/swarms/models?all=true` — live model catalog & quota pools across `claude-subscription`, `agy-gemini`, `agy-claude`, `cursor`

### Tab 1: Overview (`GET /api/swarms/{id}/overview`, `GET/PUT /api/swarms/{id}/plan`)
- `title`, `status` (`live` | `done` | `stopped`)
- `goal: { title, line }`
- `tasks_done`, `tasks_total`
- `threads[]`: `{ id, title, goal, status ("done"|"in_progress"|"pending"), done_count, total_count, tasks: [{ member, description, done, state, last_done_seq }] }`
- `team[]`: Coordinator + active members (`name`, `role`, `backend`, `model`, `family`, `state`, `summary`, `activity`)
- `screenshots[]`: parsed `Screenshot: <path> | <caption>` timeline entries
- `board_count`, `active_member_count`

### Tab 2: Board (`GET/POST /api/swarms/{id}/board`, `GET /api/swarms/{id}/wait`, `/api/swarms/{id}/channels`)
- `GET /api/swarms/{id}/board?since=&seqs=&channel=&author=&search=&limit=&as=`
- `POST /api/swarms/{id}/board` — `{ author?, text, channel? }`
- `GET /api/swarms/{id}/wait?since=<N>&as=<member>&mentions_only=true&timeout=60`
- `GET/POST /api/swarms/{id}/channels`
- `POST /api/swarms/{id}/channels/{name}/subscribe|unsubscribe|archive`

### Tab 3: Members (`GET/POST /api/swarms/{id}/members`, `PATCH .../model`, `DELETE ...`)
- `GET /api/swarms/{id}/members?include_killed=true`
- `POST /api/swarms/{id}/members` — spawn single worker or sharded group (`n` / `tasks`) with `workspace: "inherit"|"share"|"branch"` and optional `fork`
- `PATCH /api/swarms/{id}/members/{name}/model` — switch waiting worker's model/backend in-place
- `DELETE /api/swarms/{id}/members/{name}` — kill worker or group and remove its `share`/`branch` workspace

### Tab 4: Graph (`GET /api/swarms/{id}/graph`)
- `nodes[]`: `coordinator` + every member (`id`, `label`, `role`, `backend`, `model`, `family`, `state`, `added_by`, `group_name`, `post_count`)
- `edges[]`: `kind: "spawn"` (`added_by` → `member`) and `kind: "mention"` (`author` → `@mentioned`, aggregated with `count` and `last_seq`)

---

## 3. CLI Usage (`clankers swarm ...`)

Workers spawned by Clankers automatically receive `CLANKERS_API_URL`, `CLANKERS_SESSION_TOKEN`, `CLANKERS_SWARM_ID`, `CLANKERS_SWARM_MEMBER`, and the `clankers` binary on `PATH`:

```bash
clankers swarm init --title "Audit backend boundaries"
clankers swarm add auditor --backend mock --model mock-fast --task "auth" --task "billing" --brief "Audit slice"
clankers swarm status
clankers swarm read --since 0
clankers swarm post --as coordinator "@auditor check #2"
clankers swarm wait --since 2 --timeout 60
clankers swarm kill auditor
```
