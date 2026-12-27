# Built-In Tools

Canonical built-in definitions live in `crates/app/src/`. Models receive exact tool names, descriptions, and JSON Schemas from the active session registry: `task` dynamically lists available subagent roles, `skill` appears when skills are discovered, and external MCP tools register after workspace trust is granted.

## Catalog

| Tool | Arguments | Contract and limits |
|---|---|---|
| `atlas` | `operation`, `space?` and operation fields | [Atlas](ATLAS.md) for Talker, Worker and single sessions. Use `list`, `read` with a path, `search` with a query and optional limit, `write` with path, text and summary, or `card` with board and `id`, `title`, `status` (a column id), `description`, `priority` and `milestone`. A new card needs `title` and `status`; with the id of an existing card only the fields sent change. `read` with `boards/<slug>/cards/<id>.md` returns the whole card. `list`, `read` and `search` count as reading for permissions. Edits to user pages become proposals. Only status can change on user cards. |
| `github` | `operation`, `number?` and operation fields | Read and change project pull requests through the user's GitHub CLI login. Offered when the project repository has a remote. Omit the number to use the current branch's pull request. In a fork the pull requests are those of the parent repository, as on GitHub, unless the fork already has an open one for the branch. `view`, `list`, `diff`, `logs`, `watch` and `unwatch` use network permissions. Other operations use write permissions. `create` takes no `labels` or `reviewers`: they are set with `update` afterwards. `merge` needs `number`, `method` and the `headSha` of `view`, checks that head commit and requests approval in the default access mode; the confirmation shows the number, the commit and the method. Talker and Worker can watch a pull request in their chat. |
| `chats` | `operation`, `id?` and operation fields | [Orchestration](ORCHESTRATION.md): lead other chats of the project, each on its own model. `models`, `list`, `read`, `start` with `title`, `brief`, `model`, `reasoning?` and `sandbox?`, `send`, `answer`, `stop` and `apply`. `folder` goes with `computer`; without it `start` refuses. `list` shows up to 30 chats and says how many more there are. The description ends with the notes of `prompts/models.yaml` for the connected models. In Talker and Worker chats only the Talker has it. A chat another chat started may only use `models`, `list` and `read`. Not offered to Lines, headless runs or subagents. `models`, `list` and `read` count as reading for permissions. |
| `memory` | `operation` plus operation-specific fields | Project memory (`topics`, `list`, `read`, `sources`, `save`, `forget`, `reconcile`): canonical `key`, CAS `expectedRevision`, verified quote evidence, and bounded auto-delivery. See below and [MEMORY.md](MEMORY.md). |
| `read` | `path`, `offset`, `characterOffset?`, `limit`, `pages?`, `focus?` | Reads UTF-8 text, directories, Jupyter notebooks (`.ipynb`), PDFs (via `pdftotext` with `pages`), or images (`PNG`, `JPEG`, `WebP`, `GIF`, `AVIF` <= 10 MiB); 1-based line numbers (negative `offset` reads the last N lines from EOF), default 2,000 lines / 50,000 bytes, `limit` <= 10,000. Truncates individual lines > 2,000 chars in place, aligns slices to nearby symbol boundaries, lists remaining file symbols on truncation, surfaces scoped nested `AGENTS.md`/`CLAUDE.md`/`.flecten/rules/*.md` on first visit, suggests near-match filenames on `ENOENT`, and returns continuation `offset` plus `nextCursor` (`characterOffset`) on long lines. Delivers raw images to vision models or describes them via `vision` (`focus` asks a targeted question on non-vision models). |
| `media_read` | `path`, `startSeconds?`, `endSeconds?`, `framesPerSecond?`, `modalities?`, `width?`, `height?`, `crop?` | Reads a local video or audio file with FFmpeg, which has to be installed. With only a path it returns the duration, frame size, frame rate and whether there is sound; with a range it returns up to 32 frames and up to 10 minutes of sound. A model that sees and hears gets both as they are. For a model that cannot see, the vision model describes the frames. A model that cannot hear is told so (`prompts/media-no-hearing.md`) and picks its own way to the sound for the task, such as a spectrogram or a speech-to-text program it runs itself. `data.methods` and the card in the chat name what the model got. Models with `video` input on the Responses protocol call it through the native `video_read`. |
| `write` | `path`, `content`, `why` | Creates a file (including parent directories) or overwrites an existing file; overwriting requires a current `read` in the session. Hidden for patch-native models (GPT-5+/Codex) that use `apply_patch`. |
| `edit` | `path`, `oldString`, `newString`, `replaceAll`, `edits`, `why` | Exact replacement or non-overlapping batch replacements against the original file, preserving line endings; requires a unique match unless `replaceAll: true`. Detects already-applied edits and provides multi-line voting mismatch hints. Hidden for patch-native models (GPT-5+/Codex) that use `apply_patch`. |
| `apply_patch` | `patch`, `why` | `*** Begin Patch` / `*** End Patch` format supporting `Add`, `Update`, `Delete`, `Move`, and `@@` hunks; needs a prior `read` only for `Delete` and for hunks that fit several places, preserves UTF-16/BOM encodings, and validates atomically before any disk write. Exposed automatically to patch-native models (GPT-5+/Codex); hidden for edit/write models. |
| `notebook_edit` | `path`, `cellId?` or `cellNumber?`, `mode`, `cellType?`, `source?` | Rare. Worker and single agent. Replaces, inserts or deletes one cell of a `.ipynb`; `read` shows cell numbers and ids. A changed code cell loses its outputs, metadata stays. Needs a current `read`, writes atomically, checkpoints like `edit`. Permission `write`. |
| `todo` | `items` | Single-call task checklist (`[{ content, status }]` with `pending`, `in_progress`, `completed`, `cancelled`). Replaces the list in one call, but unfinished items missing from an update stay open until they are sent as `completed` or `cancelled`. Enforces at most one `in_progress` item (demoting extras to `pending`), and accepts an empty array to clear; a cleared list does not count as a met goal. Read-only for permission prompts. |
| `task` | `operation?`, `agent?`, `prompt?`, `context?`, `background?`, `id?`, `allowPeers?`, `message?`, `replyTo?`, `before?`, `offset?`, `limit?`, `timeoutMs?` | Delegate work, message named agents, change peer access, control execution and inspect logs. See [Subagents](#subagents). |
| `grep` | `pattern`, `literal`, `path`, `glob`, `type`, `caseSensitive`, `multiline`, `context`, `beforeContext`, `afterContext`, `hidden`, `count`, `filesWithMatches`, `offset`, `maxResults` | Code-aware content search backed by `rg` with a bounded worker fallback; ranks symbol definitions and source files above call sites/tests/docs, supports asymmetric `-B`/`-A` context and pagination `offset`, auto-expands compact matching definitions, prepends enclosing signatures when context > 0, falls back to multi-term BM25 identifier search on zero exact regex hits (disabled when `literal: true`), and primes `ReadTracker` for direct `edit`. Default 200 matches, max 500, context <= 20 lines, respects `.gitignore`. |
| `glob` | `pattern`, `path`, `mode`, `sort`, `hidden`, `includeGenerated`, `offset`, `maxResults` | `mode="entries"` lists immediate children non-recursively; `mode="files"` returns paths sorted by `mtime` (newest first, default) or `path` (default 500, max 5,000; slash-free patterns match at any depth). Respects `.gitignore` and skips generated/service dirs unless `includeGenerated: true`; returns `total`, `nextOffset`, and completeness flag. |
| `ask` | `questions`, `background?` | Structured question prompt (`1` to `6` questions with `header`, `question`, structured `options`, `multiple?`, and `allowCustom?`). By default pauses execution until the user submits answers or dismisses the dock; with `background: true` returns immediately so the agent continues independent work and receives the user's reply asynchronously as a steering/follow-up message. Never grants tool approvals. Hidden in headless/non-interactive contexts. |
| `web_fetch` | `url`, `timeoutMs` | Fetches public `http`/`https` URLs (default 20s timeout, max 60s, 2 MiB cap) and converts HTML into clean Markdown (preserving headings, resolved links, fenced code, lists, and tables while stripping chrome and hidden elements) without executing JavaScript. Only text content types are read; cookies are kept within one redirect chain, and a bot check named in the response headers is an error. |
| `web_search` | `query`, `maxResults`, `freshness?`, `depth?`, `topic?`, `category?`, `language?`, `region?`, `allowedDomains`, `blockedDomains` | Searches via configured AI or web search provider (Tavily, Exa, Perplexity, Linkup, Parallel, You.com, Firecrawl, Jina, Kagi, Valyu, Brave, Serper, SerpApi, Google CSE, Bing, Mojeek, SearXNG, DuckDuckGo, Custom) with configurable per-provider defaults, fallback, freshness, topic/category, language/region, depth, and domain allow/block filtering (default 8, max 20 results); a provider that fails or finds nothing passes the search on, and a page that is no results page is an error. Verify claims by opening target pages with `web_fetch`. |
| `generate_image` | `prompt`, `model?`, `images?`, `mask?`, `aspectRatio?`, `resolution?`, `quality?`, `background?`, `count?`, `path?`, `why?` | Creates, edits or combines pictures with the image models from Settings. Exists only when at least one model is configured. See [Image Generation](#image-generation). |
| `lsp` | `operation`, `path`, `symbol?`, `line?`, `column?`, `query`, `includeWarnings` | Interactive Language Server Protocol queries (`definition`, `references`, `hover`, `documentSymbol`, `workspaceSymbol`, `implementation`, `diagnostics`) over persistent stdio language servers plus an automatic TypeScript `tsserver` fallback. Resolves `symbol` (or `symbol#N`) server-side to exact 1-based line/column coordinates so models never count character offsets. |
| `terminal` | `op`, `id`, `command`, `input`, `cwd`, `timeoutMs`, `verification` | Internal compatibility interface for a persistent interactive PTY (`run`, `write`, `read`, `kill`, `list`, plus internal `resize` compatibility); waits up to 600s (timeout leaves process alive; non-zero exit on `run` reports an error). Open terminals live on when a message of the chat is edited or another version of it is chosen. |
| `bash` | `op`, `id`, `interactive`, `input`, `command`, `cwd`, `timeoutMs`, `background`, `expectedOutputs`, `verification` | Fresh shell per call (`cd` and env do not persist); default 120s timeout, max 600s. Foreground timeout sends `SIGTERM` with a 1.5s grace period before `SIGKILL`; collects head + rolling tail up to 2 MiB inline while streaming full output to disk; `background: true` returns a job ID. `verification: true` marks a foreground check for [task progress](PROGRESS.md). Foreground `expectedOutputs` verifies regular-file existence, min byte size, and optional SHA-256 separately from exit code `0`. |
| `jobs` | `op`, `id`, `lines`, `offset`, `timeoutMs` | Manages background `bash` jobs (`list`, `output`, `wait`, `stop`); tails 80 lines by default (max 2,000, character `offset`), `wait` up to 30 minutes without killing on timeout. |
| `done` | `summary`, `evidence`, optional `memoryCandidates` | Terminates the run explicitly with non-empty `evidence` and up to 3 piggybacked `memoryCandidates` (memory rejection is reported in tool output without aborting completion). |
| `skill` | `name?`, `resource?`, `action?`, `need?` | Loads a trusted skill's full `SKILL.md` body and resource list on demand by catalog name, or reads one listed resource file via `resource`. `need` describes missing know-how in plain words and loads the best matching skills. |
| `tool_search` | `names?`, `query?`, `limit?` | Loads waiting tools by exact name or by words and returns each one's description and parameters. Present only while something waits; see [Loading tools on demand](#loading-tools-on-demand). |
| `module` | `operation` plus operation-specific fields | Session-scoped module gateway (`list`, `activate`, `deactivate`, `status`, `tools`, `call`, `read`) loading instructions, MCP/SDK tools, hooks, and surfaces without mutating provider tool definitions ([MODULES.md](MODULES.md)). |

`grep` defaults to regular-expression search with BM25 multi-term fallback on zero exact hits unless `literal: true` is passed, supports cross-line matching via `multiline: true`, and gives `filesWithMatches` precedence over line `count`. For `ask`, silence or elapsed time never implies user consent.

## Running Flecten

Tools an agent uses on Flecten itself (`crates/agent-tools/`).

| Tool | Arguments | Contract and limits |
|---|---|---|
| `module_search` | `query` | Modules of the connected catalogs and the installed ones: id, title, publisher, description, installed, enabled. Talker and Worker. Runs without a prompt: it reads the catalogs the user connected. |
| `module_suggest` | `modules` (1 to 4 ids), `reason` | Card with Install and Open; installing uses the marketplace path and leaves the module off until the user trusts it. Talker and Worker. |
| `module_install_folder` | `path` | Rare. Validates and installs a module from a local folder, confirmed by the user; it stays off until trusted. |
| `send_file` | `paths` (1 to 10), `caption?` | File cards with thumbnail, Open and Reveal. Project, scratch folder and approved external folders only, checked like `read`. |
| `suggest_new_chat` | `title`, `brief`, `reason?` | Talker. Card with Start; nothing runs until the user presses it, then a new chat opens with the brief as its first message. |
| `report_findings` | `findings` (`file`, `line`, `severity`, `summary`, `failure`) | Common. Review findings as a card, worst first. |
| `mark_chapter` | `title`, `summary?` | Common. Divider in the thread and a stop in the timeline minimap. |
| `chat_search` | `query`, `limit?` | Words inside all saved chats, with chatId, time, an excerpt and the number of the user message. Stops after 20 seconds and says how far it got. |
| `chat_rename` | `chatId?`, `title` | Renames a chat, this one by default. |
| `chat_fork` | `chatId?`, `atMessage?` | Copies a chat, optionally ending after the reply to a user message. |
| `chat_export` | `chatId?` | Writes the journal and attachments under `.flecten/exports` and returns the path. |
| `chat_delete` | `chatIds` | Moves chats to the trash. The first call lists the titles; the same call again is confirmed with them. Never the calling chat. |
| `chat_change_model` | `chatId?`, `model`, `reasoning?` | Model of a chat from its next turn. A dearer model is reported first and confirmed on the second call. |
| `chat_tokens_and_cost` | `chatId?` | Tokens and cost per model, context fill and compaction point. |
| `chats_working_nearby` | none | Common. Talker and Worker. Chats of the project working now or active in the last hour, without the ones led by or leading this one: state, latest request and step, files changed in the last hour, worktree, files both changed. Permission `read`. |
| `message_another_chat` | `chatId`, `message` | Common. Talker and Worker. Writes to such a chat: a working one reads it at its next step, an idle one wakes. Refuses a chat idle over an hour, stopped by the user or of another project, and more than 6 messages between two chats without a new message of the user. No prompt; it approves nothing. |
| `who_changed_file` | `path`, `line?`, `endLine?`, `limit?` (10), `showChanges?` | Common. Talker and Worker. Which chat changed a file or folder, from the checkpoints of the project and its worktrees: chat, time, tool, lines, request. `line` traces the current text. What no chat recorded is said so, with the git commit. Command changes overlapping another chat are marked uncertain. Permission `read`. |
| `user_terminal_tabs` | none | Tabs of the user's Terminal panel and their state. |
| `user_terminal_read` | `tab?`, `lines?` | What a tab shows, secrets masked. |
| `user_terminal_run` | `command`, `tab?`, `title?`, `cwd?` | One line in a new tab or one it opened before. Refuses a tab with a running program or unsent text, and while the shell sandbox is on. Shell permission and the command in the approval. |
| `user_terminal_stop` | `tab` | Ends a tab that `user_terminal_run` opened. |
| `connector_status` | none | MCP servers: state, reason, tool count and what the user has to do. |
| `connector_reconnect` | `id` | Reconnects one server. |
| `connector_sign_in` | `id` | Starts OAuth and returns the link for the user. |
| `connector_list_resources` | `server?` | Resources of connected servers; each is read with its `mcp_<server>_read_resource`. |
| `storage_usage` | none | Sizes of what is stored for the project and free disk space. Talker only. |
| `storage_cleanup` | `what`, `olderThanDays` | Removes old trash, checkpoints, finished sandboxes, tool output logs or caches. The first call reports, the same call again is confirmed with the numbers. Talker only. |
| `keep_awake` | `minutes` | Holds off sleep for up to 12 hours; 0 releases. Talker only. |
| `see_what_user_has_open` | none | Common. What the person sees: chat, panes, tabs with path and line, settings page, split view, sidebar. Talker and Worker. |
| `window_open_pane` | `pane`, `path?`, `line?`, `id?` | Common. Changes, file, terminal, IDE, review, Twin, Atlas, kanban, pull request, history or subagent chat. Refused while the person types or reads another chat. |
| `window_close_pane` | none | Rare. Closes the one thing in front; refuses to drop unsaved settings. |
| `window_sidebar` | `open` | Rare. |
| `window_open_chat` | `chatId`, `place` (`main`, `split`) | Rare. A chat of this project; `split` only for a subagent of this chat. |
| `window_open_settings` | `page?` | Common. Opens a settings page and changes nothing. |
| `show_in_file_manager` | `path` | Rare. File manager, paths inside the project. Desktop only. |
| `open_in_external_editor` | `path`, `line?` | Rare. VS Code, Cursor, Windsurf or Zed, started by argument array; says which one. Desktop only. |
| `notify_user` | `message` | Common. One line under 200 characters; desktop notification and phone push. Skipped when the person is on this chat. |
| `write_draft_in_prompt_input` | `text` | Rare. Puts an unsent draft into the message field of this chat, below what is already there. Works while the person reads another chat of the project; refused while they type in this one. |
| `appearance_read`, `appearance_change` | `theme?`, `language?`, `scale?` | Common. Only existing values; an error lists them. |
| `settings_read` | `section?` | Common. Permission `read`. Settable values with their meaning; no secrets. |
| `settings_change` | `setting`, `currentValue`, `value?`, `provider?`, `model?` | Common. Permission `write`, always confirmed. One key of a closed list (`crates/agent-tools/src/view/settable.rs`); access mode, permissions, sandbox, trust, hooks, MCP, modules and provider keys or addresses are not on it. |
| `atlas_move` | `space?`, `from`, `to` | Rare. Talker and Worker. Moves or renames a page or subtree and rewrites wiki links. Permission `write`. |
| `atlas_delete` | `space?`, `path` | Rare. Talker and Worker. To the Atlas trash, after confirmation. |
| `atlas_list_trash`, `atlas_restore` | `space?`; `id` | Rare. Talker and Worker. Lists trashed pages and brings one back. |
| `atlas_link_chat` | `space?`, `path`, `chatId?` | Rare. Talker and Worker. Links a chat, this one by default. On a page the user wrote the link waits as a proposal. |
| `atlas_edit_board` | `space?`, `path`, `title?`, `columns?` | Rare. Talker and Worker. Creates a board or replaces its columns; a column that still holds cards cannot be dropped. |
| `atlas_card_delete` | `space?`, `board`, `id` | Rare. Talker and Worker. Deletes one card, after confirmation. |
| `atlas_unfinished` | none | Common. Talker and Worker. What was left unfinished across the project. |
| `atlas_list_proposals` | `space?` | Rare. Talker and Worker. Changes waiting for the user; only the user accepts them. |
| `flecten_status` | none | Common. Talker and Worker. Version, project, access, models, providers, connectors, modules, limits and what is broken with the settings page that fixes it. No secrets. |
| `models_list` | `query?` | Rare. Connected models with price, context, picture support and effort levels. |
| `provider_test` | `model` | Rare. One small request; says in words why a model does not answer. Permission `network`. |
| `review_start` | `target?`, `paths?`, `focus?` | Common. Starts the built-in code review in one pass with the everyday lenses. |
| `review_results` | `id?` | Common. Progress and open findings of a review, the newest by default. |
| `twin_list_rules` | `query?` | Rare. What Twin has learned about the user. |
| `twin_teach` | `rule`, `when` | Rare. `rule` must be an exact quote of a message the user typed in this chat. |
| `twin_forget` | `id` | Rare. Removes one record, after confirmation. |
| `dictionary_add` | `term`, `meaning` | Rare. Adds or updates a project dictionary term. |
| `lines_list` | none | Rare. The lines of this profile, asked from the daemon or the linked server. |
| `lines_send_message` | `line`, `message` | Rare. Passes a message to a line, marked as written by an agent. |
| `list_slash_commands` | none | Rare. Commands and skills the user can type. |
| `report_problem` | none | Rare. Writes a redacted diagnostics bundle and says where it is. Sends nothing. |
| `wake_me_later` | `minutes` (1 to 1440), `reason`, `prompt` | Talker and Worker. Continues this chat later; one waiting wake-up per chat. See [SCHEDULE.md](SCHEDULE.md). |
| `schedule_create` | `title`, `prompt`, `cron?` or `at?`, `newChat?`, `model?` | Common. Talker and Worker. Five-field cron in local time or one ISO time with offset. Permission `write`. |
| `schedule_list` | none | Common. Talker and Worker. Entries with next and last run. Permission `read`. |
| `schedule_update` | `id`, `title?`, `prompt?`, `cron?`, `at?`, `newChat?`, `model?`, `enabled?` | Rare. Talker and Worker. Changes only the given fields. Permission `write`. |
| `schedule_delete`, `schedule_run` | `id` | Rare. Talker and Worker. Deletes an entry, or runs it now. Permission `write`. |
| `monitor_command_output` | `command`, `description`, `timeoutMinutes?` (default 30, at most 1440) | Common. Worker and single agent. Every output line wakes the chat. Permission `shell`, checked like `bash`. |
| `worktree_enter`, `worktree_leave` | `name?`, `path?`; `action`, `discardChanges?` | Rare. Talker and Worker. Moves the chat into its own copy of the project and back, see [SANDBOXES.md](SANDBOXES.md). Permission `write`; discarding work is a risk. |
| `worktree_list` | none | Rare. Talker and Worker. Copies and other worktrees with their state. Permission `read`. |
| `worktree_apply`, `worktree_remove` | `id`; `discardChanges?` | Rare. Talker and Worker. Brings a copy's work into the project folder as uncommitted changes, or removes a copy nobody works in. Permission `write`. |
| `plan_start` | `reason` | Common. Talker and single agent. From here the chat only explores until a plan is approved, see [PLAN.md](PLAN.md). No prompt. |
| `plan_write` | `text`, `title?`, `section?` | Common. Talker and single agent. Writes the plan in `.flecten/plans/`, whole or one section, and returns its headings. Turns plan mode on. No prompt. |
| `plan_submit` | none | Common. Talker and single agent. Shows the written plan and waits for the review: comments, edits, a change request or a start. No prompt. |

## Agent browser

`browser_open` is always ready. Its result loads the tools of the chosen mode: `browse` (a Camoufox browser to read and use sites) or `devtools` (Chrome with its developer tools). The group is hidden when the sandbox turns the network off. One tool call runs at a time per chat, calls wait while the person has control of the page, and saved passwords, one-time codes and passkeys never reach the model. Usernames, emails and contacts reach it as placeholders such as `[[home.tel]]`, by the person's privacy settings, and are filled in on the way to the page. Definitions live in `src/tools/browser`.

| Tool | Arguments | Contract and limits |
|---|---|---|
| `browser_open` | `mode`, `url?`, `extensions?`, `profile?` | Starts the chat's browser or switches its mode, returns the page and loads the tools. A missing browser is downloaded first. `extensions: false` starts a clean browser. `profile` names a set of sign-ins; without it the chat keeps its own, or takes the one the project used last. |
| `browser_go` | `url` or `to` | Opens an address, or goes back, forward or reloads. |
| `browser_look` | `find?`, `ref?`, `all?` | Outline with refs, 8,000 characters unless `all`. |
| `browser_read` | `find?`, `ref?`, `from?` | Page text as Markdown in parts of 12,000 characters. |
| `browser_act` | `steps` | 1 to 20 steps, stops at the first failure and returns what changed. |
| `browser_tabs` | `operation`, `id?`, `url?` | Lists, opens, switches and closes tabs. |
| `browser_shot` | `ref?`, `full?` | A picture of the page or one element. |
| `browser_login` | `username?`, `submit?`, `create?`, `passkey?` | Fills a saved login and its one-time code, signs up with a new strong password, or answers a passkey request. A login set to "ask" goes through approval. |
| `browser_extensions` | `operation`, `from?`, `id?`, `page?` | Lists, installs, opens, reloads and removes the browser's extensions. Installing and removing ask the person. |
| `browser_history` | `find?`, `days?` | Pages the agent browser visited, newest first, at most 30 lines. |
| `browser_close` | none | Closes the browser, sign-ins are kept. |
| `browser_script` | `code`, `refs?` | DevTools mode. Runs JavaScript in the page. |
| `browser_console` | `level?`, `find?`, `id?` | DevTools mode. Console messages and errors. |
| `browser_network` | `type?`, `find?`, `failed?`, `id?`, `saveTo?` | DevTools mode. Requests and their bodies. `saveTo` follows the `write` checks. |
| `browser_mock` | operation fields | DevTools mode. Adds, lists and removes answers for matching requests. |
| `browser_emulate` | device and network fields | DevTools mode. Viewport, CPU, network, colour scheme, location, offline. |
| `browser_styles` | element fields | DevTools mode. Computed values and the CSS rules that set them. |
| `browser_performance` | operation fields | DevTools mode. Records a load or an interaction and explains it. |
| `browser_memory` | operation fields | DevTools mode. Heap summary, comparison and retainers. |
| `browser_audit` | none required | DevTools mode. Accessibility, SEO and best-practice findings. |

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

## Loading tools on demand

A waiting tool is known by name before it is loaded. Every MCP tool waits, and a built-in tool waits by its `loading` mark: `rare` waits for every model, `common` for frontier models, and `large` only for a model with a context window of up to 100,000 tokens (`SMALL_CONTEXT_WINDOW` in `crates/session/src/model_profile.rs`), for which `common` tools wait too. Tools without a mark are always loaded. Schemas share the prompt budget with the skill catalog, so a tool that few chats need is `rare`.

- The `tool_search` description lists every waiting tool by name, grouped by group or MCP server. A short system prompt section asks the model to read the names and load what fits, and for other than frontier models it names up to two waiting groups.
- `tool_search` takes `names`, `query`, or both. A query ranks names highest, then group, description and argument text, and loads 5 matches unless `limit` says otherwise. A query that names a group of up to 8 tools loads the whole group.
- A call to a waiting tool that was not loaded loads it and returns its description and parameters; the model calls it again.
- Loaded tools stay loaded in the chat through compaction and reopen. Up to 80 are loaded at once, because some APIs refuse more than 128 tools in a request; loading another one puts the oldest back to waiting. The list of waiting tools counts on top of the prompt budget, and past 32,000 characters the largest groups name as many tools as fit and state how many remain; `query` searches all of them. The compaction summary names them. Loading grants no permission.
- An open chat keeps the list of waiting tools, and the list of models in `chats`, as it first sent them, because a changed tool description costs the cached prefix. When connector tools appear or disappear in the middle of a chat, the next user message names them in one line; search and calls follow the current tools. A compaction between runs, or a restart, lists them anew.
- Loading a tool that is already loaded changes nothing and says so.
- On the Anthropic API with Claude 4.5 or later, waiting tools are sent with `defer_loading` and a load returns `tool_reference` blocks, so the cached prefix is kept. `compat.deferTools` turns this on for a gateway or off. Other providers receive loaded tools as ordinary tools.
- Newer Claude models refuse earlier thinking when the system prompt, the tools or an earlier message changed. The request is then sent once more without the thinking they refused, and that thinking stays out of later requests.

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

A change has to show that the model knows what it replaces. The proof is the text itself, not which tool showed it, so output of `bash`, `grep`, a parent chat or a session from before a restart counts as well as `read`:

- `edit` and the `Update` sections of `apply_patch` apply to a file that was not read, or that changed since, when their old text stands in the current file in one place (`replaceAll` takes every place). Only what cannot prove itself needs a current `read`: `hashEdits`, a place matched by its first and last line, and a hunk that fits several places. Errors name the closest current lines.
- `write` and `notebook_edit` carry no old text, so they need a current `read`. A refused call returns the current contents, which counts as that read.
- `Delete` in `apply_patch` needs a current `read`. A move does not.

The hash of a file is tracked up to 20 MiB, even on partial reads. A partial change never makes the rest of the file count as read. A file that the model may not read is never quoted in an error. Delete or move files via `apply_patch` or `bash` (`rm`, `mv`, `git mv`).

`edit` preserves per-line `LF`/`CRLF` endings across unchanged and replaced lines, applying the region's dominant newline to inserted lines within bounded line-diff limits; missing, ambiguous, or overlapping batch spans fail cleanly before touching disk so the model can re-read and fix arguments. File tools record undo/redo checkpoints and `bash` snapshots into shadow Git; `why` documents out-of-workspace intent without expanding permissions.

## Argument Validation and Deterministic Repair

The registry resolves tool names (supporting explicit recovery aliases like `read_file` -> `read` while giving canonical names priority) and validates arguments against Zod schemas. On validation failure, up to three deterministic repair passes run before re-validating:

- unwrapping a single argument object in an array, or wrapping a bare primary string. Multiple objects never collapse into one call. Only non-mutating tools allow truncated JSON recovery at the registry boundary.
- mapping known field aliases and unwrapping Markdown path links. Native tools validate accepted fields before dropping unknown keys, so compact provider schemas cannot erase supported arguments.
- dropping `null` on optional fields and `{}` where an optional array is expected;
- parsing stringified JSON arrays/objects or wrapping scalars into single-element arrays;
- coercing numeric strings and `"true"`/`"false"` only where flagged by schema type errors (`timeoutMs` is always interpreted in milliseconds regardless of magnitude).

The loop records validated calls with canonical names and arguments so page state and external tool activation survive replay. Successful repairs set the diagnostic flag `repaired` without adding any text to the model's tool result. The tool's own notices and errors are preserved. Rejected calls retain their original arguments for correction. Invalid context arguments count toward the same three-step correction limit as other invalid inputs.

Operation-specific rules stay in the runtime schema even when a provider requires a flat object. The registry builds schemas from accepted inputs so defaulted fields remain optional. Shared conversion in `crates/base/src/` exposes the fields of each operation for strict-mode null handling.

## Permissions, Retries, and Cancellation

Permissions, OS sandboxing, hooks, and active skill `allowedTools` enforce at the loop boundary (child subagents intersect permissions with the parent and fail immediately on `ask`).

Automatic retries run only on structured transient failures (`ToolFailure`, transient network codes, or retryable HTTP status codes), never via error-message substring matching: read-only tools retry up to 3 attempts, mutating tools run once by default (up to 2 attempts with an explicit `idempotencyKey`), and permission, validation, timeout, or abort errors never auto-retry. Every call receives an `AbortSignal` and timeout; verify external state before re-running any timed-out mutating tool.

## Output Truncation, Provenance, and Logs

Internal `ToolResult` objects (`ok`, `output`, `error`, `fullOutputPath`, `durationMs`, `provenance`, `data`, notices, trailers) format into readable model messages truncated first by line count and then by byte budget (preserving head + tail generally, or requested start + continuation cursor for `read`). Full redacted outputs stream to `.flecten/sessions/<id>/logs/` (`bash` caps inline collection at 2 MiB while streaming full output to disk).

Outputs from web tools and MCP are wrapped inside fenced `Untrusted data` sections with `Source`, `Source reference`, and `Trust` headers. Outputs from `read`, `grep`, and `bash` reach the model as they are; `prompts/base.md` tells it to treat them as data. Having a `fullOutputPath` never implies the model has read the truncated portion.

## Skills and MCP

`skill` caches loaded `SKILL.md` bodies per file revision and enforces `allowedTools` dynamically. External MCP schemas load on demand via `tool_search` (persisted via typed calls and `contextSummary.activeMcpTools` per chat), using normalized names `mcp_<server>_<tool>` (<= 64 chars, description <= 2,000 chars, input JSON Schema <= 24,000 chars) plus optional `read_resource` and `use_prompt` (outputs capped at 2,000,000 chars). Upstream `outputSchema` mismatches on completed `stdio` calls do not mark an already executed action as failed, whereas `isError` and transport errors propagate as failures.

## Scratch Directory and Remote SSH

`TMPDIR` and `FLECTEN_SCRATCH` point to `.flecten-scratch/<sessionId>/`, shared across foreground `bash`, background `jobs`, and `terminal` PTYs across app restarts (use `FLECTEN_SCRATCH` rather than sandbox `/tmp` when reading scratch files via file tools; scratch moves to trash with its session and is excluded from `glob`, `grep`, and checkpoints).

Remote SSH jobs preflight live `SSH_AUTH_SOCK` and verified per-host `known_hosts` entries (distinguishing `auth_unavailable`, `host_key_unavailable`, and `remote_environment_unavailable`), keeping private keys and `~/.ssh` unmounted and disabling remote agent forwarding.
