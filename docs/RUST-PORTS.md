# Ports

`fl-ports` holds every trait and shared handle through which one subsystem of the harness uses another. The caller takes `Arc<dyn Trait>`, the crate in the second column implements it, and the app or a test puts them together. Everything stands at the root of the crate: `use fl_ports::{Tool, ToolContext};`. `docs/RUST.md` has the layers.

An async method returns `BoxFuture`. A subscription, a lease or a timer ends when its `OnDrop` handle is dropped. A crate above the implementing one may also hold the concrete type and use more than the port shows.

## Tools

| Port | Implemented in | Used by |
| --- | --- | --- |
| `Tool`, `ToolSpec`, `with_spec` | every `tools-*`, mcp, modules, skills, lines, lines-github, agent-tools, atlas, twin-agent | tools-session (registry), loop, mcp-host |
| `ToolContext` | built in session, filled per call in tool-exec | every tool |
| `ToolRegistry` (`waits_up_to` is the last loading level that waits behind `tool_search`), `PreparedCall` | tools-session | tool-exec, loop, delegation, session, agent-services |
| `NestedTools`, `ToolProgress` | tool-exec, session (`NestedTools` for the page of a module) | tools-shell (`batch_exec`), agent-tools, images, modules |
| `Deadline` (the time of a call without the waits for the user) | here | tools-session, session |
| `LIVE_TEXT_TOOLS` (tools whose description may change inside a chat) | here | session |
| `ToolCalls`, `CallScope` (the running calls; a shared handle) | here | tool-exec opens them, session cancels them |
| `CodeSymbols` | tool-util (an adapter in the app) | prompt (repository map) |
| `FileDiagnostics` (`has_language_server` tells the tool list whether `lsp` has a server) | diagnostics | tools-edit, tools-fs, tools-session (`lsp`), agent-context, session |
| `PostWriteNotes`, `WrittenFile` | diagnostics | tools-fs (`write`), tools-edit |
| `ReadTracker` | tool-util | tools-fs, tools-edit, agent-context, delegation |
| `Checkpoints` (with `find` and `workspace` for a rollback) | checkpoints | tools-edit, tools-fs, session, conversation |
| `ShellCheckpoints`, `ShellCheckpointStep` | checkpoints | tools-shell, tool-exec (risk of a delete) |
| `Terminals`, `TerminalSession`, `Job` | exec | tools-shell, session, orchestration, app |
| `JobSnapshot::view` (the `JobView` of a job at a moment) | here | tools-shell, session |
| `Shell` | tools-shell | agent-tools (monitor) |
| `tool_failure`, `tool_failure_kind` | here | every tool, tools-session |
| `TOOL_NAME_ALIASES` (names models use for our tools), `format_diagnostic_delta` | here | tool-util, tools-fs, loop |

## Rights and secrets

| Port | Implemented in | Used by |
| --- | --- | --- |
| `PermissionEngine`, `PermissionAuthority` | policy | tool-exec, tools-session, session, skills, agent-services |
| `LinesPolicy` | app | policy, tool-exec |
| `ApprovalGate` | session | tool-exec, tools-session, mcp, agent-services |
| `QuestionGate` | session | tools-session (`ask`), agent-tools, conversation |
| `SandboxPolicy` | policy | every file and shell tool, tool-exec |
| `OsSandbox` | plain data, made in app-config | exec, tools-shell, hooks |
| `ProviderProtection`, `SecretVault`, `OutputGuard` | policy | provider-wire, tool-exec, exec (`OutputGuard` and `ProtectText` in `JobOptions`), tools-shell, orchestration |
| `PROTECTED_OUTPUT_TRUNCATED` | here | policy, tools-shell |
| `DEFAULT_PROTECTED_WRITE_PREFIXES`, `DEFAULT_PROTECTED_READ_PREFIXES`, `expand_home`, `permission_path` | here | policy, exec |

A tool runs with `ProviderProtection::try_restore_arguments`, and a call where it fails is refused. `restore_arguments` keeps the tags on a failure and is only for showing a call. The default rules of an access mode go through `PermissionRule::into_baseline`: a narrower rule of the user wins over them, and only they give full access.

## Models and runs

| Port | Implemented in | Used by |
| --- | --- | --- |
| `ModelProvider` | provider-wire, provider-runtime (failover), lines | loop, memory, skills, twin-data, twin-agent, agent-services, images |
| `RunBudget` | session | agent-context, loop, tool-exec, delegation, conversation, agent-services |
| `RunClock` | agent-context | loop, delegation, agent-services, conversation |
| `HookRunner` | hooks | tool-exec, loop, session |
| `ModuleLayer` | here | modules (the `ServiceLayer` of a loaded module) |
| `Services`, `ServicesFactory` | hooks | modules (gets the factory), loop, tool-exec, session, session-host |
| `ServiceLayer`, `ServiceHandler` | modules | hooks |
| `Translator`, `VisionDescriber` | loop (translation), agent-services (vision) | session, loop |
| `RunLanguage` | loop (translation) | agent-context, loop, session |
| `SessionLanguage`, `StartLanguage` (with `LanguageStart`, `TranslatedSystem`: the translation of one run and the steps before its first request) | loop (translation) | session, through its `SessionParts` |

## Sessions

| Port | Implemented in | Used by |
| --- | --- | --- |
| `SessionHandle` | session, conversation, lines | session-host, conversation, agent-services |
| `SessionOptions`, `SessionUpdate` | plain data, made in agent-services | session, conversation, lines, twin-agent |
| `SessionFactory` | app (through conversation) | session-host |
| `SessionPool`, `HistoryHold`, `RecoveryWatch` | session-host | app, orchestration, lines, workspace, review, observability |
| `SessionLogs` | session-host | agent-services, skills, review, orchestration, lines, app |
| `MemoryPort`, `DictionaryPort` | store and app | memory, context, session |
| `MemoryRuntime`, `ContextPages` | memory | tools-session (`memory`, `done`, `context`), loop |
| `PageSink`, `PageArchive` | session-host | memory |
| `ModuleSessionPort` | modules | session, app |
| `SkillSessionPort` | skills | loop, session |
| `SkillCardStorage`, `SavedSkillCards` | store | skills |

## Subagents

| Port | Implemented in | Used by |
| --- | --- | --- |
| `SubagentHost`, `Mailbox`, `ChildChat` | delegation | tools-session (`task`, `chat`), loop, agent-services |
| `SubagentRunner`, `SubagentRunnerFactory` | delegation | tools-session, session |
| `SpeechBackend` | app (provider keys, transport, ChatGPT pool, process tree) | review (voice) |
| `SubagentChildRunner` | agent-services | delegation, review |
| `push_synthetic_notice` | here | delegation |

The fresh look of a second agent takes one pass of the loop as a closure (`FreshLookRun::run_pass` in delegation), because `LoopOptions` and its types stand above this crate.

## Commands

| Port | Implemented in | Used by |
| --- | --- | --- |
| `CommandInput`, `CommandTable`, `Handler`, `reply` | here | every feature: `pub fn commands(...) -> CommandTable`; the app merges them |
| `refusal`, `refusal_of` | here | move, atlas, daemon-core make them; app and daemon-core send them |
| `CommandBus` | agent-tools | agent-tools, app |
| `CommandServer` | app | agent-tools |

## Product

| Port | Implemented in | Used by |
| --- | --- | --- |
| `LedChats` | orchestration | tools-session (`chats`) |
| `Peers` | orchestration | agent-tools, app (run command) |
| `Monitors`, `MonitorFeed` | orchestration | agent-tools |
| `PullRequests` | workspace | tools-session (`github`) |
| `PullReads` | app (over git: `read_pull`, `failed_logs`, `gh pr diff`) | tools-session (`github`) |
| `AtlasAccess` | atlas | tools-session (`atlas`), session-host, app |
| `GitHubChannel` | lines-github | lines |
| `LineSessions` | lines | conversation |
| `DaemonLink` | daemon-core (its client) | lines, orchestration |
| `SessionOpener` | session | lines |
| `RegistryMaker` | tools-session | lines |
| `ModelBinder` | agent-services | lines |
| `LinesModules`, `ModuleCopy` | modules (`ModuleCatalog`, `ModuleFiles`) | lines |
| `ModuleServersPort`, `ModuleServers` | mcp-host | modules |
| `Twin` (its errors carry `TwinFailure` in the detail: the usage and whether the model repeated itself) | twin-agent | conversation, app |
| `TextGenerator`, `ChatNames` | agent-services | workspace (texts of commits and pull requests), orchestration |
| `ModelSelection` | agent-services | orchestration, skills, conversation |
| `ConfigHost` | app | app-config (provider commands), mcp-host, modules |
| `MoveHost` (also names the origin repository, `repository_of` of the git crate) | app | move |
| `ServerProjects` | daemon-remote | computers |
| `SavedProjects` | app | computers |
| `Awake` | daemon-remote | agent-tools |
| `ModuleFolders` | modules (`ModuleFolderReader`) | agent-tools |
| `LinesHome` | app (over daemon-core) | agent-tools |
| `TelemetrySource` (with `ProviderFailure`: what the provider layer knows about an error) | app | observability |

## Kept elsewhere

- The home of Lines inside the daemon: `LinesWorkspace` in daemon-core, because it names the `Workspace` of that crate. The daemon implements it.
- The host of MCP servers of modules (questions to the user, sign-in, registration): `ModuleMcpHost` in mcp, because it names MCP types. mcp-host implements it and starts the servers of modules with it; modules reaches them through `ModuleServersPort`.
- The saved sign-ins of MCP servers: `McpSecureStore` in mcp, used only by `McpOAuthClient`. mcp-host implements it over the secrets of the app.
- What the extension commands need from the app (the extensions in use, refresh, the access check, the skill cards) and the shell lexer for pasted commands: `ExtensionApp` and `ShellReader` in mcp-host, implemented by the app. mcp-host also implements `ModuleServersPort` and `ModuleMcpHost` on `ExtensionRuntime`.
- What app-config takes from higher crates, all passed in by the app: `ChatGptSettings` (the `ConfigHost` plus why the current provider cannot run), `Recovery` (marking interrupted runs, `session-host`; led chats, orchestration), `WebSearchTester` (`test_web_search_provider` of tools-web) and `RefreshReport` (the diagnostics log of observability).
- The GitHub App on the remote listener: `GitHubHook` in daemon-remote. The daemon implements it over the signature check of lines-github and the deliveries of Lines.
- What a session is built from beside its options: `SessionParts` in session, because it names types of agent-context and prompt. The app fills it: the loop (`run_agent`, loop), the call of a module page (`run_surface_call`, tool-exec), the hooks (hooks), the translation (loop), the terminals (exec), the diagnostics and the read tracker (tool-util).
- What a run of the loop is built from beside its options: `LoopParts` in loop. The app fills it with the request through the model service (`service_model_stream`, hooks) and the registry for nested calls (`registry_maker`, tools-session).
- What led chats need from higher crates: `CodeTravel` in orchestration, implemented by the app over move (`pack_code`, `land_code`, `apply_code`, `keep_commit`, `commits_of`, `unland_code`) and git (`repository_of`). The app also passes `CapEngine`, a closure that makes a child of the permission engine of the project (policy), and for chats side by side the question whether a plan is being made (`is_held`, policy).
- Saved schedules: tools reach them through the `schedules.*` commands of the `CommandBus`.
- `read_only_memory(port)` wraps a `MemoryPort` for a subagent: it lists and refuses every write.

## Fakes

`fl_ports::testing` has `tool_context(cwd)`, `MemoryReads`, `FakeTool` and `ScriptedProvider` with `text_turn` and `tool_turn`.
