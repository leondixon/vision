---
name: slack
description: List Slack channels, read channel or thread history, and post messages via the local `clankers` CLI bridge.
---

# Slack Integration (`clankers slack`)

Use the `clankers` CLI (already on `PATH`) to interact with Slack through Clankers' local loopback bridge. Authentication is handled automatically via session token—never inspect or request `SLACK_BOT_TOKEN`.

## Discovery

Run `clankers slack --help` or `clankers slack <subcommand> --help` for exact flags. Always pass `--json` when you need structured output to parse.

## Commands

```bash
# List available channels
clankers slack channels [--json]

# Read channel messages or replies in a specific thread
clankers slack history <channel> [--thread <ts>] [--limit <n>] [--json]

# Post a message or thread reply (mutating — requires UI approval)
clankers slack post <channel> --text "<msg>" [--thread <ts>] [--json]
```

## Approval Gate

`clankers slack post` is a mutating action and pauses while Clankers prompts the user to **Approve**, **Edit**, or **Reject** the message in the UI:
- Wait for the command to finish (do not cancel prematurely; timeout is 330s).
- If approved (or edited), check the returned JSON for the final message text and timestamp.
- If rejected, the CLI exits non-zero with a `403` error on stderr—respect the rejection and inform the user.
