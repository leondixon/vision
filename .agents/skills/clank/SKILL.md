---
name: clank
disable-model-invocation: true
description: >-
  ONLY invoke when the user explicitly types `/clank` or explicitly asks to
  launch a Clank. NEVER self-invoke, proactively suggest running, or load this
  skill on your own. Launch a multi-provider Clank (`clankers clank`): split
  work into parallel lanes across Claude (your Claude subscription — Claude
  Opus for all UI, design, and Claude Design) and Antigravity Gemini 4 (`agy`),
  review every lane across model families, integrate, and verify.
argument-hint: "<goal, issue, or task>"
---

# Clank — Multi-Provider Coordinator (`clankers clank`)

> **Explicit invocation only:** NEVER run `clankers clank` or start a Clank on your own. Only use this skill when the user explicitly invoked `/clank` or explicitly asked to launch a Clank.

Orchestrate this task as a multi-provider clank hosted directly in Clankers using the `clankers clank` CLI (already on `PATH`, authenticated automatically via `CLANKERS_API_URL` and `CLANKERS_SESSION_TOKEN`). You are the **coordinator**: plan the lanes, brief the clankers, judge what comes back, and integrate — delegate technical edits, research, tests, and reviews to clankers.

## 1. Check Live Models & Quotas

Run `clankers clank models --all` first to see live availability across all quota pools (`claude-subscription`, `agy-gemini`, `agy-claude`, `cursor`).

| Lane | Backend & Model | Fallback |
|---|---|---|
| **UI & Design**: components, pages, layout, styling, visual polish, Storybook | `--backend claude --model claude-opus-5-5 --effort high` | `--effort medium` for minor polish; never Gemini, never Sonnet |
| Architecture, spec, domain modelling, riskiest core logic | `--backend claude --model claude-opus-5-5 --effort high` | `--backend agy --model gemini-4-carbon-high` (second opinion) |
| Repo scouting, context gathering, impact analysis, read-only audits | `--backend agy --model gemini-4-helium-high` | `--backend agy --model gemini-4-neon-medium` (use `neon-high` only for deep cross-module synthesis) |
| Backend, domain & general coding implementation slices (orchestrated) | `--backend agy --model gemini-4-helium-xhigh` | `--backend agy --model gemini-4-neon-high` or `--backend claude --model claude-sonnet-5-5 --effort high` |
| Non-visual frontend plumbing (BFF, hooks, API clients) | `--backend agy --model gemini-4-helium-xhigh` | `--backend claude --model claude-sonnet-5-5 --effort high` |
| Tests, boilerplate, scripts, screenshot capture, mechanical edits, sharded fan-out (`--task`/`--n`) | `--backend agy --model gemini-4-helium-high` | `--backend agy --model gemini-4-helium-medium` |
| Hard multi-file / concurrency debugging | `--backend claude --model claude-opus-5-5 --effort high` | `--backend agy --model gemini-4-neon-high` → `-xhigh` |
| **Review of Claude-written lanes** (security, edge cases, repo impact) | `--backend agy --model gemini-4-neon-high` | `gemini-4-neon-xhigh` or `gemini-4-carbon-high` |
| **Review of Gemini-written lanes** (spec drift, contracts, structure) | `--backend claude --model claude-opus-5-5 --effort high` | `--backend claude --model claude-sonnet-5-5 --effort high` |

- **Use the routing table as defaults, not suggestions:** Use **Gemini 4 Helium** (`gemini-4-helium-xhigh` for coding/implementation lanes, `gemini-4-helium-high` for scouts/tests/sharded fan-out) as the primary fast implementation worker when orchestrated by the coordinator. Save `opus` for visual UI, architecture/specs, hard debugging, and Gemini-lane reviews, and `neon-high` for Claude-lane reviews and deepest Gemini reasoning.
- **Hard UI/Design & Artifact stop rule:** Anything the user sees goes to **Claude Opus** (`--backend claude --model claude-opus-5-5 --effort high`). If a task requires accessing or editing **Claude Design artifacts** (`Artifact` tool), **stop immediately** before spawning workers and tell the user in chat that this work needs to be done in **Claude Desktop or Claude Code** (the `Artifact` tool does not exist in Roger/Clankers). Local browser testing works fine. If Opus is out of quota with UI work remaining, stop the UI lanes and tell the user — never fall back to Gemini or Sonnet for UI.
- **Cross-family review rule:** Never review a lane with the same model family that wrote it.

## 2. Pre-flight, Right-Size & Launch

0. **Mandatory pre-flight (before `clank init`):**
   - **Right-size check (advisory):** For single-owner changes, ≤3 files, docs, copy, or screenshot capture, recommend handling it with a single agent (plus at most one cross-family review) instead of a multi-lane clank — proceed with `/clank` only if the user explicitly wants multi-model eyes. For multi-layer features, use the 5-worker contract-first shape as the default.
   - **Sync base & clean tree:** Run `git fetch origin main` (and fast-forward/pin the base SHA) and include the exact base SHA in every worker brief. Require a clean working tree before using `--workspace share`.
   - **Capability check:** Confirm required runtime tools/CLI auth (e.g. `linear` CLI, `Artifact` stop rule above) before spawning workers.
1. Split independent work into 2–5 lanes with **strict one owner per file/package**. Do **not** print lane plan tables or live state updates in the main chat — Clankers renders a clickable **Open Clank** card in the chat so the user can open the Clank UI whenever they want to inspect live state.
2. Create the clank (pass `--chat $CLANKERS_CHAT_ID` when in a chat so the UI links them):
   ```bash
   clankers clank init --title "<4-8 word goal>" [--chat <chat_id>] --json
   ```
   Export or pass `--clank <id>` on subsequent commands. (For >6 clankers across distinct areas, create area channels with `clankers clank channel create <area> --topic "..."`.)
3. Spawn each **author/scout** lane with `clankers clank add` (use `--stdin` for multi-line briefs). **Do NOT spawn reviewers at `t=0`** — spawn a fresh cross-family reviewer lazily when the first lane posts `[done]`, capped at 1–2 lanes per reviewer per wave (fresh reviewer per wave to prevent context snowball):
   ```bash
   clankers clank add <name> \
     --clank <id> \
     --role <role> \
     --backend <claude|agy|cursor> --model <model> [--effort <tier>] \
     --workspace <share|inherit> \
     --stdin <<'EOF'
   Base SHA: <git rev-parse --short HEAD>.
   You own <paths>. Do not edit <other paths>.
   Goal: <lane outcome>.
   Context: <pasted spec / constraints — clankers start fresh>.
   Checks: <test/lint command> must pass before reporting.
   Done: @coordinator [done] <summary, branch, real commit SHA from git rev-parse --short HEAD, workspace path, check output>.
   EOF
   ```
   - Parallel authors who edit/commit files: `--workspace share` (creates a git worktree sharing `.git` objects so reviewers on `inherit` can run `git show <sha>`).
   - Readers, scouts, verifiers, or a lone author: `--workspace inherit`.
   - Sharded work: pass repeatable `--task "<slice>"` or `--n <count>` to spawn `<name>-1..k`.
   - Visual/UI lanes: tell clankers to flag step screenshots on their own line: `Screenshot: <absolute path> | <short caption>`.
4. Publish the Overview plan (`goal`, `tasks`, `threads` grouped by outcome, never by model) so Clankers' Overview tab tracks progress live:
   ```bash
   clankers clank plan --clank <id> --stdin <<'EOF'
   {"goal":{"title":"...","line":"..."},"tasks":{"lane-1":"..."},"threads":[{"id":"t-1","title":"...","goal":"...","tasks":["lane-1"]}]}
   EOF
   ```

## 3. Coordinate, Review & Integrate

- **Keep the main chat quiet:** Publish plans and high-level live status to the Clank UI (`clankers clank plan`, `clankers clank status --set "<short high-level status>"`, and board posts) rather than echoing lane status, worker activity, or wait check-ins into the main chat. Update `clankers clank status --set` whenever the overall phase shifts (e.g. launching lanes, reviewing, integrating, verifying). Only message the main chat for decisions/blockers that need the user, and a concise final summary when done.
- Wait without polling in a loop:
  ```bash
  clankers clank wait --clank <id> --since <last_seq> --as coordinator --timeout 60
  ```
- Inspect live progress with `clankers clank status --clank <id>` and `clankers clank read --clank <id> --since <N>`.
- **Refer to earlier board posts by `#seq`** (`@reviewer check #4 and #6`) instead of copy-pasting long reports.
- **`@name` is a wakeup doorbell, never a CC:** only tag the member(s) who need to act next. In prose, summaries, or praise, refer to peers in backticks (`` `lane-1` ``), never `@lane-1`.
- **Cross-family review loop (lazy, per-wave):** author posts `@coordinator [done] ... <real SHA>` → coordinator spawns a fresh cross-family reviewer (max 1–2 lanes per reviewer per wave) and posts `@<reviewer> check #<seq>` → reviewer inspects via `git show <sha>` / `git diff` (never edits product files) and replies to `@<author>` with `file:line` issues → author fixes → repeat until reviewer posts `@coordinator [done] <lane> clean`.
- **Quota fallback:** on a `[quota]` alert, check `clankers clank models` and switch the waiting clanker in-place with `clankers clank model <name> <new-model> --reason "..."` — never `kill` and re-`add`.
- **Integrate:** merge or cherry-pick reviewed commits in dependency order, run the repo's full checks on the integrated tree, and only then `clankers clank kill <lane>` (which deletes `share` worktrees).
- **Finish:** post `[done] <summary>` with no `@` on the board (`clankers clank post --clank <id> "[done] <summary>"`) and summarize lanes, commits, and any decisions for the user. Never push unless the user asks.
