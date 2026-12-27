# Protocol

## Service

The core exposes a single interface:

```ts
interface HarnessService {
  send(command: Command): Promise<unknown>;
  subscribe(listener: (event: Event) => void): () => void;
}
```

Everything else is an adapter: the runtime process behind the `flectend` daemon and direct in-process calls in tests. All sidecar commands are listed in `shell/agent-commands.json`, and core events are defined in `crates/events/src/event/kind.rs`. `bun scripts/docs-check.mjs` cross-checks this document against both sources in both directions: any undocumented command/event or stale table row fails CI.

## Transport

A workspace runtime, the sidecar (`dist/flecten-agent`), speaks newline-delimited JSON on its pipes (one JSON object per line). The `flectend` daemon starts one runtime per open folder and relays the same JSON documents to its clients over HTTP, server-sent events and WebSocket; the Electron shell is one of those clients. Addresses, authentication, cursors, reconnects and daemon refusals are described in [DAEMON.md](DAEMON.md); this document describes the messages themselves.

- Commands arrive on `stdin`, events and responses write to `stdout`, and diagnostics write to `stderr`.
- Any command may carry a string `requestId`. When present, the sidecar replies with a `response` carrying the same `requestId`: `ok: true` plus the fields listed under **Response**, or `ok: false` and `error`.
- Without `requestId`, no `response` envelope is sent. Validation failures emit `invalid_input`, except for `run` payloads with a validated `sessionId` or `clientId`: these emit `run_failed` with those IDs so clients can identify the rejected send.
- `run` and `hello` stream their results as events (`session.started` onward, or `status`). With a `requestId` they are acknowledged with a bare `ok: true` as soon as the command is accepted, so a correlated command always gets exactly one `response`. `stop` with `requestId` also acknowledges the command and returns canonical session `state`.
- Error messages pass through `redact` so API keys and tokens never reach the window or logs.

```json
{ "type": "checkpoint.list", "requestId": "r7", "sessionId": "s_1" }
```

```json
{ "type": "response", "requestId": "r7", "ok": true, "checkpoints": [] }
```

```json
{ "type": "response", "requestId": "r8", "ok": false, "error": "id is required" }
```

Each project is served by a single live core process. On startup, the sidecar acquires `.flecten/sidecar.lock` (PID, token, start timestamp; created atomically via hard link), opens a private local IPC broker (owner-only Unix domain socket or Windows named pipe authenticated by a 32-byte secret and `protocolVersion`), and publishes the endpoint into `sidecar.lock`. A second sidecar on the same workspace attaches to the running broker over that local socket instead of spawning a competing runtime: command responses route strictly to the calling client by `requestId`, while live session events and mutating status updates fan out to all attached clients. If the primary exits while secondary clients remain open, an attached client seamlessly promotes itself to primary (or re-attaches to the new primary). Locks held by dead PIDs are reclaimed immediately; only a live unattachable lock held past 5 seconds emits `error` with code `project_locked` and exits without Electron restart-looping it. On read-only filesystems, the core runs lock-free.

The Electron shell validates every command before forwarding it: JSON object, `type` in `shell/agent-commands.json`, string `requestId`, `prompt` <= 200,000 characters, and raw line <= 4 MiB. The daemon repeats the envelope check (object, known `type`, string `requestId`, body <= 4 MiB) for every client. The sidecar re-validates every field at its own boundary (`crates/app/src/sidecar/`): `text` and `prompt` <= 200,000 characters, plus typed IDs, numbers, and arrays.

## Pre-Launch Migration

Before starting the normal core service, the sidecar may emit `storage.migration` events matching `shared/storage-migration.ts`: `version`, `phase`, `step`, `completed`, `total`, `paths`, `backups`, and optional `currentPath`, `error` and `damaged` (the `path` of a record that cannot be read, and `canRepair`). Phases are `required`, `running`, `failed`, and `complete`. While migration is pending, `hello`, `status`, and `storage.status` return the current migration snapshot and all other core commands are blocked. `storage.migrate` acknowledges startup immediately and streams progress via events (duplicate calls while running are idempotent). `storage.accept` is valid after `complete`, re-verifies published data, records acceptance durably, and boots the core; the UI modal closes only once a live core `status` arrives.

The migration transaction log at `.flecten-migration/v1/state.json` advances through `planned`, `backed-up`, `merged`, `verified`, `retiring`, `retired`, `published`, and `ready`. Each source records a content `scope` (`durable` for new plans; legacy transactions without `scope` default to `full`). Prior to `retiring` (while all source stores remain in place and no `retired-*` directory exists), a legacy `full` plan upgrades automatically to a `durable` revision without walking rebuildable trees: the exact prior state is preserved via an immutable `state-N-full.json` link, existing backups stay untouched, and the upgraded plan writes into `originals-N`. Once `retiring` begins, full-scope checks stay pinned. `originals/current` and `originals/legacy` backups are verified by SHA-256 within scope, original directories are preserved intact as `retired-current` and `retired-legacy`, and publication uses atomic directory renames with `fsync`. Interrupted runs resume automatically on restart, unaccepted completions re-open the confirmation screen, remembered accessible projects migrate together without recreating deleted folders, and discovery inspects only metadata directories of selected and remembered roots rather than crawling user trees.

File reads and copies run with bounded concurrency of 16, copying via open file descriptors with per-file `fsync` and directory sync before advancing stages. SHA-256 manifests verify backups, staging, and pre-retirement sources. `durable` plans skip enumerating, hashing, or copying rebuildable `shadow`, `cache`, `diagnostics`, and `sidecar.lock` data, bounding migration time regardless of shadow Git size. Verification caches apply only within a single locked invocation and re-run after restart; `storage.accept` holds locks across all pending stores from verification through durable acceptance writes. Benchmark isolated stores via `bun scripts/measure-storage-migration.ts` (`--source` tests an isolated copy of a target directory).

Disjoint sessions merge cleanly, preserving identical files and verified journal prefixes without rewriting user prompts, whereas conflicting substantive files halt migration with paths to preserved originals. Checkpoint objects and manifests are always copied and verified byte-for-byte. Disk-full errors, permission failures, active competing sidecars, or corrupt state transition to `failed` rather than producing an empty store, and `Retry` never resolves data conflicts automatically. Accepted workspaces skip stale manifest checks on subsequent boots, and backup directories are never auto-deleted (crash safety covers `SIGKILL`; power-loss durability depends on OS/drive `fsync` semantics).

## Tasks and Routing

Multiple tasks can run concurrently up to `sessions.maxConcurrent` (default `4`). Each task is an isolated session with its own queue, pending approvals, background jobs, and budget.

- Commands marked **Session: yes** accept `sessionId` and fall back to the focused session when omitted.
- `approval.respond`, `approval.allowAll`, `approval.denyAll`, `question.respond`, and `question.dismiss` without `sessionId` resolve the owning session by request `id`, routing responses from any window to the session that requested them.
- Every task event carries `sessionId`, and background job completion notices route exclusively to the session that spawned the job.
- Sending a second `run` to an already active session fails with `a run is already active`; use `steer` or `queue.add` while a run is in flight.

## Event Ordering and Replay

`sessions.get` returns visible events alongside `messageVersions` ordered by user turns (`messageId`, 1-based `current` index, and opaque `variants` IDs). `sessions.edit` preserves the prior continuation branch, keeps the history prefix before the edited message, and starts a new run with updated `text`, replying once `session.started` is persisted so clients refresh from journal + live replay without issuing a second `run`. `sessions.branch` switches to a saved variant along with its latest nested continuation.

`messageVersions.attachments` lists stored attachment metadata (`id`, `name`, `kind`, `size`, optional `inlineImageLabels`). The editor reserves the labels of retained images when adding new ones. Legacy unindexed snapshots appear as a single grouped attachment and may carry several labels. On `sessions.edit`, `retainedAttachments` selects which prior attachments and context references carry over before appending new `attachments` and `contexts` (`[]` drops all prior attachments; omitting `retainedAttachments` replaces only the arrays explicitly passed). IDs and newly attached files are validated and persisted before branching; `model.set` commits model changes prior to editing, and `reasoning` sets the new run's level.

`run`, `queue.add`, `steer` and `sessions.edit` accept an optional `inlineImages` array of up to 100 entries `{ start, path, label? }`. The zero-based UTF-16 offset points at the atomic `@path` in the original prompt or text. The chip must match an independently supplied image in `attachments`; a position alone never loads a file. Only the model view replaces a bound chip with its label (for example `Image 2`) and image or vision description. Saved media retain placements. Unpositioned attachments and those whose tokens no longer resolve follow the text as before.

History edits and branch switches are rejected while the agent is running or when queued messages, pending approvals, background jobs, or active subagents exist. `history.edited` and `history.selected` persist in the durable journal without appearing in visible UI event projections, and switching conversation branches does not revert workspace files.

When translation is enabled, `session.started.prompt` keeps the user's original message verbatim while `input.translated` records English `input`, detected `language`, and actual compiled `system` stamp. `message.finished` stores canonical English `text`, `reasoning`, and `summary` alongside translated `display` fields for the UI (similarly, `context.compacted.displaySummary` is separate from canonical `summary`): model replay reads canonical English, while the renderer shows `display` (falling back to canonical text and emitting `translation.failed` if back-translation fails). `usage` events with `purpose: "translation"` or `purpose: "vision"` carry `provider`, `model`, and `durationMs` billed at that model's rates.

- Every wire event carries a process-wide monotonically increasing `seq`.
- Per-session events arrive in causal order; `tool.finished` emits as calls complete while tool results enter model history in invocation order.
- `events.replay` returns events for the active (or latest) run starting from its `session.started` (a continuing task may also carry its preceding progress snapshot): `{ "replay": { "sessionId", "events", "seq", "running" } }`. Streaming deltas for already completed messages are omitted because `message.finished` carries the full text.
- Reconnecting or secondary windows apply `replay.events` and ignore live events with `seq <= replay.seq`, preventing dropped or duplicate deltas.
- Up to 32 recent sessions (up to 20,000 events per run) stay buffered in memory; full histories live on disk and `sessions.get` loads the active conversation branch.

```json
{ "type": "events.replay", "requestId": "r9", "sessionId": "s_1" }
```

## Commands

| Command | Session | Fields | Response |
|---|---|---|---|
| `atlas.tree` | no | `space` | `AtlasTree` with root, existence and entries |
| `atlas.read` | no | `space`, `path` | `AtlasDocument` with text, revision, backlinks, outdated sources and proposal count |
| `atlas.write` | no | `space`, `path`, `text`, `expectedRevision` (null to create) | `revision` |
| `atlas.move` | no | `space`, `from`, `to` | ACK after moving and updating wiki links |
| `atlas.delete` | no | `space`, `path` | Trash item `id` |
| `atlas.trash.list` | no | `space` | `items` containing `AtlasTrashItem` records, newest first |
| `atlas.trash.restore` | no | `space`, `id` | Restored `path` |
| `atlas.search` | no | `query`, `space?`, `limit?` | `hits` across selected or both spaces, titles first, default limit 30 |
| `atlas.link` | no | `space`, `path`, `sessionId` | ACK after linking the session once |
| `atlas.image.add` | no | `space`, `path`, `name`, `data` (base64, at most 10 MB) | `name` of the picture written beside the page |
| `atlas.board.get` | no | `space`, `path` | `AtlasBoard` with cards |
| `atlas.board.save` | no | `space`, `path`, `board` | `revision` of the saved `board.json`; a `board.revision` that no longer matches is a conflict |
| `atlas.card.save` | no | `space`, `board`, `card` | `revision`, checking the supplied card revision |
| `atlas.card.delete` | no | `space`, `board`, `id` | Trash item `id` |
| `atlas.proposals.list` | no | `space?`, `path?` | `proposals` awaiting review |
| `atlas.proposals.accept` | no | `id`, `text?` | `revision` after applying the proposal or edited text against the base revision |
| `atlas.proposals.reject` | no | `id` | ACK after discarding the proposal |
| `atlas.unfinished` | no | none | `items` for unfinished sessions and unapplied sandboxes |
| `atlas.import.kanban` | no | `state` | `boards` with id, space and path for each new board |
| `flamewake.state` | no | none | Daemon snapshot with `status` (missing, off, starting, on, failed), `error` or null, and `history`, which starts with `models`, the models Flamewake can use |
| `flamewake.enable` | no | `on` (boolean) | Save the switch and return the same snapshot |
| `flamewake.ask` | no | `ask` (`FlamewakeAsk` in `shared/flamewake.ts`) | ACK. Only the daemon sends `ready`. Setting `key` stores the Fireworks key in profile secrets |
| `computers.list` | no | none | `self` (`name`, `version`, `load`, read while another computer is online) and `computers`, the added computers (`ComputersState` in `shared/computers.ts`). The `computers.*` commands are answered by the daemon, not on a server. A failure also carries `code`, a `ComputerErrorCode`, when there is one |
| `computers.projects` | no | `known?` (computer id to `revision`) | `computers`: per computer its `id`, `revision`, `activityRevision`, saved folders (`projects`, left out while `known` names the current `revision`) and what runs or waits in them (`activity`) |
| `computers.pair` | no | `url` (an address or a whole pairing link), `code?` | `computer` once it is online, or after 15 s |
| `computers.ssh.hosts` | no | none | `hosts` from the SSH configuration of this computer |
| `computers.ssh` | no | `host`, `install?` | `computer`, after setting up and pairing over SSH; progress arrives as `computers.step` |
| `computers.update` | no | `id` | `computer`, after installing Flecten again over SSH (SSH computers only) |
| `computers.rename` | no | `id`, `name` (1 to 80 characters) | `computer` |
| `computers.retry` | no | `id?` (none means all) | ACK; reconnects at once |
| `computers.wake` | no | `id` | ACK after sending a Wake-on-LAN packet to each known hardware address; reconnects every 3 s for 90 s. Refused unless the computer is not online, told its addresses and was last reached over the local network |
| `computers.remove` | no | `id` | ACK after closing its workspaces, forgetting it and asking it to drop this device |
| `computers.folders` | no | `id`, `path?` (none means the home folder) | `path`, `parent`, `folders` (`name`, `path`, `repository`) |
| `computers.projects.add` | no | `id`, `path` | `project` (`path`, `name`) remembered on that computer |
| `computers.move.look` | no | `from` (`location?`, `cwd`), `sessionId` | `look`: `MoveLook` (`shared/moves.ts`) of the chat, asked from its computer. A failure of the `computers.move*` commands carries `code`, a `MoveErrorCode` |
| `computers.move` | no | `from` (`location?`, `cwd`), `sessionId`, `to` (`location?`, `cwd?`), `include?` | `move`, at once; the daemon goes on alone. Without `to.cwd` a new folder is made in `~/Flecten` there. No `location` means this computer |
| `computers.move.cancel` | no | `id` | `move`; gives the chat back. After it arrived nothing changes |
| `computers.moves` | no | none | `moves`: running ones and those finished in the last day |
| `computers.ports` | no | `id` | `ports` (`port`, `program`, `cwd`, `local?`) listening on that computer; `local` is set when open here |
| `computers.ports.open` | no | `id`, `port` | `local`: the port on 127.0.0.1 of this computer, the same number when free |
| `computers.ports.close` | no | `id`, `port` | ACK |
| `lines.state` | no | none | `LinesState` (`shared/lines.ts`): settings, pause, every line with threads, watches, tasks, journal, digest, activity, rhythm, presence, plugins, inbox, templates and active snoozes. A profile that never used Lines answers with an empty state (no lines, the templates) and does not create the Lines home; the first other Lines command opens it |
| `lines.inbox.respond` | no | `itemId`, `response` | ACK after an approval (`approval` of `allow_once` or `deny`, optional `feedback`), question or ask (`answers`) or thread closure (`thread` of `done` or `cancelled`, `reason`) |
| `lines.send` | no | `lineId`, `text`, `context` (array of `LinesContext`), `origin`, optional `attachments` (paths) and `inlineImages` as in `run` | ACK for the person message with up to 20,000 characters of attached text |
| `lines.undo` | no | `lineId`, `entryId` | ACK after undoing an action once within seven days |
| `lines.snooze` | no | `lineId`, `toolCallId`, `until` (`at` timestamp, `back: true` or `desk: true`) | ACK after scheduling the reminder |
| `lines.settings.change` | no | `patch` (`LinesSettingsPatchSchema`) | ACK after saving the shared Lines settings |
| `lines.line.create` | no | `name`, `shape?`, `role?`, `projects?`, `template?` | `line` with template defaults and watches installed before the first run |
| `lines.line.update` | no | `id`, `patch` (`LinesLinePatchSchema`) | ACK |
| `lines.line.delete` | no | `id` | ACK; refused for the last line; stops its tasks and watches and removes its runtime files and session |
| `lines.line.reorder` | no | `ids` | ACK; `ids` lists every line once |
| `lines.read` | no | `lineId`, `unread`, `known` | ACK; lowers the line's unread count to `unread`, plus what arrived after the client saw `known` |
| `lines.pause` | no | `lineId?` | `results` of stopping tasks; one line with `lineId`, all lines without |
| `lines.resume` | no | `lineId?` | `results`; resumes the watches that pause stopped |
| `lines.threads.save` | no | `lineId`, `thread` | `thread`; same validation as the `threads` tool except the quote check |
| `lines.threads.close` | no | `lineId`, `id`, `status` (`done` / `cancelled`), `reason` | ACK |
| `lines.watches.save` | no | `lineId`, `watch` | `id`; the only path that may set `check` |
| `lines.watches.delete` | no | `lineId`, `id` | ACK |
| `lines.watches.run` | no | `lineId`, `id` | ACK; the scout runs in the background |
| `lines.actions` | no | `device`, `now`, `actions` | ACK; kept in memory for the next message of that device |
| `link.connect` | no | `url`, `code` | `state`: pairs this computer with a server using its pairing code, stores the device secret in this profile and opens the link. A failure answers `ok: false` with the text in `error` and a stable `code`: `bad_address` (not https, or http outside the loopback), `unreachable` (no answer, refused, timeout), `tls` (the certificate was not accepted), `bad_code` (wrong, used or expired pairing code), `version` (not a Flecten server, or one too old to pair) or `refused` (the server declined the pairing or the link). Translate the `code`, never the text. See [SERVER.md](SERVER.md) |
| `link.disconnect` | no | none | `state`: closes the link, forgets the secret and asks the server to drop this computer |
| `link.migrate` | no | none | `state`: moves `lines/` and the personal Atlas `lines/` pages to the server and, only after the server confirmed the number of files and their hash, renames the local folder to the backup `lines.moved-<date and time>`; refused when the server already has lines. See [SERVER.md](SERVER.md) |
| `link.share` | no | `paths` | `state`: the local projects the server may reach; none by default |
| `link.state` | no | none | `state`: `ServerLinkState` (`shared/server.ts`): `status`, `url`, `serverName`, `serverVersion`, `shared`, `error?` |
| `lines.feedback` | no | `lineId`, `toolCallId`, `value` (`like` / `dislike`), `reason?` | ACK after updating the journal and the line's `what-lands.md` |
| `lines.github.state` | no | none | `github`: `LinesGitHubState` (`shared/lines.ts`): `connected`, `appSlug?`, `botLogin?`, `personLogin?` and `installations` with each repository's `fullName`, owning `lineId` and `project`. Refreshes the installations first when older than a minute |
| `lines.github.connect` | no | none | `url`: a page on `127.0.0.1` that sends GitHub the App manifest; open it in the browser, then poll `lines.github.state` until `connected`. The listener closes after the redirect or ten minutes |
| `lines.github.disconnect` | no | none | `url`: where to delete the App on GitHub; the key, the webhook secret and the installations are forgotten here |
| `lines.github.login` | no | `login` | ACK; the person's own GitHub login, which makes their comments `principal` and selects their pull requests. Defaults to the account of a personal installation |
| `lines.github.comment` | no | `lineId`, `repo`, `id` | `comment`: `{ url, author, text }` of a comment in a repository that line owns, fetched through the App, for the "Fix in Flecten" context |
| `lines.github.pulls` | no | `lineId`, `repo` | `pulls`: open pull requests `{ repo, number, title, url, state: "open" }` of a repository that line owns, for "Link pull request" on an Atlas card; the UI then saves the card with `pullRequest` |
| `lines.skill.approve` | no | `lineId`, `name` | ACK after moving the proposal to the user skills folder |
| `lines.skill.discard` | no | `lineId`, `name` | ACK after deleting the proposal |
| `lines.event` | no | `kind`, `source`, `trust`, `body`, `dedupeKey`, `threadId?` | daemon only: task, incident, watch and plugin events for the Lines runtime, verified GitHub webhook deliveries (`github.delivery`) and task progress (`task.progress`) |
| `memory.list` | no | none | active project `records` with id, topic, text, kind, sources and creation time |
| `memory.forget` | no | `id` | ACK after writing the memory tombstone |
| `storage.status` | no | none | current `migration` snapshot, or `null` once accepted |
| `storage.migrate` | no | none | immediate ACK, followed by live `storage.migration` progress events |
| `storage.repair` | no | none | Sets a damaged record of the migration aside in `damaged-N` and plans again; refused when `damaged.canRepair` is false |
| `storage.accept` | no | none | ACK after verification and durable acceptance, then core startup |
| `twin.get` | no | none | `twin`: shared case library, sources, and training state |
| `twin.scan` | no | none | `twin`: discovered source paths and session counts |
| `twin.train` | no | `sourceIds`, `trainingModel?` | `twin`: immediate snapshot while training runs in background |
| `twin.cancel` | no | none | `twin`: cancels active training |
| `twin.configure` | no | `enabled?`, `sourceIds?`, `trainingModel?` | `twin`: updates Twin configuration |
| `twin.review` | no | `candidateId`, `action`, `edits?` | `twin`: applies or dismisses a legacy candidate trait |
| `twin.update` | no | `id`, `expectedRevision`, `edits` | `twin`: CAS update of an existing trait |
| `twin.forget` | no | `id`, `expectedRevision` | `twin`: removes a trait |
| `twin.teach` | no | `summary`, `content`, `appliesWhen`, `path?`, `before?`, `after?`, `reaction?`, `strength?`, `voice?` | `twin`: records a rule the user wrote, with their edit as the example, without calling a model |
| `dictionary.list` | no | none | `dictionary`: public and local entries with provenance and revision |
| `dictionary.sync` | no | none | `dictionary`: verified GitHub snapshot, or prior dataset with sync error |
| `dictionary.save` | no | `entry`, `expectedRevision?` | `dictionary`: saves a local definition in project memory |
| `dictionary.forget` | no | `id`, `expectedRevision` | `dictionary`: deletes a local override, uncovering any public definition |
| `review.overview` | no | none | `review.overview`: ready-made review targets with their size, saved runs, and remembered dismissals |
| `review.suggest` | no | `model?`, `language?` | `review.suggestions`: project areas, review types, and recent agent sessions worth reviewing, worded in `language` when it is given |
| `review.start` | no | `target`, `lenses`, `mode`, `models?`, `note?`, `language?` | `review.run`: immediate snapshot while read-only reviewers run in background; findings and the summary are written in `language` when it is given |
| `review.get` | no | `id` | `review.run`: progress, coverage, findings, score, and verdict |
| `review.stop` | no | `id` | `review.run`: stops reviewers and keeps what was already verified |
| `review.list` | no | none | `review.runs`: saved run summaries, newest first |
| `review.triage` | no | `id`, `findingIds`, `triage` | `review.run`, plus `review.handoff` (fix prompt for a new chat) when `triage` is `fixing` |
| `review.delete` | no | `id` | `review.runs` after removing the saved run |
| `review.forget` | no | `file`, `title` | `review.overview` without that remembered dismissal |
| `review.unsuggest` | no | none | `review.suggestions`: cancels the running suggestion request |
| `server.clone` | no | `url`, `name?` | `project`: clones a repository into `<profile>/projects/<name>` on the server with the system `git` and saves it as a server project |
| `server.providers.copy` | no | `providers` | `providers`: copies the API-key credentials of the named providers to the server; sign-ins are not copied |
| `server.remove` | no | `path` | ACK: removes a cloned server project once its workspaces are idle |
| `server.state` | no | none | `state`: `ServerState` (`shared/server.ts`): `name`, `version`, `url`, `computers`, `projects`, `providers`, `migratedAt` |
| `sessions.export` | no | `id` | `exported.path`: atomic redacted JSONL + attachments bundle in `.flecten/exports/` |
| `context.pull-request` | no | `url` | `contextReference`: public GitHub PR metadata and summary |
| `diagnostics.export` | no | none | `diagnostics.path`, `diagnostics.report` |
| `telemetry.rotate` | no | none | `telemetry`: status with the new anonymous ID, stored for the whole profile |
| `telemetry.send` | no | none | flushes queued PostHog telemetry and sends a test ping when enabled |
| `telemetry.track` | no | `event`, `properties` | records schema-validated anonymous UI or shell telemetry |
| `hooks.test` | no | `event`, `index` | `hookTest`: dry-run execution result for a configured hook |
| `modules.list` | optional | `sessionId?` | `moduleState`: catalog, active revisions, and surfaces |
| `modules.marketplace` | no | `action: list/install/addSource/removeSource`, `refresh?`, `url?`, `source?`, `name?`, `revision?` | `moduleMarketplace`, `moduleState`: catalog browsing, source management, and verified installs with dependencies |
| `modules.change` | no | `operation`, `path`, `revision?`, `enabled?` | `moduleState`: install/trust/enable/development/interface/remove |
| `modules.surface` | optional | `name`, `surface`, `revision` | `moduleHtml`: verified HTML surface bundle |
| `modules.invoke` | yes | `name`, `surface`, `revision`, `request` | `moduleResult`: executes surface tool/resource call via shared executor |
| `modules.styles` | no | `name`, `revision` | `moduleStyles`: bundled CSS for the active module interface |
| `modules.authorize` | optional | `name`, `surface`, `revision`, `request` | `moduleAuthorized`: verifies surface host-API grant |
| `skills.list` | no | none | `skills`: discovered skill metadata and resource files |
| `skills.reload` | no | none | `skills`: reloaded skill catalog |
| `skills.cards` | no | none | `skillCards`: metadata status (`enabled`, `state`, `ready`, `missing`, `progress`, `failed`, `model?`, `usage`) |
| `skills.cards.write` | no | `model`, `all?` | `skillCards`: status after starting the job; `all` also rewrites existing cards |
| `skills.cards.cancel` | no | none | `skillCards`: status after stopping; finished cards stay |
| `skills.resource` | no | `name`, `path` | bounded UTF-8 text of a skill resource file |
| `mcp.status` | no | none | `mcp`: servers with tools and problems, logs, catalogs, pending questions and sign-ins |
| `mcp.detect` | no | `text` or `path` (`.mcpb`, `.dxt`) | `mcpDrafts`: servers recognized, empty when none |
| `mcp.search` | no | `query` | `mcpCatalog`: popular servers for an empty query, else registry results |
| `mcp.found` | no | none | `mcpFound`: servers other apps have, without values |
| `mcp.import` | no | `app`, `ids` | `mcp`, `ids`, `mcpDrafts`: chosen servers that wait for a required value |
| `mcp.add` | no | `draft`, `values` | `mcp`, `id`; answers while the server is still connecting |
| `mcp.edit` | no | `id`, `edit` | `mcp`; `null` removes a value |
| `mcp.detail` | no | `id` | `mcpDetail`: editable connection data without secret values |
| `mcp.remove` | no | `id` | `mcp` |
| `mcp.access` | no | `id`, `tools`, `access` | `mcp` |
| `mcp.reconnect` | no | `id?` | `mcp` |
| `mcp.resource` | no | `server`, `uri` | `attachedContext`: bounded resource text and budget metadata |
| `mcp.prompt` | no | `server`, `name`, `args?` | `attachedContext`: rendered MCP server prompt |
| `mcp.oauth.start` | no | `id` | `authorization`: consent URL (tokens remain in sidecar) |
| `mcp.oauth.cancel` | no | `id` | cancels pending OAuth flow |
| `mcp.oauth.signout` | no | `id` | `mcp`; tokens and registration deleted |
| `mcp.app.open` | no | `server`, `uri` | `mcpApp`: widget page and its declared needs, `saved` when from the stored copy |
| `mcp.app.call` | no | `server`, `tool`, `args?` | `mcpResult`: tool result for the widget, not recorded in the chat |
| `mcp.app.read` | no | `server`, `uri` | `mcpResource` of that server |
| `mcp.app.context` | yes | `callId`, `server`, `text` | goes with the next message; empty text removes it |
| `mcp.elicitation.respond` | no | `id`, `response` | `answered`: validates and submits server elicitation form response |
| `hello` | no | none | no `response`; sidecar emits `status` |
| `status` | optional | `sessionId?`, `forRestart?` | with `sessionId`: session `state` and `info`; followed by global `status`. Internal `forRestart: true` instead returns only `restartable` and, while something is scheduled, `scheduled` in the response, without a broadcast. |
| `run` | yes | `prompt`, `reasoning?`, `difficulty?`, `sessionId?`, `clientId?`, `attachments?`, `inlineImages?`, `contexts?`, `resumed?`, `continuation?`, `origin?`, `voiceShare?`, `surface?` | acknowledges `requestId` if present; streams task events |
| `summary.interaction` | yes | `sessionId`, `summaryId`, `interaction` (delivery policy, named value, or trigger) | no `response`; delivers interaction payload into the same chat per policy |
| `stop` | yes | `sessionId?`, `mode?: graceful / force`, `target?: worker` | `result`, `state`; run concludes with `session.finished` |
| `steer` | yes | `text`, `attachments?`, `inlineImages?`, `contexts?`, `id?`, `origin?`, `voiceShare?`, `surface?` | `result`; injects message into active run (`steer.applied`) |
| `queue.add` | yes | `text`, `attachments?`, `inlineImages?`, `contexts?`, `id?`, `voiceShare?`, `surface?` | `result`; enqueues message for next run |
| `queue.edit` | yes | `id`, `text` | `result` |
| `queue.hold` | yes | `id`, `held` | `result`; while `held`, the message and those behind it do not go out; lets the queue go on when released |
| `queue.remove` | yes | `id` | `result` |
| `queue.send` | yes | `id` | `result`; sends a queued message visually right away and delivers it at the next safe point (or starts a run immediately when idle) |
| `approval.respond` | yes | `id`, `decision`, `feedback?` | `result` |
| `approval.allowAll` | yes | `ids` | `result` |
| `approval.denyAll` | yes | `ids` | `result` |
| `question.respond` | yes | `id`, `answers` | `result`; resumes a blocking `ask` tool call or delivers a background `ask` answer as steering / follow-up input |
| `question.dismiss` | yes | `id` | `result`; dismisses a pending `ask` prompt (notifying a running session for background questions) |
| `tool.cancel` | yes | `callId` | `result` |
| `subagent.message` | yes | `message` with `target` (kind `team` or `direct` with two agent `ids`), `text`, optional `replyTo` | `result.id`, `state`. The host posts as the user and queues a notification for each agent participant. |
| `subagent.stop` | yes | `id` | `result.stopped`, `state`; stops the target subagent (including Worker subagents) |
| `jobs.list` | yes | none | `jobs` |
| `jobs.stop` | yes | `id` | `job` |
| `checkpoint.list` | yes | none | `checkpoints` |
| `checkpoint.diff` | yes | `id` | `diff` |
| `checkpoint.restore` | yes | `id`, `target?`, `paths?`, `force?`, `includeProtected?`, `currentTaskOnly?` | `restore` |
| `context.compact` | yes | `focus?`, `action?` (`cancel`, `check`) | `compacted`, `scheduled`, `running`, `reason`, `context`; `cancel` answers `cancelled`, `check` answers `compactable`. Progress and result arrive as events |
| `plan.set` | yes | `active`, `approved?` | `plan.active`; starts or ends plan mode of the chat. `approved` names the file of a plan now being carried out. A change arrives as `plan.changed` and as `state.planning`. See [PLAN.md](PLAN.md) |
| `events.replay` | yes | `sessionId`, `paged?`, `pageToken?` | `replay` (with `nextPage` when `paged: true` spans multiple responses) |
| `sessions.list` | no | `query?`, `limit?`, `offset?` | `sessions`; one that moved between computers carries `moved` (`state`: `leaving`, `left`, `arrived`; `peer`: `location`, `name`, `cwd`), as in `projects.list` |
| `sessions.search` | no | `query`, `limit?`, `offset?` | `sessions` |
| `sessions.get` | no | `id`, `paged?`, `pageToken?`, `versionsOnly?` | `events`, `messageVersions` for the active branch (or `messageVersions` only when `versionsOnly: true`; `nextPage` when `paged: true` spans multiple responses) |
| `sessions.edit` | no | `id`, `messageId`, `text`, `reasoning?`, `difficulty?`, `attachments?`, `inlineImages?`, `contexts?`, `retainedAttachments?`, `voiceShare?`, `surface?`, `acknowledgeOnly?` | `events`, `messageVersions` (or empty object when `acknowledgeOnly: true`); launches the edited branch automatically |
| `sessions.branch` | no | `id`, `messageId`, `variantId`, `acknowledgeOnly?` | `events`, `messageVersions` (or empty object when `acknowledgeOnly: true`); activates a saved continuation variant |
| `sessions.rename` | no | `id`, `title` | `session` |
| `sessions.delete` | no | `id`, `confirm: true` | deletion result |
| `sessions.fork` | no | `id`, `sequence?`, `turn?` or `message?` (user message number to end after its reply) | `session` |
| `settings.get` | no | none | `settings` |
| `access.set` | no | `mode: agent/confirm/full` | `info`; followed by `status` |
| `agent.ui.result` | no | `result` (`id`, `ok`, `data?`, `error?`) | no body; a window answers an `agent.ui` message, and the first answer counts |
| `voice.status` | no | none | `voice`: `engine` (`api` or `local`), `providerId`, provider or model name, `model`, `language`, `live` (a local model keeps up with speech). A local model starts loading; an error says what is not installed. `speech`: `engine`, `voice`, `ready`, `message?` |
| `voice.transcribe` | no | `id` (UUID), `audio` (base64: <= 2,900,044 bytes, 90 s of 16 kHz mono WAV), `mimeType`, `live?` (another recording follows soon: the local model stays loaded for it), `destination?` (`engine`, `providerId`, `model`, `language` from `voice.status`) | `text`: transcribed speech |
| `voice.cancel` | no | `id` | stops a transcription or synthesis with its process, or a download, which can be continued |
| `voice.check` | no | `id` (UUID), `language` (`auto` or an ISO 639 code) | `voiceSetup`: `engine` (installed or not), `languages`, `device?`, `recommended?`, `models` (`id`, `name`, `bytes`, `languages`, `missing`, `error?`, `installed`, `speed`), `download?` (`model?`, `received`, `total`) |
| `voice.prepare` | no | `id` (UUID), `language`, `model?` | downloads the recognition engine and the given model; returns `voiceSetup` |
| `voice.speak` | no | `id` (UUID), `text` (up to 1,000 characters), `language` (BCP 47, up to 35 characters) | `speech`: base64 mono PCM16 WAV in `audio`, plus `sampleRate` |
| `voice.speech.prepare` | no | `id` (UUID) | installs the local synthesis engine and its voices; returns `speechSetup`: `ready`, `message` |
| `voice.warm` | no | none | ACK while configured local speech and recognition models load |
| `vr.scene` | yes | `id` (UUID), `sessionId`, `question` (up to 8,000 characters), `answer` (up to 20,000), `materials?` (up to 12,000: real pictures and changed lines the scene may show), `previous?` with `code` (up to 60,000) and `error` (up to 4,000), `language?` (BCP 47, up to 35 characters) | `scene`: `code` (first fenced block or trimmed response, null for empty output or `none`) |
| `vr.cancel` | no | `id` (UUID) | aborts the scene request |
| `chatgpt.status` | no | `refresh?` | `chatgpt`: `ChatGptState` of `shared/chatgpt.ts` (accounts with plan, priority, state and usage windows, `activeId`, sign-in progress). `refresh` asks for new usage, at most once a minute. |
| `chatgpt.login` | no | none | `chatgpt` with `login.state` `pending` and the browser `url`; completion arrives as `chatgpt.changed` |
| `chatgpt.login.cancel` | no | none | `chatgpt` |
| `chatgpt.priority` | no | `id`, `priority`: `burn_first`, `normal` or `preserve` | `chatgpt`; accounts of an earlier priority serve while any of them is usable |
| `chatgpt.remove` | no | `id` | `chatgpt` without that account |
| `settings.save` | no | `config`, `clearApiKeys?` | `info`; followed by `status` |
| `trust.accept` | no | none | `info`; persists workspace trust, followed by `status` |
| `trust.reject` | no | none | `info`; persists workspace rejection, followed by `status` |
| `projects.list` | no | none | `projects`: registered folders, trust state, sessions, plus the `projectRoot: null` group |
| `git.status` | optional | `sessionId?`, `fetch?` | `gitStatus` for the project folder or the chat worktree. An optional fetch refreshes remote tracking refs at most once per 45 seconds per repository. After a failed one, such as a refused sign-in, the repository is not fetched in the background again for 30 minutes, or until a push or an update through `git.run` succeeds. A file in `files` with `partial` is staged in part and changed again; a commit takes the whole file. |
| `git.run` | optional | `actionId`, `sessionId?`, `action`, `expectedBranch`, `message?`, `paths?`, `newBranch?`, `draft?` | `gitResult` with the branch, completed changes and current status. A branch mismatch stops the action before changes. |
| `git.cancel` | no | `actionId` | ACK after requesting cancellation of that git action |
| `git.branches` | optional | `sessionId?` | `branches` in newest-first order, including branches available to track |
| `git.switch` | optional | `sessionId?`, `branch`, `create?` | `gitStatus` after switching or creating the branch |
| `pulls.links` | no | none | `pullLinks` by chat id |
| `pulls.list` | optional | `sessionId?`, `state?`, `involvement?`, `query?` | `pulls` ordered by latest update. State defaults to `open`. When the remote is a fork, this and every other pull request of the checkout is that of the parent repository, unless the fork itself has an open one for the branch. |
| `pulls.get` | optional | `sessionId?`, `number` | `pullDetail` with checks and review discussion. Checks stay `pending` while a GitHub Actions workflow of the head commit has not ended, also when every check so far has passed. |
| `pulls.act` | optional | `PullActSchema` | Updated `pullDetail`. Merge and auto-merge check the expected head commit. |
| `pulls.link` | yes | `sessionId`, `number` | Updated `pullLinks` |
| `pulls.unlink` | yes | `sessionId`, `number` | Updated `pullLinks`. Discovery skips the removed pull request for this chat. |
| `pulls.watch` | yes | `sessionId`, `number`, `watching` | Updated `pullLinks`. A watch links the pull request and can wake an idle trusted chat. |
| `pulls.checkout` | optional | `number`, `sessionId?`, `worktree` | `gitStatus` and, for a new chat worktree, its `sessionId` |
| `schedules.list` | no | none | `schedules`: every entry with its `when` in structured form. See [SCHEDULE.md](SCHEDULE.md) |
| `schedules.save` | no | `ScheduleSaveSchema`: `id?`, `sessionId?`, `title?`, `prompt?`, `cron?`, `at?`, `newChat?`, `wake?`, `model?`, `enabled?` | `schedule`: the created or changed entry |
| `schedules.run` | no | `id` | Runs the entry now and keeps its planned time |
| `schedules.delete` | no | `id` | Removes the entry |
| `sandboxes.create` | no | `label?`, `base?` | `sandbox`, `sessionId`: cuts a git worktree for a new chat; the first `run` with this `sessionId` starts the chat inside it. See [SANDBOXES.md](SANDBOXES.md) |
| `sandboxes.enter` | no | `sessionId`, `name?` or `path?` | `sandbox`, `when` (`now`, `next_turn`), `previous?`: moves the chat into a new worktree, or with `path` into an existing one of the repository. A running chat moves when its run ends and then continues by itself; `error` with code `move_failed` if it cannot |
| `sandboxes.leave` | no | `sessionId`, `action` (`keep`, `remove`), `discardChanges?` | `sandbox`, `when`, `removed`: back to the project folder. `remove` is refused with the list of changed files and unmerged commits without `discardChanges` |
| `sandboxes.list` | no | none | `sandboxes`: each with `id`, `path`, `branch`, `base`, `port`, `owner`, `state` (`active`, `finished`) and `status` (`dirty`, `commits`, `files`, `insertions`, `deletions`) |
| `sandboxes.apply` | no | `id`, `by?` | `apply`: `applied: true` with `files`, or `applied: false` with `reason` (`no_changes`, `conflict`) and `detail`; a conflict changes nothing |
| `sandboxes.remove` | no | `id`, `force?`, `by?` | `removed`; work that exists nowhere else is refused without `force`. `by` is the chat of the agent that asks (also on `apply`): a sandbox somebody works in is then refused |
| `chat.move.look` | yes | `sessionId` | `look` (`MoveLook` in `shared/moves.ts`): what stops a move and what would travel. Reads only. A failed `chat.move.*` command also carries `code`, a `MoveErrorCode` |
| `chat.move.commits` | yes | `sessionId` | `commits`: up to 4000 newest commits of the folder the chat works in, empty without Git |
| `chat.move.known` | no | `commits` | `known`: at most 200 of them that this repository has with their history, newest first |
| `chat.move.pack` | yes | `sessionId`, `moveId`, `known`, `to` (`location`, `name`), `include?` | `manifest`; the package is in `<profile>/moves/<moveId>/`. From here the chat is `leaving`: `run`, `steer`, queue and history changes fail with `code` `chat_moved` |
| `chat.move.land` | no | `manifest` | `landed` (`MoveLanded`): the chat and its files are in place. A repeat answers the same. `projects.changed` follows |
| `chat.move.landed` | no | `moveId`, `close?` | `landed`, or `null`. With `close` a move that has not arrived never will |
| `chat.move.settle` | yes | `sessionId`, `moveId`, `outcome` (`left`, `stayed`), `to?` (`location`, `name`, `cwd`) | ACK. `left`: the chat stays here as history only; `stayed`: it works on here. `projects.changed` follows |
| `chats.led` | yes | `leader` (`id`, `title`, `computer`), `args` of the `chats` tool, `access?`, `chat?`, `drop?`, `unland?` | `result` (`ok`, `output`) of the tool, run for a leading chat on another computer (`LedCommandSchema` in `shared/chats.ts`). `start` needs `access` and `chat`; the chat never gets more than `access`, and the folder must be trusted. With `drop` the chat and its sandbox are removed; `unland` is the commit that landed in a folder made for it, taken out again while nothing else is in that folder. `apply` is refused: its work goes back with `code.pack` |
| `chats.led.news` | no | `leader` | `news` (`LedNews`): `prompt` to wake the leader with, or `null`, the `chats` it covers and the `states` of all its chats here, each with `sandbox`: whether that still exists |
| `chats.led.heard` | no | `leader`, `chats` (`chat`, `state`, `news`) | ACK: that news is delivered; what changed since is not |
| `chats.wake` | yes | `sessionId`, `prompt`, `id` | `accepted`: an internal run of the chat started with news from another computer, or that `id` already ran. `false` while the chat is busy |
| `code.land` | no | `code` (`id`, `file`, `work`), `chat`, `title` | `folder`, `branch`: a sandbox for the chat holding the code whose package is in `<profile>/moves/<id>/`. A repeat answers the same sandbox. The folder must be trusted |
| `code.pack` | yes | `id`, `chat`, `leader` | `packed`: what a finished chat of that leader changed, as one commit on the code it started from, packed into `<profile>/moves/<id>/` |
| `model.set` | optional | `sessionId?`, `provider`, `model`, `reasoning?`, `variant?` | `info` for target chat or global defaults; followed by global `status` |
| `model.probe` | no | `provider`, `model` | model connectivity probe result |
| `provider.discover` | no | `protocol`, `baseUrl`, `apiKey?`, `headers?` | `result` |
| `provider.inspect` | no | `baseUrl` | `result`: unauthenticated gateway fingerprint |
| `provider.draft` | no | `provider`, `providerId?` | `result` with temporary draft token |
| `provider.test` | no | `model` plus `providerId` or `draftToken` | `result` |
| `websearch.test` | no | `providerId`, `query?`, `config?` | `result`: web search connectivity and sample results |
| `images.models` | no | `service`, `images?` (unsaved draft) | `result`: whether the image service answers and the models it lists; generates nothing |
| `model.metadata` | no | `model`, `providerId` or `draftToken`, `refresh?` | `result.model`, `result.warnings` (read-only API/catalog lookup without generation or saving) |
| `provider.reauthorize` | no | `id`, `model` | `result`; refreshes auth-command token cache and probes model |
| `provider.actualize` | no | `id` | `result`, `info`; followed by `status` |
| `catalog.status` | no | none | `status` |
| `catalog.sync` | no | none | `status` |
| `catalog.list` | no | none | `providers` |
| `catalog.provider` | no | `id` | `provider` |
| `files.list` | no | none | `files` |
| `files.change` | no | `operation`, `path`, `destination?`, `directory?`, `confirm?` | file/directory create, rename, or trash result |
| `files.search` | no | `query`, `caseSensitive`, `wholeWord`, `include` | `search`: workspace search matches |
| `files.replace` | no | search and replacement parameters | `replacement`: verified workspace replacement result; a preview also lists `skipped` files with a `reason` |
| `files.git` | no | `action`, `path?`, `staged?`, `message?` | `git`: repository status or operation result; `truncated` when a status or a diff was cut |
| `ide.terminal` | no | `action`, `id?`, `shell?`, `cwd?`, `title?`, `data?`, `cursor?`, `cols?`, `rows?`, `noReply?`, `agent?` | `terminal`: multi-tab native user PTYs and live agent PTY tabs. `create` with `agent` marks a tab an agent opened; `run` types one line into such a tab only when its line is empty and no program holds it |
| `browser` | no | `action`, `sessionId?`, the fields of the action (`shared/browser.ts`), `noReply?` | `browser`: the agent browser of a chat. State, watching, control, tabs, input while the person has control, pause and drawing, the passkey question, the offer to save a login, logs, and login import. An agent tool cannot send it |
| `browser.library` | no | the fields of `BrowserLibraryCommand` (`shared/browser-library.ts`) | `library`: saved logins and the vault lock, profiles, contacts, privacy, extensions and history, for the person's settings. An agent tool cannot send it |
| `files.read` | no | `path` | `file`: `path`, `size`, `text`, `truncated`, `binary`, `kind?`, `mime?`, `hash?`, `readOnlyReason?`, `modified` |
| `files.sqlite` | no | `action`, `path`, `table?`, `limit?`, `offset?`, `orderBy?`, `orderDir?`, `search?`, `sql?` | `sqlite`: read-only SQLite schema inspection, paginated table rows, or query result |
| `files.write` | no | `path`, `text`, `expectedHash` | updated `file` snapshot |
| `files.draft` | no | `path`, `text?`, `hash?` | none: keeps the unsaved text of a file, or removes it when `text` is absent |
| `files.drafts` | no | none | `drafts`: unsaved texts left for this project |
| `commands.list` | no | none | `commands` |

[Atlas](ATLAS.md) uses the schemas in `shared/atlas.ts`. Paths are relative to the selected `project` or `personal` space. Failed Atlas operations can return `ok: false` with the same string in `error` and `code`. Codes include `invalid_path`, `not_found`, `exists` and `conflict`. A conflict includes the current `revision` or null for a missing file.

[Flamewake](DAEMON.md#flamewake) history contains the latest hello, state, notes, spend, check per subject and active countdown, plus up to 300 ordered speech, action and answer records. Each action keeps its latest state per `said` and `id`. Replacing the engine or sending `clear` resets the snapshot.

[Lines](LINES.md) commands are handled by the Lines workspace; other workspaces refuse them. `origin` (`LinesMessageOriginSchema`: `device`, `input`, `channel?`) tells a Lines conversation where a person message came from and is ignored elsewhere; a missing `origin` means the desktop app by text. Sessions started by Lines carry `origin: "lines"` on `session.started`.

Field semantics:

- `reasoning`: `none`, `minimal`, `low`, `medium`, `high`, `xhigh`, or `max`; defaults to config when omitted and clamps to the nearest level supported by the model.
- `surface`: `"vr"` adds the VR speech note to `time.note` after the dictation note when present. The user's stored words stay verbatim. Queued messages and message branches preserve the field under the same rules as `voiceShare`.
- `voiceShare`: whole percent, 0 to 100, of a message that was dictated. From 7 up the model reads a note about it after the message (part of `time.note`); the stored words stay verbatim. A line keeps it in `origin.voiceShare`, and `origin.input` is `voice` from 7 up.
- A live transcription replaces a pending live transcription. See [Voice Input](VOICE.md) for engine behavior, setup and speech configuration.
- `vr.scene` sends one tool-free request with a 120-second timeout. Set `vr.scene` in config to `{ provider, model, reasoning?, variant? }` to select a model. An unset or unavailable target uses the chat's model. Usage is recorded in the chat's `task.budget` and reported with `purpose: "vr_scene"`.
- `difficulty`: `standard`, `cardinal`, `flash`, `ux-overthink`, `crash-test`, or `persistent`. When omitted, the chat keeps the mode already in force. `session.started.difficulty` reports it and is absent in chats that never left Standard.
- `files.read`: project-relative path with symlinks resolved prior to boundary checks (external paths, FIFOs, and device nodes are rejected). Returns up to 512 KiB of secret-redacted UTF-8 text aligned to a line boundary (`truncated: true`), or `binary: true` with empty `text` for binary files; backs both the file viewer and full tool-log inspection.
- `files.write`: atomically updates an existing UTF-8 file up to 512 KiB while preserving permissions and BOM. `expectedHash` must match the latest `files.read` (on mismatch, write rejects and prompts reloading). Binary, truncated, redacted, UTF-16, and protected `.git`/`.flecten` files omit `hash` and expose `readOnlyReason` instead; external paths are rejected.
- `files.draft`: drafts live in the user profile, outside the project, one folder per project. `hash` is the one of the `files.read` the text was edited from, so a file that changed since goes through the usual write conflict. Drafts of `.env*` files are never written.
- `decision`: `allow_once`, `allow_session`, `allow_always`, or `deny`. On `external_path`, `allow_once` covers the prepared call, `allow_session` authorizes that directory tree in session memory, and `allow_always` writes an `external_path` + `pathPrefix` rule to config; other actions scope session/always grants to exact arguments, `cwd`, and target resources. Human checkpoints permit `allow_once` only. `feedback` forwards user guidance to the model.
- `access.set.mode`: `agent`, `confirm`, or `full`. Updates baseline permissions and sandbox settings while preserving providers, custom rules, checkpoints, and other config fields. `info.accessMode` and `status` report `agent | confirm | full | custom` (`custom` is computed when baseline fields diverge and is not accepted as an input mode).
- `target`: `before` (default pre-turn state) or `after`. `force` overwrites files modified manually since the checkpoint; `includeProtected` includes protected paths.
- Automatic Undo and Redo set `currentTaskOnly: true` and require an explicit `sessionId`. The store rejects unfinished snapshots and snapshots not owned by that task, even on forced retries. A confirmed manual restore from project History can also select other snapshots within that workspace.
- `protocol`: `openai-chat`, `openai-responses`, `anthropic-messages`, or `gemini`.
- `clientId` correlates a pre-session `run_failed` error back to the originating send. The desktop uses the same value for `requestId` so it can also handle a negative command response before the run starts. A late refusal never cancels a newer send.
- `resumed` marks a run continuing an interrupted task after a crash or restart.
- `continuation` marks a user-triggered Continue run that resumes the active work silently without adding a user message to the thread.
- `review.start`: targets, review types (`lenses`), modes, and the finding contract are defined in [REVIEW.md](REVIEW.md). Reviewers are read-only subagents, a run never streams events (clients poll `review.get`), and results persist under `.flecten/reviews/`.

```json
{ "type": "run", "prompt": "Build a landing page", "reasoning": "medium" }
```

```json
{ "type": "approval.respond", "id": "a_12", "decision": "allow_once" }
```

```json
{ "type": "checkpoint.restore", "sessionId": "s_1", "id": "c_3", "target": "before", "paths": ["src/app.ts"] }
```

## Events

| Event | Payload |
|---|---|
| `session.started` | `prompt`, `provider`, `model`, `input?`, `time?` (`sentAt`, `note`), `attachments?` (validated metadata references), `reasoning?`, `effort?`, `voiceShare?`, `surface?`, `difficulty?`, `system?`, `queueId?`, `resumed?`, `continuation?`, `actor?`, `orchestrator?`, `startedBy?` (`chat`, `model`), `budget?` |
| `session.state` | `sessionId`, `state`: canonical phase, epoch/revision, queue, approvals, pending questions, and jobs |
| `history.edited` | `branchId`, `parentBranchId`, `messageId`, `targetSequence`: an edited message started a branch |
| `history.selected` | `branchId`: another branch of the conversation is shown |
| `model.selected` | `provider`, `model`, `reasoning?`, `variant?`: the choice of this chat |
| `turn.started` | `turn` |
| `message.started` | none; anchors the chronological slot of the first assistant text chunk |
| `message.delta` | `text` |
| `reasoning.delta` | `text` |
| `message.finished` | `text`, `reasoning`, `toolCalls`, `summary?`, `complete?`, `display?`, `private?` (Lines conversations: the text is never shown, only `say` calls are) |
| `message.reset` | `reason` |
| `model.fallback` | `provider`, `model`, `reason` |
| `provider.retry` | `kind`, `attempt`, `delayMs`, `until`, `reason` |
| `tool_call.progress` | `index`, `name?`, `delta?` |
| `tool.output` | `callId`, `text` (redacted live output chunk from an active call), `image?` (`index`, `stage`, `progress?`, `preview?`: state of a picture being generated, only for the interface) |
| `twin.activity` | `activity` (`taskId?`, `phase`, `state`, `emotion`, `voice`, `instructions`, `entryIds`, `corrections`, `provider`, `model`, `usage?`): durable Twin-Worker dialogue, acceptance, and cost |
| `worker.event` | parent `sessionId` plus nested `event` from the Worker session (recursive Worker envelopes disallowed) |
| `worker.acceptance` | `sessionId`, `acceptance`: assignment criteria and verification state |
| `provider.response` | `sessionId`, `response`: redacted stream-completeness receipt without prompt or response text |
| `context.summary.failed` | `sessionId`, `stage`, `reason`: compaction summary failure stage and cause |
| `subagent.started` | `subagent`: stable `id`, `callId`, `name`, `avatar`, `agent`, and initial `prompt` |
| `subagent.event` | `id`, `event`: typed child-session event (no nested child runners) |
| `subagent.update` | Inside `subagent.event`, `update.kind` is `message` (message ID, sender, recipient, sentAt, text and optional replyTo), `pause` (paused), `peers` (allowed), or `delete`. The same peer message ID appears in both participating tabs. |
| `subagent.finished` | `id`, `result` (validated report, usage, error), `cancelled` (explicit stop) |
| `tool.started` | `call` |
| `tool.explained` | `callId`, `explanation`: short 2-5 word plain-language command description generated by the small-tasks model |
| `session.titled` | `title`, `source` (`auto` / `user`): updated session title from small-tasks generation or manual rename |
| `tool.finished` | `call`, `result` |
| `steer.applied` | `text`, `input?`, `time?` (`sentAt`, `note`), `effort?`, `voiceShare?`, `surface?`, `queueId?`, `actor?`, `orchestrator?` |
| `clock.applied` | `text` |
| `notice.applied` | `text`, `skillReferences?` |
| `job.started` | `job` |
| `job.finished` | `job`, `notify`, `checkpoint?` |
| `budget` | `budget` |
| `task.progress` | `sessionId`, `progress` per [PROGRESS.md](PROGRESS.md). Parent task snapshot, ordered by task ID and revision |
| `guard.stuck` | `sessionId` when the run guard detects repetition or oscillation |
| `verification.finished` | `sessionId`, `exitCode` (integer or null) from the harness Stage 0 check |
| `task.budget` | `budget`: combined chat ledger across Talker, Worker, and auxiliary calls |
| `run.interrupted` | `at`, `reason` |
| `context.compaction` | `id`, `status` (`scheduled`, `started`, `failed`, `cancelled`), `trigger` (`manual`, `automatic`, `agent`), `before?`, `focus?`, `reason?`, `detail?`: the life of one compaction. It ends with `context.compacted` of the same `id`, `failed` or `cancelled`; a restart closes an unfinished one with reason `interrupted` |
| `context.compacted` | `id?`, `trigger?`, `fallback?` (simpler summary because the model failed), `summary`, `displaySummary?` (the page as a person reads it), `sentAt?`, `difficulty?`, `pruned`, `before?`, `after?`, `kept?`, `page?`, `path?`, `source?`, `focus?` |
| `context.rewound` | `summary`, `next`, `focus?` |
| `context.usage` | `used`, `window`, `reserve`, `source` |
| `memory.context` | `text`, `references`: array of `{ id, revision, level }` (`index`, `full`, `invalidated`) |
| `usage` | `usage`, `purpose?`, `provider?`, `model?`, `durationMs?`. Progress samples use `purpose: "progress"`. VR scenes use `purpose: "vr_scene"` |
| `usage.unavailable` | `purpose?`, `provider?`, `model?` when upstream omitted usage receipts |
| `input.translated` | `input`, `language`, `system?` |
| `translation.failed` | `message` |
| `hook.finished` | `hook` |
| `turn.finished` | `turn`, `reason` |
| `session.finished` | `result` |
| `approval.requested` | `approval` |
| `approval.resolved` | `id`, `choice`, `by` |
| `question.requested` | `question`: blocking `ask` prompt payload (`id`, `callId`, `questions`, `createdAt`) |
| `question.resolved` | `id`, `outcome` (`answered`, `dismissed`, `aborted`), `answers?` |
| `plan.changed` | `active`, `approved?`: plan mode of the chat started or ended, and the file of the approved plan. It is stored, so it survives a restart |
| `error` | `code`, `message`, `sessionId?`, `limit?`, `resetAt?` |

Every event (except non-session `error` events) carries `sessionId` plus wire `seq`.

`memory.context` persists in durable JSONL and replays into internal model context: `text` becomes a dedicated context message carrying `memoryReferences` (`{ id, revision, level }`, plus `catalog:<SHA-256>` at revision `1` for topic-catalog snapshots) without granting user-quote `memorySource` authority, preserving visibility tracking across reopen and clearing it on compaction ([MEMORY.md](MEMORY.md)). During bulk revocations, `invalidated` references strip stale memory messages from provider projections and replay across the entire 500-entry bank without inflating model-facing prose.

- `tool_call.progress`, `message.delta`, `reasoning.delta`, and `provider.retry` are transient live indicators excluded from durable JSONL and post-completion replay.
- `message.reset` discards a partially streamed assistant message when an upstream stream drops mid-turn and retries.
- `provider.retry` announces that the request will retry at epoch timestamp `until` (ms).
- `model.fallback` fires before the first token from a backup route after primary failure `reason` (`rate_limit`, `quota`, `server`, `network`, `timeout`, `circuit_open`, etc.) and persists in the log to record which model answered.
- `steer.applied` fires when a steered user message enters model context (`queueId` links back to a dequeued item).
- `actor` is `user`, `twin` or `agent`; absent means the user. `agent` marks text written by the agent of another chat, whose id is `orchestrator`; it never counts as the user's words. `startedBy` is set on the first run of a chat that another chat started, and `sessions.list` returns it for that chat. Clients cannot set any of the three.
- `time.note` is the text the model read right after the message, and `clock.applied.text` the line it read after the last result of a tool batch. Clients show neither as user or tool text.
- `notice.applied` fires when the model receives a runtime notice (such as background job completion) or skills picked in the background, listed in `skillReferences`.
- `budget` fires on every spend update; `budget.exceeded` names the limit (`tokens`, `cost`, or `time`) that halted the run.
- `run.interrupted` is appended to sessions cut short by a sidecar crash or restart. It does not authorize repeating a tool call. See [interrupted tasks](DAEMON.md#interrupted-tasks) for the one-attempt recovery policy.
- `approval.requested` includes `approval.expiresAt`. `approval.resolved.by` is `user`, `timeout`, `aborted`, `policy`, or `persistence`: `policy` re-evaluates pending prompts when rules or grants change (`allow_once` if newly permitted, `deny` if newly blocked, without fabricating a user grant, while keeping `ask` and human checkpoints pending); `persistence` marks a grant-save failure.
- `error.limit` (`rate`, `five_hour`, `weekly`, `billing`) and `resetAt` arrive when an upstream rate or billing quota halts the run.

## Service messages

These messages originate from the sidecar wrapper (`crates/app/src/sidecar/`), the daemon (`crates/daemon-core/src/wire.rs`) or the Electron shell (`shell/main.mjs`) rather than `core`:

| Message | Source | Payload |
|---|---|---|
| `status` | sidecar | workspace, Git branch, user, default provider/model, context window, providers list, skills, MCP, sandbox, `accessMode`, prompt info, shell snapshots, `telemetry`, `configError?`, `sessions` |
| `response` | sidecar, daemon and shell | `requestId`, `ok`, response payload fields or `error` |
| `storage.migration` | sidecar | `migration`: progress of moving project data, before the normal service starts, see above |
| `sessions.interrupted` | sidecar | `interrupted`, `resumed` |
| `atlas.changed` | sidecar | `space` and relative `paths`, debounced for 200 ms. An empty array signals a root change. `space` is `project` or `personal` on this computer, and `server` for a change in the personal space of the linked server (never a folder on this computer). |
| `chatgpt.changed` | sidecar | `state`: the full `ChatGptState`, on every account, limit or sign-in change. Never carries a token. |
| `git.changed` | sidecar | `cwd` of the project folder or chat worktree whose git status changed |
| `git.progress` | sidecar | `actionId`, `step` and optional latest output `line` |
| `pulls.changed` | sidecar | `links` with current pull requests and watch status by chat id |
| `schedules.changed` | sidecar | `schedules`: every entry with its `when` in structured form, on each change |
| `agent.ui` | sidecar | `id`, `sessionId`, `sentAt`, `action`: what an agent asks of the open window, described below |
| `flamewake.changed` | daemon | `status`, `error` on engine status changes across all workspaces |
| `flamewake.tell` | daemon | `tell` validated by `FlamewakeTellSchema`. Only live streams receive `level`, `heard` and `fuse`, without cursors. Slow readers receive the newest level. The daemon consumes `pass` and `finished` privately |
| `lines.changed` | sidecar | `state`: the full `lines.state` object, debounced for 300 ms |
| `link.changed` | daemon | `state`: `ServerLinkState`, sent to every workspace stream when the link of this computer changes |
| `computers.changed` | daemon | `ComputersState`, sent to every workspace stream when anything but `latencyMs` or `lastSeenAt` changes, including `revision` and `activityRevision`; load changes come at most every 15 s |
| `computers.step` | daemon | `host`, `step` (`connecting`, `checking`, `installing`, `starting`, `pairing`) while a computer is added or updated over SSH |
| `computers.moves.changed` | daemon | `moves` (`Move[]`, `shared/moves.ts`), sent to every workspace stream when a move changes, at most every 200 ms while bytes grow |
| `lines.push` | sidecar | `lineId`, `name`, `text`, `kind` (`message`, the default, or `approval`): a delivered proactive message of that line or an approval one of its tasks waits for; the daemon turns it into a push of that kind that opens the line, without answer buttons |
| `browser.event` | sidecar | `event`: the state of a chat's browser, or a picture of its page (`kind: "frame"`). Frames carry no cursor and are not replayed |
| `terminal.event` | sidecar | `event`: live push stream of terminal tab lists, PTY chunks, exits, and errors |
| `agent.exit` | daemon and shell | `code`, `signal?`, `message?`, `restarting?` (shell only, planned host replacement) |
| `stream.hello` | daemon | `protocolVersion`, `epoch`, `cursor`, `resumed`, `reason?`: first message of every event stream |
| `stream.error` | daemon | `code`, `message`: a WebSocket frame the daemon could not read |
| `daemon.ready` | daemon | `name`, `pid`, `url`, `profile`: the single stdout line of `host start` |
| `project.changed` | shell | `cwd` |
| `project.blocked` | shell | none: unsaved files held the window in its folder |
| `projects.changed` | shell and sidecar | Without `pending`, refresh the workspace list via `projects.list`. With `pending`, replace parked waits with the complete array of `{cwd, sessionId, approvals, questions}` counts, including an empty array when cleared. Never includes request ids, tools, arguments or chat content. |
| `session.open` | shell | `id`; open target session once workspace is ready |

`status` carries `projectRoot: string | null` (`null` when running without an open project) and `trustState: "unknown" | "trusted" | "untrusted"`.

Global `status` broadcasts the default `provider` and `model` without `sessionId`, whereas `status` called with `sessionId` returns chat-scoped `info` first. `model.set` with `sessionId` appends a durable `model.selected` event (`sessionId`, `provider`, `model`, `reasoning?`, `variant?`) to that chat without altering global defaults; omitting `sessionId` updates the default model for new chats. Reopened chats restore their latest `model.selected` (or latest primary run model on legacy logs), applying changes on the next turn after any in-flight request finishes.

`status` is emitted on boot and after `hello`, `status`, `trust.accept`, `trust.reject`, `settings.save`, `access.set`, and `model.set`. `sessions` summarizes all active sessions (`sessionId`, `running`, `turns`, `queue`, `approvals`, `jobs`). Missing provider credentials populate `configError` while keeping the sidecar alive.

`sessions.interrupted` emits on boot when prior sessions were cut short, listing all `interrupted` IDs alongside any auto-`resumed` IDs (`sessions.autoResume`, capped at `sessions.maxConcurrent` and never re-resuming an already resumed run).

`agent.exit` notifies clients that a runtime exited without being asked to, or tells the window that the shell lost its connection to the daemon, so the window can reconnect using bounded backoff. A planned service restart reconnects without spending a crash retry. A `response` from the daemon fails the commands that were waiting on that runtime. `project.changed` announces that the shell switched workspaces and attached to the runtime of the new one. `stream.hello`, `stream.error` and `daemon.ready` never reach the renderer: the shell consumes them.

## Window actions

An agent reaches the open window with the message `agent.ui`: `id`, `sessionId` of the chat, `sentAt` (epoch milliseconds) and `action` (`shared/agent-ui.ts`: layout, panes, sidebar, chats, settings page, appearance, notification, file manager, editor). Every window of the workspace gets it, runs it and answers with `agent.ui.result`; the tool gives up after 8 seconds. A window ignores an action sent more than 60 seconds earlier, which only a replay can bring, and stays silent about what it cannot do at all, such as a file manager in a browser. A browser or phone answers 1.5 seconds late so that the desktop window is heard first. An action that would move the view is refused while the person types or looks at another chat. A background workspace passes only `notify` on; the daemon also pushes it to paired phones.

## Errors

Uncorrelated command failures (without `requestId`) and fatal task errors emit an `error` event:

```json
{ "type": "error", "code": "invalid_input", "message": "prompt is required" }
```

| Code | Condition |
|---|---|
| `invalid_input` | Command envelope or field failed schema validation |
| `provider_failed` | Upstream provider failed after all retries and failover routes |
| `context_overflow` | Prompt still exceeds context window after compaction |
| `provider_limit` | Provider rate or quota limit hit (includes `limit` and `resetAt`) |
| `cancelled` | Task stopped by user or abort signal |
| `run_failed` | `run` failed to start (includes `sessionId` or `clientId`) |
| `startup_failed` | Sidecar failed during initialization |
| `project_locked` | Another Flecten sidecar holds `.flecten/sidecar.lock` (message includes PID and lock path) |
| `protocol` | The daemon received a non-JSON or oversized line from a runtime, or the shell a frame it cannot read |
| `computer_folder` | The other computer does not open this folder; its runtime on this computer ends |
| `invalid_frame` | `stream.error` only: a WebSocket frame was not a JSON text frame with a `command` |

## Between computers

A computer keeps `GET /api/computer` of every added one open (`ComputerFrameSchema` in `shared/computers.ts`). Its `hello` carries `features`, the `addresses` its listener answers at and the `macs` of its network cards; `addresses`, `load` and `models` frames follow while it is connected, looked at every 15 s.

Before a device secret goes to an address the computer told by itself, that address answers `POST /api/proof` `{deviceId, nonce}` without a cookie with `{proof}`: HMAC-SHA-256 keyed with the SHA-256 of the device secret over `flecten-computer-proof-1`, a newline and the nonce. An unknown device gets a random answer. A secret paired over https or SSH never goes to a plain http address, and no request between computers follows a redirect.

## Versioning

Breaking protocol changes bump both sidecar and app versions; mismatched clients must surface an explicit error rather than hanging silently. The daemon API carries its own `protocolVersion` in `GET /v1/hello`, in the discovery record and in `stream.hello`: a client that finds a daemon with another version reports it instead of talking to it or replacing it.

## Deep Links

Installed builds handle `flecten://mcp/add` with `url` and `name`, or `config` (base64url) and `name`, up to 8192 characters. The shell emits `mcp.link` with the original link; it never adds or connects a server.

Installed builds handle `flecten://session/<id>?project=<absolute-path>` via the OS protocol handler. The shell validates URL scheme, session `id`, existing absolute project directory, and absence of extra query parameters, then emits `session.open` once the window connects. Opening a deep link selects the saved session without invoking the model or altering workspace trust; dev and test runs never mutate OS protocol registrations.

Installed builds also handle `flecten://line/<line id>?repo=<owner/name>&number=<n>&comment=<id>` (from the "Fix in Flecten" links that lines post on GitHub, which reach it through `https://annenkovlabs.github.io/flecten/open/#line=<line id>&repo=<owner/name>&number=<n>&comment=<id>`). The shell accepts exactly these three parameters with a line id of lowercase words, a two-part repository name and positive integers, and emits `line.open`; it never starts work. `line.open` carries `lineId`, `repo`, `number` and `comment`: the UI opens that line's chat, sets the composer to "Fix this", attaches the comment text from `lines.github.comment` as context and waits for Send.

### GitHub state for the settings UI

Everything the GitHub section of a line's settings needs: `lines.github.state` (connection and per-repository owner), `lines.github.connect` (open the returned `url` in the browser, show "Waiting for GitHub" until `connected`), `lines.github.disconnect` (All lines settings; show the returned `url`), `lines.github.login`, and `lines.line.update` with `github` (switch) and `githubRepos` (`{ "<owner/name>": { triage, triagePublic } }`) from `LinesLine`. "Add repositories" opens `https://github.com/apps/<appSlug>/installations/new`. In the chat, a thread with `source.kind: "github"` has `source.ref` as the comment URL; journal entries have `kind: "github"`; `github` tool calls with `operation` `reply` or `check` carry `repo` and `number` for the line "Replied on <repo>#<number>". GitHub writes that wait for approval appear in `inbox` as items of kind `approval` with `title: "github"` and no `project`; answer them with `lines.inbox.respond` like other approvals. For the card inspector, `AtlasCard.pullRequest` is saved with the normal card write.

## Talker and Worker Events

In dual-role chats, the Worker status includes optional `time` (`mode`, `elapsedMs`, optional `leftMs`, and `overMs` once a sprint is past its target), `watchdog` (active incidents with `incidentId` and `kind`, optionally `cause`, `attempt` or `until`) and optional `checkpointId`. Recovery operations belong to the [Talker tool](TALKER-WORKER.md) and reuse the existing command and event channels.

`session.started` may carry `role: "talker" | "worker"`, plus `internal: true` when Talker wakes on an internal harness notification (preserving the user's last raw prompt untouched); external `run` commands cannot spoof either field.

`worker.event` wraps a validated Worker event under the parent chat's `sessionId` (disallowing nested `worker.event` envelopes). Scoped `call.id` (`w_<uuid>`) stays identical across `tool.started`, `tool.output`, `tool.finished` (authoritative final status and full log), and `[[id]]` card references.

`stop` with `target: "worker"` halts only Worker using `mode`, whereas plain `stop` halts both Talker and Worker loops. Graceful stop releases parent waits and leaves children running. Force stop cancels children. Use `subagent.stop` or `task` with `operation: "stop"` for one agent. `tool.cancel` resolves scoped call IDs strictly within their owning parent chat, and quitting the application terminates all child executions cleanly.
