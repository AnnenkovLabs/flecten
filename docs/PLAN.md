# Plan mode

A plan is made before the work when there are several reasonable ways and a wrong one would cost real rework, or when the user asks for one. Small clear work is simply done.

The plan is a living Markdown document. The agent writes it as it learns, the user reviews it in the thread, and the approved text is what gets built.

## Tools

All three are common tools of the group `plan`, offered to the Talker and to single chats. None asks a permission.

| Tool | Arguments | What it does |
|---|---|---|
| `plan_start` | `reason` | Turns plan mode on and returns the guide to writing a plan (`prompts/plan-guide.md`), which therefore costs nothing until planning begins |
| `plan_write` | `text`, `title?`, `section?` | Writes the plan and returns its path and headings. Turns plan mode on |
| `plan_submit` | none | Shows the written plan and waits for the review |

Without `section`, `plan_write` replaces the whole plan. With `section`, an exact heading, it replaces that section up to the next heading of the same or a higher level, adds it at the end when there is none, and removes it when `text` is empty.

## Files

Plans are kept in `.flecten/plans/` of the folder the chat works in, written atomically with secrets redacted.

| File | What it is |
|---|---|
| `<chat>.md` | The plan being written; its title is the leading `#` heading |
| `<chat>.reviewed.md` | The version the user last commented on, to mark what changed |
| `<chat>-<time>.md` | An approved plan. It is never rewritten |

The agent reads them with `read` and passes the path to the Worker and subagents.

## Review

The card in the thread is the review. The user selects text to comment on a passage, comments on a section by the button beside its heading, or edits the Markdown source. A plan with four or more sections gets an outline, and a later version offers "Show changes". Comments and edits stay in the window's storage until the plan is answered, so a reload keeps them.

While a plan waits, one row above the composer offers "Request changes" and "Start work", and a message sent from the composer is the user's word on the plan, together with the comments. Stop still stops.

The agent receives each comment with its section and quoted words, the message, and a diff of what the user edited. The edited text is what gets approved.

| Start | What happens |
|---|---|
| Start here | The discussion stays |
| Start with a clean context | The context is compacted with a focus on decisions, reasons, rejected ways, preferences and found files, before the next model step. In a Talker and Worker chat that is the Worker's context; the Talker keeps the conversation |
| Start in a new chat | A new chat gets the whole plan as its first message, on the model picked there. This chat leaves plan mode and is told the work moved |
| Save to Atlas | Copies the plan to `plans/` of the project's Atlas space, or the personal one; the plan keeps waiting |

The phone client shows the same card and row. A plain `question.respond` with the value "Start work" still approves.

`plan_submit` waits on the question gate of `ask`, so notifications and waiting work as they do for a question. The answer carries the review in `plan` (`PlanAnswerSchema` of `shared/plan.ts`). A dismissed plan or a change request leaves plan mode on. A question that was still open when the app stopped is not answered later: plan mode stays on, the file stays, and the agent submits again. Older chats whose `plan_submit` calls carried the text still show it.

## After approval

Every compaction of the chat ends its summary with the path of the approved plan, and its text when that fits 8,000 tokens and a fifth of the working limit (`crates/agent-context/src/carried_plan.rs`). It stops once the todo list written after approval is all closed, or a new plan begins.

## What is refused

While a chat plans, the permission layer refuses every action of kind `write` or `shell`, before any rule, grant or access mode, for the chat, its Worker and its subagents. The Talker may still start and steer the Worker, which explores under the same refusal.

`bash` commands that only read stay allowed. `crates/policy/src/read_only.rs` decides it from the parsed command line: every program on a fixed list, no option that writes or runs another program, no redirect into a file. Anything it cannot be sure of counts as a change, such as arithmetic over a name, a parameter form that can run code, `case` inside a substitution or a continuation that joins two words.

MCP and module tools run while a plan is made only when their server marks them `readOnlyHint`, or a trusted module lists them in `readOnlyTools`. The hint opens nothing outside plan mode.

## State and interface

Plan mode is the last `plan.changed` event of the chat's journal, which also names the approved plan, so both survive restarts and compaction. The session state carries `planning`, and the interface shows a quiet "Planning" mark above the composer with a button that ends it (`plan.set`). While a plan waits, only the plan row is shown.

## Verification

`tests/integration/agent-plan.test.ts` covers section edits, submitting without a plan, comments and user edits, a restart while a plan waits, the clean start and compaction, and the move to a new chat.
