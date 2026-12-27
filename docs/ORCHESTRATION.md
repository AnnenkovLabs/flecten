# Orchestration

An agent can lead other chats of its project. Each led chat is a full Flecten conversation on a model the agent chose for that part of the job. It appears in the sidebar under its leading chat, and the user can open it, read along and write in it.

Subagents and led chats serve different needs. A `task` subagent is a quick piece inside one step: it returns a report and is gone. A led chat keeps its history, can be corrected and continued, runs on any connected model, and stays with the user after the job.

## Model notes

`prompts/models.yaml` is a list written by the makers of Flecten from real use. It says what a model is good at, where it is weak, how to write a task for it and what to check in its result. It holds no benchmarks and no API features. Where several models can do the same work, the entries say which one comes first.

The agent sees the notes of the connected models in the description of the `chats` tool. When a chat finishes, the `check` text of its model arrives together with the result, so the weak side is in view at the moment of judging.

When a model comes out:

1. Add its id to an existing entry if it behaves the same.
2. Otherwise write a new entry with `name`, `models`, `good`, `weak`, `brief` and `check`.

`models` holds plain ids such as `gpt-6.3-astra`. Provider prefixes, separators and version order are matched by the same lookup as model metadata. A model without an entry can still be chosen through `models`. It has no notes until someone writes them, and notes are never carried over to a new version by themselves.

## The `chats` tool

| Operation | What it does |
|---|---|
| `models` | Connected models with their addresses, narrowed by `query` |
| `start` | Opens a chat with `title`, `brief` and `model`, optionally `reasoning` and `sandbox` |
| `list`, `read` | Chats of the project; one chat with its state, questions, last messages and changed files |
| `send` | Writes to a chat: a working one reads it at its next step, an idle one continues |
| `answer` | Answers a question of a led chat |
| `stop` | Stops a led chat |
| `apply` | Brings the work of a sandboxed chat into the project as uncommitted changes |

In a Talker and Worker chat the tool belongs to Talker, which holds the conversation. Led chats run as single agents: their brief is already written, so a second Talker would only retell it.

## Coming back

`start` returns at once and the leading agent ends its turn. Flecten wakes it when a led chat finishes, fails or asks a question. News from several chats is joined into one message. If the leading chat is busy, or all `sessions.maxConcurrent` places are taken, the news waits for the next free moment. Links and undelivered news are kept in `.flecten/chats.json`, so they survive a restart.

Stopping the leading chat stops the chats it started, and nothing wakes it afterwards.

## Limits and rights

- Text written by an agent never counts as the words of the user. It gives no permissions, does not enter memory and does not train Twin.
- Approvals inside a led chat belong to the user.
- A chat started by another chat leads no chats of its own.
- When the leading chat works in a [sandbox](SANDBOXES.md), its chats get sandboxes cut from its branch.
- The tool is absent in headless runs and in Lines, which has its own [tasks](LINES.md).

## Chats that work side by side

Leading is one relation between chats. The other is equality: several chats work on the same project at once, nobody leads and nobody reports, and their agents keep out of each other's way.

| Tool | What it does |
|---|---|
| `chats_working_nearby` | Chats that work now or were active within the last hour, with what each is on and which files it changed |
| `message_another_chat` | Writes to one of them: a working chat reads it at its next step, an idle one wakes |
| `who_changed_file` | Which chat changed a file or some of its lines, from the checkpoints |

When the user sends a message while other chats are working, a short note travels with it as attached context: who works alongside, on what, and which files they changed. It is not part of the system prompt, so the prompt cache holds, and it is not repeated while it would say the same.

A message from a colleague is shown in the receiving chat as coming from that chat, with a link. It is information, never the words of the user: it gives no permissions, does not enter memory, does not train Twin and approves nothing. A chat whose user pressed Stop is not woken. When the run of the receiving chat ends without success while such a message still waits in its queue, the sender is told once: a working sender reads the notice at its next step, an idle one wakes. The receiving chat is not restarted, and a stopped sender is not woken. After 6 messages between the same two chats without a new message of the user in either, `message_another_chat` refuses; the count starts over when the app restarts.

`who_changed_file` knows what checkpoints record: file edits and what shell commands changed. A command's record holds everything that changed while it ran, so when another chat wrote the same file in that time, the attribution is marked uncertain. Changes made outside Flecten, and changes older than the kept checkpoints, are named as such.

