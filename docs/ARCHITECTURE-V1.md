# Flecten 0.2.5 Kinetic Harness Architecture

Flecten 0.2.5 separates the harness into a single high-speed mechanical core (shared across every model and contour) and a parametric surface compiler driven by two axes: **Model Archetype** and **Run Contour** (Interactive vs Benchmark).

## 1. Mechanical Core

- **KV-cache-safe reasoning:** `sandwichReasoning()` never toggles top-level `reasoning.effort` or `thinking.budget_tokens` mid-session, preventing prefix invalidation across Anthropic and OpenAI caches.
- **Proportional working set:** Models with context windows above 250K scale their working set to 68% of window (capped at 650K) instead of the legacy 140K cap, avoiding premature compaction and cache drops. Provider token calibration supports snapshot/restore via `prefix-guard.ts`.
- **Zero-Step Preflight (`src/core/preflight.ts`):** Runs locally in under 150ms before Turn 1 on fresh sessions, detecting installed toolchains, primary verification commands, and up to 3 task-seeded source files pre-registered into `ReadTracker`. Appended to the first user message so the static system prefix remains immutable.
- **Non-blocking async LSP (`src/tools/diagnostics/service.ts`):** File edits run only instant local syntax checks synchronously (<30ms) while full `tsserver`/LSP checks execute asynchronously and drain via `drainPendingDiagnostics()` between turns with zero write-path latency.
- **Epoch-fenced shadow verification (`src/core/loop/shadow-verify.ts`):** Starts the detected check command in the background after edits; matching foreground `bash` calls at the same mutation epoch consume the result immediately.
- **Two-stage post-verification (`src/core/loop/diff-critic.ts`):** Stage 0 runs the detected check command deterministically (0 LLM tokens) if files changed after the last check; Stage 1 runs a single-turn fresh-context diff critic over only task prompt + `git diff` + test tail, permitting at most one bounded repair pass.
- **Unicode BM25 parity (`native/src/bm25.rs`):** Supports non-ASCII Unicode identifiers and hyphenated terms in the native Rust ranker.

## 2. Three Model Archetypes

Resolved by `compileModelProfile()` (`src/core/session/model-profile.ts`) with persistent overrides from `flecten calibrate <model>` (`src/core/session/calibrated-profiles.ts`):

1. **`frontier-minimal`:** Frontier models (Opus 5 / Sonnet 5 / Fable 5, GPT-5/6/Codex, Gemini 4). Minimal system prompt (`prompts/minimal-base.md`), lean 3-4 tool benchmark surface (`bash`, edit/patch, `read`, `done`), and per-turn resource meter.
2. **`structured-open`:** Open-weight and mid-tier models (GLM, Kimi, Qwen, DeepSeek, MiniMax, Grok, Flash). Empirically corrected edit formats: `edit` for DeepSeek and Python files, `hashline` for GLM/Kimi/Qwen/MiniMax/Grok on JS/TS/Rust, `apply_patch` for Codex.
3. **`guided-small`:** Small and local models (<=32B, Haiku, mini/nano). Retains structured search tools, `todo`, and a concise 3-line pre-edit planning directive.

## 3. Contours: Interactive vs Benchmark

- **Interactive (Desktop / CLI):** Preserves full UX (`ask`, `memory`, persistent VT100 terminal tabs, background jobs, skills, MCP, sandbox, checkpoints).
- **Benchmark (`--benchmark`):** Strips UX-only tools (`ask`, `memory`, `skill`, `web_search`, `web_fetch`, `jobs`, `task`, `terminal`, `batch_exec`, `lsp`), exposes full host `process.env` consistently across `bash` and `batch_exec`, enables Zero-Step Preflight, Shadow Verification, Turn Meter, and the independent Diff Critic (opt-out with `--no-critic`), and exports `patch.diff` alongside ATIF trajectories in Harbor (`scripts/harbor/flecten_agent.py`).
