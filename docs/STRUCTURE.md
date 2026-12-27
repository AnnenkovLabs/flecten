# Repository Structure

One file, one responsibility. Soft limit: 300 lines; hard limit: 500 lines. Directories group domains; files split by responsibility.

## Localization

`ui/src/lib/i18n.svelte.ts` holds the active locale and interpolates values into catalog strings. `ui/src/lib/i18n/locales.ts` defines the seven supported locales with English as default. Message catalogs are partitioned by UI domain under `ui/src/lib/i18n/messages/`. `shell/dialog-copy.mjs` provides the copy of the native close and update dialogs. The marketing site uses `web/i18n.js` and `web/locales/`, and translated READMEs live in `docs/i18n/`.

## Backend

The core is the Cargo workspace in `crates/`; [RUST.md](RUST.md) holds its rules. `js/` is the small JavaScript program that runs the scripts and modules of the user, `schemas/` the tools and answers as a model sees them, `shared/` the contracts of the window.

| Path | Responsibility |
|---|---|
| `crates/agent/` | `flecten-agent`: the sidecar behind a window, the daemon and its clients, the command line, and the hosts of scripts and modules. |
| `crates/agent-context/` | What a run of the agent keeps in the window of the model: the history and its sizes, compaction, rewinding, media for the model, the time of the run and its running calls. |
| `crates/agent-services/` | What the app builds around its sessions: the parts that follow from the settings, the models of the chats, the small background requests, and the subagents. |
| `crates/agent-tools/` | The tools that let an agent run Flecten itself: its window, chats, plans, schedules, storage, settings and the rest of the product. |
| `crates/app/` | The app: every part of the harness put together for one project, its commands and the sidecar. |
| `crates/app-config/` | The settings as the running app uses them: secrets hidden from and restored for the settings screen, provider checks and model refresh, sign-in, and the parts of a session that follow from the settings. |
| `crates/atlas/` | Atlas (pages, boards, canvases of a project and of the person) and the stored state of Lines. |
| `crates/base/` | What every crate of the core stands on: errors, cancellation, tasks, files, paths, text and time. |
| `crates/browser/` | The browsers of the chats: their tools, permissions, and the process that holds the pages. |
| `crates/browser-extensions/` | Extensions of the agent browser and the installation of its two browsers. |
| `crates/browser-vault/` | Logins, profiles, contacts and visited pages of the agent browser, and what a model never reads of them. |
| `crates/checkpoints/` | Checkpoints of a workspace: what a step changed, kept so that it can be undone and redone. |
| `crates/computers/` | Other computers: the ones added here (their connections, folders, ports, moves and led chats) and what this computer serves to a computer that added it. |
| `crates/config/` | Settings: their shape and defaults, loading and saving, stored keys, and the pure questions that several crates ask of them. |
| `crates/context/` | What goes into the model's window: estimates, budgets, compaction, instructions and terms. |
| `crates/conversation/` | Chats: one agent, or a Talker who speaks with the user and a Worker who does the work. |
| `crates/daemon/` | `flectend` with everything only the whole daemon knows (Lines, Flamewake, added computers, remote control, the server link), its `host` command line, and the headless and ACP modes. |
| `crates/daemon-core/` | The gateway of `flectend`: workspaces with their runtimes, and the HTTP, SSE and WebSocket surface that serves them. |
| `crates/daemon-remote/` | Remote control of `flectend` (the listener for paired devices, tunnels, notifications) and server mode (the link between a computer and a server, both of its ends). |
| `crates/delegation/` | Work a chat gives away: subagents with their messages, the fresh look at a finished result, what modules and skills hand to the model, and how far a task is. |
| `crates/diagnostics/` | Errors in the files a session changes: fast local syntax checks, `tsserver` and language servers, and the notes a writing tool adds to its result. |
| `crates/events/` | The data language of the core: events, commands, messages and the queue, with the plain types that more than one subsystem reads. Everything that runs lives in the crates above. |
| `crates/exec/` | Processes of the agent: commands, terminals, background jobs, the sandbox of the system and git worktrees that work as sandboxes. |
| `crates/git/` | The repository of a chat and its pull requests, through the `git` and `gh` programs. |
| `crates/hooks/` | Hooks of the user (commands and HTTP endpoints run on events of a session) and the services that modules replace or wrap. |
| `crates/images/` | Image generation over the APIs of the image services. |
| `crates/lines/` | Lines: the teammate that keeps threads, watches the person's projects and starts work in them. |
| `crates/lines-github/` | GitHub as a channel of Lines: one personal App, webhooks on a server, polling elsewhere. |
| `crates/loop/` | The run of an agent: it asks the model, runs the tools the model calls and goes on until the work is done. |
| `crates/mcp/` | Client of the Model Context Protocol: connects servers, keeps them healthy and gives their tools, resources, prompts and widgets to the model and the window. |
| `crates/mcp-host/` | MCP and skills as the app wires them: setup of servers, their sign-ins and secrets, the window's commands, widgets, and the extensions of a session. |
| `crates/memory/` | Project memory and the pages that take the place of old conversation. |
| `crates/modules/` | Modules: packages of guides, tools, hooks, pages and services that the user installs into a project and trusts by revision. |
| `crates/move/` | Carries a chat, its files and its history to another computer. At any moment exactly one copy of the chat can take a turn. |
| `crates/observability/` | Local diagnostics and anonymous product telemetry. Prompts, outputs, paths and credentials never leave through either. |
| `crates/orchestration/` | What goes on beside the chat in front of the user: schedules, chats that lead others, and what the chats of a folder know of each other. |
| `crates/policy/` | What a session may do: the shell reader, the permission rules, the paths of the sandbox and the protection of secrets from a model provider. |
| `crates/ports/` | Every trait and shared handle through which one subsystem of the harness uses another. |
| `crates/prompt/` | What opens a run: the system prompt and its environment, attachments, slash commands, the look at the workspace before the first turn, and the rules of goals and retries. |
| `crates/proto/` | Wire and disk types shared by the runtime and the window, with their validation. |
| `crates/proto-services/` | Wire and disk types of the product services, with their validation. |
| `crates/provider-catalog/` | What is known about providers and their models: the public catalogs with their cache, the models a provider lists itself, matching one to the other, and what kind of gateway answers. |
| `crates/provider-protocols/` | The four protocols that models speak: OpenAI chat completions, OpenAI Responses, Anthropic Messages and Gemini. Each adapter builds the request for one protocol and reads its answer. |
| `crates/provider-runtime/` | Turns settings into a working model provider: keys, routing per model, failover, the ChatGPT sign-in, images that fit the provider, and the checks of a connection. |
| `crates/provider-wire/` | The wire to a model provider: HTTP with its limits and retries, server-sent events, the errors that decisions are made on, receipts, and the way from a failing model to its fallback. |
| `crates/review/` | Code review of a change or an area, and speech recognition. |
| `crates/session/` | One chat with the model: its state, its queue, its approvals and the runs in it. |
| `crates/session-host/` | The sessions of a workspace: who runs, what was written down, what goes on after a crash, and how a second process shares them. |
| `crates/skills/` | Agent Skills: finding them, loading their text, the `skill` tool and its limits, the background choice of skills for a task, and the cards that describe them. |
| `crates/store/` | What a project keeps on disk: journals of sessions and their list, attachments, pages, the queue, memory, cards of skills, the lock and the trust of the project, and moving older storage over. |
| `crates/text/` | Pure text algorithms shared by the crates above. |
| `crates/tool-exec/` | Runs the tool calls of a model: permissions, hooks, locks, reads ahead of time, and the guards that notice when a run goes in circles. |
| `crates/tool-util/` | What the file tools share: paths, encodings, line references, read tracking, symbols of source files and the repair of tool arguments. |
| `crates/tools-edit/` | The tools that change existing files: `edit` and `apply_patch`. |
| `crates/tools-fs/` | The file tools: `media_read`, `read`, `write`, `glob`, `grep` and `notebook_edit`. |
| `crates/tools-session/` | The tool registry of a session and the tools that work on the session itself. |
| `crates/tools-shell/` | Tools that run commands: `bash`, `jobs`, `terminal` and `batch_exec`. |
| `crates/tools-web/` | The `web_fetch` and `web_search` tools. |
| `crates/twin-agent/` | Twin speaks for the user. It learns their taste from what they wrote to agents, follows a chat in a session of its own and says what they would say about the work. |
| `crates/twin-data/` | What Twin learns from and where it keeps it: the histories of other agents, this project's settings and the library of cases that every project shares. |
| `crates/workspace/` | The open project as the window works on it: its files, search and replace, source control, SQLite databases, terminal tabs, and the pull requests of its chats. |

### Contracts and their screens

| Path | Responsibility |
|---|---|
| `shared/flamewake.ts`, `flamewake/` | Voice agent contract, child supervision, history, project and line handoffs, desktop tasks and Rust engine |
| `flamewake/ui/`, `ui/src/components/flamewake/Flamewake.svelte`, `ui/src/lib/flamewake/api.ts`, `store.svelte.ts` | The original React page of Flamewake, built into `ui/dist/flamewake/` and shown in one same-origin frame; the store is only the bridge (`ask` from the page, `tell` and `host` to it), status for the sidebar dot and focus-driven `home` |
| `shared/browser.ts`, `shared/browser-library.ts`, `shared/browser-placeholders.ts` | Contract of the agent browser with the window, of its passwords, contacts, extensions and history, and the names that hide personal data; see [BROWSER.md](BROWSER.md) |
| `prompts/browser/` | The agent's browser tools and the guide of each mode |
| `ui/src/components/browser/`, `ui/src/components/browser-library/` | The Browser tab, and its section in Settings |
| `shared/remote.ts` | Remote schemas, loopback management, settings, pairing, credentials and live device connections |
| `shared/server.ts` | Server mode: the link between a computer and a server, server commands, migration and loopback routes |
| `shared/computers.ts`, `install/computer.sh`, `shell/computer-files.mjs` | Several computers: saved computers and secrets, pairing by link or SSH with installation, presence, remote folders and their relayed runtimes, attachments sent there, and the repository identity that matches folders between computers; see [COMPUTERS.md](COMPUTERS.md) |
| `shared/moves.ts` | Moving a chat with its files and history to another computer, the side of the runtime: packing into git bundles, the choice between the old folder, a separate copy and a new one, taking back a land that did not finish, and the mark that holds a chat which left |
| `ui/src/lib/computers/`, `ui/src/components/computers/`, `ui/src/lib/place.ts` | Computers in the window: settings, sidebar filter, folder browser, chat chip, lost connection notice, and the key of a folder on a given computer |
| `shared/storage-migration.ts` | Mandatory startup migration gate, typed progress, verified originals, resumable publication, and durable acceptance |
| `ui/src/components/StorageMigration.svelte`, `ui/src/lib/run/storage-migration.svelte.ts` | Non-dismissible migration screen, error retry, and handoff to live runtime status |
| `shared/review*.ts`, `prompts/review/` | Independent read-only code review tab: git/area scope resolution, single/panel/swarm orchestration, deterministic checks, verification, scoring, and fix handoff; see [REVIEW.md](REVIEW.md) |
| `ui/src/components/review/`, `ui/src/lib/review/`, `ui/src/lib/i18n/messages/*/review.ts` | Review tab interface: two-column panel with target, lens, mode, and model setup, saved custom lenses, polled run view with findings, coverage, and triage, run history, and seven locale catalogs |
| `shared/twin*.ts` | Twin state, commands, training runs and the wire schemas; see [TWIN.md](TWIN.md) |
| `shared/access-mode.ts` | Shared access-mode catalog, custom-policy detection, and validated security config updates |
| `shared/chats.ts`, `shared/actor.ts`, `prompts/chats/`, `prompts/models.yaml` | [Orchestration](ORCHESTRATION.md): the `chats` tool, links between a leading chat and its chats, the wake, and the curated model notes |
| `shared/model-choice.ts` | Per-chat model, reasoning, and variant selection, durable restore, and resolved provider transport options |
| `shared/model-variants.ts`, `model-name.ts`, `reasoning-effort.ts`, `ui/src/lib/models/`, `ui/src/components/models/` | Ids that are levels of one model folded together, the combined model, reasoning and speed popup, and the question before a change that drops the prompt cache |
| `shared/difficulty.ts`, `prompts/difficulty/`, `ui/src/lib/run/difficulty.ts` | Per-chat difficulty mode: prompt delivery, restatement after compaction, Flash inheritance by subagents, and the composer choice; design in [DIFFICULTY.md](DIFFICULTY.md) |
| `shared/fresh-look.ts`, `prompts/fresh-look/` | Persistent: an independent read-only look at a finished result, and the loop that returns objections to the author |
| `shared/task-progress.ts` | [Task progress](PROGRESS.md) snapshots, evidence, bounded model estimates and per-session lifecycle |
| `shared/message-branches.ts` | Typed message revisions, reused stored attachments, append-only branch selection, branched continuations, and branch-scoped page archives |
| `shared/model-draft.ts`, `ui/src/components/ProviderModelRefresh.svelte` | Hourly model metadata refresh, baseline-preserving manual overrides, open-draft reconciliation, and per-provider settings |
| `shared/compaction.ts`, `ui/src/lib/run/compaction-row*.ts`, `ui/src/components/CompactionRow.svelte` | The life of one compaction: typed events, the manual command, the close after a restart, and the single thread row |
| `shared/hooks.ts` | Shared hook event catalog and schemas, matcher/executor, and draft dry-run runner; see [HOOKS.md](HOOKS.md) |
| `ui/src/lib/messenger.svelte.ts`, `ui/src/components/AgentChats.svelte`, `AgentDialogue.svelte`, `SubagentChat.svelte` | Agent mailboxes, lifecycle controls, log snapshots, the Chats tab and per-agent history |
| `shared/atlas.ts` | [Atlas](ATLAS.md) schemas, project and personal files, links, watching, proposals, runtime commands, unfinished sessions and agent tool |
| `site/open/` | The static page behind the "Fix in Flecten" links of the GitHub channel |
| `shared/lines-activity.ts`, `ui/src/lib/lines/activity*.ts` | What the person just did in Flecten, as Lines sees it, and where a line finds Flecten's own source |
| `shared/lines.ts` | [Lines](LINES.md) contract, per-line threads, tasks, watches, journal and delivery policy, presence and rhythm, scouts, plugin channels, the daemon observer of task events and incidents, commands and the tools of the Lines session |
| `shared/dictionary.ts` | Term schemas, remote category sync, surface-form matching, and project-local memory overrides |
| `shared/image-generation.ts` | Image service catalog and settings, one adapter per API format, `generate_image` tool, stored keys and the free connection check |
| `ui/src/lib/image-sketch/` | Drawing shown while a picture is generated: composition motifs, strokes and their player |
| `scripts/sync-mcp-logos.mjs` | Downloads the service logos in `ui/public/mcp-logos` and writes `ui/src/lib/mcp/logos.generated.ts` |
| `shared/module-marketplace.ts` | Built-in and HTTPS module catalogs, package verification, dependency resolution, and marketplace IPC |
| `shared/provider-protection.ts` | Per-provider secret tagging, reversible placeholders, and bounded response checks; see [PROVIDER-PROTECTION.md](PROVIDER-PROTECTION.md) |
| `shared/chatgpt.ts` | ChatGPT sign-in, stored accounts, the sticky account pool and its usage limits, the streaming request that moves to the next account and the plan's model list |
| `ui/src/lib/settings/model-metadata.ts` | Generation-free model capability/limit lookup from provider APIs and catalog |
| `shared/plan.ts`, `ui/src/components/PlanCard.svelte`, `PlanDock.svelte`, `plan/` | [Plan mode](PLAN.md) and moving a running chat into a worktree: the tools, the plan files, the review, the refusals of the permission layer and the classifier of reading commands |
| `shared/git.ts` | Git status, commits, push, update and branch switching in the project or chat worktree, with progress and change events |
| `shared/schedule.ts` | Cron and one-time entries, wake-ups, monitors and the runs that wake a chat; see [SCHEDULE.md](SCHEDULE.md) |

## VR client

`vr/` is the page the remote listener serves at `/vr/` for a headset browser, built with Three.js into `ui/dist/vr/`; `vr/DESIGN.md` holds its direction. In `vr/src`, `client/` pairs with the daemon, follows its socket and turns protocol events into what the room shows, with a scripted stand-in for tests; `room/` builds the room, its light, fire and holiday decor, and in `room/outside/` the view behind the window; `places/` holds the hall with a door per project, the library with a book per chat and the way between them and the room; `mascot/` models and animates the plush teammate and its subagents; `desk/` holds the things on the table (keyboard, notebook, cards, bell, captions, project tags, the computer screen); `hands/` draws the mittens on the controllers and handles poking and pointing; `voice/` listens, detects where a sentence ends and speaks; `sound/` synthesises the ambience, effects and music; `session/` covers the flat landing page, entering the headset and the director that turns agent events into moods, speech and things on the table; `stage/` runs the scene code the agent writes inside a sandboxed QuickJS worker, lays it out on the table and checks it can be seen and read; `surface/` is the shared kit for every surface with text; `games/` holds the three exercise rounds; `share/` sends a computer window to the headset over WebRTC. The files at the top are the entry point, the contracts between modules, the seven-language strings, the palette, the view without a headset and frame statistics. The desktop side is `ui/src/components/remote/VrCard.svelte`, `PairDialog.svelte` and `components/settings/SpeechSettings.svelte`.

## Window and UI

| Path | Responsibility |
|---|---|
| `shell/remote-bridge.mjs`, `summary-protocol.mjs`, `summary-protocol.d.mts`, `workspace-media.mjs` | Remote IPC and desktop presence, shared summary, module and media responses |
| `shell/main.mjs` | Electron lifecycle, window management, and wiring of the daemon bridge to the window |
| `shell/agent-bridge.mjs`, `daemon-client.mjs`, `daemon-link.mjs`, `workspace-lease.mjs`, `workspace-waits.mjs`, `agent-process.mjs` | Daemon client of the shell: discovery, owned daemon start, workspace attach with cursor resume, busy workspace retention across project switches, and agent launch resolution |
| `shared/project-index.cjs`, `shell/projects.mjs` | Saved workspaces, canonical trust state, active workspace switching, and cross-project session listing |
| `shell/preload.cjs`, `agent-commands.json` | Validated `window.desktop` IPC bridge and command allowlist |
| `shell/deep-links.mjs`, `window-state.mjs` | Deep-link session routing and monitor-aware window bounds restoration |
| `shell/updater.mjs` | Ed25519-verified update loop: scheduled checks, background download, and restart/quit installation |
| `shell/github-update-provider.mjs` | GitHub Releases feed resolver: latest published release and signed channel manifest lookup |
| `shell/update-runtime.mjs` | Shell updater controller wiring feed, runtime status settings, and IPC |
| `shell/update-consent.mjs` | The questions before an install: unsaved files, then work of the daemon that it would cut off |
| `shell/update-policy.mjs`, `shared/update-settings.cjs` | Channel/feed/backoff policy and shared update settings normalization across sidecar and shell |
| `ui/src/App.svelte` | Top-level screen composition and global keyboard shortcuts |
| `ui/src/components/ProjectNavigation.svelte`, `ProjectTrust.svelte`, `ProjectGroup.svelte`, `ui/src/lib/run/projects.svelte.ts` | Sidebar project/session tree, folder context menu, and workspace trust prompt |
| `ui/src/components/TaskCard.svelte`, `ui/src/lib/task-card.svelte.ts` | The one card beside the sidebar that follows the hovered or focused chat row |
| `ui/src/app.css` | Single source of design tokens, font declarations, and base styles |
| `ui/src/lib/interface-scale.svelte.ts`, `ui/src/lib/appearance.svelte.ts`, `components/settings/AppearanceSettings.svelte`, `ScaleSlider.svelte` | Window-persisted interface zoom (75-125% via `webFrame`), reading text scale, HTML summary scale, chat width, and code/terminal font sizes |
| `ui/src/lib/themes/flexure/`, `ui/src/components/themes/flexure/`, `ui/src/themes/flexure*.css` | The Flexure theme: the string at the sidebar edge, the seats other places take in the sidebar, the one shared light, chat order and settled chats, places menu, the model scale, and the theme's styles by surface |
| `ui/src/controls.css` | Shared button, input, and toggle primitives across surfaces |
| `ui/src/components/TaskProgressBar.svelte`, `ProgressDetails.svelte`, `ui/src/lib/run/progress.svelte.ts` | Chat and IDE progress row, evidence, timing and replay state in the shared checklist dock |
| `ui/src/custom-controls.css`, `ui/src/components/controls/`, `ui/src/lib/tooltip.ts` | Custom checkbox, slider, progress, keyboard-accessible select/combobox, and `data-tooltip` floating layer |
| `ui/src/lib/modal.ts`, `clipboard.svelte.ts` | Unified modal focus/escape lifecycle and confirmed clipboard copy |
| `ui/src/lib/run.svelte.ts`, `run/` | Renderer state projection from canonical sidecar events and IPC responses |
| `ui/src/lib/run/model.ts` | Per-chat model state, global defaults separation, and serialized updates immune to stale cross-chat responses |
| `ui/src/lib/run/message-history.svelte.ts`, `composer/drafts.svelte.ts`, `composer/attachment-draft.ts` | In-composer message editing, isolated edit vs new-message drafts, and chat-bound async attachments |
| `ui/src/lib/composer/draft-storage.ts` | Schema-validated per-chat/per-project composer draft persistence, throttled writes, lifecycle flush, and last-chat restore |
| `ui/src/lib/composer/file-drop.svelte.ts`, `incoming.svelte.ts`, `thumbnails.svelte.ts`, `components/composer/DropVeil.svelte` | Files dropped anywhere on a chat: which message box takes them, cards for files that are still being read, small pictures of images known by path |
| `ui/src/lib/settings/elicitation-place.svelte.ts`, `components/mcp/ElicitationWindow.svelte` | The request of an MCP server above the window while its chat is out of sight, with the answer typed so far |
| `ui/src/components/settings/ProviderEmpty.svelte` | Provider settings before the first provider |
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
| `ui/src/lib/thread-*` | Virtualized thread windowing, height measurement, scroll-anchor preservation, and the glide after new rows |
| `ui/src/components/` | Svelte 5 components driven strictly by props and `ui/src/lib` stores |
| `ui/src/components/settings/` | Settings sections: providers, trust, MCP, hooks, skills, modules, and diagnostics |
| `ui/src/components/skills/`, `ui/src/lib/skill-cards.svelte.ts` | Skill metadata window, shared settings form, and job state |
| `ui/src/components/permissions/`, `settings/PermissionsSettings.svelte`, `settings/SandboxSettings.svelte` | Unified Access view: modes, saved rules, action permissions, and OS sandbox settings |
| `ui/src/components/ApprovalDock.svelte`, `ApprovalCard.svelte` | Pending approval dock above chat and IDE composers with action buttons and persisted history receipts |
| `ui/src/lib/dock/`, `ui/src/components/dock/`, `RightDockBar.svelte`, `RightDockLauncher.svelte`, `NewTabButton.svelte`, `PanelTabs.svelte`, `InspectorPanel.svelte`, `PanelResizer.svelte` | The right panel as a browser of the project: tab ids and the panes of item tabs (file, chat, page, terminal), the tab row of both layouts, the new-tab page, tab keys and per-project tabs; the row itself is `ui/src/lib/workspace.svelte.ts` |
| `ui/src/components/ide/` | File tree, Monaco editor, and diff views |

`shared/session-state.ts` defines the shared schema for lifecycle snapshots across backend and renderer.

## Prompts, Tooling, and Verification

- `prompts/`: System prompt Markdown, capability sections, role contracts, and completion protocols; `memory.md`, `memory-checkpoint.md`, and `tool-description-memory.md` define the memory contract.
- `scripts/`: Build pipelines, lint/architecture rules, docs-as-code checks, coverage, packaged smoke tests, and release tooling.
- `crates/*/tests/`: Tests of the core, by crate.
- `tests/unit/`, `tests/integration/`, `tests/smoke.test.ts`, `vr/src/**/*.test.ts`: Tests exercising real services and protocol adapters against local fixtures.
- `tests/e2e/`: Headless Electron suite with a local mock provider covering core user journeys and visual regression at 1480x940 and 1180x640.
- `tests/fixtures/modules/`: Reference SDK module packages kept exclusively for tests rather than shipped in builds.
- `.github/workflows/`: Reusable quality gates, text/LCOV coverage, Electron visual regression, per-OS packaged smoke tests, signing/release pipelines, and diagnostics.
- `docs/`: Architecture, wire protocol, tools, extensions, modules, security model, and feature guides.

`docs/MEMORY.md` specifies the memory runtime and token budgets. `crates/memory/src/execute.rs` implements the `memory` tool, while compaction checkpoints piggyback on `crates/memory/src/pages/writer.rs` without an extra model round-trip.

## Data Flow

1. Electron attaches to the `flectend` daemon of its profile or starts one, and opens the selected workspace or the profile's `projectless` workspace; the daemon spawns the workspace runtime (the sidecar), which acquires `.flecten/sidecar.lock`.
2. `app` loads config, secrets, instructions, and extensions, then constructs the tool/provider registries and `SessionPool`.
3. The renderer dispatches allowlisted commands through `preload.cjs`; the shell forwards them over its WebSocket and the daemon writes them to the runtime's pipe. The renderer never reads files or calls models directly.
4. `crates/session` drives the run loop, message queue, approvals, and tools, emitting typed events.
5. `app` redacts secrets, fsyncs durable event records, and publishes to the in-memory live journal; the daemon stamps each line with a cursor and fans it out, and the renderer receives session-tagged, sequenced events.
6. `run.svelte.ts` projects UI state and reconciles canonical snapshots on IPC completion; reopening a chat hydrates from `events.jsonl`, `events.replay`, and live status.

## Module Boundaries

- `core` never imports `ui`, `shell`, or `store`; persistence enters via explicit ports and callbacks.
- `ui` never imports `core`, `store`, or `tools`; components consume props and helpers from `ui/src/lib`.
- `shell` owns OS windowing and the IPC transport to the window, and is a client of the daemon, with zero harness logic.
- `daemon` owns runtime process supervision and the local API; it relays JSON lines and observes typed session transitions for remote notifications.
- `providers` translates canonical messages and tool schemas into wire protocols without knowing about the agent loop.
- `tools` validates schemas, permissions, and canonical paths prior to execution; all tool output is treated as untrusted data.
- `app` wires domain ports together; new domain capabilities belong in dedicated modules rather than growing `crates/app`.

IDE workspace services: `crates/workspace` validates file operations, runs workspace search, applies verified replacement plans, wraps Git operations, and owns the user's interactive PTY. In the renderer, `ide/commands.ts` defines commands and keybindings, `layout.svelte.ts` persists layout preferences, `search.svelte.ts` manages search/replace state, and `git.svelte.ts` projects Git status. IDE components receive workspace state via props and never touch the filesystem directly.

Talker/Worker UI: `ui/src/lib/run/worker.svelte.ts`, `ui/src/lib/run/thread-segments.ts`, `ui/src/lib/run/internal-tools.ts`, `markdown/tool-references.ts`, and `MirroredMarkdown.svelte` project Talker and Worker into one unified `ThreadView` and `RunGroup` activity trace, hiding internal coordination tools while keeping the composer seamlessly responsive during execution.

Twin UI: `ui/src/components/twin/` (including `TwinBlob.svelte`), `ui/src/lib/twin.svelte.ts`, and `ui/src/lib/run/twin-view.svelte.ts` present Twin sources, traits, training progress, dialogue turns, and 3D furry rounded-rectangle chat blobs. `ui/src/lib/twin/` isolates the rig, interactive scene lifecycle, and WebGL2 renderers (`renderer.ts` for the 3D character mesh and `blob-renderer.ts` / `twin-blob.frag` for 3D furry chat message blobs), while `scripts/twin/render-assets.mjs` pre-renders static fallbacks into `ui/public/twin/` from the same canonical shader.
