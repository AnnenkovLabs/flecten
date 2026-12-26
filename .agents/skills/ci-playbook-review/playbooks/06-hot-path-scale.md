# Playbook 6: Real-Scale Desktop Freezes and Hot-Path `O(N)` (`P6`)

In `bun test`, a fixture has 3 files, 4 messages, and a `1 KB` transcript, so `O(N)` scans and subprocess spawns finish in `2 ms`. In daily desktop use, Flecten runs against `50,000` workspace files, `500` saved sessions, `10+ MiB` chat histories, and `100+ chunks/s` streams. Multiply every touched path by those numbers before approving.

## Rules

### `P6.1` Subprocess and filesystem storms on per-message or poll paths
- **Slop pattern:** Spawning `git`, `rg`, `ps`, `lsof`, or walking workspace directories on every user prompt, model turn, or UI poll tick (real incident: 12 `git` spawns + repo-map rebuild + dictionary re-indexing on every message slowed turn startup to `1,353 ms` before `perf/harness-10x` cut it to `87 ms`).
- **Required replacement:** Index once or freeze per session, cache behind explicit invalidation events, enforce strict time/entry caps (`1.5 s` / `5,000` files / `1 MiB` Git output with `AbortSignal`), and run independent I/O in parallel rather than sequential `await` loops.

### `P6.2` Multi-megabyte IPC transfers and line-limit overflows
- **Slop pattern:** Fetching or broadcasting full session histories (`sessions.get`, `events.replay`, full review/diagnostic logs) after every turn, internal wake-up (`internal: true`), or sidebar refresh when the caller only needs lightweight metadata (such as `messageVersions`, unread counts, or status badges).
  - Concrete blast radius: a `10+ MiB` session response exceeds the JSONL pipe ceiling (`MAX_IPC_LINE_BYTES` = `4 MiB` / `MAX_RUNTIME_LINE_CHARS` = `8 MiB` in `crates/daemon-core/`), dropping frames, stalling the bridge, or triggering false protocol errors in the UI.
- **Required replacement:** Serve bounded, paginated slices (`offset` / cursor) for full transcripts, expose dedicated lightweight projections for metadata refreshes, and always attach `sessionId` / `clientId` so background session traffic or errors never leak into the active thread.

### `P6.3` Uncoalesced streaming floods across IPC and reactive stores
- **Slop pattern:** Emitting one IPC frame, DOM mutation, or full array clone per streamed token, PTY byte chunk, or progress counter tick (real incident: `4,000` unbatched stream events per answer freezing the renderer).
- **Required replacement:** Coalesce high-frequency stream deltas into `~16 ms` frame batches (flushing the very first token immediately for TTFT, then batching subsequent deltas until stream end or tool boundary).

### `P6.4` Main-thread layout thrashing and `O(N)` transcript re-renders
- **Slop pattern:**
  - Re-parsing Markdown (`marked` + `DOMPurify`) across all historical messages when only the trailing streaming message changed, or bypassing thread virtualization (`ui/src/lib/thread-*`).
  - Reading layout geometry (`getBoundingClientRect`, `offsetHeight`, `scrollHeight`, ` getComputedStyle`) inside `requestAnimationFrame` loops, pointer-move handlers, or per-chunk stream callbacks (`design.md` Section 5: recompute Goo/overlay geometry strictly on selection or `ResizeObserver` events).
  - Synchronous `fs` calls (`readFileSync`, `statSync`, `execSync`) anywhere in `shell/` runtime IPC paths after startup.

### `P6.5` Leaked WebGL contexts, timers, and background animation loops
- **Slop pattern:** Mounting more than one visible WebGL context per workspace view (`Twin`, `LiveGlow`), keeping `requestAnimationFrame` shaders ticking while a tab/panel/window is hidden or idle, omitting WebGL context-loss handlers, or leaving `EventEmitter` / IPC listeners, `setInterval` pollers, and `MutationObserver`s alive after component destroy.
