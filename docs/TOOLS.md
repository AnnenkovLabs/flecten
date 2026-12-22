# Built-In Tools

Canonical built-in definitions live in `src/tools/builtin.ts`. Models receive exact tool names, descriptions, and JSON Schemas from the active session registry: `task` dynamically lists available subagent roles, `skill` appears when skills are discovered, and external MCP tools register after workspace trust is granted.

## Catalog

| Tool | Arguments | Contract and limits |
|---|---|---|
| `atlas` | `operation`, `space?` and operation fields | [Atlas](ATLAS.md) for Talker, Worker and single sessions. Use `list`, `read` with a path, `search` with a query and optional limit, `write` with path, text and summary, or `card` with board and `id`, `title`, `status` (a column id), `description`, `priority` and `milestone`. A new card needs `title` and `status`; with the id of an existing card only the fields sent change. `read` with `boards/<slug>/cards/<id>.md` returns the whole card. `list`, `read` and `search` count as reading for permissions. Edits to user pages become proposals. Only status can change on user cards. |
| `memory` | `operation` plus operation-specific fields | Project memory (`topics`, `list`, `read`, `sources`, `save`, `forget`, `reconcile`): canonical `key`, CAS `expectedRevision`, verified quote evidence, and bounded auto-delivery. See below and [MEMORY.md](MEMORY.md). |
| `read` | `path`, `offset`, `characterOffset?`, `limit`, `pages?`, `focus?` | Reads UTF-8 text, directories, Jupyter notebooks (`.ipynb`), PDFs (via `pdftotext` with `pages`), or images (`PNG`, `JPEG`, `WebP`, `GIF`, `AVIF` <= 10 MiB); 1-based line numbers (negative `offset` reads the last N lines from EOF), default 2,000 lines / 50,000 bytes, `limit` <= 10,000. Truncates individual lines > 2,000 chars in place, aligns slices to nearby symbol boundaries, lists remaining file symbols on truncation, surfaces scoped nested `AGENTS.md`/`CLAUDE.md`/`.flecten/rules/*.md` on first visit, suggests near-match filenames on `ENOENT`, and returns continuation `offset` plus `nextCursor` (`characterOffset`) on long lines. Delivers raw images to vision models or describes them via `vision` (`focus` asks a targeted question on non-vision models). |
| `write` | `path`, `content`, `why` | Creates a file (including parent directories) or overwrites an existing file; overwriting requires a current `read` in the session. Hidden for patch-native models (GPT-5+/Codex) that use `apply_patch`. |
| `edit` | `path`, `oldString`, `newString`, `replaceAll`, `edits`, `why` | Exact replacement or non-overlapping batch replacements against the original file, preserving line endings; requires a unique match unless `replaceAll: true`. Detects already-applied edits and provides multi-line voting mismatch hints. Hidden for patch-native models (GPT-5+/Codex) that use `apply_patch`. |
| `apply_patch` | `patch`, `why` | `*** Begin Patch` / `*** End Patch` format supporting `Add`, `Update`, `Delete`, `Move`, and `@@` hunks; enforces prior `read` on updated/deleted files, preserves UTF-16/BOM encodings, and validates atomically before any disk write. Exposed automatically to patch-native models (GPT-5+/Codex); hidden for edit/write models. |
| `todo` | `items` | Single-call task checklist (`[{ content, status }]` with `pending`, `in_progress`, `completed`, `cancelled`). Replaces the list in one call, but unfinished items missing from an update stay open until they are sent as `completed` or `cancelled`. Enforces at most one `in_progress` item (demoting extras to `pending`), and accepts an empty array to clear; a cleared list does not count as a met goal. Read-only for permission prompts. |
| `task` | `operation?`, `agent?`, `prompt?`, `context?`, `background?`, `id?`, `allowPeers?`, `message?`, `replyTo?`, `before?`, `offset?`, `limit?`, `timeoutMs?` | Delegate work, message named agents, change peer access, control execution and inspect logs. See [Subagents](#subagents). |
| `grep` | `pattern`, `literal`, `path`, `glob`, `type`, `caseSensitive`, `multiline`, `context`, `beforeContext`, `afterContext`, `hidden`, `count`, `filesWithMatches`, `offset`, `maxResults` | Code-aware content search backed by `rg` with a bounded worker fallback; ranks symbol definitions and source files above call sites/tests/docs, supports asymmetric `-B`/`-A` context and pagination `offset`, auto-expands compact matching definitions, prepends enclosing signatures when context > 0, falls back to multi-term BM25 identifier search on zero exact regex hits (disabled when `literal: true`), and primes `ReadTracker` for direct `edit`. Default 200 matches, max 500, context <= 20 lines, respects `.gitignore`. |
| `glob` | `pattern`, `path`, `mode`, `sort`, `hidden`, `includeGenerated`, `offset`, `maxResults` | `mode="entries"` lists immediate children non-recursively; `mode="files"` returns paths sorted by `mtime` (newest first, default) or `path` (default 500, max 5,000; slash-free patterns match at any depth). Respects `.gitignore` and skips generated/service dirs unless `includeGenerated: true`; returns `total`, `nextOffset`, and completeness flag. |
| `ask` | `questions`, `background?` | Structured question prompt (`1` to `6` questions with `header`, `question`, structured `options`, `multiple?`, and `allowCustom?`). By default pauses execution until the user submits answers or dismisses the dock; with `background: true` returns immediately so the agent continues independent work and receives the user's reply asynchronously as a steering/follow-up message. Never grants tool approvals. Hidden in headless/non-interactive contexts. |
| `web_fetch` | `url`, `timeoutMs` | Fetches public `http`/`https` URLs (default 20s timeout, max 60s, 2 MiB cap) and converts HTML into clean Markdown (preserving headings, resolved links, fenced code, lists, and tables while stripping chrome) without executing JavaScript. |
| `web_search` | `query`, `maxResults`, `freshness?`, `depth?`, `topic?`, `category?`, `language?`, `region?`, `allowedDomains`, `blockedDomains` | Searches via configured AI or web search provider (Tavily, Exa, Perplexity, Linkup, Parallel, You.com, Firecrawl, Jina, Kagi, Valyu, Brave, Serper, SerpApi, Google CSE, Bing, Mojeek, SearXNG, DuckDuckGo, Custom) with configurable per-provider defaults, fallback, freshness, topic/category, language/region, depth, and domain allow/block filtering (default 8, max 20 results); verify claims by opening target pages with `web_fetch`. |
| `generate_image` | `prompt`, `model?`, `images?`, `mask?`, `aspectRatio?`, `resolution?`, `quality?`, `background?`, `count?`, `path?`, `why?` | Creates, edits or combines pictures with the image models from Settings. Exists only when at least one model is configured. See [Image Generation](#image-generation). |
| `lsp` | `operation`, `path`, `symbol?`, `line?`, `column?`, `query`, `includeWarnings` | Interactive Language Server Protocol queries (`definition`, `references`, `hover`, `documentSymbol`, `workspaceSymbol`, `implementation`, `diagnostics`) over persistent stdio language servers plus an automatic TypeScript `tsserver` fallback. Resolves `symbol` (or `symbol#N`) server-side to exact 1-based line/column coordinates so models never count character offsets. |
| `terminal` | `op`, `id`, `command`, `input`, `cwd`, `timeoutMs`, `verification` | Internal compatibility interface for a persistent interactive PTY (`run`, `write`, `read`, `kill`, `list`, plus internal `resize` compatibility); waits up to 600s (timeout leaves process alive; non-zero exit on `run` reports an error). |
| `bash` | `op`, `id`, `interactive`, `input`, `command`, `cwd`, `timeoutMs`, `background`, `expectedOutputs`, `verification` | Fresh shell per call (`cd` and env do not persist); default 120s timeout, max 600s. Foreground timeout sends `SIGTERM` with a 1.5s grace period before `SIGKILL`; collects head + rolling tail up to 2 MiB inline while streaming full output to disk; `background: true` returns a job ID. `verification: true` marks a foreground check for [task progress](PROGRESS.md). Foreground `expectedOutputs` verifies regular-file existence, min byte size, and optional SHA-256 separately from exit code `0`. |
| `jobs` | `op`, `id`, `lines`, `offset`, `timeoutMs` | Manages background `bash` jobs (`list`, `output`, `wait`, `stop`); tails 80 lines by default (max 2,000, character `offset`), `wait` up to 30 minutes without killing on timeout. |
| `done` | `summary`, `evidence`, optional `memoryCandidates` | Terminates the run explicitly with non-empty `evidence` and up to 3 piggybacked `memoryCandidates` (memory rejection is reported in tool output without aborting completion). |
| `skill` | `name?`, `resource?`, `action?`, `need?` | Loads a trusted skill's full `SKILL.md` body and resource list on demand by catalog name, or reads one listed resource file via `resource`. `need` describes missing know-how in plain words and loads the best matching skills. |
| `tool_catalog` | `operation`, `names`, `query`, `offset`, `limit` | Lazy discovery for external MCP tools: `list` browses names and descriptions, `search` ranks tools by keyword query, and `activate` enables exact tool schemas starting on the next turn without altering execution permissions. |
| `module` | `operation` plus operation-specific fields | Session-scoped module gateway (`list`, `activate`, `deactivate`, `status`, `tools`, `call`, `read`) loading instructions, MCP/SDK tools, hooks, and surfaces without mutating provider tool definitions ([MODULES.md](MODULES.md)). |

`grep` defaults to regular-expression search with BM25 multi-term fallback on zero exact hits unless `literal: true` is passed, supports cross-line matching via `multiline: true`, and gives `filesWithMatches` precedence over line `count`. For `ask`, silence or elapsed time never implies user consent.

## Image Generation

Settings, Models, Image generation holds an ordered list of image models. Each entry names a service, a model and the user's own text on when to use it. The list goes into the tool description, the agent picks `model` by that text, and the first entry is the default.

Results are saved under `generated-images/` or at `path`. An existing file is never replaced: the next free name gets a number. The extension follows the real format of the file. Results up to 10 MiB, or a smaller copy of larger ones, are also kept with the chat, so a picture stays visible after its file moves. Models that see images receive the result as an attachment. Drafts from the service travel in `tool.output.image`, are shown only in the interface and are not written to the session log.

Saving follows the `write` permission. Paths outside the project, input pictures and the mask go through the same path checks. The tool is hidden when the sandbox turns the network off. Rate limits are retried because nothing was produced yet; no other paid request is repeated on its own, and another model is never chosen without the agent saying so.

The time limit of a service counts time without progress: it restarts when the reported stage, progress or draft changes and when a picture arrives. A job that keeps progressing is ended after 6 hours.

| Service | API format |
| --- | --- |
| OpenAI, OpenRouter, xAI, ByteDance Seedream, Recraft, MiniMax, Azure OpenAI, any compatible gateway | `openai-images` |
| Gateways with the `image_generation` tool | `openai-responses` |
| Gateways that return images from chat completions | `openai-chat` |
| Google Gemini | `gemini` |
| Black Forest Labs, fal, Replicate: queued jobs; fal and Replicate jobs are cancelled together with the call | `black-forest-labs`, `fal`, `replicate` |
| Ideogram, Alibaba Qwen Image, Stability AI | `ideogram`, `dashscope`, `stability` |
| Local ComfyUI, with the standard workflow or your own in API format with `{{prompt}}`, `{{width}}`, `{{height}}`, `{{seed}}`, `{{model}}` and `{{image}}` | `comfyui` |
| Local AUTOMATIC1111 and compatible forks | `automatic1111` |

A mask is a PNG that is transparent where the picture may change. Adapters convert it for services that expect white areas. An option a service does not know is reported in the result; a mask or input picture it cannot take, and a mask without a picture, is an error before anything is paid for.

## Lines Tools

The conversation of a [line](LINES.md) has its own tool set instead of the catalog above: `say`, `threads`, `delegate`, `tasks`, `watch`, `skill_propose` and, for a line with GitHub on, `github` are new, and `atlas`, `ask`, `read`, `grep`, `glob`, `web_search`, `web_fetch` and `module` are the regular tools. Descriptions live in `prompts/tool-description-lines-<name>.md`. A scout session for a watch gets `read`, `grep`, `glob`, `web_search`, `web_fetch`, `atlas` (`list`, `read`, `search`), `tasks` (`projects`, `list`, `unfinished`, `status`), `notes` (`read`, `list`, `checkpoint` inside its own folder) and `report` (once per run). The `watch` tool cannot set a watch's `check` command.

When Flamewake is starting or on, the line conversation also has `desktop`. Operation `do` takes `text`, records the action and returns a task `id`. The result wakes the line. Background work needs the person's approval first. Operation `status` shows the engine activity and this line's pending tasks. Operation `stop` takes an `id` to withdraw one of them.

## Subagents

The execution session (Worker in dual mode) owns the team. The role catalog identifies types such as `explore`. Each instance has a separate name and stable ID. For example, two explorers can be addressed as `Milo` and `Lumi`.

| Operation | Behavior |
|---|---|
| `run` (default) | Supply `agent` and `prompt`, optionally `context`. Set `background: true` to return the name and ID immediately. Otherwise wait for the report, a message, a pause or a timeout. |
| `list`, `wait` | List names, IDs, roles, states, peer access and short previews. Wait for a particular `id` (exact name or ID). A wait lasts 60 seconds by default, adjustable with `timeoutMs` up to 600000. Expiry leaves the agent running. |
| `send`, `history`, `receive` | Use `id` and `message` to send up to 4000 characters. Optional `replyTo` must identify a message in this dialogue. History takes `id`, an exclusive `before` message ID and `limit` (default 5, maximum 10). Receive waits for incoming messages. The session delivers unread messages at turn boundaries as untrusted data. |
| Set `peers` | Set `allowPeers` for a single `id` or supply it at launch. Both endpoints must allow peer communication. The parent remains reachable. |
| `pause`, `resume` | Target one `id`. In-flight work can finish. The next tool execution, model request or final report waits for resume without discarding the session. Incoming messages queue while paused. |
| `stop`, `delete` | Stop aborts one child. Delete also removes the child from the roster and tab strip. The audit journal and workspace changes remain. Graceful parent stop releases waits. Force stop cancels children. |
| Read `log` | Request a redacted Markdown snapshot for one `id` and selected line anchors from the active branch. Supply a 1-based `offset` and `limit` (up to 100 lines) for an excerpt. Truncated tool results link to the tool's separate output file. |

Children have a scoped `agent_chat` tool with only `list`, `send`, `history` and `receive`. Use `parent` for the owner. Use `team` for group announcements and history. The host binds the sender. A user can post in a pair dialogue or the team chat from Chats. The active agents in that chat, except the author, receive one notification with the sender, audience, chat ID and message at a safe turn boundary or via `receive`. The host appends notifications without changing earlier messages, system instructions or tools. Paused agents receive queued messages on resume. A stopped parent reads its queue on the next run. Team delivery excludes agents with peer access disabled. Peer access governs this channel. Agents sharing a workspace can still observe the same files. Completed reports and chat history restore from the journal. The live roster retains up to 32 completed agents.

## Selection and Ordering

Use `glob` to locate paths, `grep` to search file contents, `read` to inspect files, and `edit` / `apply_patch` / `write` to modify them instead of running shell equivalents (`rg`, `grep`, `find`, `ls`, `cat`, `head`, `tail`, `sed`) through `bash`. Use `bash` for stateless builds, tests, git, and command execution, `bash` with `interactive: true` for stateful interactive PTYs, and `jobs` to monitor background `bash` runs.

Run independent reads in parallel, and chain dependent read -> edit -> verify steps sequentially. Obtaining a background job ID never proves command success: inspect terminal status and exit code first, and end runs explicitly via `done` rather than relying on prose cues.

## Agent Memory (`memory`)

`memory` runs inline during regular primary-model turns with no background observer, embeddings API, or extra save turn:

- `topics`: up to 12 active topics per page with `cursor` (untagged records appear under `Uncategorized`).
- `list`: up to 12 active non-expired records filtered by exact `topic`, `kind`, and NFKC case-folded substring `query` over `key`/`summary`/`cues`.
- `read`: 1-6 IDs returning bodies, evidence, and revisions (6,000-token batch cap with deferred IDs returned explicitly; already visible revisions return a short confirmation).
- `sources`: up to 12 eligible session user/tool sources (excluding summaries, notices, and `memory` outputs).
- `save`: send `key`, `summary`, `content`, `reason` and `evidence` (1-4 verbatim quotes of 8-1,200 characters) at the top level. New records default to `kind: context`, `priority: normal` and `expectedRevision: 0`. Updates require all three fields with the current revision. Preferences and lessons require user quotes.
- `forget`: writes a logical tombstone at `expectedRevision`, removing active recall while keeping audit history.
- `reconcile`: commits up to 8 `save` and 8 `forget` operations atomically.
- `done.memoryCandidates`: commits up to 3 candidates alongside run completion.

Secrets are rejected before commit, corrupt memory files fail explicitly without wiping data, and permission checks map `topics`/`list`/`read`/`sources` to `read` and `save`/`forget`/`reconcile` to `write` on `.flecten/memory.json` ([MEMORY.md](MEMORY.md)).

## File Reading and Mutation

Overwriting with `write`, editing with `edit`, and updating or deleting with `apply_patch` fail if an existing file has not been read in the current session or if its content hash (tracked for files <= 20 MiB even on partial reads) changed on disk since the last read. Delete or move files via `apply_patch` or `bash` (`rm`, `mv`, `git mv`).

`edit` preserves per-line `LF`/`CRLF` endings across unchanged and replaced lines, applying the region's dominant newline to inserted lines within bounded line-diff limits; missing, ambiguous, or overlapping batch spans fail cleanly before touching disk so the model can re-read and fix arguments. File tools record undo/redo checkpoints and `bash` snapshots into shadow Git; `why` documents out-of-workspace intent without expanding permissions.

## Argument Validation and Deterministic Repair

The registry resolves tool names (supporting explicit recovery aliases like `read_file` -> `read` while giving canonical names priority) and validates arguments against Zod schemas. On validation failure, up to three deterministic repair passes run before re-validating:

- unwrapping a single argument object in an array, or wrapping a bare primary string. Multiple objects never collapse into one call. Only non-mutating tools allow truncated JSON recovery at the registry boundary.
- mapping known field aliases and unwrapping Markdown path links. Native tools validate accepted fields before dropping unknown keys, so compact provider schemas cannot erase supported arguments.
- dropping `null` on optional fields and `{}` where an optional array is expected;
- parsing stringified JSON arrays/objects or wrapping scalars into single-element arrays;
- coercing numeric strings and `"true"`/`"false"` only where flagged by schema type errors (`timeoutMs` is always interpreted in milliseconds regardless of magnitude).

The loop records validated calls with canonical names and arguments so page state and external tool activation survive replay. Successful repairs set the diagnostic flag `repaired` without adding any text to the model's tool result. The tool's own notices and errors are preserved. Rejected calls retain their original arguments for correction. Invalid context arguments count toward the same three-step correction limit as other invalid inputs.

Operation-specific rules stay in the runtime schema even when a provider requires a flat object. The registry builds schemas from accepted inputs so defaulted fields remain optional. Shared conversion in `src/util/schema-flatten.ts` exposes the fields of each operation for strict-mode null handling.

## Permissions, Retries, and Cancellation

Permissions, OS sandboxing, hooks, and active skill `allowedTools` enforce at the loop boundary (child subagents intersect permissions with the parent and fail immediately on `ask`).

Automatic retries run only on structured transient failures (`ToolFailure`, transient network codes, or retryable HTTP status codes), never via error-message substring matching: read-only tools retry up to 3 attempts, mutating tools run once by default (up to 2 attempts with an explicit `idempotencyKey`), and permission, validation, timeout, or abort errors never auto-retry. Every call receives an `AbortSignal` and timeout; verify external state before re-running any timed-out mutating tool.

## Output Truncation, Provenance, and Logs

Internal `ToolResult` objects (`ok`, `output`, `error`, `fullOutputPath`, `durationMs`, `provenance`, `data`, notices, trailers) format into readable model messages truncated first by line count and then by byte budget (preserving head + tail generally, or requested start + continuation cursor for `read`). Full redacted outputs stream to `.flecten/sessions/<id>/logs/` (`bash` caps inline collection at 2 MiB while streaming full output to disk).

Outputs from `read`, `grep`, web tools, MCP, and `bash` are wrapped inside fenced `Untrusted data` sections with `Source`, `Source reference`, and `Trust` headers while keeping exit codes, durations, and log paths outside the untrusted fence. Having a `fullOutputPath` never implies the model has read the truncated portion.

## Skills and MCP

`skill` caches loaded `SKILL.md` bodies per file revision and enforces `allowedTools` dynamically. External MCP schemas activate lazily via `tool_catalog` (persisted via typed calls and `contextSummary.activeMcpTools` per chat), using normalized names `mcp_<server>_<tool>` (<= 64 chars, description <= 2,000 chars, input JSON Schema <= 24,000 chars) plus optional `read_resource` and `use_prompt` (outputs capped at 2,000,000 chars). Upstream `outputSchema` mismatches on completed `stdio` calls do not mark an already executed action as failed, whereas `isError` and transport errors propagate as failures.

## Scratch Directory and Remote SSH

`TMPDIR` and `FLECTEN_SCRATCH` point to `.flecten-scratch/<sessionId>/`, shared across foreground `bash`, background `jobs`, and `terminal` PTYs across app restarts (use `FLECTEN_SCRATCH` rather than sandbox `/tmp` when reading scratch files via file tools; scratch moves to trash with its session and is excluded from `glob`, `grep`, and checkpoints).

Remote SSH jobs preflight live `SSH_AUTH_SOCK` and verified per-host `known_hosts` entries (distinguishing `auth_unavailable`, `host_key_unavailable`, and `remote_environment_unavailable`), keeping private keys and `~/.ssh` unmounted and disabling remote agent forwarding.
