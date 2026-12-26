# Playbook 1: Hardcoded UX Ceilings and Artificial Guards (`P1`)

Coding agents reflexively invent arbitrary numeric caps ("for safety") and rigid multi-step ceremony. Unit tests pass because fixtures run 2 turns, while real engineering tasks hit a wall mid-flight.

## Rules

### `P1.1` Artificial turn, round, or step ceilings
- **Slop pattern:** Hardcoding `maxTurns`, `MAX_STEPS`, `MAX_ITERATIONS`, `MAX_REVISIONS`, or `MAX_ROUNDS` on primary sessions, Worker, subagents (`crates/delegation/`), or Twin (`crates/twin-data/`, `crates/twin-agent/`) that terminate a productive agent while it is still making forward progress.
- **Flecten contract:** Config schema v3 defaults to `maxTurns: 0` (unbounded) and `maxOutputTokens: 0` (derived automatically from model metadata and `context.reserve`). Built-in subagent roles and Twin reviews must not impose hidden turn/token ceilings behind the user's back; explicit user-configured `RunBudget` ceilings and explicit read-only review-tab budgets documented in `docs/REVIEW.md` are the only allowed caps.
- **Required replacement:** Replace fixed round caps with progress-aware doom-loop protection (`CommandRepeatTracker`, `stuck-detector`, identical-diff / repetition fingerprinting) that halts only stuck loops while letting productive runs finish.

### `P1.2` Arbitrary wall-clock kill timers on active work
- **Slop pattern:** Hardcoding session or subagent wall-clock timeouts (such as a fixed `30 * 60_000` timer on subagents or background tasks) that kill an actively streaming or command-executing agent, or cutting off long builds/migrations that emit output or hold valid leases.
- **Required replacement:** Enforce timeouts on *transport inactivity* (stalled socket/stream chunks, dead PTY heartbeat via the worker watchdog) and propagate explicit cancellation via `AbortSignal` plus user `RunBudget` wall-clock settings.

### `P1.3` Hardcoded output-token or context clamps
- **Slop pattern:** Clamping `maxTokens` / `max_output_tokens` to magic numbers (`1024`, `2048`, `4096`) on user-facing or code-generating calls, or hardcoding a context window instead of reading resolved provider/catalog model limits (`model_metadata`, `context.reserve`).
- **Required replacement:** Derive output headroom dynamically from the model's declared capabilities and remaining window, falling back to automatic continuation (`crates/loop/`) on `max_tokens` cutoffs.

### `P1.4` Heavyweight ceremony forced onto trivial tasks
- **Slop pattern:** Mandatory runtime guards or default prompt rules (`prompts/base.md`, `talker.md`, `worker.md`) forcing multi-step exploration, planning, todo-list creation, or "understand cross-file contracts across the whole surface first" before running a 1-command user request (such as converting a media file or answering a direct question), or forcing `todo` onto frontier models where it is intentionally hidden.
- **Required replacement:** Keep execution proportional to task complexity. Enforce structural boundaries (like `context` pages when page storage is configured for multi-page Worker assignments) via explicit state, never via blanket exploration mandates on 1-step tasks.

### `P1.5` Fake settings and hidden UX overrides
- **Slop pattern:** Ignoring a user setting in runtime code via `Math.min(userValue, HARDCODED_CAP)`, re-introducing turn-cap sliders into primary Settings, or silently substituting a different model/reasoning tier when the chosen model is unavailable (violating the no-silent-fallback contract where explicit model selection is required).

## Legitimate bounds (do NOT flag)

- Transport and memory safety boundaries that prevent OOM or protocol corruption and report truncation explicitly: `MAX_IPC_LINE_BYTES`, `512 KB` `files.read` preview cap, workspace indexing budget (`1.5 s` / `5,000` files setting `files.list.limited`), shadow-git snapshot caps (`5 s` / `256 MiB` disabling auto-snapshots with a clear notice), and bounded retry counts (`3` compaction circuit-breaker attempts).
