# Composer slash commands

Type `/` at the start of a single-line draft in Agent or the IDE. Type a name or alias to filter the list. Arrow keys move the selection, Enter runs it and Escape closes the list. The send button resolves complete names only. Arguments follow a space. Each action appears once.

| Shown in Flecten | Also accepted | Result |
| --- | --- | --- |
| `/new` | `/clear`, `/reset`, `/newtask`, `/new-chat`, `/newchat` | Start a chat. Previous chats stay in history. |
| `/model [query]` | `/models`, `/m` | Open the model picker with an optional filter. |
| `/compact [topic]` | `/compress`, `/summarize`, `/summarise`, `/smol` | Compact context with an optional focus. |
| `/continue [clarification]` | | Continue the current task. |
| `/find [query]` | `/search` | Search the current conversation. |
| `/terminal` | `/term`, `/shell`, `/sh` | Open the terminal. No shell command runs. |
| `/permissions` | `/permission`, `/perms`, `/approvals`, `/allowed-tools` | Open Access settings. All rules stay unchanged until edited. |
| `/undo` | | Undo the last file change in this task. |
| `/redo` | | Reapply the undone change. |
| `/rewind` | `/checkpoints`, `/checkpoint`, `/restore`, `/rollback`, `/revert`, `/rewind-conversation` | Browse file checkpoints. Choose a restore action separately. |
| `/export` | `/save`, `/export-md`, `/export-session` | Save the conversation as Markdown. |

Aliases use Flecten's arguments and behavior. For example, `/models sonnet` filters the picker and `/compress tests` focuses compaction on tests. Some tools use `/resume` for a session browser, `/share` for publishing and `/context` for a usage report. These actions are distinct from continuing work, exporting locally and compacting context.

The [command catalog](../ui/src/lib/composer/commands.ts) reserves the displayed names, except that a custom command can replace the built-in `/continue` prompt. A custom command wins over a skill of the same name. Both win over hidden aliases. For example, a project command called `models` keeps its own invocation and `/model` still opens the picker.

## Naming references

This comparison covers overlapping actions in public references checked on 2026-12-16. Names reflect how often the same action appears under that spelling across tools. There is no cross-product usage telemetry. Some tools distinguish starting a session from clearing context, so `/new` is the visible name for a fresh chat.

| Reference | Relevant spellings or differences |
| --- | --- |
| [Claude Code](https://code.claude.com/docs/en/commands) | `clear`, `reset`, `new`, `model`, `compact`, `permissions`, `allowed-tools`, `rewind`, `checkpoint`, `export` |
| [Codex](https://github.com/openai/codex/blob/main/codex-rs/tui/src/slash_command.rs) and [earlier approvals alias](https://github.com/openai/codex/issues/13119) | `new`, `clear`, `model`, `compact`, `permissions`, `approvals`, `export` |
| [Pi](https://github.com/badlogic/pi-mono/blob/main/packages/coding-agent/src/core/slash-commands.ts) | `new`, `model`, `compact`, `export`. The session selector uses `resume`. |
| [Oh My Pi sessions](https://github.com/can1357/oh-my-pi/blob/main/packages/coding-agent/src/slash-commands/builtin-lifecycle.ts) and [model selection](https://github.com/can1357/oh-my-pi/blob/main/packages/coding-agent/src/slash-commands/builtin-modes.ts) | `new`, `compact`, `model`, `models`. Here `clear` keeps the session. |
| [DeepSeek Harness compaction](https://github.com/deepseek-ai/deepseek-harness/blob/master/packages/compaction/command-compact/README.md) and [IM integration](https://github.com/deepseek-ai/deepseek-harness/blob/master/packages/experimental/im-session-commands/src/commands.ts) | `compact` is a composable command. The IM plugin supplies `new` and `clear`. |
| [OpenClaw](https://docs.openclaw.ai/tools/slash-commands) | `new`, `reset`, `model`, `models`, `compact`, `export-session`, `export` |
| [Hermes](https://github.com/NousResearch/hermes-agent/blob/main/hermes_cli/commands.py) | `new`, `clear`, `reset`, `model`, `compress`, `compact`, `undo`, `rewind`, `save` |
| [OpenCode](https://github.com/anomalyco/opencode/blob/dev/packages/tui/src/app.tsx) and [session actions](https://github.com/anomalyco/opencode/blob/dev/packages/tui/src/routes/session/index.tsx) | `new`, `clear`, `models`, `find`, `compact`, `undo`, `redo`, `export` |
| [Factory Droid](https://docs.factory.com/droid-cli/cli-reference) | `new`, `clear`, `model`, `compress`, `rewind-conversation` |
| [Copilot CLI](https://docs.github.com/en/copilot/reference/copilot-cli-reference/cli-command-reference) | `clear`, `new`, `reset`, `model`, `models`, `compact`, `search`, `find`, `permissions`, `undo`, `rewind` |
| [Gemini CLI](https://geminicli.com/docs/reference/commands/) and [Qwen Code](https://qwenlm.github.io/qwen-code-docs/en/users/features/commands/) | Both use `compress`, `model`, `permissions`, `restore` and `rewind`. Qwen adds `summarize` and `rollback`. |
| [Kimi Code](https://www.kimi.com/code/docs/en/kimi-code-cli/reference/slash-commands.html) | `new`, `clear`, `model`, `permission`, `compact`, `find`, `undo`, `export-md`, `export` |
| [Kilo](https://kilo.ai/docs/code-with-ai/platforms/cli) | `new`, `clear`, `models`, `compact`, `summarize`, `undo`, `redo`, `export` |
| [Cline](https://cline.bot/blog/how-to-think-about-context-engineering-in-cline) and [task management](https://docs.cline.bot/core-workflows/task-management) | `newtask`, `smol`, `compact` |
| [Mistral Vibe](https://docs.mistral.ai/vibe/code/cli/commands-shortcuts), [Continue](https://docs.continue.dev/cli/tui-mode) and [goose](https://goose-docs.ai/docs/guides/goose-cli-commands/) | `clear`, `model`, `compact`. Vibe also uses `new` and `rewind`. |
| [Warp](https://docs.warp.dev/agents/local-agents/interacting-with-agents/terminal-and-agent-modes/) and [Ryu](https://docs.ryuhq.com/docs/surfaces/cli/tui-chat) | Both use `new` and `model`. Ryu also recognizes `newchat`. |
| [Cursor CLI reference archived by Arantic](https://docs.arantic.com/cursor/commands) | `new-chat`, `newchat`, `summarize`, `compress`, `shell`, `sh` |
| [Grok](https://docs.grok.com/build/modes-and-commands) | `model`, `m`, `find`, `new`, `clear`, `compact`, `rewind`, `export` |
| [Xi](https://xi-agent.com/docs/commands/) and [term-llm](https://term-llm.com/guides/usage/) | `term` and `shell` open a terminal or interactive shell. |
| [Aider](https://aider.chat/docs/usage/commands.html) and [Open CLI Codex](https://github.com/phiiggfdg/Open-cli-codex/wiki/Slash-Commands) | Both use `model` and `undo`. Open CLI Codex uses `perms`. |
| [Conch](https://conchagent.com/reference/slash-commands/) | `summarise`, `summarize`, `compress`, `compact`, `revert`. Flecten routes ambiguous restore names to the picker. |
| [Nodecode](https://nodecode.ai/docs/slash-commands) | `clear`, `new`, `export`, `undo`, `redo`. Its `evict` drops context and has no equivalent here. |
