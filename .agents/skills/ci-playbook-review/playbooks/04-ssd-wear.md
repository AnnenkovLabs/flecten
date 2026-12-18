# Playbook 4: SSD Wear, Write Amplification, and Fsync Storms (`P4`)

A classic AI-agent storage bug (seen in both Codex and Antigravity ecosystems): implementing persistence by serializing the entire state/session/index array from byte 0 and `fsync`-ing on every event, streamed chunk, or poll tick. On 3 test events it takes `1 ms`; in real daily use it writes tens of gigabytes per hour and prematurely wears out the user's NVMe SSD.

## Rules

### `P4.1` Full-file rewrite-from-zero (`O(N^2)` bytes) on high-frequency events
- **Slop pattern:** Calling `atomicWrite`, `writeFile`, `writeFileSync`, or rewriting a full JSON/JSONL/SQLite blob of size `O(N)` on every streamed delta, tool output line, progress tick, or individual turn/message event (`events.jsonl`, `sessions/index.json`, `reviews/<id>.json`, `memory.json`, `twin.json`, `diagnostics/*.jsonl`, `queue.json`).
  - Watch closely for derived workspace-wide files (like `sessions/index.json` holding hundreds of sessions, or `twin.json` holding `50,000` processed hashes): rewriting a `500 KB` file 200 times per run writes `100 MB` + 400 `fsync` barriers for a single chat.
- **Required replacement:**
  - Event and diagnostic streams (`events.jsonl`, tool output logs, PTY logs) MUST stay strictly **append-only** (`FileHandle.appendFile` / streaming writes) with bounded rotation (`MAX_LOG_BYTES`).
  - Derived indexes and snapshots (`sessions/index.json`, review progress snapshots, UI state caches) MUST coalesce/debounce in memory (skipping intermediate overtaken versions, as in versioned write queues, and batching bursts) and flush only on coarse lifecycle transitions (`session.started`, `session.finished`, `run.interrupted`, graceful shutdown) or a bounded timer.

### `P4.2` `fsync` and directory-`fsync` storms
- **Slop pattern:** Using `atomicWrite` (which allocates a `.tmp` file, writes full bytes, `fsync`s the file, `rename`s, and `fsync`s the parent directory) or `append(..., { fsync: true })` inside tight loops, per-chunk streaming handlers, derived cache updates, or background metadata refreshes.
- **Required replacement:** Reserve synchronous `fsync` durability strictly for primary source-of-truth commits where power-loss data loss violates `ARCHITECTURE.md` Section 3 (confirmed durable turn events, explicit config saves, user queue mutations, page archive commits prior to transcript replacement). Derived caches and reconstructible indexes must never force per-event hardware flush barriers.

### `P4.3` Redundant writes without dirty-state or content-hash checks
- **Slop pattern:** Re-saving config, model catalog baselines, Twin state, session state events (`session.state`), checkpoints, or draft records when the logical payload has not changed, or re-writing identical binary blobs instead of content-addressed existence checks (`objects.ts` checking `lstatOrNull(path)` before `atomicWrite`).
- **Required replacement:** Fingerprint or compare canonical state before touching the disk (as `SessionLogs` does for `durableStateKey`, skipping transient `phase: "writing"` ticks and unchanged state snapshots).

### `P4.4` Unbounded temp-file, checkpoint, or shadow-git churn
- **Slop pattern:** Writing full working-tree copies, unpruned diagnostic bundles, screenshots, or oversized tool outputs on every command without enforcing byte/file caps (such as `ShadowGit` `50,000` paths / `256 MiB` index cap and `128 MiB` diff cap) or leaving `.tmp` artifacts behind on aborted `AbortSignal` paths.

### `P4.5` Unthrottled renderer/profile storage writes
- **Slop pattern:** Flushing composer drafts, editor buffers, layout geometry (`window-state.mjs`), or Kanban pan/zoom state to Chromium profile storage or disk on every `keydown`, `input`, `scroll`, `mousemove`, or `resize` event.
- **Required replacement:** Enforce a non-sliding burst throttle (`>= 200 ms`, flushing immediately only on chat/project switch, blur, hide, send/clear, or window close) and skip writes when serialized state equals the last persisted snapshot.
