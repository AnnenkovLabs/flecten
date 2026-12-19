# Difficulty

Choose a mode in the composer or pass its ID to the CLI with `--difficulty`. New chats start in Standard. The mode belongs to the chat and is independent of the model and reasoning level. It changes the instructions for the task. Permissions and configured budgets still apply.

| Mode | CLI ID | What the agent is asked to do |
| --- | --- | --- |
| Standard | `standard` | Follow the usual instructions. |
| Cardinal | `cardinal` | Investigate the cause of a recurring issue and fix it at its source. |
| Flash | `flash` | Take the shortest reliable path and stop when the evidence is sufficient. |
| UX Overthink | `ux-overthink` | Consider how people will use the result and track interaction details in the task list. |
| Persistent | `persistent` | Continue useful work independently and submit the result for a second opinion. |
| Crash Test | `crash-test` | Try failure scenarios on local copies and test data, fix defects and report what was tested. |

The original message is stored verbatim. The first run after a change receives a separate instruction alongside the task. The history restores the choice when reopening a chat or switching branches. Compaction restates the mode. Changing back to Standard cancels the previous instructions. Worker receives the full instructions and Talker receives a shorter handoff. Subagents inherit only Flash.

## Persistent review

With [Twin](TWIN.md) enabled, Twin receives the mode and checks the result in the background. A correction can start another run. The chat does not start a second reviewer for the same result.

Otherwise a read-only subagent gets the request, report, changed file list and command evidence. It can inspect files and diagnostics. It cannot run shell commands or edit the project. An objection goes back to the author. A new tool result allows another review. Repeating the same result or editing the checklist alone does not. If no new evidence appears, the report includes the unresolved objection. A failed review is reported separately.

Each review can use additional model tokens. Stop and configured limits apply. A [Sprint target](TALKER-WORKER.md) can pass while work continues. A standard time limit stops the run.

## Verification

The automated tests check mode delivery, history, review decisions and budget handling with scripted providers. Results and token use on live models depend on the model and task.
