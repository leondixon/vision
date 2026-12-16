---
name: grok-bot
description: Ask configured external Grok Bots (such as PM or QA bots) headlessly via the local `clankers` CLI bridge, inspect replies, and optionally trigger an internal Clankers persona when the response arrives.
---

# Grok Bot Integration (`clankers grok-bot`)

Use the `clankers` CLI (already on `PATH`) to query configured Grok Bots headlessly through Clankers' local loopback bridge. Webhook bearer tokens, callback URLs, and tunneling are managed automatically by Clankers—never inspect or request bot secrets.

## Discovery

Run `clankers grok-bot --help` or `clankers grok-bot <subcommand> --help` for exact flags. Always pass `--json` when you need structured output to parse.

## Commands

```bash
# List configured Grok Bots (slug, id, name, default trigger persona, role)
clankers grok-bot list [--json]

# Ask a Grok Bot by slug, id, or name (waits up to 120s by default for the callback reply)
clankers grok-bot ask <bot> "<prompt>" \
  [--payload '<json>'] \
  [--trigger-bot <persona-id>] \
  [--no-wait] \
  [--timeout <secs>] \
  [--json]

# Inspect a specific request's status, summary, answer, error, and triggered_id
clankers grok-bot status <request-id> [--json]

# List recent Grok Bot requests (default limit: 20)
clankers grok-bot requests [--limit <n>] [--json]
```

## Options & Patterns

- **Synchronous vs. async**: By default `ask` waits (`wait: true`, `--timeout 120`) and returns the completed reply directly. Pass `--no-wait` for long-running bots to get a `request-id` immediately, then poll later with `clankers grok-bot status <request-id>`.
- **Structured context (`--payload`)**: Pass valid JSON (e.g. `--payload '{"pr": 42, "branch": "main"}'`) to attach structured metadata alongside `<prompt>`.
- **Triggering internal personas (`--trigger-bot`)**: Pass `--trigger-bot <persona-id>` to trigger a Clankers team persona automatically when the Grok Bot replies (otherwise the bot's configured default trigger persona is used, if any). Check `triggered_id` in the output to confirm the trigger fired.
- **Credentials & tunneling**: Clankers automatically handles session auth, outbound webhook bearer tokens, single-use callback tokens, and callback tunneling (via `cloudflared` or a configured callback base URL).
