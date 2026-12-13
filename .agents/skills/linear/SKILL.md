---
name: linear
description: Read, search, comment on, and update Linear issues via the local `clankers` CLI bridge.
---

# Linear Integration (`clankers linear`)

Use the `clankers` CLI (already on `PATH`) to interact with Linear through Clankers' local loopback bridge. Authentication is handled automatically via session token—never inspect or request `LINEAR_API_KEY`.

## Discovery

Run `clankers linear --help` or `clankers linear <subcommand> --help` for exact flags. Always pass `--json` when you need structured output to parse.

## Commands

```bash
# List issues (optional search query and/or status filter)
clankers linear list [--query <q>] [--status <s>] [--json]

# Get full issue details and comments
clankers linear get <issue-id> [--json]

# Add a comment to an issue (mutating — requires UI approval)
clankers linear comment <issue-id> --body "<text>" [--json]

# Update issue fields (mutating — requires UI approval; at least one field required)
clankers linear update <issue-id> [--status <s>] [--priority <p>] [--title <t>] [--json]
```

## Approval Gate

Mutating commands (`comment`, `update`) pause while Clankers prompts the user to **Approve**, **Edit**, or **Reject** the action in the UI:
- Wait for the command to finish (do not cancel prematurely; timeout is 330s).
- If approved (or edited), inspect the returned JSON to see the final applied payload.
- If rejected, the CLI exits non-zero with a `403` error on stderr—respect the rejection and inform the user.
