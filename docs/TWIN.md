# Twin

Twin acts as a literal clone of the user. It is a separate background agent with its own context, model and tools that follows the work of the other agents, and it speaks in the chat as the user (`actor: "twin"`), wrapped in a 3D furry shader blob (`TwinBlob.svelte`). It learns from what the user corrected, calm or not, together with the work each correction was about.

## A background agent, not a gate

`crates/conversation/src/` decides when to wake Twin and where its words go. `crates/twin-agent/src/` keeps one agent session per chat. Nobody waits for it: a finished result reaches the chat at once, and a remark arrives later as an ordinary message from the user.

1. **Before work (`prepare`).** When the user gives a task and the library has cases, Twin picks the areas the task belongs to, opens the cases that fit and steers the agent before the work takes shape. With an empty library this look is skipped.
2. **During work (`checkpoint`).** Twin looks after 6 steps that change something, or after the number of steps it asked for itself (`lookAgainAfter`, 1 to 60). The agent keeps working meanwhile, so a remark about steps that have since moved on is checked once more before it is sent.
3. **At the end (`final`).** Twin checks the result itself. `revise` starts a new run in the same chat in the user's voice.
4. New words from the user cancel a look in progress, and the user's stop cancels it too. A failed look never counts as approval and never takes back finished work.
5. If the model chosen for Twin fails, the chat's own model gets the same question.
6. There are no fixed caps on rounds or tool calls. Guards stop degenerate repetition, repeated directives and unchanged output (`state: "exhausted"`). One look ends after 10 minutes.

Approvals stay in `PermissionEngine`. No case, pattern or rule can grant one.

## Tools and boundary

Twin has two general tools, `bash` and `read`, and no tool made for a single action (`crates/twin-agent/src/tools.rs`). A wake message says what changed and where to look; it never pastes the work (`crates/twin-agent/src/wake.rs`).

| Twin wants to | It does |
|---|---|
| Follow the trajectory | Searches `events.jsonl` of the chat, with full outputs in `logs/` beside it |
| See what changed | `git diff`, and the old and new text of each edit in the trajectory |
| Open a page | Runs the Chromium-based browser already installed (`TWIN_BROWSER`), saves a screenshot and opens it with `read`, or drives the page from a script |
| Remember within a chat | Writes notes to its desk, `.flecten/twin/<chat>/` |
| Recall the user's taste | Reads the library folders |

The shell exists only where the OS can confine it. On Linux `crates/exec/src/` hides the home folder, mounts the project, the session folder and the library read-only, masks protected files such as `.env`, gives Twin its own process namespace and leaves one writable folder, the desk. The project's network setting, denied paths and environment allowlist apply on top. macOS uses a Seatbelt profile with the same roots. Where no OS sandbox is available, including Windows, Twin gets `read`, `grep` and `glob` instead. Learning from imported histories always runs without network access. Twin never downloads a browser; without one it judges files and text only.

## Library

Cases belong to the person, so they live in the profile and every project shares them: `<profile>/twin/library.json`, mirrored as Markdown in `library/<type>/<subtype>/`. Switches, sources and training status stay in the project (`.flecten/twin.json`).

| Layer | What it is | How far it reaches |
|---|---|---|
| `case` | One thing that happened: what the agent did, what the user said, what it became | Only a situation of the same kind |
| `pattern` | The same thing in at least two different sessions, with the IDs of its cases | Where those cases happened |
| `rule` | Something the user said holds always or never, or wrote by hand | Its own scope |
| `hint` | A summary from before this version, without the work behind it | Points somewhere, decides nothing |

One event never becomes a principle. The model may propose a pattern, but `crates/twin-agent/src/extraction.rs` keeps it a case unless its basis spans two sessions. A `rule` from learning needs the exact words of the user that say it always holds; without them it stays a case. Newer words from the user retire a pattern or a hint, by the date they were said, whatever order histories are imported in; older words never do. Cases and stated rules stay until the user removes them, and a pattern that loses its basis becomes a case again.

Types and subtypes name the kind of work (`web design / landing pages`). They are created as needed and shared by all projects. One chat uses at most 3 types and 4 subtypes, which Twin picks itself and may change as the work changes. An entry without an area applies everywhere.

## Learning

The unit of learning is an episode: the steps before the user's words, the words, and the steps after them (`crates/conversation/src/` live, `crates/twin-data/src/episodes.rs` for imports). Tone only sets `strength`. A changed number, "1080p is enough", an option picked in a question and work accepted without comment count as much as anger. After work even a one-word message is learned; without any work before it, a message needs 12 characters.

Every entry must quote the user exactly. A quote that does not occur in its source is rejected. Imports read the tool calls of JSONL sessions (Flecten, Claude Code, Command Code, Codex, OMP), so "a bit lighter" comes with the value before and after. SQLite stores (OpenCode, Kilo, Hermes) give the previous reply but not the steps yet.

## Source Filtering, Agentic Training, and Character Controls

The Twin view mirrors the trailer layout: interactive 3D character, discovered transcript and memory sources with live session counts, training model/reasoning/variant selector, cost notice, training flow with subtle expandable agent trace, and trait editor. The character renders in real time via the v12 WebGL2 raymarched SDF shader (volumetric body, fur, eyes, paws, updated violet palette, and extended anger facial/body rig, with zero external mesh assets).

Supported transcript and memory importers (`crates/twin-data/`, `crates/twin-agent/`): **Claude Code** (sessions + `~/.claude/projects/*/memory` and `CLAUDE.md`), **Codex** (`.jsonl` and `.jsonl.zst` sessions + `~/.codex/memories` and `AGENTS.md`), **Cursor** (structured exports + `.cursor/rules`), **OMP** (sessions + `mnemopi.db` memories and `AGENTS.md`), **Kilo** (CLI/Desktop `kilo.db` SQLite, IDE task folders, and `AGENTS.md`/memory), **DeepSeek** (`.jsonl`/`.jsonl.zst`/`.jsonl.zstd` sessions + `~/.dsh/memories`), **OpenCode** (read-only SQLite v1/v2 + `instruction_entry`), **Hermes** (read-only SQLite + `~/.hermes/memories`), **Command Code** (sessions + full global and project `.commandcode/taste` category hierarchy), and **Flecten** (sessions + `.flecten/memory.json`). Discovery and ingestion strictly filter out service sessions, internal prompts, and subagents across all harnesses (such as Claude `subagents/` directories, `isSidechain`, `agentId`, and `sourceToolAssistantUUID` records; Codex `thread_source: "subagent"`, `parent_thread_id`, and non-user provenance blocks; OMP `parentSession` and nested subagent folders; Command Code `isMeta`, `isSidechain`, `isAutomated`, `agentId`, and non-user sources; OpenCode `parent_id` child sessions; Hermes `parent_session_id`, `subagent` sources, and `display_kind` delegation notices; and Flecten `_worker` sessions, `internal` runs, and Twin's own `actor: "twin"` messages).

During training, Twin processes all unread user messages and saved memories in batches without artificial session/message/character ceilings. Each batch carries the messages with the work around them (one message longer than 16,000 characters keeps its start and end, and credentials are masked), plus `bash` and `read` scoped to the project and the selected source directories for sessions that need a closer look.

Starting training expands the portrait into the full stage over `500 ms`. Redacted message preview cards (up to 16 real excerpts per import, <= 4,000 characters each, kept strictly ephemeral in memory) arc continuously into Twin along overlapping trajectories: each absorption steers gaze and paws, impulses the spring rig, and ripples across the surface without resetting velocity, settling to `100%` and a ready reaction once the backend reaches `ready`. Pause and `prefers-reduced-motion` freeze both cards and character; cancelling returns immediately to source selection.

Users can drag to rotate Twin, move the cursor to steer gaze, click or press `Enter`/`Space` to greet, use arrow keys to rotate/look, and press `Home` to reset framing. The header toggle remains reachable mid-training: switching Twin off plays an `8s` farewell sequence (`6.5s` tearful reach, `~1s` gravity-accelerated topple as the supporting paw slips, normal-axis squash on impact, delayed crest/paw follow-through, and desaturation to gray over `2.4s`, persisted in `twin.json` so restarts render the resting gray pose directly), while toggling back on interrupts the fall and lifts Twin back up in color with hearts over `3.2s`. Disabling cancels active training while keeping already saved traits.

Rendering pauses off-screen and in hidden windows; thumbnails draw static poses, internal resolution scales with load up to `512 px` at max `1.5` DPR and `24 fps`, WebGL resources release on unmount, and a static WebP fallback covers pre-first-frame or lost-context states. Interacting with the 3D character makes zero model calls.

Newly learned cases activate Twin automatically on completion and support CAS editing/deletion (`expectedRevision`), plus zero-model manual lessons from IDE code diffs (`twin.teach`). Twin can also be enabled before training; it then judges by the current messages alone. Twin answers with a single JSON object (raw or inside one CommonMark code fence) validated by Zod. A malformed look gets one request to repair its shape. Spend is recorded even when a response is rejected, and entries appear only after an atomic disk commit.

## Storage, Budgets, and Protocol

- **Persistence**: `library.json` in the profile (up to 1,000 entries and 50,000 processed hashes, written under a lock so two projects never overwrite each other) and `.flecten/twin.json` in the project (schema v3). When the library is full, the oldest hints leave first.
- **Migration**: a version 2 project file is copied to `twin.json.v2.bak`, its traits move to the library as hints, and its processed hashes are dropped so the same history can be read again with the work in it.
- **Training batches**: up to 120 messages or 80,000 characters each, including the work around them.
- **Wake message**: the latest 16 user messages (up to 10,000 characters), the task, the reply as shown in the chat, the list of areas and the rules that apply everywhere. Long messages are cut, never rejected.
- **Accounting & RPC**: Twin's looks, live learning and the runs they start roll up into the shared chat budget (imports are tracked separately) via `twin.get`, `scan`, `train`, `cancel`, `configure`, `review`, `update`, `forget`, `teach`, and durable `twin.activity` events.

"Training" builds a library of cases rather than fine-tuning model weights. Automated suites verify routing, isolation, learning boundaries and loop halts; they do not measure how often Twin agrees with a person.
