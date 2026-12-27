# Extensions

## Task-Scoped Modules

The `module` gateway bundles an SDK runtime, MCP servers, instructions, lazy resources, hooks, and custom HTML surfaces into a single package. Agents activate modules per chat; hot-loading appends updated context to the tail of the conversation history while keeping the system prompt prefix and provider tool definitions byte-stable. Package layout, SDK contracts, trust, and cache invariants are documented in [MODULES.md](MODULES.md). Standalone skills, MCP servers, and hooks remain configurable directly in Settings. The experimental `plugins` system has been removed: legacy `plugins` keys in config files are ignored on load and omitted on the next save, while previously installed files stay untouched on disk and are never auto-converted into modules.

Status as of `2026-11-10`: all extension paths run through standard sessions, the shared tool registry, the permission engine, durable events, and context budgeting. Settings surface discovery roots, trust state, and connection health. Adding any new npm dependency requires a decision-log entry.

## Skills

A skill is a directory containing `SKILL.md` with YAML frontmatter and Markdown instructions. The names of all of them enter the system prompt of Talker, Worker, and single-agent chats, each with one line about when to use it (see [Skill Metadata](#skill-metadata)) or, until that line is written, with its description. When space runs out these texts are shortened; no installed skill is left out. The full body reaches a model in three ways: an explicit slash invocation, a `skill` tool call, or background selection.

| Scope | Discovery roots (highest priority last or per override rule below) |
|---|---|
| Built-in | Bundled in `prompts/skills` (`convert-plugin`, `self-config`, enabled by `skills.builtin: true`) |
| User | `~/.claude/skills`, `~/.agents/skills`, `~/.flecten/skills` |
| Project | `.claude/skills`, `.agents/skills`, `.flecten/skills` |

A folder without `SKILL.md` may sort skills into one level of subfolders (`skills/web/probe/SKILL.md`). Project skills override user skills, and user/project skills override built-in skills of the same name. Within each scope, `.flecten` overrides `.agents`, which overrides `.claude`; shadowed definitions are reported in diagnostics. `skills.sources` enables folder discovery roots individually (`[]` disables folder discovery), while `skills.builtin` toggles Flecten's built-in skills (`true` by default). Bundled skill reference/playbook files load on demand via `skill({ name, resource })` without entering the initial system prompt.

- Skill catalogs refresh before each new run and when opening the [slash menu](SLASH-COMMANDS.md); an active run keeps its snapshot until a safe boundary.
- Project trust is verified before loading a skill body. Settings let users allow or block individual skills and inspect their source, revision, and bundled files.
- Repeated activations are deduplicated while the text is in the conversation; once compaction removed it, activating again returns it. `allowed-tools` (a line or a YAML list) narrows the session tool registry (restored on reopen from durable tool events) and never expands permissions. Names used by Claude skills (`Read`, `Edit`, `Bash(git:*)` and so on) mean the matching Flecten tools; the argument pattern in brackets is not applied.
- `disable-model-invocation: true` leaves a skill out of the catalog and of background selection, so it is started with `/name`.
- When a model batches `skill` activation alongside another tool call in the same turn, the activation constraint applies before subsequent calls in that batch.
- `SKILL.md` is capped at 256 KiB and the catalog at 200 skills, and every installed, trusted skill is listed. Descriptions stay whole until together they exceed 24,000 characters; then only the longest ones are shortened, evenly.
- The resource browser previews regular UTF-8 text files inside the skill directory after canonical-path, symlink, depth, file-count, and size checks; previewing never executes code.

### Background Selection

When the user sends a message, the Scout (`crates/skills/src/`) asks a model which skills fit. This is a separate request with its own cached prefix, so the chat's prefix does not change. In dual-role chats it runs while Talker writes the brief, and the Worker receives the result; in single-agent chats the agent itself does. Nothing waits for the answer.

- Chosen skills are appended as one `# Working knowledge for this task` message, after the task or at the next step boundary. It is never presented as a tool call the model made. The author's text goes in verbatim; a skill that does not fit in 15% of the role's context is only named.
- A new message replaces a selection still in progress. A correction, a continued Worker run, or a brief can add skills; those already delivered are not repeated, and compaction restores the ones it removed.
- An agent can ask for know-how it has no name for with `skill({ need })`. The same selection runs and returns the matching skills.
- Delivered skills do not activate `allowed-tools`, because the model did not choose the restriction. A skill whose `skill` permission is not automatic is never delivered.
- A failed or timed-out selection changes nothing: the catalog and the `skill` tool still work.
- `skills.scout.enabled` turns selection off. `skills.scout.model` picks its model; without it, the Talker's model answers with reasoning off unless the Talker has an explicit level. Usage is recorded as `small_tasks`.

### Skill Metadata

Authors usually write a description as a summary of the skill, which does not tell an agent when to open it. Flecten can write a card for each user and project skill: the situations it fits, what it changes, when it is the wrong choice, how it differs from the closest skills, and `when`, one line of at most 160 characters naming the moment to use it. Agents see the name and `when` instead of the description. The Scout, which picks skills in a separate request, reads the description and the whole card. `SKILL.md` files are never edited.

A card without `when`, written by an older version, still serves the Scout and counts as missing until it is written again.

While an agent is working, a window offers to write the missing cards with a model, variant, and reasoning level chosen there. Nothing is sent before the user presses **Write metadata**. Declining is remembered for those skills, and **Settings > Skills** keeps the same controls. Cards live in `~/.flecten/skill-cards.json` keyed by the SHA-256 of the skill file, so an edited skill needs a new card.

## MCP

MCP integration uses `@modelcontextprotocol/client` 2.6. `protocol: "auto"` negotiates the current protocol and falls back to legacy initialization. Servers connect over `stdio` (`command`, `args`, `env`, `cwd`) or Streamable HTTP (`url`, `headers`, `oauth`). Project servers require project trust.

### Adding and managing servers

**Settings > MCP** adds a server from a popular list or a registry search, from pasted text (an address, a command, a config snippet or an install link), from a `.mcpb` or `.dxt` bundle, or from the servers other apps on this computer already have. A server can ask for values before it starts; the person types them. Flecten never fills a value from its own environment variables, because an install link or a project file could then send a key to someone else's address. The exception is importing servers from configuration files in the home folder.

Everything saves at once and only the changed server reconnects. Each server can be turned off, made read-only (all tools blocked, resources and prompts stay), renamed and edited. Each tool can be allowed, asked about, turned off or left to the permission default; the choice is a permission rule or an `offTools` entry and applies to the running chat at once. Removing a server also removes its tool rules, sign-in, saved values and saved widget pages.

Start-up does not wait for servers: each one adds its tools when it is ready. A run waits at most 3 seconds for servers that are still connecting (15 seconds in a headless run), then goes on, and later tools are announced to the model. When a server is off because of a problem (sign-in needed, key refused, program missing, no answer), the model is told once and again only when that changes.

`timeoutMs` also limits how long a server may take to connect, a first `npx` or `uvx` download included. A connection that fails or ends within a minute of starting is retried quickly five times and then once a minute. A local server that never started is not retried on a timer. On Linux and macOS, when Flecten was not started from a terminal, a local server is also searched for on the `PATH` of the login shell.

Deep link `flecten://mcp/add?url=<address>&name=<name>` or `?config=<base64url JSON>&name=<name>` opens the window with the server offered. It never adds or connects anything.

### Tools, resources and prompts

Tool names are namespaced as `mcp_<server>_<tool>` and checked by the server's input schema, the permission engine and the shared registry. Upstream `readOnlyHint` annotations grant no permissions. `list_changed` notifications refresh the lists live.

Tool schemas load on demand: the `tool_search` description lists by name every tool that waited when the chat began, a message names the ones that came or went since, and calling it with `names` or `query` enables their schemas in the current chat, 80 at a time (see [TOOLS.md](TOOLS.md#loading-tools-on-demand)). Loaded names persist across reopen, compaction, model switches and list refreshes while the tools exist.

Resources attach with `@` or `read_resource`; prompts run as slash commands or `use_prompt`. Server instructions and outputs are untrusted data under size and context limits. Binary blobs never enter a prompt as base64.

### Widgets (MCP Apps)

A tool can name a `ui://` page that shows its result in the chat. The page must be `text/html;profile=mcp-app`. Flecten keeps a copy of each opened page (200 newest) so an old chat still shows it while the server is off. A widget can call the tools of its own server that are marked for apps and not turned off, read that server's resources, and give the model a note that goes with the next message. See [SECURITY.md](SECURITY.md#mcp-hooks-and-modules) for the sandbox.

### Sign-in and questions

A remote server without its own `Authorization` header can be signed in to in the browser: OAuth discovery, PKCE, a callback on `http://127.0.0.1:47823/oauth/callback` (another free port when that one is taken), and token refresh in the background. Microsoft Entra takes only `localhost` in its portal, so there the address is `http://localhost:47823/oauth/callback`. Sign-in opens a browser only when the person asks. A service that does not register apps itself (GitHub, Slack) needs a client id and usually a client secret of an app the person creates there, with the address above as its redirect address.

When a tool call needs a sign-in during a chat, the chat asks for it, waits up to 10 minutes and repeats the call once. If the person declines, the model is told to go on without the service or to ask. Runs without a window (headless, Lines) fail the call at once.

Servers can ask the person questions over both transports: the window renders a form from the validated schema and validates the answer. MCP `sampling` is not implemented.

## Hooks

Named command and HTTP hooks are configured via form controls: lifecycle event, literal match conditions, shell command or URL, failure policy, and timeout. `shared/hooks.ts` is the single source of truth for hook events, schemas, and capabilities across core and UI. Newly created form actions default to `responseFormat: "text"`, while `"json"` is selected explicitly when returning `decision`, `reason`, or `additionalContext`; omitting `responseFormat` preserves legacy JSON semantics.

Draft hooks can be dry-tested before saving through the production runner with a typed sample payload; non-matching conditions short-circuit without spawning a command or HTTP request. Recent-run history records the last 50 real executions in the active task, reconstructs from `hook.finished` on replay, and stays separate from manual editor test runs. Command hooks run through shared terminal helpers with an environment allowlist, timeout, cancellation, and bounded output; HTTP hooks send `POST` requests with redirects disabled.

Exit code `2` or `decision: "deny"` blocks interceptable events; transport/process failures block when `failClosed: true`. Observer hooks cannot retroactively undo completed operations, and `async` execution is restricted to observer events. `sessionStart` and `sessionEnd` scope to each run, while `stop` fires on natural model completion rather than user cancellation. Full event semantics, limits, examples, and wire payloads are documented in [HOOKS.md](HOOKS.md).

## Subagents, LSP, and Formatters

Subagent definitions in user directories and `.flecten/agents` configure model, allowed tools, permissions and optional budgets. Each of `budget.maxTurns`, `budget.maxTokens` and `budget.maxCost` is optional. Zero disables a turn or token limit. Built-in task roles have no fixed lifetime or token ceiling. Explicit chat limits still apply. Project definitions require project trust. `task` spawns an isolated child session whose effective permissions are the intersection of child rules, parent permissions, and active parent skill restrictions. Parent `deny` or `ask` policies reject child calls immediately instead of surfacing hidden approval prompts.

LSP servers and code formatters are configured in `flecten.config.json` and invoked by built-in tools under the same schema checks, path boundaries, and cancellation signals, without any external agent framework.

## Other Runtime Paths

- Checkpoints store pre/post-images for file edits, while shell commands snapshot into an isolated shadow Git repository so `/undo` and `/redo` never touch the user's `.git`.
- Persistent PTY terminals and background jobs track stable IDs, status, streamed logs, bounded waits, stop signals, and session-scoped completion notices.
- Message queues and live steering persist to disk with stable message IDs.
- Attachments support images, PDFs, and audio (`WAV`/`MP3` on OpenAI Chat, inline audio on Gemini; unsupported protocols fail fast before sending). Context token estimation accounts for image dimensions, PDF size, and supported audio duration.
- Voice input transcribes into an editable composer draft; see [VOICE.md](VOICE.md).
- HTML summaries run inline CSS/JS inside a `sandbox="allow-scripts"` iframe without `allow-same-origin` or network access, receiving theme tokens and Manrope font data via `postMessage`.

## Configuration Examples

Settings forms persist these exact shapes, and `docs:check` validates every JSON block below against `HarnessConfigSchema`.

```json
{
  "skills": { "sources": ["user-agents", "project-flecten"], "scout": { "enabled": true } },
  "mcp": {
    "servers": {
      "docs": { "command": "bun", "args": ["mcp/docs-server.ts"], "env": { "DOCS_ROOT": "./docs" }, "protocol": "auto", "timeoutMs": 60000 }
    }
  }
}
```

```json
{
  "hooks": {
    "preToolUse": [{ "command": "bun .agents/hooks/guard.ts", "matcher": "bash", "timeoutMs": 5000, "failClosed": true }],
    "sessionEnd": [{ "command": "bun .agents/hooks/cleanup.ts", "timeoutMs": 10000 }]
  }
}
```

```json
{
  "permissions": {
    "read": "auto", "write": "auto", "shell": "ask", "network": "ask", "mcp": "ask", "skill": "allow", "externalPath": "deny",
    "rules": [{ "action": "write", "tool": "edit", "pathPrefix": "src", "policy": "allow", "note": "Edit project source files" }]
  }
}
```

```json
{
  "sessions": { "retentionDays": 90, "maxSessions": 1000, "trashDays": 30 },
  "telemetry": { "enabled": false }
}
```

## Platform Boundaries and Verification

Windows AppContainer isolation and per-command Job Objects are not wired in yet. Persistent PTY uses Bun `1.5.0` native ConPTY; Windows path edge cases, native shells, CIM snapshots, and process-tree teardown require verification on a Windows runner. The sidecar enables Bun's `no-orphans` guard so child processes terminate when the parent exits. Signed release/update channels require CI signing certificates. Linux test fixtures do not substitute for native OS acceptance on those paths.

Core test suites: `extension-runtime`, `skill-lifecycle`, `skill-scout`, `mcp-oauth`, `mcp-elicitation`, `modules`, `hooks`, `subagent-integration`, `attachments`, and `queue` under `tests/unit`, `skill-scout` and `skill-cards` under `tests/integration`, plus `tests/e2e/extensions.spec.ts` and `skill-metadata.spec.ts`.

## References

- [Agent Skills specification](https://agentskills.io/specification)
- [MCP lifecycle](https://modelcontextprotocol.io/specification/2026-07-28/basic/lifecycle)
- [MCP transports](https://modelcontextprotocol.io/specification/2026-07-28/basic/transports)
- [SDK v2 client](https://ts.sdk.modelcontextprotocol.io/v2/clients/connect)

## Vision Fallback (`vision`)

`vision` configures an optional `{ provider, model }` pair for describing images when the active working model lacks native image input. Omitting `provider` defaults to the working model's provider; omitting `model` picks the enabled vision-capable model with known pricing that minimizes `cost.input + cost.output` (breaking ties by `model` ID). If no candidate has known pricing, explicit selection is required because unknown pricing is never treated as free. Manual selection accepts models without tool-calling support or known pricing as long as they declare image input. Vision-capable working models always receive raw images directly.

General Settings reuse the shared `ModelPicker` (search, provider grouping, favorites), saving `vision: { "provider": "provider-id", "model": "model-id" }`, with an **Auto** button to restore automatic selection. Clipboard pastes stage in private mode-`0700` temp directories and copy into durable session attachments on send. Non-vision models receive the generated description plus the attachment path, and subsequent `read` calls accept an optional `focus` question. Descriptions are capped at 60,000 characters, vision requests time out at 120 seconds, and up to 64 descriptions are cached per session; vision failures surface explicitly while keeping the attachment intact for retry.

## Dependency decisions

`@modelcontextprotocol/ext-apps` 2.2.0 (MCP Apps widgets in the chat).

- Context: a server widget talks to its host with the MCP Apps protocol (specification 2026-01-26), and the protocol keeps changing.
- Decision: the window uses `AppBridge` of the official package, loaded only when a chat shows a widget. The frame, its policy and the permissions stay our own code.
- Consequences: a chunk of about 120 kB for chats with widgets and none for the others. The build drops the package's `console.debug` calls.
