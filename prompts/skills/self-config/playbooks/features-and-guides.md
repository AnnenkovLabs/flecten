# How the features work

## Talker and Worker

With **Separate conversation from execution** on (Settings, Models), Talker answers the user and briefs a Worker that reads, edits and runs commands in its own context. A new message while the Worker runs steers it at the next safe step. Off (new chats only), one agent does both. Final answers can be interactive HTML with tables, buttons and `flecten://` links.

## Led chats and neighbouring chats

The `chats` tool starts, reads, steers and stops other chats of the project, each a full chat on its own model, listed under its leader in the sidebar; Flecten wakes the leader when one finishes, fails or asks. Subagents (`task`) are short pieces inside one step. Agents of chats working side by side, or active within the last hour, can write to each other (`chats_working_nearby`, `message_another_chat`). `who_changed_file` finds which chat changed a file or its lines, when and for what request. Words written by an agent never count as the user's: they grant nothing and teach neither memory nor Twin.

## Tabs beside the chat

A file, a chat, an Atlas page or board, a terminal and Git changes each open as a tab of their own, any number at once: beside the conversation in split view, in the header otherwise. A file tab is the full editor. Closing a terminal tab leaves its shell running. In split view a file clicked in the chat opens as a tab; without it the file viewer has **Open as a tab**.

## Twin

A background agent that follows the work and speaks in the chat as the user when the result misses their taste. It learns from what the user corrected: cases, patterns, rules and hints, each backed by an exact quote, kept in the profile and shared by all projects; switches stay per project. It can import histories of other coding tools, or be taught from an IDE diff. It never grants approvals. Open it with Twin in the sidebar.

## Memory and dictionary

Project memory (`.flecten/memory.json`, `memory` tool) keeps facts shared by the project's chats; preferences and lessons require the user's exact words. The dictionary explains the user's terms to the model: a public one that syncs from the Flecten repository and a project one (Settings, Memory and dictionary, or `dictionary_add`).

## Atlas and Kanban

Notes, plans, specs, milestones, boards and canvases as ordinary files: project space `<project>/.atlas/`, personal space `<profile>/atlas/`. Kanban shows the boards. `[[Page]]` in a prompt attaches a page. When an agent edits a page or canvas of the user, the change waits as a proposal until the user accepts it; on user cards an agent changes only the status.

## Lines

A teammate that keeps following up across projects while the app is closed. Each line has a name, role, projects, models, watches, initiative and a memory page in Atlas; templates are GitHub, Business and Personal. Type `@` in a project chat to send to a line. **Waiting for you** collects approvals and questions, **Why?** explains a proactive message, **Activity** can undo recent actions. A line can work on GitHub through the user's own GitHub App.

## Flamewake

A voice agent on the user's desktop with its own pointer and keyboard that works while the user does. Off by default, opened from the sidebar. It thinks with a provider and model of the profile chosen in its settings (one that accepts images and tools), or with its built-in model and a Fireworks key. It can pass tasks to lines.

## Code review

Choose a target (uncommitted, last commit, unpushed, branch, since last release, commit or range, paths, an agent session, a description, the whole project) and lenses (correctness, security, performance, maintainability, tests, intent, adversarial, accessibility, SEO, contracts, custom). Depth: single, panel or swarm with up to three models. Findings are verified before they are shown.

## Git, pull requests and sandboxes

The Git actions button commits, pushes, updates and opens pull requests; the Pull request tab shows checks, threads and merge (GitHub CLI login). A sandbox is a git worktree on branch `flecten/<id>` with its own ports and checkpoints, used by a chat with **Its own copy**, by led chats or by subagents with `isolation: worktree`. Uncommitted work of the checkout is not carried into it. `.worktreeinclude` lists ignored files to copy, `.flecten/sandbox.json` the setup commands.

## Several computers, remote access, server

- **Computers:** folders and chats of other computers in one window, added by pairing link or over SSH. The agent runs on the computer that has the folder, with its keys and settings.
- **Remote access:** a paired phone or browser uses the same chats. Off by default; routes are the local network, Tailscale or Cloudflare; pairing codes work once for five minutes. Can keep running as a background service.
- **Server:** a Linux server runs Lines and server projects while the computer is off. One person, systemd only.

## Schedules and waiting

A schedule runs a prompt once or by cron while Flecten is open. The user sees them in Settings, Schedule, and can pause, run or delete them. A wake-up (`wake_me_later`) and a monitor (`monitor_command_output`) bring the agent back to the same chat.

## Voice input

Microphone in the composer, up to 90 seconds; the text lands in the draft unsent, `Escape` cancels. Set up in Settings, General: through a provider, or on this computer: **Pick a model**, **Download** next to the recommended one, Save. The recommendation follows the system languages, keyboard layouts, memory and graphics card.

## Undo

File tools record checkpoints and shell commands are snapshotted outside git, so `/undo`, `/redo` and `/rewind` restore both without touching `.git`. Each chat has a scratch folder (`FLECTEN_SCRATCH`) that is left out of search and checkpoints.

## Slash commands

| Command | Does |
|---|---|
| `/new` | Start a new chat |
| `/model [query]` | Pick the model |
| `/compact [topic]` | Compact context |
| `/continue [note]` | Continue an interrupted task |
| `/find [query]` | Search the conversation |
| `/terminal` | Open the terminal |
| `/permissions` | Open Access settings |
| `/undo`, `/redo`, `/rewind` | Undo, redo, browse checkpoints |
| `/export` | Save the chat as Markdown |

## Troubleshooting

| Symptom | Fix |
|---|---|
| `project_locked` when opening a folder | Another Flecten window has it; close that one |
| Auth error after changing a provider address or proxy | Stored keys are bound to the address: enter the key again in Settings, Providers |
| A gateway lists no models | Add them by hand in Settings, Providers |
| Sandbox unavailable on Linux | Install `bubblewrap` |
| Project hooks, MCP or modules do not run | Trust the folder; modules also need **Trust this version** in Settings, Modules |
| Writing `flecten.config.json` or `.env` is denied | The sandbox protects them; the user changes these in Settings or the IDE |
| Local voice fails on the graphics card | Flecten repeats it on the processor by itself; if that is slow, update the driver or pick NVIDIA Parakeet Ultra or Cohere Transcribe 2 Nano, the lightest models |
| A module broke the layout | `Ctrl+Shift+F12`, then turn the module off |
