# Agent Guidelines

## Product Validation Mode (Functionality First)
- **Prioritize end-to-end working functionality over implementation details right now.** The product idea is actively being validated, so focus on making features work reliably and visibly for the user rather than over-engineering abstractions, refactoring, or perfecting code structure.
- Keep changes pragmatic, minimal, and fast to verify.

## Accessibility-First UI Default
- **Expose accessible semantics by default on every interactive UI control** in Clankers and in any UI applications built or automated by Clankers bots.
- Use native semantic elements (`<button>`, `<label for>`, `<input>`, `<select>`) and proper ARIA attributes (`role`, `aria-label`, `aria-labelledby`, `aria-selected`, `aria-pressed`, `aria-checked`, `aria-live`) alongside full keyboard navigation (`Tab`, `Enter`, `Space`, `Escape`, arrow keys for tabs/lists).
- Prefer semantic accessibility trees (ARIA roles/labels, macOS Accessibility API, or Playwright `getByRole`/`getByLabel`) over brittle raw `x`/`y` pixel coordinates so both human users and AI automation agents can inspect and interact reliably.
