# Screens, everyday actions and keyboard shortcuts

## Screens

- **Header switch: Agent, IDE, Atlas.** Agent is chats and their results. IDE is a file explorer, editor tabs, workspace search and replace, source control, the agent's changes as inline diffs, a terminal and a docked chat. Atlas is pages, boards, milestones, roadmap, memory and trash.
- **Sidebar.** New task, Search tasks, project folders with their chats (chats started by another chat sit under it), then Kanban (boards), Code review, Twin, Lines and Flamewake (only where its engine is present). The user menu at the bottom opens Settings.
- **New chat screen.** Pick the project (recent, a selected folder, a folder on another computer, or without a project) and where it works: **Current folder**, or **Its own copy** (a git worktree) with its branch.
- **Task view.** The thread, and a right panel of tabs: Chats (subagents), Changes, Git, Pull request, History, Terminal, and any number of tabs of the project: files, other chats, Atlas pages, terminals. It sits side by side with the conversation (**More**, Conversation and panel side by side), or its tabs stand in the header after Conversation. **+** opens a new tab page that finds a file, chat or page by a few letters. A tab's right click menu keeps a preview, closes it, the others or those to the right, and reopens a closed tab. A chat's Actions menu has **Open beside**.
- **Composer.** Attach files, images and PDFs; type `@` for files, folders, symbols, task items, pull requests, MCP resources or a line; type `/` for commands and skills; microphone for voice; model picker; context meter with Compact now; Send, or Queue and Guide now while a run works.

## How to do common things in the interface

| To | Do |
|---|---|
| Stop a run | **Stop** finishes the current step; press again (**Force stop**) to abort. **Stop Worker** stops only the Worker |
| Change the direction of a running task | Send a new message |
| Try another version of an earlier message | Edit the message; the chat branches and you switch between versions |
| Undo file changes | `/undo`, `/redo`, or `/rewind` to pick a checkpoint |
| Rename, fork, export or delete a chat | The chat's Actions menu in the sidebar |
| Trust or untrust a folder, reorder or remove it | The folder's Project options menu |
| Commit, push, update, open a pull request, switch or create a branch | The Git actions button and the branch menu; **Start Git here** in a folder without git |
| Connect a provider | Settings, Providers |
| Split Talker and Worker or pick their models | Settings, Models |
| Change what the agent may do | Settings, Access, or `/permissions` |
| Turn on phone or browser access | Settings, Remote access, then Pair a device |
| Add another computer | Settings, Computers |
| Collect a diagnostics report | Settings, About, Diagnostics, Copy report |

## Settings pages

| Page | `flecten://settings/...` | Holds |
|---|---|---|
| General | `general` | Send key, messages while working, task recovery, concurrent tasks, interface language, reopening tabs after a restart, voice input |
| Appearance | `appearance` | Interface scale, workspace panels, side by side, progress bar, tag icons, text, summary, code and terminal sizes, chat width |
| Themes | `themes` | Theme, interface style, colours and palettes |
| Remote access | `remote` | Paired devices, pairing, notifications |
| Computers | `computers` | Other computers, by link or SSH |
| Server | `server` | Server connection, shared projects, moving lines |
| Models | `models` | Main model, Talker and Worker, subagents, Twin, small tasks, image understanding and generation |
| Providers | `providers` | Providers, keys, models, web search and AI search |
| Access | `permissions` | Access mode, saved rules, approvals, sandbox, blocked paths, environment variables |
| Schedule | `schedule` | Tasks the agent runs later, with pause, run now and delete |
| Terminal and tools | `tools` | Shell, background commands, output limits, timeouts |
| History and rollback | `history` | File and command snapshots, retention |
| Memory and dictionary | `dictionary` | Public and project dictionary |
| MCP, Hooks, Skills, Modules | `mcp`, `hooks`, `skills`, `modules` | Extensions |
| About | `about` | Version, paths, updates, diagnostics, telemetry |

## Keyboard shortcuts

`Mod` is Cmd on macOS and Ctrl elsewhere.

| Where | Keys |
|---|---|
| Anywhere in Agent | `Mod+B` sidebar, `Mod+N` new task, `Escape` stops the running task while the thread has focus |
| Tabs (Agent) | `Mod+T` or `Mod+P` new tab, `Mod+W` close tab, `Mod+Shift+T` reopen it, `Ctrl+Tab` and `Ctrl+Shift+Tab` next and previous; `Mod`+click or middle click on a chat in the sidebar opens it beside |
| Thread | `Mod+Z` and `Mod+Shift+Z` undo and redo a file change; `Mod+F` search, `F3` or `Mod+G` next match (`Shift` for previous) |
| Terminal | ``Mod+` `` show or hide, ``Mod+Shift+` `` new terminal |
| Lines | `Mod+1` to `Mod+9` open a line, `Alt+Up/Down` previous or next, `Mod+Shift+N` new line |
| IDE | `Mod+P` quick open, `Mod+Shift+P` command palette, `Mod+S` save (`Shift` for all), `Mod+W` close, `Mod+Shift+T` reopen, `Mod+F` find, `Mod+H` replace, `Mod+Shift+F` search the project, `Mod+G` go to line, `Mod+/` comment, `Mod+D` next occurrence, `Alt+Z` word wrap, `Alt+Left/Right` back and forward, `Mod+\` split |
| Settings | `Mod+S` save |
| Modules | `Ctrl+Shift+F12` restores the native interface, again to resume |
