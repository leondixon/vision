# Agent Guidelines

## Product Validation Mode (Functionality First)
- **Prioritize end-to-end working functionality over implementation details right now.** The product idea is actively being validated, so focus on making features work reliably and visibly for the user rather than over-engineering abstractions, refactoring, or perfecting code structure.
- Keep changes pragmatic, minimal, and fast to verify.

## Automation & Verification
- When building or automating external UI apps, prefer semantic accessibility trees (ARIA roles/labels, macOS Accessibility API, or Playwright `getByRole`/`getByLabel`) over brittle raw `x`/`y` pixel coordinates.
- Run `bun run lint` to enforce Clankers UI styling rules (`scripts/lint-ui.mjs`) and strict Svelte accessibility checks (`svelte-check --fail-on-warnings`).
