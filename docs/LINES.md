# Lines

Lines is a teammate that can follow up across projects while the app is closed. Each line has one continuing conversation. Give a line a name, a role in your own words and, optionally, a list of project paths. The first line is called Lines. The daemon starts its home at `<profile>/lines` by default.

## People and projects

The order in `lines.json` determines which line gets an unassigned event. A line with a null project list can work in every project. A restricted line sees only its projects in the task tools. Two lines can see the same project's tasks. A delegated task belongs to the line that started it until a hand-off transfers ownership. Only its current owner can control it. Task events and incidents about that task go to its owner. Other incidents go to the first line that covers the project and has incidents enabled.

Each line owns its threads, tasks, watches, journal, digest, checkpoints and proposals. They live in `<profile>/lines/<id>/`. Deleting a line stops its work and removes its runtime files and session. Its Atlas pages survive. Tasks that could not be stopped, because their computer cannot be reached, are named after the removal, since they may still run. Keep at least one line. A line whose files cannot be read is switched off and reported, and the other lines run.

The profile shares the activity log, daily rhythm, presence, quiet hours, digest timing, pause switch and plugin processes. A line's picture shows, in priority order, answering or thinking, waiting for the person, working, blocked and idle.

## On a server

Lines can run on a [server](SERVER.md). The server resolves a project by its location: its own clones directly, a computer's shared projects through the link. `tasks` `projects` lists both, with the computer name and whether it is online. A task for an offline computer is stored with the state `queued`, the reason "Waiting for <computer> to come online" and the same note in its thread; it starts when the computer reconnects, in the order of creation, and `stop` removes it. A queued task that cannot start wakes its line as a failed task. Plugins, watches, scouts, the digest and GitHub run only on the server.

A turn that the line started by itself stays written in the journal until it has ended. After a model error it is tried again in 5, 20 and 80 minutes, and after a restart at once, three tries in all. A task that a restart cut off is reported to its line as interrupted. The same covers reminders and the introduction.

After a restart the inbox is rebuilt from the tasks that are waiting for an approval or an answer, from the live state of their sessions.  Tasks whose computer is offline at that moment are left out.

## Conversations and tasks

The **Lines** button beside Kanban, Code review and Twin in the sidebar opens Lines on the last open line and shows a count when the inbox has something waiting. Inside Lines the sidebar lists the inbox and the lines instead of projects; press the button again or open another tool to leave. A line has one view, its chat, and a settings sheet. The chat looks like a messenger: the line's picture and name float at the top, your messages sit on the right in the Lines accent, the line's on the left, and a short stamp appears only after a day change or a pause of about an hour. A message the line started has a small caption with its source. Like, dislike, **Why?** and the reminder clock appear beside a bubble on hover or focus and in a long press menu on touch; a like or dislike shows as a badge on the bubble corner. Three pulsing dots show that the line is thinking. Models are chosen in the line's settings, not in the chat. **Work** in the settings lists running tasks and open threads in one list, with what waits on you first, then the line's watches. Finished threads stay behind **Show finished**. The settings also open its Activity (the journal) and its memory page in Atlas.

The voice uses session `line_<id>` and the line's model, defaulting to the Talker. A new conversation starts with an internal introduction unless the person has written first. New messages steer an active run. A message that misses the run, or the answer to a question, starts a turn of its own in which the line speaks as usual. A question in a turn that the line started does not hold the turn, so the next events are handled while it waits. The journal keeps the original words and the device, channel and text or voice origin. After the time note the model sees where the person sent the message, so it can keep a phone reply short or respond naturally to a voice note. Missing origin means desktop text.

Assistant prose is private. Clients render the text of a `say` call only when its result says `delivered`. A call with `done` ends the run. The voice can ask questions, read files and the web, use Atlas and module tools, propose skills, manage threads and watches, and delegate. A proposed skill stays in the line's proposals folder until the person approves moving it to `~/.flecten/skills` or discards it.

Project work runs as a regular task through the daemon, in a new sandbox by default. The project keeps its permissions, questions and approvals. A line can forward selected messages verbatim, inspect progress, steer or stop work, answer questions and apply sandbox changes. A line answers an approval of a task it started with allow once or deny, never a session or permanent grant, and never one of a task it did not start. It answers a routine approval, for example a path outside the project, in any turn and the person sees it afterwards as an action in the journal. A critical approval is only the person's: the runtime checks the live approval when the line tries to answer, and refuses unless the person started the turn. An approval is critical when the permission engine requires a human (`humanOnly`, including checkpoint rules), when it carries a destructive risk that no checkpoint or sandbox can undo, when the access mode of the computer that runs the task is not `agent` or `full`, or when any of this is unknown. A critical approval reaches the inbox and the phone at once. A routine one reaches them only if the line is paused, fails or ends its turn without answering. Allow and Deny in the inbox are the person's own answers. A line and its tasks may work in any folder of the computer, except a fixed list of critical places per system that stays closed or read only whatever anyone approves (see [SECURITY.md](SECURITY.md)). The configured fallback model gets one attempt after the normal provider retries fail.

## Reactions, and Flecten itself

A line can put one emoji on the person's message with `react`. It is saved on the message's journal entry, shows as a round badge on the bubble's corner on every device, and raises no notification and no unread count. With `done: true` it ends the turn like `say`. It is not available in a background turn. An empty emoji takes the reaction back.

A line may read Flecten's own source with `read`, `grep` and `glob`, also in a watch scout. The environment of its prompt names the folder and the version. In development it is the repository; an install carries `ui/src`, `src`, `shared`, `shell`, `prompts`, `docs`, `design.md` and Flamewake's sources, without tests, images or dependencies, as `source/` in the application resources and the server package.

With **Lines sees what you do in Flecten** on, the UI reports every activation of a control: the screen and nearest labelled area, the role and accessible name, the new state of a switch or choice, whether it was disabled, plus screens, projects and chats opened, runs started, stopped or failed and errors shown. It never reports typing, keys in text fields, content of messages, files, the terminal or the IDE, selections, password fields or anything in a browser preview. Names are cut at 80 characters. The runtime keeps the last 200 per device in memory. A message of the person carries at most the last 15 since their previous one, under `What they did in Flecten just before`, fixed on the journal entry. Actions never wake a line, except an error shown to the person: it goes through the gate to the line of that project, or the first line, once an hour per error text, and not when the line's own task raised it.

## Memory

Each personal Atlas folder `lines/<id>/` starts with `persona.md`, `profile.md`, `memory.md` and `what-lands.md`. Creation preserves existing pages. The system prompt combines the shared instructions, identity and other lines, the four page bodies and the environment. That prefix stays fixed until compaction. Changes arrive in the next input with their path, author and current contents. Identity, scope and membership changes notify all lines. History uses the conversation page archive.

Feedback records a like or dislike in the journal and adds a dated excerpt and optional reason to the line's What lands page. Changing the answer replaces its previous entry.

## Threads and events

A thread records the source, what remains open, who moves next, blockers and optional local deadlines. Message and speech quotes must match the conversation verbatim. Dependencies must exist and remain acyclic. The minute timer wakes the voice once for each overdue value while Lines owes the next step. A separate check time fires once. Speaking about a thread clears its check and releases the line's obligation. Closed threads move to the archive after seven days.

Task completion, failure, approvals, questions, incidents, watch reports and plugin events enter the journal. Messages for a plugin wait while its process restarts. When the process of a project workspace dies, its approvals and questions leave the inbox. The daemon looks for unresolved Worker incidents after 90 seconds, running tasks silent for ten minutes without a pending question or approval, exhausted runtime restarts and provider failures. It limits each incident kind per session to once in ten minutes.

The line discards duplicate event keys for 24 hours. An open thread or a reconciliation report wakes the voice directly. Otherwise a small model sees the event, open threads and What lands. It has 30 seconds to return a decision and reason. A gate that fails or runs out of time wakes the line and journals "gate failed": the line can still stay silent, while a skipped event would be lost for a day to its duplicate key. The cause goes to the diagnostics log with secrets redacted. The gate uses the line's wake check model, then the small tasks model, then the Talker. Wakes queue behind the current turn. The journal records the outcome and background cost. The state snapshot shows the newest 200 entries per line.

## Activity and delivery

Activity comes from messages, desktop presence and visible remote clients. The local log keeps at most one observation per device every five minutes for 56 days. At startup and daily, Lines finds the longest quiet interval in each of the last 28 completed noon-to-noon days with activity. Weekday medians give double weight to the latest 14 days. The median absolute deviation estimates the spread. Learning needs seven active days. A median spread above 90 minutes disables predictions for deciding rest.

Activity in the last ten minutes means active. Six hours of inactivity means away. With a regular rhythm, 30 minutes idle during the usual rest interval widened by its spread also means away. Otherwise the person is around. Fixed quiet hours override delivery timing.

Replies to person-started runs always appear in the conversation. For proactive speech, the runtime checks pause, initiative and rest in that order. An introduction, a digest or a follow-up on work the person requested can speak with initiative off. Requested work can deliver in chat during rest.

Held text goes into the digest queue and leaves it only when a digest was told. On return, messages held for absence appear individually before the digest unless already covered. Proactive messages delivered in chat during rest wait for a single summary push on return. An active desktop needs no extra notification. Other devices can receive a Web Push preview of up to 200 plain text characters for proactive messages. An approval that waits for you arrives as an approval notification in the device's language and opens the line.

## Watches and scheduled work

A watch runs at an interval, on selected weekdays at a local time or on a plugin event. Only the person can set a login shell check. Exit zero passes the last 4,000 characters of output to the scout. Failure or timeout skips the run. Watches can wait through rest. A daily watch that the computer slept through runs once when it is back, within a week. A run that a restart cut off runs again. Two empty runs double an interval and three quadruple it. Reports reset the interval. After 14 days without news the watch pauses and leaves a digest item.

Each scout gets a fresh hidden session. It stops after ten minutes without a session event, and after two hours at the latest; a shell check has ten minutes of its own. It can read files, the web, Atlas and task status, keep dated checkpoints in its own folder and report once. Its context includes the watch, previous checkpoint, open threads, memory index and up to 40 quoted messages from two hours. Silence ends the run without waking the voice. Checkpoints expire after 14 days.

- A digest runs on the first activity after at least four hours away, or at the configured local time. Each line needs held items or a deadline in the coming seven days.
- At 15:00 the gate considers threads untouched for three days, oldest first. This waits through rest.
- At 03:30 a private reconciliation scout reviews up to 300 messages from 24 hours, even during rest. Its report is a peer wake. A reconciliation that a restart cut off runs again the same day.
- A run more than ten minutes late receives the scheduled and actual times.

The journal is append-only. Each save appends the rows that are new or changed, the last row of an id wins on load, and superseded rows or a line cut off by a crash are compacted at startup. The other Lines state files are written only when their content changes.

## Settings and privacy

The profile's `lines` settings control enablement, quiet hours, digest time, and whether lines see what you do in Flecten. Each line has its own model choices, initiative, project list, incident switch and channels. Nothing caps a line's spending, turns, steps or tasks; the cost of background runs stays in the journal for information. Pause stops running delegated tasks and watches, globally or per line. Resume restores watches stopped by pause.

[Trusted daemon modules](MODULES.md#lines-channels-and-events) can submit messages as the person. Only enable code you trust with that authority. A plugin receives its channel's outgoing plain text and Markdown. It runs as local code with the account's access. Unassigned channels and events without a watch go to the first line. A plugin event with a listening watch starts its scout. Private assistant prose is excluded from channel deliveries.

## Inbox

Open **Waiting for you** at the top of the line list in the sidebar. The inbox groups pending task approvals and questions, conversation questions and open threads waiting on you by line. Allow grants permission once. Deny refuses the request. Answer questions with the available choices or your own text when allowed. To finish or drop a thread, press Done or Drop. A reason is optional. Open takes you to the original conversation or thread.

## Send to a line

In a project chat, type `@` and choose one line. The message goes to that line with the project, session, chat title, selected message text and the images and files in the prompt. The project chat shows a link to the line and starts no run. You can also send selected message or terminal text, a diff or part of it, an Atlas selection or a whole page with a note. Attachments are limited to 20,000 characters in total. The journal keeps the original message and attachments separately. The model sees each attachment in a fenced section after the message. Screenshots stay in the text as `Image 1` chips, and a task that starts from your message on this computer gets the same images.

## Why a line spoke

Choose **Why?** beside a proactive message to see the source, the first 300 characters of the event, the gate decision when checked, the outcome and the cost. Open in Activity shows the line's activity at the corresponding entry.

## Undo

Open **Activity** in the line's settings and filter by **Actions**. Undo works once within seven days for thread edits and closures, watch changes and applied sandbox patches. It restores the previous record or removes a newly created one. A patch is reversed only if Git can apply it cleanly. The line receives a note about the reversal on its next input.

## Reminders

The clock beside a line's message schedules a reminder in the line's `snoozes.json`. Choose an hour from now, a specific time, the first activity after four hours away or the next desktop activity. Recent desktop use within ten minutes qualifies immediately. The line rechecks the message in an internal run without a gate or initiative requirement. Pausing the line defers the reminder.

## Templates

New line offers a blank setup and three templates from `prompts/lines/templates/`: GitHub, Business and Personal. Edit the suggested name, picture and role before creating the line. Its watches start with the selected project names or all projects before the first conversation. A daily watch scheduled at `rest_end` uses the usual end of rest for that weekday, recalculated from the rhythm, with 09:00 as the fallback.

## Hand-off

A line can hand a thread to a different line covering all its task projects. The receiving line gets the thread, source, quote, notes and task records. Future task events follow the new owner. Both journals record the hand-off. The recipient wakes with the note and up to ten related messages and sees the sender on the thread.

## GitHub

A line can work on GitHub through one personal GitHub App that only you own. **Connect GitHub** in a line's settings opens a page on `127.0.0.1` that sends GitHub the App manifest (name `Flecten <suffix>`, private, no webhook unless Lines runs on a server). GitHub redirects back with a code, Flecten exchanges it for the App's id, private key and webhook secret, stores the key and secret in the profile secrets and sends you to the App's install page. Install it on the repositories you want. **Disconnect GitHub** forgets the App here and shows the link to delete it on GitHub. The App has read and write access to contents (for `push` and `open_pr`), pull requests, issues and checks, read access to Actions and metadata.

A repository belongs to the first line, in your order, that has GitHub on and a project whose `origin` is that repository (a line with no project list has them all). Repositories no line owns are ignored. Settings show the owning line and project per repository.

**What reaches a line.** Without a server Flecten polls every owned repository every 60 seconds with conditional requests: a 304 costs nothing, and 403 or 429 slows polling to five minutes or the `retry-after` time. On a server, GitHub sends webhooks to `/api/github/webhook` and polling only catches up every 15 minutes. A delivery or event is handled once, by its id, and the bot's own comments, checks and pushes are ignored, so a line cannot answer itself.

- A comment or issue body that mentions `@<app slug>`, in any letter case. The author's repository permission decides the trust: your own login is `principal`, `write`, `maintain` or `admin` is `relay`, everyone else is journaled as skipped ("No write access") and the model is never asked. The wake carries the comment verbatim in a quoted block, the title, author, state and labels, and for a pull request the branches, whether it comes from a fork and the changed files. A thread keeps the conversation.
- The label `flecten` (created in each owned repository on first poll) on an issue by a user with write access starts the issue prompt: plan, task in a sandbox, draft pull request. Removing the label stops the line's tasks for that thread.
- A failing check on your pull request (with the last 60 lines of an Actions job log), a pull request of yours that no longer merges cleanly, and a pull request of yours opened with an empty description. Merge conflicts and checks go through the gate.
- New issues, when "Triage new issues" is on for the repository. "Comment and label on GitHub" lets the line ask the author for details and set labels; without it the line only tells you.

**The `github` tool** works only in repositories the line owns. It reads threads, diffs, checks, logs, open pull requests with their checks, workflow runs, security alerts (never a secret itself), releases, branch rules, community files, labels and files; a watch gets only this reading half. It reviews the commit it read, even if more was pushed since, reruns failed jobs, marks drafts ready, updates a branch, asks for reviews, opens, edits, closes and reopens issues, and drafts releases. Merging (several pull requests on one card), publishing a release, dismissing an alert and approving a pull request that is not yours always show your approval card. `reply` keeps one comment per issue or pull request, edits it on every later reply and ends it with `<sub>Flecten · <line name></sub>`, and `check` writes a check run named `Flecten: <name>`; both are allowed in a turn that began on that issue or pull request or in Flecten, otherwise they answer "Ask the person first.". `describe` and `labels` (existing labels only) and `push` and `open_pr` need your approval card, except when the turn traces back to you: started in Flecten, by your own GitHub login, by a label you applied, by your own pull request, or, for `labels` on a triaged issue, by public triage. `push` never goes to the default branch, never forces, and only to a branch with an open pull request of the same repository (not a fork). `open_pr` pushes a new branch `flecten/<line id>/<slug>` and opens a draft pull request. Commits are made by Flecten, not by the model: from the finished sandbox's files, in a temporary repository that reads the sandbox's objects, authored by the App's bot, so your checkout, branches, index and hooks are never touched. A sandbox cut from an older commit than the branch tip is merged onto the tip and refused on conflict.

**GitHub lines.** A line with GitHub on, or made from the GitHub template, has `prompts/lines/github-standards.md` and the bundled rules for code work (`prompts/lines/github/dopamine-engineering.md`) after its system prompt, and every task it delegates carries those rules. Dependency bots never wake it one pull request at a time: failed update checks are gathered until all have finished and arrive in one wake with new critical or high Dependabot alerts.

**Errors.** When GitHub cannot be checked, for example after access was revoked, Lines settings shows the reason until a check succeeds.

**Permissions.** The App asks for read and write on contents, pull requests, issues, checks, actions, workflows, Dependabot alerts, code scanning alerts and secret scanning alerts, and read on metadata. An App made before this asks for less; Lines settings then lists what is missing with a button to the GitHub page that grants it.

**Merge conflicts.** When a pull request of yours from a branch of the same repository (not a fork) stops merging, the runtime merges the base into the head in a temporary repository. A merge without textual conflicts is pushed as a plain merge commit and no task starts. Otherwise the merge, conflict markers included, becomes the starting commit of a task's sandbox with the conflicting files in its brief; the task only edits files and runs the project's checks. `push` of that sandbox needs no approval card when every conflict was a line conflict. If a file clashed in a way markers cannot show (deleted on one side and changed on the other, added on both sides, a rename, mode, link or submodule change, a binary file), the brief says so, the task decides it, and `push` shows the normal approval card naming those files in plain words. The runtime merges the base into the branch again from their current tips, applies the sandbox's resolution on top, refuses while a file that held markers still has the exact marker lines, and pushes a merge commit with two parents (head, base) as a fast-forward. It never forces and never touches your checkout. When the two sides want genuinely different behaviour, the line asks you before it pushes, and afterwards tells you in one message what clashed and how it was settled. Needs git 2.38 or newer.

**Progress in the comment.** While a task the line delegated for a thread runs, the line's comment ends with a block built from the task's own progress snapshots (see [PROGRESS.md](PROGRESS.md)): title and line name, a 20-cell bar and percent, the current step and an estimate. It is edited when the percent moves by 5 points or the step or state changes, at most every 20 seconds, and once when the task settles. After the line posts its result the block moves into a collapsed `Progress` section.

**Fix in Flecten.** Every `reply` on a pull request and every triage reply ends with a `Fix in Flecten` link to `https://annenkovlabs.github.io/flecten/open/` (the static page `site/open/index.html`; GitHub Pages must be switched on for the `site/` folder). The page turns its fragment into `flecten://line/<line id>?repo=<owner/name>&number=<n>&comment=<id>`, which opens that line's chat with the composer ready; nothing is sent until you press Send.

**Atlas cards.** A card may carry `pullRequest`. A line that opens a pull request from a task whose session is a card's session links it; you can link one in the card inspector. Linked open pull requests are polled: a merge moves the card to the board's first `done` column and adds "Merged in <url> on <date>.", a close without merge adds "Closed without merging on <date>.".
