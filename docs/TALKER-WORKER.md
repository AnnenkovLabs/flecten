# Talker and Worker

New chats run the dual-role **Talker + Worker** architecture by default, controlled by **Separate conversation from execution** under **Settings > Models** (toggling applies to newly created chats). Talker converses directly in the user's language, loads skills, answers questions or streams short HTML `<status>` updates during execution, and renders an HTML `<summary>` exclusively for the final accepted task deliverable, eliminating separate translation calls. Worker receives structured assignments, executes tools, and reports results in plain Markdown.

**Settings > Models** configures the primary model (used in single-agent chats), dedicated **Talker** and **Worker** overrides, per-subagent-role models, and the **Vision** fallback model. In dual-role chats, the composer model picker sets Worker for that chat while Talker uses its configured model; an unset Worker inherits the primary model, and an unset Talker inherits Worker. Subagents resolve role-specific overrides first, then their agent definition, then the caller's model; Vision runs only when the active model lacks native image input.

Splitting roles isolates verbose tool context from user conversation rather than guaranteeing lower spend on short tasks: both loops consume tokens, tracked on separate **Talker** and **Worker** lines in context details (the top-level context indicator reflects Talker).

Each row in **Settings > Models** exposes its own `reasoning` selector populated from model metadata (boolean thinking toggle where applicable, disabled when unsupported). Changing reasoning on an inherited Talker or Worker row promotes the resolved model into an explicit role setting; resetting restores inheritance alongside reasoning and variant defaults. When left unset, Talker and Vision send requests without reasoning rather than inheriting an expensive Worker thinking budget, whereas primary, Worker, and subagent runs use the model/provider default. Vision maintains its own pricing and cache key independent of Worker settings.

## Conversing During Execution

Talker acts as a semantic compiler (resolving user slang, shorthand, and implicit references through the term dictionary, project memory, and conversation history) and coordinates Worker through the `worker` tool:

| Operation | Argument | Behavior |
|---|---|---|
| `start` | `task` or `assignment` | Launches an asynchronous Worker run with a dense compiled English brief (`task`, focused on taste, user intent, and the real end result rather than verification checklists) or structured `assignment` and returns control to Talker immediately while preserving the latest raw user quote in `userConstraints`. |
| `steer` | `message` | Delivers updated guidance at Worker's next safe turn boundary without interrupting an in-flight command. |
| `resume` | none | Resumes an unfinished assignment with preserved criteria and blockers after re-checking workspace state. |
| `status` | none | Returns current Worker phase and latest result summary without dumping raw logs. |
| `stop` | none | Cancels Worker immediately via its `AbortSignal`. |
| `kill` | `incidentId` | Closes only the Worker PTY identified by an active silence, input or timeout alert. |
| `rollback` | `checkpointId` | Undoes the latest observed file or shell checkpoint of this unfinished assignment while idle. |
| `restart` | `incidentId`, `message` | Interrupts a looping Worker once and resumes its assignment with a new direction and fresh acceptance criteria. |

At most one Worker runs per chat at a time (calling `start` while active is rejected in favor of `steer`). Talker has read/search tools and `skill` access, delegating all file mutations and shell execution to Worker (which enforces project instructions, permissions, sandboxing, and gates; Worker also sees the skill catalog and can load skills itself). While Talker writes the brief, [background selection](EXTENSIONS.md#background-selection) picks skills for the Worker and appends them to its first request or the next step.

## Worker pacing

Talker interprets timing requests in the user's language. On `start` or `resume` it can supply `mode` (`standard` or `sprint`) and `seconds` (1 to 86400). `mode` is the pace. `seconds` is a target in a sprint and a limit at the standard pace.

| The user says | Talker sends | Worker |
| --- | --- | --- |
| "сделай быстро" | `mode: "sprint"` | Cuts everything but the result, aims at 120 seconds |
| "сделай за пять минут" | `mode: "sprint"`, `seconds: 300` | Cuts everything but the result, aims at 5 minutes, keeps working past them |
| "работай три часа" | `mode: "standard"`, `seconds: 10800` | Works at full depth, stops after 3 hours |
| Nothing about time | Neither | No pace change and no limit of its own |

A duration without `mode` is a limit at the standard pace. It never selects sprint. A sprint is never stopped by its own time, because half a result is slower than a late one. Both modes respect the configured wall-clock limit, token budget and cost budget.

The clock starts at delegation. The runtime adds a line like `[time: now=2026-12-19 01:04, elapsed=42s, left=1m18s, mode=sprint]` after the final tool result in each batch. Unlimited runs show `left=unlimited`. A sprint past its target shows `left=0s, over=35s`. This model-facing line leaves the raw tool output and the system prompt intact. Talker, single-role chats and subagents get the same line from a clock of their own. A subagent starts with the time its parent has left and keeps its pace. It shares the target of a sprint and the deadline of a limited run.

A limited run is told its limit up front. In standard mode the text says that the limit is not a request to hurry. Sprint asks Worker to take the shortest path, skip tests, type checks, linters, builds and reviews unless the task itself asks for them, and split large work between parallel subagents. The runtime also skips its own project check and diff critic. The report says that the result was not checked. Sprint lowers an explicitly selected reasoning effort by one supported level when available and keeps the selected provider. An unspecified effort stays at the provider default.

When a limit expires, the existing run budget aborts the active stream or foreground tool. Expiry is reported as a budget stop. Time spent on Twin revisions and watchdog restarts counts against the same deadline. Subagents stop with it. The clock does not terminate independent jobs, bound the time of a separate Twin request or limit the final Talker response. An explicit resume starts a fresh run.

## Watchdog and recovery

Each conversation inside the workspace runtime watches its own Worker. Monitoring uses typed signals and a timer, with no model calls for polling. The first alert of each kind in an execution reaches Talker at the next safe boundary or wakes it immediately when idle. `worker status` exposes live incidents under `watchdog`, the current clock under `time`, and the latest observed checkpoint ID when available.

- A running interactive terminal with no output for 30 seconds raises `silent_pty`. Actual PTY output resets the timer. The terminal's existing input probe and command timeout can also raise `waiting_input` and `timeout`. Silence alone never kills a process. Kill takes a live incident ID. Output, a replacement command, exit and stop invalidate stale handles.
- Repeated failing commands, redundant reads and unchanged polling trigger the loop guard after three consecutive matches. Existing oscillation and edit reversal checks also feed `doom_loop`. A new approach can be steered without interruption. Restart requires an active loop incident and no pending approvals, jobs, active terminals or provider wait. It preserves the assignment, prior history and original deadline.
- A typed rate-limit retry raises `rate_limit` with the next retry time. HTTP retries and model failover report the wait before sleeping. The existing provider retry policy owns backoff. When Talker shares an active provider limit the incident stays visible in status without starting another throttled request. Restart cannot bypass it.

Rollback requires an idle, unfinished assignment with no active jobs and a complete, finalized checkpoint owned by its Worker. The runtime checks write restrictions, skips later edits using the checkpoint store's conflict checks and invalidates acceptance evidence. It never forces a restore. Interrupted restores can leave a partial result. Review the workspace before resuming. Live incident handles and the rollback capability expire with the runtime. Manual checkpoint operations remain available.

## Assignments and Runtime Acceptance

`task` provides a direct, zero-ceremony compiled brief (automatically preserving the user's latest verbatim quote in `userConstraints`), while `assignment` works uniformly across coding, research, writing, math, media, and desktop tasks when distinct `acceptanceCriteria` (`"tool_result"` or `"model_assertion"`), `expectedOutputs`, or step boundaries add clarity.

Runtime acceptance automatically binds observed successful tool results from the current revision to open criteria on Worker completion, while rejecting completion when a `"tool_result"` criterion has no successful tool execution in the active revision. Worker can also call `criterion` explicitly to inspect criteria, bind a specific tool call ID, or mark an item `blocked` (with cause and required next action). User steering or Twin `revise` feedback bumps `revision` and reopens criteria so stale evidence from a superseded direction no longer counts. Acceptance state persists via `worker.acceptance` events and blocks Talker from emitting a final completion summary while Worker is still running or while criteria remain `open`/`blocked` (Talker may still report status in plain Markdown).

For modules, tool schemas restrict Talker to `list`, `status`, `tools`, and `read`, reserving `activate`, `call`, and `deactivate` for Worker while binding both roles and the **Computer** workspace tab to the same shared module instance (human Computer previews use a separate observation ID at one in-flight refresh at a time so they never overwrite Worker's action observation ID).

Users can message Talker mid-stream: **Send** steers Talker at the next step boundary while Worker keeps running uninterrupted, **Queue** holds the prompt for a subsequent run, **Stop Worker** aborts only Worker, global **Stop** halts both loops, and per-card cancel targets that individual tool call.

Worker can call `ask_talker` (a single tool-free call to Talker's model with recent dialogue context, billed to the shared chat ledger) to clarify already stated user intent, or `ask` when genuine new user input is required. Each Talker turn occupies its own chronological slot between Worker tool cards without overwriting earlier commentary (`message.started` anchors position even if Worker starts another call mid-stream, and adjacent tool cards stack tightly while preserving 40 px hit targets).

## Unified Agent Experience

Although Talker and Worker run as two isolated sessions under the hood, the interface presents them as one cohesive agent:

- Talker speaks to the user in the first person without mentioning Worker, Talker, briefs, or internal handoffs.
- Worker reasoning, real tool calls, live command output, file diffs, and errors project directly into Conversation's collapsible `RunGroup` activity trace (folding consecutive `read`/`grep`/`glob` streaks and showing changed file chips identically to single-agent mode), with no separate Worker tab in the workspace header.
- Internal coordination tools (`worker`, `ask_talker`, `criterion`, `context`) are hidden from the user-facing activity trace and pending-call previews so execution plumbing never clutters the thread.
- Every Worker tool call still receives a random chat-scoped ID (`w_<uuid>`) so any explicit `[[w_<uuid>]]` reference embedded in Markdown prose resolves to its live interactive card without duplication.
- When Talker and Worker use the same provider and model, token usage merges into a single model row in the context popover; distinct role models remain itemized. Only Worker compacts (both automatic compaction and manual `/compact`); Talker always keeps its full uncompacted conversation history so user intent and dialogue stay intact, and the top-level context meter tracks Worker's compactable context once execution starts.

Worker progress notifications to Talker coalesce via `WorkerProgressScheduler` to at most one automatic wake-up every 2.5 minutes (completion delivers immediately), passing completed tool/milestone digests, mirrored call IDs, and bounded untrusted summaries while keeping raw logs out of Talker's context window and preserving the user's raw prompt history untouched.

## Persistence and Crash Recovery

Talker and Worker serialize writes through one shared conversation event queue in exact real-time arrival order, wrapping Worker events inside parent `worker.event` envelopes so reopening restores identical card IDs and rebuilds Worker's context independently of Talker's chat transcript. `session.started.role` pins chat architecture at creation time (`conversation.enabled: false` preserves single-agent mode for new chats while existing chats keep their original loop). After an unexpected crash, an unfinished Worker run is marked interrupted and never replays shell commands blindly on `resume`.

## Verification

Covered by `tests/integration/worker-supervision.test.ts` (sprint, abort, silent PTY, recovery, rate limit and three parallel worktrees), `tests/integration/conversation.test.ts` (concurrent chat during live shell execution, steering, card cancellation, stop, replay), `tests/integration/conversation-modules.test.ts` (shared Computer runtime, takeover, stop, Talker schema restriction), `tests/unit/worker-mirrors.test.ts` (reference parsing and event projection), and `tests/e2e/conversation.spec.ts` (settings, sidecar, live output streaming, mirrored cards, and session reopen in headless Electron at `1480x940` and `1180x640`).

## Worker Context Pages

Worker uses `context` (`op: "compact"` or `"complete"`, plus archive `list`, `read`, `search`) to compact completed logical blocks at natural boundaries without mandatory page-opening ceremony: `compact` archives the full segment to `.flecten/sessions/<chat>_worker/pages/` and replaces active history with its structured summary immediately, even when context utilization is low. Short single-block tasks can complete directly without an extra compaction round-trip. When blocked by an external dependency, `context block` records cause, evidence, and next action, returning a blocker report to Talker so the next run resumes cleanly.
