---
name: browser
description: Capture browser page screenshots and attach them to the active Clankers chat via the local `clankers` CLI bridge.
---

# Browser Capture (`clankers browser`)

Use the `clankers` CLI (already on `PATH`) to capture webpage screenshots or ingest local screenshot files into Clankers so they render inline in the chat UI.

## Discovery

Run `clankers browser --help` or `clankers browser capture --help` for exact flags. Pass `--json` for structured output (screenshot `id`, `url`, `path`, `page_url`).

## Commands

```bash
# Capture a URL (or ingest a local image via --file) into Clankers
clankers browser capture <url> [--title <t>] [--file <path>] [--chat <chat_id>] [--json]
```

## Notes

- `--chat <chat_id>` defaults to `$CLANKERS_CHAT_ID` when set, automatically linking the screenshot to the current conversation.
- Pass `--file <path>` if you already captured a PNG/image locally and want Clankers to store and display it for `<url>`.
- Authentication is handled automatically via Clankers' local loopback bridge.
