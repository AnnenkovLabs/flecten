# Playbook 2: KV-Cache and Prefix Stability (`P2`)

Prefix caching across OpenAI, Anthropic, Gemini, and compatible gateways requires byte-identical prefixes (`tools` + `thinking`/request config + `system` + prior `messages`). Coding agents routinely mutate one field mid-session; every unit test stays green while real token bills jump 5-10x and TTFT spikes.

## Rules

### `P2.1` Volatile `system` or `systemDynamic` placed before `messages`
- **Slop pattern:** Injecting per-turn timestamps, `Date.now()`, live `git status` / dirty-file counts / recent commits, elapsed timers, changing counters, random nonces, or dynamic memory/dictionary/module updates into `request.system` or `request.systemDynamic` when provider adapters serialize `systemDynamic` **ahead of** `messages`. Any byte change in `systemDynamic` invalidates the KV-cache of the entire conversation history.
- **Required replacement:** Freeze session-scoped environment/repo snapshots at session start (`PromptStability` / `sessionFrozen`), and deliver mid-session updates (memory recalls, term definitions, subagent/chat notifications, Worker supervision alerts, module context) strictly by **appending** to the tail of `messages`.

### `P2.2` Floating `thinking` / `reasoning` budgets and header toggles
- **Slop pattern:** Deriving `thinking.budget_tokens` (Anthropic budget models, OpenRouter, Alibaba `thinking_budget`) from a per-call `request.maxTokens` override, or toggling `thinking`, `anthropic-beta: interleaved-thinking-*`, or `temperature` on auxiliary calls that share the warm conversation prefix (`src/core/progress/probe.ts`, `src/core/loop/page-compact.ts`, `src/core/loop/stream.ts`).
  - Concrete failure: clamping `maxTokens: 256` on a warm progress probe or `maxTokens: 4000` on warm page compaction shrinks `budget_tokens` (or drops `< 1024` and disables `thinking` + beta header + restores `temperature`), thrashing the entire cached prefix on a call specifically meant to ride the hot cache.
- **Required replacement:** Keep `thinking` configuration, `budget_tokens`, `temperature`, and beta headers invariant across all requests sharing a session/page prefix; bound short auxiliary outputs by stopping stream consumption early or instructing concise output without mutating `maxTokens` below the thinking budget threshold.

### `P2.3` Tool-array churn, `tools: []` retries, and unstable ordering
- **Slop pattern:**
  - Retrying or running warm-cache auxiliary calls (`page-compact.ts`, `probe.ts`, `submit_report` repair) with `tools: []` while sending the full `system` + `messages` prefix (tools sit at the very front of provider KV-caches, so `tools: []` guarantees a 0% cache hit on the entire transcript).
  - Adding, removing, renaming, or mutating tool descriptions/JSON Schemas mid-page (outside explicit user-initiated `tool_catalog` MCP activation or skill activation boundaries).
  - Iterating over `Set`/`Map`/filesystem discovery without canonical sorting (`orderToolsForCache`), or serializing object keys non-deterministically inside tool schemas.
- **Required replacement:** Preserve the exact `orderedTools` array on warm-cache requests (use `tool_choice: "none"` where supported without stripping `tools`, or keep tool definitions identical), and mutate active tool sets only at explicit activation or page-compaction boundaries.

### `P2.4` Retroactive mutation of historical `messages[0..N-1]`
- **Slop pattern:** Editing, re-formatting, re-truncating, stripping/re-wrapping `Untrusted data` fences, or injecting `"Input repair"` / warning text into earlier turns of `messages` during an active page (`src/core/loop/prefix-guard.ts`). Includes mutating `reasoning_content` / `thinking` signatures on prior assistant turns or shifting Anthropic/OpenRouter `cache_control` breakpoints unpredictably so cached blocks fail to match.
- **Required replacement:** Within an active page, `messages[0..N-1]` must remain byte-identical (`ARCHITECTURE.md` Section 4: Prefix Stability). Prune or compact strictly at page boundaries (`context complete`) or emergency threshold compaction (`resetStablePrefix`).

### `P2.5` Missing or unstable `promptCacheKey` routing
- **Slop pattern:** Generating a fresh random `promptCacheKey` per turn instead of binding a stable session/role key, or dropping `promptCacheKey` on continuations, warm probes, and failover-compatible retries on the same provider.
