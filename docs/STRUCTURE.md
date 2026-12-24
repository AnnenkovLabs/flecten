# Repository Structure

One file, one responsibility. Soft limit: 300 lines; hard limit: 500 lines. Directories group domains; files split by responsibility.

## Localization

`ui/src/lib/i18n.svelte.ts` holds the active locale and interpolates values into catalog strings. `ui/src/lib/i18n/locales.ts` defines the seven supported locales with English as default. Message catalogs are partitioned by UI domain under `ui/src/lib/i18n/messages/`. `shell/dialog-copy.mjs` provides native close-dialog copy. The marketing site uses `web/i18n.js` and `web/locales/`, and translated READMEs live in `docs/i18n/`.

## Backend

| Path | Responsibility |
|---|---|
| `src/app/server.ts`, `server-handlers.ts`, `sidecar-broker.ts`, `sidecar-attach.ts` | Sidecar JSONL protocol, local IPC broker fan-out, secondary attach/promotion, command schema validation, and responses |
| `src/daemon/daemon.ts`, `cli.ts`, `client.ts`, `shared/daemon-protocol.cjs` | `flectend` headless core: profile lock, loopback listener, discovery record, `host` commands and their HTTP client; see [DAEMON.md](DAEMON.md) |
| `shared/flamewake.ts`, `src/daemon/flamewake/`, `flamewake/` | Voice agent contract, child supervision, history, project and line handoffs, desktop tasks and Rust engine |
| `flamewake/ui/`, `ui/src/components/flamewake/Flamewake.svelte`, `ui/src/lib/flamewake/api.ts`, `store.svelte.ts` | The original React page of Flamewake, built into `ui/dist/flamewake/` and shown in one same-origin frame; the store is only the bridge (`ask` from the page, `tell` and `host` to it), status for the sidebar dot and focus-driven `home` |
| `shared/browser.ts`, `shared/browser-library.ts`, `shared/browser-placeholders.ts` | Contract of the agent browser with the window, of its passwords, contacts, extensions and history, and the names that hide personal data; see [BROWSER.md](BROWSER.md) |
| `src/browser/` | Sessions, control, steps, page outline, request card, download and start of the two browsers |
| `src/browser/logins/`, `passkeys/`, `private-data/` | Encrypted vault, profiles and import; passkeys inside pages; replacing passwords and personal data before a model sees them |
| `src/browser/extensions/`, `history.ts`, `devtools/` | Extensions for both browsers, visited pages, and the developer tools |
| `src/tools/browser/`, `prompts/browser/` | The agent's browser tools and the guide of each mode |
| `ui/src/components/browser/`, `ui/src/components/browser-library/` | The Browser tab, and its section in Settings |
| `src/lines/desktop.ts`, `ask-person.ts` | Lines desktop tool and the human approval shared with GitHub writes |
| `shared/remote.ts`, `src/daemon/remote/control.ts`, `storage.ts`, `devices.ts` | Remote schemas, loopback management, settings, pairing, credentials and live device connections |
| `src/daemon/remote/listener.ts`, `files.ts`, `routes.ts` | Browser API, static files, uploads, workspace protocols, LAN and tunnel lifecycle |
| `src/server/hub.ts`, `link-client.ts`, `link-store.ts`, `host.ts`, `migrate.ts`, `routes.ts`, `shared/server.ts` | Server mode: the link between a computer and a server, server commands, migration and loopback routes |
| `shared/computers.ts`, `src/computers/`, `src/git/origin.ts`, `install/computer.sh`, `shell/computer-files.mjs` | Several computers: saved computers and secrets, pairing by link or SSH with installation, presence, remote folders and their relayed runtimes, attachments sent there, and the repository identity that matches folders between computers; see [COMPUTERS.md](COMPUTERS.md) |
| `shared/moves.ts`, `src/move/` | Moving a chat with its files and history to another computer, the side of the runtime: packing into git bundles, the choice between the old folder, a separate copy and a new one, taking back a land that did not finish, and the mark that holds a chat which left |
| `src/app/daemon-commands.ts` | Protocol commands the daemon answers itself, before a runtime sees them |
| `ui/src/lib/computers/`, `ui/src/components/computers/`, `ui/src/lib/place.ts` | Computers in the window: settings, sidebar filter, folder browser, chat chip, lost connection notice, and the key of a folder on a given computer |
| `src/daemon/remote/notifications.ts`, `web-push.ts`, `awake.ts`, `background.ts` | Notification transitions, Web Push delivery, sleep inhibition and user services |
| `src/daemon/http.ts`, `auth.ts`, `problem.ts`, `schema.ts`, `command-check.ts` | Daemon API routing, request guard (Host, Origin, bearer token), problem details, boundary schemas, and command envelope check |
| `src/daemon/workspaces.ts`, `workspace.ts`, `runtime-process.ts`, `restart-policy.ts`, `line-pump.ts` | Workspace registry and ids, runtime supervision, reply routing, retention, unattended restarts, and bounded UTF-8 line reading |
| `src/daemon/sse.ts`, `socket.ts`, `event-ring.ts`, `wire.ts` | Server-sent event and WebSocket transports, bounded replay ring for resumable streams, and daemon-originated messages |
| `shared/storage-migration.ts`, `src/app/storage-bootstrap.ts`, `src/store/storage-migration/` | Mandatory startup migration gate, typed progress, verified originals, resumable publication, and durable acceptance |
| `ui/src/components/StorageMigration.svelte`, `ui/src/lib/run/storage-migration.svelte.ts` | Non-dismissible migration screen, error retry, and handoff to live runtime status |
| `shared/review*.ts`, `src/app/review/`, `src/app/review-handlers.ts`, `prompts/review/` | Independent read-only code review tab: git/area scope resolution, single/panel/swarm orchestration, deterministic checks, verification, scoring, and fix handoff; see [REVIEW.md](REVIEW.md) |
| `ui/src/components/review/`, `ui/src/lib/review/`, `ui/src/lib/i18n/messages/*/review.ts` | Review tab interface: two-column panel with target, lens, mode, and model setup, saved custom lenses, polled run view with findings, coverage, and triage, run history, and seven locale catalogs |
| `shared/twin*.ts`, `src/app/twin.ts`, `twin-factory.ts`, `twin-handlers.ts` | Twin state, commands, training runs and the wire schemas; see [TWIN.md](TWIN.md) |
| `src/app/session-twin.ts`, `twin-recorder.ts`, `twin-dispatch.ts` | When Twin wakes in a chat, which words belong to which work, and where its remarks go |
| `src/app/twin-agent.ts`, `twin-watch.ts`, `src/twin/wake.ts`, `workspace.ts`, `browser.ts`, `tools.ts` | The background agent per chat: model fallback, wake message, confined workspace, `bash` and `read` |
| `src/twin/library.ts`, `library-view.ts`, `state.ts` | Cases shared by all projects, their Markdown mirror, project switches and migration |
| `src/twin/extraction.ts`, `inference.ts`, `episodes.ts`, `sources.ts` | Learning: history import with the work around each message, quote checks, and the rule that one event stays a case |
| `src/security/isolated-sandbox.ts` | Read-only view of selected roots with home hidden, one writable folder and its own process namespace |
| `src/app/service.ts`, `service-types.ts` | Dependency wiring and public application API |
| `shared/access-mode.ts`, `src/app/access.ts` | Shared access-mode catalog, custom-policy detection, and validated security config updates |
| `src/app/conversation.ts`, `conversation-options.ts`, `worker-tool.ts`, `worker-references.ts` | Independent Talker/Worker sessions, routing, role models, scoped references, and Worker events |
| `src/app/conversation-budget.ts`, `single-session.ts`, `twin-accounting.ts`, `src/core/session/run-accounting.ts` | Shared durable chat budget, primary and auxiliary call accounting, and missing-receipt tracking |
| `src/app/worker-run.ts`, `worker-notices.ts`, `worker-watchdog.ts`, `worker-rollback.ts` | Worker execution lifecycle, Talker wake-ups, local incident handles, and checkpoint recovery |
| `src/core/session/run-clock.ts` | Monotonic clock of every run: deadline, pace, child clocks and the time line after tool batches |
| `src/core/message-time.ts`, `src/util/local-time.ts` | Local time, pause and date change delivered with each message; formatting in the user's zone |
| `src/app/worker-recovery.ts`, `conversation-restore.ts` | Operational Worker recovery, session handles, uncertain side effects, and persisted partial progress |
| `src/app/session-pool.ts`, `recovery.ts`, `session-replay.ts` | Concurrent sessions, crash recovery, and model history reconstruction |
| `shared/chats.ts`, `shared/actor.ts`, `src/app/chats/`, `src/tools/chats/`, `prompts/chats/`, `prompts/models.yaml` | [Orchestration](ORCHESTRATION.md): the `chats` tool, links between a leading chat and its chats, the wake, and the curated model notes |
| `shared/model-choice.ts`, `src/app/session-models.ts`, `session-model-options.ts` | Per-chat model, reasoning, and variant selection, durable restore, and resolved provider transport options |
| `shared/model-variants.ts`, `model-name.ts`, `reasoning-effort.ts`, `src/app/model-families.ts`, `ui/src/lib/models/`, `ui/src/components/models/` | Ids that are levels of one model folded together, the combined model, reasoning and speed popup, and the question before a change that drops the prompt cache |
| `shared/difficulty.ts`, `src/core/difficulty.ts`, `src/core/subagents/inheritance.ts`, `prompts/difficulty/`, `ui/src/lib/run/difficulty.ts` | Per-chat difficulty mode: prompt delivery, restatement after compaction, Flash inheritance by subagents, and the composer choice; design in [DIFFICULTY.md](DIFFICULTY.md) |
| `src/core/fresh-look/`, `shared/fresh-look.ts`, `prompts/fresh-look/` | Persistent: an independent read-only look at a finished result, and the loop that returns objections to the author |
| `shared/task-progress.ts`, `src/core/progress/`, `src/app/task-progress-tracker.ts` | [Task progress](PROGRESS.md) snapshots, evidence, bounded model estimates and per-session lifecycle |
| `src/app/event-journal.ts`, `session-logs.ts` | Cursor-based live event replay and durable JSONL persistence |
| `src/app/session-history.ts`, `session-export.ts` | Retention policy, trash, and portable session export |
| `shared/message-branches.ts`, `src/store/events/branches.ts`, `src/app/message-branches.ts`, `message-attachments.ts`, `session-pages.ts` | Typed message revisions, reused stored attachments, append-only branch selection, branched continuations, and branch-scoped page archives |
| `src/app/extensions.ts`, `extension-runtime.ts`, `extension-handlers.ts` | MCP/skill lifecycle and UI elicitation requests |
| `src/app/mcp-service.ts`, `mcp-edit.ts` | The MCP commands of the window: add, import, edit, access, remove, sign-in |
| `src/app/mcp-widgets.ts`, `mcp-app-context.ts` | MCP widgets: open, call, read, and the note for the next message |
| `src/app/provider-state.ts`, `provider-ops.ts`, `provider-secrets.ts` | Provider status projection, connectivity probes, catalog sync, and secret redaction |
| `src/app/provider-auto-refresh.ts`, `src/providers/actualize.ts`, `shared/model-draft.ts`, `ui/src/components/ProviderModelRefresh.svelte` | Hourly model metadata refresh, baseline-preserving manual overrides, open-draft reconciliation, and per-provider settings |
| `src/config/` | Schema versions, migrations, Zod schemas, defaults, unified global desktop profile, scoped secrets, destination binding, and atomic writes |
| `src/core/session/` | Canonical session lifecycle, budgets, approvals, run start/stop, and typed events |
| `src/core/loop/` | Model stream consumption, tool batches, continuation, retries, and emergency compaction |
| `shared/compaction.ts`, `src/core/session/compact-command.ts`, `src/core/loop/compaction-life.ts`, `src/app/compaction-recovery.ts`, `ui/src/lib/run/compaction-row*.ts`, `ui/src/components/CompactionRow.svelte` | The life of one compaction: typed events, the manual command, the close after a restart, and the single thread row |
| `src/core/loop/external-access.ts`, `tool-authorization.ts` | Canonical external-directory scopes, chat-wide grants, pre-execution authorization, and logical/OS sandbox updates |
| `src/core/pages/`, `src/context/` | Typed Worker page lifecycle, archive port, structured summaries, tokenizers, context budget, and pruning |
| `src/tools/context/run.ts`, `src/store/pages.ts` | `begin`/`complete`/`list`/`read`/`search` context tool and durable segment archive with restore and fork copy |
| `src/core/queue/`, `goal/`, `subagents/` | Session message queue, goal tracking, and subagent runtime |
| `shared/hooks.ts`, `src/core/hooks/`, `src/app/hook-test.ts` | Shared hook event catalog and schemas, matcher/executor, and draft dry-run runner; see [HOOKS.md](HOOKS.md) |
| `src/core/subagents/chat.ts`, `src/tools/task/`, `ui/src/lib/messenger.svelte.ts`, `ui/src/components/AgentChats.svelte`, `AgentDialogue.svelte`, `SubagentChat.svelte` | Agent mailboxes, lifecycle controls, log snapshots, the Chats tab and per-agent history |
| `src/core/subagents/tasks.ts`, `result.ts`, `src/app/subagent-report.ts` | Independent child task lifecycle, report schema validation, and single tool-free `submit_report` repair pass |
| `src/core/memory/` | Main-model `memory` tool, topic catalog, batch reads, quote/source verification, schemas, pre-request delivery, and revision visibility |
| `shared/atlas.ts`, `src/atlas/`, `src/app/atlas-handlers.ts`, `atlas-unfinished.ts`, `src/tools/atlas/` | [Atlas](ATLAS.md) schemas, project and personal files, links, watching, proposals, runtime commands, unfinished sessions and agent tool |
| `src/lines/github/`, `src/daemon/remote/github.ts`, `site/open/` | The GitHub channel of Lines: the personal App, polling and webhooks, the `github` tool, runtime-made commits for `push` and `open_pr`, progress in the line's comment, Atlas cards with pull requests, and the static page behind "Fix in Flecten" links |
| `shared/lines-activity.ts`, `ui/src/lib/lines/activity*.ts`, `src/lines/awareness.ts`, `source.ts` | What the person just did in Flecten, as Lines sees it, and where a line finds Flecten's own source |
| `shared/lines.ts`, `src/lines/`, `src/app/lines-handlers.ts`, `line-origin.ts`, `src/daemon/lines.ts`, `src/tools/lines/` | [Lines](LINES.md) contract, per-line threads, tasks, watches, journal and delivery policy, presence and rhythm, scouts, plugin channels, the daemon observer of task events and incidents, commands and the tools of the Lines session |
| `src/app/memory.ts`, `src/store/memory.ts`, `memory-mutations.ts` | Workspace-shared `MemoryPort`, CAS updates, atomic reconciliation, metadata cache, audit trail, and legacy migration |
| `shared/dictionary.ts`, `src/dictionary/`, `src/app/dictionary.ts` | Term schemas, remote category sync, surface-form matching, and project-local memory overrides |
| `src/core/types/` | Message, event, tool, command, and result types |
| `src/core/attachments.ts`, `media.ts`, `audio-duration.ts`, `image.ts` | Multimodal content parts, modality checks, image magic-byte detection, and media token estimation |
| `shared/image-generation.ts`, `src/images/`, `src/tools/image/`, `src/app/image-secrets.ts`, `image-ops.ts` | Image service catalog and settings, one adapter per API format, `generate_image` tool, stored keys and the free connection check |
| `ui/src/lib/image-sketch/` | Drawing shown while a picture is generated: composition motifs, strokes and their player |
| `src/app/vision.ts`, `src/core/session/vision.ts`, `src/core/loop/vision.ts` | Vision helper selection, image description fallback for text-only models, caching, and cost accounting |
| `src/skills/` | Skill discovery, SHA-256 trust, catalog, activation, `allowed-tools` scoping, resources, replay, Scout request, and metadata writer |
| `src/core/skills/` | Port and step-boundary delivery of background-selected skills |
| `src/app/skill-scout.ts`, `skill-conversation.ts`, `skill-service.ts` | Background selection lifecycle, the conversation it reads, and service wiring |
| `src/app/skill-cards.ts`, `src/store/skill-cards.ts` | User-started metadata job and its per-user card file |
| `src/mcp/` | SDK transports, OAuth PKCE, health checks, tool/resource/prompt catalogs, elicitation, server views and widget pages |
| `src/mcp/setup/` | Recognizing, finding and searching servers to add, and MCP bundles |
| `src/config/mcp-secrets.ts` | Keys of MCP servers in the secret store |
| `scripts/sync-mcp-logos.mjs` | Downloads the service logos in `ui/public/mcp-logos` and writes `ui/src/lib/mcp/logos.generated.ts` |
| `src/modules/`, `src/core/modules/`, `src/app/modules.ts` | SDK/MCP module bundles, session/project platform services, hot-loading, dependency graph, trust, and append-only context |
| `src/modules/marketplace.ts`, `marketplace-download.ts`, `shared/module-marketplace.ts` | Built-in and HTTPS module catalogs, package verification, dependency resolution, and marketplace IPC |
| `src/marketplace/index.json` | Empty built-in catalog compiled into the binary with no implicit remote seeding |
| `src/core/services/`, `src/app/session-storage.ts` | `replace`/`wrap`/`provide`/`require` typed service container, leases, and unified event-log/index storage |
| `src/core/types/event-schema.ts` | Shared Zod event schemas for native drivers and durable log readers |
| `src/commands/` | User-level and project-level slash commands |
| `src/security/provider-protection.ts`, `src/security/provider-secrets/`, `shared/provider-protection.ts` | Per-provider secret tagging, reversible placeholders, and bounded response checks; see [PROVIDER-PROTECTION.md](PROVIDER-PROTECTION.md) |
| `src/providers/gateway-detection.ts`, `gateway-signals.ts` | Unauthenticated detection of public New API / One API gateway signatures |
| `src/providers/` | Four protocol adapters, HTTP/SSE transport, auth helpers, model catalog, probes, discovery, and failover |
| `src/providers/chatgpt/`, `shared/chatgpt.ts` | ChatGPT sign-in (`oauth.ts`), stored accounts (`store.ts`), the sticky account pool and its usage limits (`pool.ts`, `account.ts`, `limits.ts`), the streaming request that moves to the next account (`stream.ts`) and the plan's model list (`models.ts`) |
| `src/app/chatgpt-service.ts`, `chatgpt-handlers.ts` | What a sign-in adds to the settings, and the `chatgpt.*` commands |
| `src/providers/forced-tools.ts`, `claude-strict-schema.ts`, `src/config/model-compat.ts` | Documented forced tool use limits, the tool choice each request sends, strict schemas within the Claude subset, and per-model compatibility settings |
| `src/providers/model-metadata.ts`, `ui/src/lib/settings/model-metadata.ts` | Generation-free model capability/limit lookup from provider APIs and catalog |
| `src/providers/model-identity.ts`, `model-version-order.ts` | Catalog metadata matching across canonical IDs, declared version/tier orders and uncensored/abliterated derivatives, preserving checkpoints and API precedence |
| `src/translation/`, `src/app/translation.ts` | Streaming Markdown/text node translation, bounded cache, session agent language, localized view projection, and provider routing |
| `src/tools/` | Tool registry, argument repair, output budgets, log persistence, and built-in tools |
| `src/tools/tool-search.ts`, `registry.ts`, `src/providers/anthropic-deferred.ts` | Tools that wait until loaded: search, loading, restoration across compaction and reopen, and native loading on the Anthropic API |
| `src/tools/jobs/remote.ts`, `remote-runner.py`, `ssh-capability.ts` | Durable remote Linux jobs, process identity verification, reconnect, and scoped SSH agent access |
| `src/tools/util/scratch.ts`, `src/security/session-grant.ts` | Session-scoped scratch directories and owner/policy-versioned grants |
| `src/tools/grep/line-matcher.ts`, `glob/gitignore.ts`, `read/run.ts` | Interruptible regex worker, nested `.gitignore` scopes, and mid-line/byte-bounded file reads |
| `src/sandbox/` | Sandboxes: git worktree lifecycle, port leases, include-list copy, project setup, records, and the manager; see [SANDBOXES.md](SANDBOXES.md) |
| `src/app/agent/plan.ts`, `plan/`, `worktree.ts`, `src/app/sandbox-move.ts`, `src/security/holds.ts`, `read-only-command.ts`, `src/core/loop/carried-plan.ts`, `shared/plan.ts`, `ui/src/components/PlanCard.svelte`, `PlanDock.svelte`, `plan/` | [Plan mode](PLAN.md) and moving a running chat into a worktree: the tools, the plan files, the review, the refusals of the permission layer and the classifier of reading commands |
| `src/tools/notebook/` | `notebook_edit`: one cell of a Jupyter notebook |
| `src/app/sandbox-session.ts`, `subagent-sandbox.ts`, `sandbox-handlers.ts` | Session options bound to a sandbox, subagent worktree isolation and folder inheritance, and the `sandboxes.*` commands |
| `src/app/voice-handlers.ts` | The `voice.*` and `vr.*` commands: dictation, speech and the scenes a headset asks for |
| `shared/git.ts`, `src/git/`, `src/app/git-service.ts`, `git-handlers.ts` | Git status, commits, push, update and branch switching in the project or chat worktree, with progress and change events |
| `src/github/`, `src/app/pull-service.ts`, `pull-handlers.ts`, `pull-links.ts`, `pull-watch.ts`, `src/tools/github/` | GitHub CLI transport, pull request details and actions, chat links and watches, and the project GitHub tool |
| `shared/schedule.ts`, `src/app/schedule/`, `src/app/agent/schedule.ts`, `monitor.ts` | Cron and one-time entries, wake-ups, monitors and the runs that wake a chat; see [SCHEDULE.md](SCHEDULE.md) |
| `src/terminal/` | Persistent PTY, background jobs, process-tree termination, and resource monitors |
| `src/terminal/command-completion.ts` | Explicit shell command framing with nonce, exit code, and intact line endings across ConPTY/POSIX |
| `src/terminal/process-scope.ts`, `native-processes.ts`, `windows-processes.ts` | Inherited Linux process markers, POSIX process/socket metrics, and schema-validated Windows CIM snapshots |
| `src/security/` | PermissionEngine, workspace trust, OS/logical sandbox, protected paths, and secret backends |
| `src/security/shell-lexer.ts`, `shell-expansions.ts`, `shell-paths.ts`, `src/tools/util/mutation-path.ts` | Lexer-driven shell path extraction and pre-mutation canonical path re-verification |
| `src/store/` | Durable event log, message queue, page archives, memory store, and file/shell checkpoints |
| `src/util/abort.ts`, `mutex.ts`, `atomic.ts` | Abortable IO waits, async mutexes, and deadline-bounded atomic file writes |
| `src/util/child-pipe.ts` | Child stdin writes whose broken-pipe rejection must never end the agent process |
| `src/observability/` | Bounded structured logs, counters, trace IDs, crash reports, diagnostic bundles, and opt-in telemetry |
| `src/util/`, `src/errors/` | Pure utility helpers and typed error hierarchy |

## VR client

`vr/` is the page the remote listener serves at `/vr/` for a headset browser, built with Three.js into `ui/dist/vr/`; `vr/DESIGN.md` holds its direction. In `vr/src`, `client/` pairs with the daemon, follows its socket and turns protocol events into what the room shows, with a scripted stand-in for tests; `room/` builds the room, its light, fire and holiday decor, and in `room/outside/` the view behind the window; `places/` holds the hall with a door per project, the library with a book per chat and the way between them and the room; `mascot/` models and animates the plush teammate and its subagents; `desk/` holds the things on the table (keyboard, notebook, cards, bell, captions, project tags, the computer screen); `hands/` draws the mittens on the controllers and handles poking and pointing; `voice/` listens, detects where a sentence ends and speaks; `sound/` synthesises the ambience, effects and music; `session/` covers the flat landing page, entering the headset and the director that turns agent events into moods, speech and things on the table; `stage/` runs the scene code the agent writes inside a sandboxed QuickJS worker, lays it out on the table and checks it can be seen and read; `surface/` is the shared kit for every surface with text; `games/` holds the three exercise rounds; `share/` sends a computer window to the headset over WebRTC. The files at the top are the entry point, the contracts between modules, the seven-language strings, the palette, the view without a headset and frame statistics. The desktop side is `ui/src/components/remote/VrCard.svelte`, `PairDialog.svelte` and `components/settings/SpeechSettings.svelte`.

## Window and UI

| Path | Responsibility |
|---|---|
| `shell/remote-bridge.mjs`, `summary-protocol.mjs`, `summary-protocol.d.mts`, `workspace-media.mjs` | Remote IPC and desktop presence, shared summary, module and media responses |
| `shell/main.mjs` | Electron lifecycle, window management, and wiring of the daemon bridge to the window |
| `shell/agent-bridge.mjs`, `daemon-client.mjs`, `daemon-link.mjs`, `workspace-lease.mjs`, `workspace-waits.mjs`, `agent-process.mjs` | Daemon client of the shell: discovery, owned daemon start, workspace attach with cursor resume, busy workspace retention across project switches, and agent launch resolution |
| `shared/project-index.cjs`, `shell/projects.mjs`, `src/app/project-list.ts`, `project-trust.ts` | Saved workspaces, canonical trust state, active workspace switching, and cross-project session listing |
| `shell/preload.cjs`, `agent-commands.json` | Validated `window.desktop` IPC bridge and command allowlist |
| `shell/deep-links.mjs`, `window-state.mjs` | Deep-link session routing and monitor-aware window bounds restoration |
| `shell/updater.mjs` | Ed25519-verified update loop: scheduled checks, background download, and restart/quit installation |
| `shell/github-update-provider.mjs` | GitHub Releases feed resolver: latest published release and signed channel manifest lookup |
| `shell/update-runtime.mjs` | Shell updater controller wiring feed, runtime status settings, and IPC |
| `shell/update-policy.mjs`, `shared/update-settings.cjs` | Channel/feed/backoff policy and shared update settings normalization across sidecar and shell |
| `ui/src/App.svelte` | Top-level screen composition and global keyboard shortcuts |
| `ui/src/components/ProjectNavigation.svelte`, `ProjectTrust.svelte`, `ProjectGroup.svelte`, `ui/src/lib/run/projects.svelte.ts` | Sidebar project/session tree, folder context menu, and workspace trust prompt |
| `ui/src/components/TaskCard.svelte`, `ui/src/lib/task-card.svelte.ts` | The one card beside the sidebar that follows the hovered or focused chat row |
| `ui/src/app.css` | Single source of design tokens, font declarations, and base styles |
| `ui/src/lib/interface-scale.svelte.ts`, `ui/src/lib/appearance.svelte.ts`, `components/settings/AppearanceSettings.svelte`, `ScaleSlider.svelte` | Window-persisted interface zoom (75-125% via `webFrame`), reading text scale, HTML summary scale, chat width, and code/terminal font sizes |
| `ui/src/controls.css` | Shared button, input, and toggle primitives across surfaces |
| `ui/src/components/TaskProgressBar.svelte`, `ProgressDetails.svelte`, `ui/src/lib/run/progress.svelte.ts` | Chat and IDE progress row, evidence, timing and replay state in the shared checklist dock |
| `ui/src/custom-controls.css`, `ui/src/components/controls/`, `ui/src/lib/tooltip.ts` | Custom checkbox, slider, progress, keyboard-accessible select/combobox, and `data-tooltip` floating layer |
| `ui/src/lib/modal.ts`, `clipboard.svelte.ts` | Unified modal focus/escape lifecycle and confirmed clipboard copy |
| `ui/src/lib/run.svelte.ts`, `run/` | Renderer state projection from canonical sidecar events and IPC responses |
| `ui/src/lib/run/model.ts` | Per-chat model state, global defaults separation, and serialized updates immune to stale cross-chat responses |
| `ui/src/lib/run/message-history.svelte.ts`, `composer/drafts.svelte.ts`, `composer/attachment-draft.ts` | In-composer message editing, isolated edit vs new-message drafts, and chat-bound async attachments |
| `ui/src/lib/composer/draft-storage.ts` | Schema-validated per-chat/per-project composer draft persistence, throttled writes, lifecycle flush, and last-chat restore |
| `ui/src/lib/link-tags/`, `ui/src/tags.css` | Tags for web addresses, files and GitHub references: labels, outline and filled icons (the style is chosen in Appearance), the form of a file path, and where a click leads |
| `ui/src/components/TagLayer.svelte` | Shared behaviour of the chat's tags: context menu, pull request glance on hover, quoting a selected passage |
| `ui/src/lib/composer/command-tag.ts`, `quote.ts` | Tag of a known command at the start of a message, and a selected passage as a mention with its text |
| `ui/src/lib/updater.svelte.ts` | Reactive update status store shared by header pill and About settings card |
| `ui/src/lib/tool-presentation.ts`, `subagent-report.ts` | Human-readable tool labels/states and validated subagent report presentation |
| `ui/src/lib/run/subagents.svelte.ts`, `SubagentPane.svelte`, `SubagentAvatar.svelte` | Dedicated subagent tabs, live logs, independent stop controls, and deterministic subagent avatars |
| `ui/src/lib/agent-protocol.ts`, `types.ts` | Renderer IPC contract and UI view types |
| `ui/src/lib/settings.svelte.ts`, `settings/` | Validated settings drafts, provider connectivity checks, and dirty-state tracking |
| `ui/src/lib/settings/modules.svelte.ts`, `components/settings/ModuleMarketplace.svelte`, `InstalledModules.svelte` | Module catalog browsing, installation, custom HTTPS feeds, and installed package management |
| `ui/src/lib/ide.svelte.ts`, `ide/` | Editor state, tabs, syntax tree, selection symbols, and sidecar-backed file saves |
| `ui/src/lib/thread-*` | Virtualized thread windowing, height measurement, and scroll-anchor preservation |
| `ui/src/components/` | Svelte 5 components driven strictly by props and `ui/src/lib` stores |
| `ui/src/components/settings/` | Settings sections: providers, trust, MCP, hooks, skills, modules, and diagnostics |
| `ui/src/components/skills/`, `ui/src/lib/skill-cards.svelte.ts` | Skill metadata window, shared settings form, and job state |
| `ui/src/components/permissions/`, `settings/PermissionsSettings.svelte`, `settings/SandboxSettings.svelte` | Unified Access view: modes, saved rules, action permissions, and OS sandbox settings |
| `ui/src/components/ApprovalDock.svelte`, `ApprovalCard.svelte` | Pending approval dock above chat and IDE composers with action buttons and persisted history receipts |
| `ui/src/lib/dock/`, `ui/src/components/dock/`, `RightDockBar.svelte`, `RightDockLauncher.svelte`, `NewTabButton.svelte`, `PanelTabs.svelte`, `InspectorPanel.svelte`, `PanelResizer.svelte` | The right panel as a browser of the project: tab ids and the panes of item tabs (file, chat, page, terminal), the tab row of both layouts, the new-tab page, tab keys and per-project tabs; the row itself is `ui/src/lib/workspace.svelte.ts` |
| `ui/src/components/ide/` | File tree, Monaco editor, and diff views |

`shared/session-state.ts` defines the shared schema for lifecycle snapshots across backend and renderer.

## Prompts, Tooling, and Verification

`tests/integration/remote.test.ts` covers pairing, workspace access and revocation. `tests/unit/remote-web-push.test.ts` covers the RFC 8291 encryption vector.

- `prompts/`: System prompt Markdown, capability sections, role contracts, and completion protocols; `memory.md`, `memory-checkpoint.md`, and `tool-description-memory.md` define the memory contract.
- `scripts/`: Build pipelines, lint/architecture rules, docs-as-code checks, coverage, packaged smoke tests, and release tooling.
- `tests/unit/`, `tests/integration/`, `tests/smoke.test.ts`, `vr/src/**/*.test.ts`: Tests exercising real services and protocol adapters against local fixtures.
- `tests/e2e/`: Headless Electron suite with a local mock provider covering core user journeys and visual regression at 1480x940 and 1180x640.
- `tests/fixtures/modules/`: Reference SDK module packages kept exclusively for tests rather than shipped in builds; `computer-use/` exercises Linux Computer Use (session control, private Xvfb/D-Bus display backend, bounded AT-SPI tree, instructions, and Computer surface) via `tests/integration/computer-use.test.ts`.
- `.github/workflows/`: Reusable quality gates, text/LCOV coverage, Electron visual regression, per-OS packaged smoke tests, signing/release pipelines, and diagnostics.
- `docs/`: Architecture, wire protocol, tools, extensions, modules, security model, and feature guides.

`docs/MEMORY.md` specifies the memory runtime and token budgets. `src/tools/memory/run.ts` implements the `memory` tool, while compaction checkpoints piggyback on `src/core/pages/writer.ts` without an extra model round-trip.

## Data Flow

1. Electron attaches to the `flectend` daemon of its profile or starts one, and opens the selected workspace or the profile's `projectless` workspace; the daemon spawns the workspace runtime (the sidecar), which acquires `.flecten/sidecar.lock`.
2. `app` loads config, secrets, instructions, and extensions, then constructs the tool/provider registries and `SessionPool`.
3. The renderer dispatches allowlisted commands through `preload.cjs`; the shell forwards them over its WebSocket and the daemon writes them to the runtime's pipe. The renderer never reads files or calls models directly.
4. `core/session` drives the run loop, message queue, approvals, and tools, emitting typed events.
5. `app` redacts secrets, fsyncs durable event records, and publishes to the in-memory live journal; the daemon stamps each line with a cursor and fans it out, and the renderer receives session-tagged, sequenced events.
6. `run.svelte.ts` projects UI state and reconciles canonical snapshots on IPC completion; reopening a chat hydrates from `events.jsonl`, `events.replay`, and live status.

## Module Boundaries

- `core` never imports `ui`, `shell`, or `store`; persistence enters via explicit ports and callbacks.
- `ui` never imports `core`, `store`, or `tools`; components consume props and helpers from `ui/src/lib`.
- `shell` owns OS windowing and the IPC transport to the window, and is a client of the daemon, with zero harness logic.
- `daemon` owns runtime process supervision and the local API; it relays JSON lines and observes typed session transitions for remote notifications.
- `providers` translates canonical messages and tool schemas into wire protocols without knowing about the agent loop.
- `tools` validates schemas, permissions, and canonical paths prior to execution; all tool output is treated as untrusted data.
- `app` wires domain ports together; new domain capabilities belong in dedicated modules rather than growing `service.ts`.

IDE workspace services: `workspace-files.ts` validates file operations, `workspace-search.ts` runs workspace search, `workspace-replace.ts` applies verified replacement plans, `workspace-git.ts` wraps Git operations, and `ide-terminal.ts` owns the user's interactive PTY. In the renderer, `ide/commands.ts` defines commands and keybindings, `layout.svelte.ts` persists layout preferences, `search.svelte.ts` manages search/replace state, and `git.svelte.ts` projects Git status. IDE components receive workspace state via props and never touch the filesystem directly.

Talker/Worker UI: `ui/src/lib/run/worker.svelte.ts`, `ui/src/lib/run/thread-segments.ts`, `ui/src/lib/run/internal-tools.ts`, `markdown/tool-references.ts`, and `MirroredMarkdown.svelte` project Talker and Worker into one unified `ThreadView` and `RunGroup` activity trace, hiding internal coordination tools while keeping the composer seamlessly responsive during execution.

Twin UI: `ui/src/components/twin/` (including `TwinBlob.svelte`), `ui/src/lib/twin.svelte.ts`, and `ui/src/lib/run/twin-view.svelte.ts` present Twin sources, traits, training progress, dialogue turns, and 3D furry rounded-rectangle chat blobs. `ui/src/lib/twin/` isolates the rig, interactive scene lifecycle, and WebGL2 renderers (`renderer.ts` for the 3D character mesh and `blob-renderer.ts` / `twin-blob.frag` for 3D furry chat message blobs), while `scripts/twin/render-assets.mjs` pre-renders static fallbacks into `ui/public/twin/` from the same canonical shader.
