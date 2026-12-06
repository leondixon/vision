# Ideas & Deferred Roadmap

Items intentionally deferred during product validation so we can stay focused on core workflows first and revisit them when needed.

## Gemini Live Voice Mode
- **What:** Natural, interruptible voice overlay powered by the Gemini Live API, with spoken turns persisted into DM and thread chat history.
- **Why deferred:** Currently using a personal external voice tool, so built-in live voice is not an immediate bottleneck.
- **When to revisit:** When tighter hands-free integration with bot threads, interruptions, or inline artifact/decision control becomes valuable.

## Semantic Search & Automatic Decision Memory
- **What:** SQLite-backed vector embeddings powering semantic `Cmd+K` search across conversations and automatic recall of relevant past `ThreadDecision`s into new threads.
- **Why deferred:** Deferred for now while validating core thread orchestration, decisions, and PR Guide workflows.
- **When to revisit:** Once conversation and decision history grows large enough that keyword search and manual context linking start missing important prior decisions.

## OpenAI-Compatible Provider (`~/.omlx` + Colab vLLM)
- **What:** Support for OpenAI-compatible HTTP endpoints, including local MLX servers (`~/.omlx`) and remote Colab vLLM instances.
- **Why deferred:** Warm, reusable `agy acp` process sessions already cover daily work cleanly with low latency.
- **When to revisit:** When offline/private local inference or open-weights experimentation on Colab vLLM becomes a priority.
