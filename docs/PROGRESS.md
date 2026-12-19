# Task progress

A progress snapshot answers three different questions. What has been reported complete? How far along does the work appear? Has the result been accepted? Only the last question can release 100%. Progress is advisory and never controls the loop, retries, billing limits or acceptance.

## In the desktop app

Agent chat and the IDE sidebar share one progress row above the composer. Turn off **Task progress bar** in **Settings > Appearance** to hide it in both views. The checklist and the underlying estimate remain available. The label follows the active item, review or attention state. If a checklist exists, its disclosure stays on the left. The percentage opens details on hover, keyboard focus or click. Escape closes them. On narrow panes the counts move into the details. Work cycles stay there even in wide panes.

The row uses the session snapshot and a local clock. Time estimates cover remaining items up to review and disappear when the interval expires. Waiting and recovery use the warning color and a specific reason. Only a verified result gets a green check. The outcome stays briefly after the run, longer while inspected, and is suppressed when reopening settled history. Reduced motion skips sliding digits, animated fill and the exit slide.

## Client contract

Listen for parent `task.progress` events in the same stream as `task.budget`. Import `TaskProgressSchema` and `projectTaskProgress` from `shared/task-progress.ts`. Use journal sequence for live ordering and keep the highest `progress.revision` per `(sessionId, taskId)` when reconciling history. A new ID resets the bar. A new Talker message does not imply a new task.

```ts
const snapshot = TaskProgressSchema.parse(event.progress);
const { value, percent, elapsedMs, eta } = projectTaskProgress(snapshot, Date.now());
```

Project locally while visible. There are no polling calls, token deltas or timer writes for the bar. Use a nondecreasing clock, clamp to the last displayed value within a task across network delay and reconnects, and stop projecting on any settled status. Display untrusted `step` as plain text. Localize labels in the client.

| Field | Interpretation |
| --- | --- |
| `phase` | `working` or `reviewing`. A revision may return to working. There is no prescribed sequence of activities. |
| `basis` | `activity` for an unknown scope, `model` for an advisory sample without a count, `criteria` or `steps` for measured coverage, `review` for final gates. |
| `confirmed`, `value` | Fractions in [0, 1]. Confirmed tracks credited items and final proof. Value includes estimated effort and bounded drift. The percent is an estimate even when item counts are exact. |
| `detail` | Exact counts for reported items or gates. Files count distinct known paths (up to 2,000 per run). Rounds count productive batches. Never invent a total for files or rounds. |
| `estimate` | Optional raw model percent, confidence and timestamp. It cannot complete a task. Render the projected value, not this raw sample. |
| `at`, `startedAt`, `activeMs` | Epoch milliseconds for timestamps. Active time excludes blocking waits and downtime. |
| `eta` | Optional remaining active milliseconds for open items, based on the fastest and slowest of the last five samples after at least two updates. Excludes final review. Hide when absent or expired. |
| `attention` | `approval`, `question`, `retrying`, `check_failed`, `failing`, `looping`, `repairing` or `revising`. Use a localized label, with `until` for a known retry time. No drift during trouble. |
| `status` | `running` and `waiting` are live. `complete`, `unverified`, `stopped` and `failed` settle the current run. An unverified result may still be useful. |

## Evidence and boundaries

A single chat starts on an external run. A dual chat follows the assignment ID from `worker.acceptance`. Talker updates and child plans do not earn Worker credit. Multiple explicit criteria take precedence over an optional `todo`. A legacy brief needs neither. One successful batch of parallel reads counts as one productive round. Successful delegates and completed pages also signal activity. Without a denominator the display advances with diminishing returns proportional to `rounds / (rounds + scale)`. Scale starts at six and uses the median of up to 21 previous completed tasks in the chat after three samples, with a minimum of two.

Open items divide remaining work credit. Reopening preserves the displayed floor and invalidates earlier checks and approvals. Work uses 85% of the headroom up to 95%. Local drift approaches 80% of the distance to the next increment. These are initial display parameters, not calibrated accuracy claims. During blocking questions or approvals the active clock and drift freeze until the last response. Background questions do not block. Startup settles orphaned snapshots as stopped. Resume keeps ID, display floor, rounds, active time and revision order. Timing samples and file sets start fresh.

An approved result requires a passing final Twin decision to reach 100%. Twin looks after the result is already in the chat, so a dual chat keeps the task open until that look ends. A disabled, skipped, failed or exhausted reviewer cannot confer the last gate, and does not take the result back. A task with no observed edits or checks can finish on acceptance and Twin alone, including research, translation or a text answer. Explicit edits, observed shell changes and child edits require a subsequent successful check. A foreground `bash` or `terminal` run marked `verification: true`, verified outputs, a consumed shadow check or the harness Stage 0 check can qualify. A check needs an actual zero exit and success. An unmarked successful listing supplies no proof. A later detected edit or failed verification invalidates the check. The tool author identifies intent, so this does not prove test quality. Unobserved mutations outside the tracked tools cannot be certified. An approved result missing proof settles at 95%. Stops, errors and unconfirmed results preserve the reached value.

## Optional model estimate

The core branches from a just-served tool turn before executing its new calls. It copies the input message list and appends [a temporary measurement prompt](../prompts/task-progress.md). The system, tools, reasoning settings, images, model and cache key stay in place. Only the branch sees the suffix. Its output never becomes an assistant turn, tool execution, transcript entry or future prefix. Structured estimates and usage are recorded. A probe has no fallback route or application retry. Set `FLECTEN_NO_PROGRESS_PROBE=1` to use event-only estimates.

The first sample needs at least 30 active seconds, two productive rounds, a cache key, 768 tokens of output room and a primary receipt with at least 75% cached input. Later samples require 90 additional active seconds and two more productive rounds. One sample may run at a time, up to four per execution, with a 12 second deadline and 256 requested output tokens. Token or cost limits disable sampling. Waiting, revision, stop and review cancel pending work. Malformed, low-confidence, stale, truncated or tool-bearing replies cannot advance the display. One medium or high confidence estimate may advance at most 8 or 15 percentage points respectively. It cannot close a criterion. A cold or missing sample receipt disables further samples for this run. Normal usage events with `purpose: "progress"` include cached tokens. Missing receipts use `usage.unavailable`.

Cache reuse is an opportunity. Matching prefixes do not guarantee a hit, and a miss may bill the full input. Compare cached and input tokens per purpose before claiming savings. See [OpenAI prompt caching](https://developers.openai.com/api/docs/guides/prompt-caching/) and [Claude cache invalidation](https://platform.claude.com/docs/en/build-with-claude/prompt-caching).

## Evaluation

The separation between estimated and confirmed progress addresses [stale plan reports](https://github.com/openai/codex/issues/21327) and [stage-dependent self-report errors](https://arxiv.org/abs/2609.08589). [Progress perception research](https://chrisharrison.net/index.php/Research/ProgressBars) motivates testing pauses and jumps separately from estimation error.

Unit tests cover projection, growth, stalls, uncertainty and cancellation. Scripted integration tests exercise the production streams, accounting, replay, restart, approval and rework. To calibrate, replay held-out research, writing, code and mixed tasks by model and duration. Compare the same event sequences with and without samples. Measure false completions, regressions, time at the cap, ETA coverage, error against independently labeled milestones, and incremental cached and uncached cost. Elapsed-time fraction alone cannot establish work completed.
