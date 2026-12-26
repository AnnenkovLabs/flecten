# Schedule

The agent can plan work and come back to it: "check the deploy in 20 minutes", "every weekday at nine go through new issues", "tell me when the build breaks". The code is in `crates/orchestration/`, the tools in `crates/agent-tools/src/schedule.rs` and `monitor.rs`.

## Entries

`.flecten/schedules.json` holds them, written atomically and checked against `shared/schedule.ts`. An invalid file is renamed aside and the list starts empty.

An entry has either a five-field cron expression in local time or one moment. It targets the chat that created it or a new chat for every run, and may name a model. A wake-up (`wake_me_later`) is a one-time entry of its chat; a new one replaces the waiting one.

## Runs

A woken run is internal: it is not the user's words, grants no permissions, enters no memory and trains no Twin. The prompt header is `prompts/schedule-wake.md`.

- Only in a trusted project, and only while Flecten is open. A background project keeps its runtime while entries are planned.
- A busy chat gets everything waiting for it, joined, at the next free moment.
- An entry missed while Flecten was closed runs once on the next start if it is less than seven days late, and says how late. Older ones are not run: a repeating entry moves on, a one-time entry stays switched off.
- A one-time entry is removed after it ran. Three failures in a row pause an entry and say why.
- Stopping a woken run cancels the wake-up and the monitors of that chat. Deleting a chat removes its entries.
- Daylight saving: a time that does not exist that day runs at the next one, and a repeated hour runs once.

## Monitors and background commands

`monitor_command_output` runs a command as a background job; each line on standard output is an event that wakes the chat. Lines within two seconds are joined. More than 100 lines in a minute, or 20 reports in ten minutes, stops the monitor and says so. A background `bash` command that exits while its chat is idle wakes it too.

Monitors and pending job news live in memory and do not survive a restart.

## Interface

Settings, Schedule lists every entry with a switch, run now and delete. A chat waiting for a wake-up shows it above the composer with a way to cancel.
