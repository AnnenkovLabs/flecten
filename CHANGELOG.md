# Changelog

## 0.3.1

December 27, 2026 · Beta

This version is mostly repairs. More than 500 problems are fixed, and what you reported here and in Telegram came first.

### New

- **The agent watches video and listens to audio.** An attached MP4 used to reach the model as "Binary file", `read` refused to open it, and the agent had to cut frames out by hand. The new `media_read` tool gives it the exact frames and sound it asks for, natively over the OpenAI Responses API. A model that cannot hear is told so and finds another way. Needs FFmpeg.
- **The Flexure theme is finished.** Only the Agent section followed the theme, spacing was off all over, buttons slid under the header, and the message box in Lines was completely broken. Now one sidebar and one look cover the IDE, Atlas and Lines too, and old chats fold away into `Settled` at the bottom.
- **A `Dark` palette with the colours of T3 Code.** It works in every theme. Light palettes are repaired along the way: the code editor stayed dark with nearly invisible text, hover fills could not be seen, and the GPT and Grok logos were white on white.
- **Mermaid diagrams look hand-drawn, like in Excalidraw.** Same font, hatching and colours, in light and dark palettes.

### Fixed

- **An approved command no longer times out at once.** In `batch_exec`, the clock kept running while the permission prompt was open, so if you answered late, the approved call stopped immediately. Now the time counts only while the work runs.
- **"The file must be read in this session" no longer gets in the way.** The read-before-edit rule worked badly: it refused edits to files the agent had just seen through `bash` or `grep`. An edit now goes through when the text it replaces is found in exactly one place, and a refused `write` returns the current file at once.
- **Pasting into the terminal works.** Neither `Ctrl+V` nor the right-click menu pasted anything. Escape sequences are now also stripped from the pasted text, so a copied snippet cannot run by itself.
- **The chat no longer jerks when the agent calls a tool.** The screen could twitch for up to three seconds, for example during a file search. New rows now glide in and the view stays in place.
- **Dropped pictures show up.** A photo dragged in from Telegram was attached, but nothing on screen said so, and one tester added the same photo ten times. You can now drop files anywhere in the chat, you see where they will land, and a thumbnail appears right away. A file dropped twice is highlighted, not added again.
- **Providers no longer appear or disappear on their own.** A fresh install listed eleven providers nobody had added, and commands run by the agent inherited internal variables of Flecten and could overwrite your settings. The list now starts empty, with a clear screen for connecting a model.
- **Flamewake waits until it is set up.** Turning it on was saved before you had picked a model, so a setup you closed came back with every launch, and when its window could not be drawn, only the log knew. It now starts with Flecten only once it has a model, and the app says so when it cannot draw. ([#31](https://github.com/AnnenkovLabs/flecten/issues/31))
- **Requests from MCP servers are visible again.** If you were in the browser or terminal tab, the card stayed hidden inside the chat, and the call silently gave up after ten minutes. The card now opens over the window when the chat is not on screen.
- **Someone else's project can no longer run code when you open it.** Git settings, a prepared `.flecten` folder or a replaced TypeScript server inside a project could start a program before you had decided to trust the folder. Nothing of the project starts now until you do.
- **Agent commands no longer see your passwords.** In the Linux sandbox a command could read your GitHub sign-in, GPG keys, nested `.env` files and Flecten's own keys, and reach Docker and system services. All of that is closed, and `docker`, `gh` and `git push` ask once per folder.
- **Unsaved work survives.** Edits in the editor were lost when you clicked a notification or a chat link, and a screenshot in a draft was gone after a restart. Both now stay, and unsaved edits come back even after a crash.

<details>
<summary>More fixes (373)</summary>

#### Chat

- The warning about switching models now says that the cache is reset and the next message costs more, instead of "the new model will read the whole chat again".
- A message that could not be sent returns to the input with its attachments.
- A queued message waits while you edit it, instead of leaving with the old text.
- A half-typed answer to the agent's question survives a switch to another chat.
- A file that is still uploading no longer lands in the draft of the next chat.
- An answer cut off by an error or a forced stop stays in the chat after a restart.
- A chat with more than a hundred pictures keeps working: the oldest ones are left out of the request.
- Long answers slow the window down less while they are being written.
- `Copy response` also copies the summary card.
- Markdown is shown correctly: two single `~` no longer strike text through, `<br>` works in tables, bold text works next to Chinese and Japanese characters, and signs in formulas are kept.
- Arabic and Hebrew are written from right to left.
- Pictures from the project show up in answers, mail and phone links open, and a link's tooltip shows its real address.
- You can copy a code block while it is still growing, and an unfinished diagram no longer flashes an error.
- Text after a summary card no longer disappears, and tabs inside a card keep their state when you scroll away.
- Links to other applications, such as `vscode://`, now show their address after the label so you can copy it.
- A bare link followed by Chinese or Japanese punctuation no longer swallows the text after it.
- A summary card without any ordinary text no longer stays an empty placeholder.
- Mentioning a `<summary>` tag inside a sentence no longer turns the rest of the answer into a card.
- Footnotes are shown as written, and `[^1]` no longer turns into a wrong link.
- An answer that the Markdown parser cannot handle, such as extremely deep quoting, is shown as plain text instead of breaking the chat.

#### Agent and subagents

- An agent no longer gets "not changed since the last read" for a file that only another agent had read.
- A read sent right after an edit in the same reply returns the new content.
- Two agents editing one file no longer erase each other's changes.
- When a background subagent finishes, the main agent wakes up and continues.
- A chat you stopped is not started again by the agent that leads it, and a failed chat is no longer shown as finished.
- The number of subagents and of attempts to repair a pull request is limited, so they cannot spend without end.
- After compaction the agent gets the instructions of subfolders and active skills again.
- `write` through a symbolic link changes the file behind it and keeps the link.
- `grep` finds line ends in files with Windows line breaks, and both `grep` and `glob` say when a search was cut short.
- One broken role file turns off only that role, not the whole project.
- A led chat that answered but left a server running now reports to the leading agent after five minutes, instead of staying busy forever.
- The leading agent and neighbouring chats now see files changed by another chat's subagents.
- A subagent that once called a tool outside its role no longer has its finished report turned into a failure.
- When a chat fails before reading a message from another chat, the sender is now told.
- Rust definitions with `pub(crate)` or `pub(super)`, `pub const`, `const fn` and TypeScript `export enum` are recognised in code outlines and search ranking.
- After a large `read` result is shortened to fit, reading the file again returns its text instead of "unchanged since earlier read".
- `grep` with look-around or backreferences now names the files over 1 MB it did not search, instead of skipping them silently.
- Outside a Git repository, a `.gitignore` in a parent folder no longer hides your files from search.
- When `grep` output is capped part way, it now says that `offset` does not continue the same results.
- Compaction no longer brings back whole files of which the agent had only seen `grep` matches.
- Full output of one tool call is no longer overwritten when a provider repeats the call ID.

#### Models and providers

- Finished answers from servers that never send `[DONE]` are no longer requested a second time.
- A model that thinks for more than a minute is no longer cut off and asked again.
- Switching providers in the middle of a chat no longer breaks it with rejected reasoning signatures.
- Gemini 3 as a fallback, Groq, Cerebras, Mistral and Azure deployments with your own names accept the chat history.
- Flecten uses the context size that Ollama or LM Studio really started the model with, and an overflow in llama.cpp compacts the chat.
- `<think>` tags of local models can be moved into the reasoning with `compat.thinkTags`.
- Costs include the higher price of long requests and of the one-hour cache.
- Gemini and Anthropic lists show up to a thousand models, and one duplicate no longer discards a whole list.
- ChatGPT sign-in goes through the proxy of the provider, and a failed early renewal no longer drops an account that is still valid.
- An API key in a custom header is not passed on when a server redirects to another host.
- An empty assistant reply is no longer sent in `Chat Completions` requests, where some providers rejected the chat on every following message.
- Unfamiliar pieces in a `Chat Completions` stream, such as extra cost frames or parts without text, are skipped instead of failing the whole answer.
- Switching to Claude after tool calls from a model with ids like `functions.read:0` no longer gets the request rejected.
- A tool call that arrives without an `id` from a compatible server now runs, instead of ending the turn with an error.
- After a `401`, the token from `auth.command` is fetched again for the next request, instead of being reused until the refresh interval ends.
- A Gemini answer stopped with `OTHER`, `LANGUAGE` or an unknown reason is now shown as an error, not as a finished answer.

#### Security

- Passwords inside database addresses and more kinds of keys are masked, while ordinary text after `token` or `password` is no longer cut out.
- `.env` files and keys that Git does not track are no longer sent to the review model.
- `web_fetch` refuses more kinds of addresses that lead into your local network.
- The three open CodeQL alerts in our own code are fixed: how random keys are made, how network interfaces are listed, and how logo names are decoded.
- Ordinary words and paths from your settings are no longer treated as secrets and masked.

#### Sandbox and commands

- `npm install`, `cargo build` with a new dependency and other package managers work in the sandbox: their caches were read-only.
- `nvidia-smi` and programs that compute on the graphics card see it.
- Large builds are no longer killed by a limit of 64 processes: it is 512 now.
- `pkill` from an agent can no longer close your programs or Flecten itself, and `pkill -f` no longer kills its own shell.
- Whatever your login profile prints no longer ends up in the result of every command.
- The full output of a background job is kept, not only the last megabyte.
- Commands find `bash` on systems without `/bin/bash`, and on macOS they see tools installed in the home folder.
- When `bash` folds repeated lines in its output, the result now gives the path to the full text.
- On Linux, when `bwrap` is installed but cannot start, commands now fail with a clear explanation.
- On Linux, memory shared between processes is no longer counted many times over, so large process groups are not killed for nothing.
- On macOS, the installed app takes `PATH` from your login shell, so commands and Git hooks find tools such as `node` from `nvm`.
- When a sandboxed command creates a protected file that did not exist before, such as `.mcp.json`, the result names it.
- Commands and terminals started from the Linux AppImage no longer inherit the libraries bundled inside it.

#### Terminal

- `Ctrl+V` and `Ctrl+F` go to full-screen programs such as `vim`; paste and search stay on `Ctrl+Shift+V` and `Ctrl+Shift+F`.
- Emoji no longer shift the line with the cursor.
- Links made by programs open, and a link wrapped onto a second line opens whole.
- Search finds text that is split by a line wrap.
- `vim`, `tmux` and programs over SSH can copy to your clipboard.
- `Option` types special characters on macOS.
- Editing a message no longer closes the terminals of the chat.
- A reopened terminal tab with a long output no longer starts in the middle of a line or colour code.

#### Undo and history

- Undo brings back large files, files hidden by `.gitignore` and files in nested repositories.
- Undoing a command leaves alone what others changed in the meantime.
- `/undo` works after subagents, goes further back when repeated, and `/redo` remembers its place after a reload.
- Undo also restores file permissions and removes the empty folders a command made.
- A link or folder in the way no longer stops an undo halfway.
- Files cannot be rolled back under a working agent, and the agent is told which files were rolled back.
- What cannot be undone is named instead of passed over in silence.
- Snapshots of one project take up to 2 GiB, not as much as they like.
- Editing a file outside the project no longer costs the project files in the same change their undo.
- The history panel now shows which other chat a checkpoint came from.
- Restore no longer pre-selects overwriting later edits, and if you choose to, their current content is saved first.
- Restoring a checkpoint of an interrupted write no longer silently overwrites edits made after it.
- Undo of commands now works in repositories that use SHA-256.
- When you open a subfolder of a repository, command snapshots now follow the `.gitignore` rules above it.
- One failed preparation or a damaged snapshot index no longer turns off undo of commands until a restart.
- Files listed in your `core.excludesfile` or global git ignore are no longer copied into undo snapshots.

#### Git and pull requests

- Push goes to your own branch, not to the one it was created from.
- A commit with long checks is no longer cut off after 15 seconds: it gets ten minutes.
- Switching branches and updating no longer overwrite files that Git ignores.
- Chats, memory and keys in `.flecten` no longer get into your commits.
- From a fork, a pull request opens in the original repository and push goes to the fork.
- Pull requests work with SSH aliases.
- "All checks passed" waits until every check has really finished.
- When Git fails, you see its own message instead of "no repository here".
- Background fetching no longer retries every 45 seconds after a failed sign-in and no longer gets in the way of your `git pull`.
- Branches deleted on the server disappear from the menu.
- A worktree with commits or files written by the agent is no longer deleted, and applying it a second time no longer conflicts.
- A file that is only partly staged is marked before you commit it.
- Checking out a pull request into the project folder is refused while a task is running there.
- A `git worktree add` cut off halfway is now removed with its new branch and reported as an error, instead of passing as success.
- A chat whose worktree copy was deleted now refuses messages until you remove the copy from the list, instead of writing into the project.
- Committing a worktree copy now gets ten minutes instead of 30 seconds, and a failure there no longer replaces the subagent's report.
- A long Git error, such as from a hook, now keeps its beginning and end, not only the last 600 characters.
- The agent's list of worktrees now says how many `.worktreeinclude` files were over the limit and not copied.
- After the default branch is renamed on the server, old clones now pick up the new name.
- A pull request template in the repository root, or `docs/PULL_REQUEST_TEMPLATE.md`, is now used.
- Files you delete in the file tree can no longer get into a commit from the project's trash.

#### Editor

- When an open file changed on disk, you can compare both versions side by side and take the pieces you need.
- Language servers survive a slow answer, read the current text of files and wait for indexing, instead of answering "no problems".
- Python servers use the `.venv` of the project, and servers start for projects in a subfolder.
- Submodules and nested repositories show up in the tree and in search, and deleted files leave the tree.
- `Tab` follows the indentation of the file, with real tabs in a Makefile.
- Replace in project works in large projects and skips read-only files, naming them.
- Long diffs and lists of changes say when they are cut.
- The cursor stays in place when the agent changes the open file, and an open PDF or video no longer starts over.
- `Ctrl+Z` works on AZERTY keyboards, and on macOS `Option` with the arrows moves by words: back and forward are `Control+-` and `Control+Shift+-`.
- `Ctrl` and a click open links in code, and `.proto` files are highlighted.
- The Git panel updates after you save, and the file tree after you work in the terminal.
- A slow SQLite query stops after ten seconds.
- Files open beside a chat are read again when you return to the window, so outside edits show up.
- A language server that answers one request with an error is no longer restarted or switched off.
- In a diff, a removed line that begins with two dashes is no longer shown as a header.
- Jumping from search results into a CSV or SVG file now shows the found place.
- Search no longer lists a file with merge conflicts three times.
- A file with mixed line endings now warns that saving will write every line with `CRLF`.
- Typing in large JavaScript and TypeScript files lags less: the symbol under the cursor is worked out after a short pause.

#### Atlas and boards

- The agent no longer overwrites a page you changed since it read it, and its changes to your canvas wait for your consent.
- The canvas has undo with `Ctrl+Z`.
- The mouse wheel moves the canvas and `Ctrl` with the wheel zooms, groups move with their contents, and a large canvas fits on the screen.
- If a page is deleted or moved while you type, your text is saved next to it.
- In a conflict you can see the differences, and the version you drop goes to the trash.
- Moving or renaming a page keeps links, pictures, canvas cards and milestones, and leaves `[[...]]` in code examples alone.
- `[[Page|label]]` and `[[Page#section]]` work.
- You can paste or drop a picture into a page, and pictures show up on personal pages.
- One damaged card no longer blocks the whole board, and a card with an unknown status stays visible.
- A task window saves only the fields you changed, and `Escape` asks before it throws your text away.
- A double click on `Start chat` no longer starts two agents.
- Kanban opens the board you already have instead of sometimes offering a new one.
- Atlas shortcuts work on Russian and Ukrainian keyboard layouts.
- A wiki link written in different letter case now also works for attaching a page to a request and for renaming.
- Moving one of two pages with the same title no longer redirects links that point to the other.
- Atlas pages now show `data:` images, and pictures from the web appear as an `Open image` link instead of nothing.
- Fields you added by hand to a card's header are no longer lost when the card is saved.
- On a Mac, the usual delete key removes a canvas card.
- Resizing the window no longer resets your canvas view.
- Custom `#rrggbb` colours in an imported canvas are shown.
- `Enter` that confirms input of Chinese or Japanese characters no longer closes the canvas label field or move dialog early.
- If the project is switched from elsewhere, such as your phone, unsaved page text is now kept instead of thrown away.
- A file that is not UTF-8 is no longer damaged by saving it in Atlas: it is not opened for editing.
- Pages saved with a BOM now have their title and author read correctly.
- Saving board columns no longer overwrites a newer change to the board.
- A page preview on a canvas now updates after another program edits the page.
- Project pages can be deleted when the folder with Flecten's data is on another disk.

#### Agent browser

- A click on a file field opens the usual file dialog of your computer, for files up to 50 MB.
- A download no longer replaces a file with the same name, and the window shows where it was saved.
- Your own `localhost` site with a self-signed certificate opens in `devtools` mode.
- `Ctrl+C` and `Ctrl+X` in the browser copy to your clipboard, and very long text is pasted whole.
- Waiting for text looks at all matches and inside embedded frames.
- WebSocket connections and the full body of long requests are in the network log.
- A page with an endless script stops the agent for five minutes at most, not for more than half an hour.
- A sign-in made while the vault is locked is saved when you unlock it.
- `type` with a `ref` now types into that element, and fails without typing if it cannot take the keyboard, instead of typing wherever the focus was.
- Closing a background tab no longer switches you and the agent to a different page.
- A crashed tab is closed and the agent is told its address, instead of staying active and answering every command with an error.
- `browser_read` reads every embedded frame of a page, not only the first ten documents.
- A dialog that opens while a page loads is reported at once, instead of after 30 seconds as a page that did not open.

#### Web search

- A captcha or an error page is no longer taken for "nothing found": the next service is asked, and you see why the first one failed.
- Search limited to a site works with DuckDuckGo and the other services that have no such filter.
- Pages are read properly: merged table cells, nested lists, quotes, code in tables and picture captions are kept, hidden text is left out.
- Sites that set cookies during a redirect open, and archives no longer reach the model as garbage.
- A search service that failed is asked last for five minutes.
- The page content setting for web search now passes page text from `Tavily`, `Brave`, `Firecrawl` and `Jina` to the model.
- When a search service cannot filter by date, the answer now says that results may be of any date.
- Links on fetched pages that set `<base href>` now lead to the right address.
- Codes such as `&mdash;` and `&copy;` in fetched pages are now turned into the characters they stand for.
- A `>` inside an HTML attribute no longer leaks markup into the page text or loses a link.
- A bot check served with status 200 by `Cloudflare` or `AWS WAF` is now an error instead of page content.
- Allowed and blocked search domains now work when written as full addresses or in non-Latin letters such as Cyrillic.
- Advertisements are no longer listed among `DuckDuckGo` results.
- A page with an unclosed `nav`, `aside` or `svg` tag no longer loses everything after it.
- A search that hits `429` or a temporary failure can now be retried, `web_fetch` retries `429`, and short `Retry-After` waits are respected.
- Setting only a search language or only a region now works with `DuckDuckGo` and `Bing`.
- Feeds that name their encoding in the `XML` declaration, and pages that declare it late, are now read in that encoding.
- A page that redirects with `meta refresh` shows the target address to the agent instead of an empty text.
- `Brave` result titles and descriptions no longer arrive with HTML tags and entity codes.
- Multi-line search descriptions are now quoted under their result instead of looking like extra results.
- The response of a search service is now limited to 8 MB; a larger one is an error.
- Huge `data:` links are no longer copied into the text of fetched pages.

#### Code review

- The change under review can no longer give instructions to the reviewer or hide its code through `.gitattributes`.
- A skipped or cut file makes the review incomplete, and only files that the reviewer really opened count as read.
- A reviewer that runs out of budget hands in what it found, and one that crashed is started again once.
- The same defect found by several models is shown once.
- A finding you marked as `Intended` does not come back in other words, and you can take the mark back.
- Deleted lines and files are reviewed too.
- Suggestions can be stopped while they are being made.
- A verifier can now dismiss a finding only by quoting a line; an explanation alone leaves it unresolved.
- A review of a commit or range now takes its file list, rules and quote checks from that revision, not from your working folder.
- Files tracked by Git are now reviewed even in folders named like build output, such as `out`, `target` or `vendor`.
- When a project is too large to list in full, the review now says that the list was cut.
- In swarm mode, a review of a range or a described scope now shows the agent count as a minimum, "or more".
- The agent now sees which files a review did not read or skipped, so it cannot take them for checked.
- The warning about a third review round now counts only finished runs of the same target and base.
- A `REVIEW.md` that is a symbolic link now applies its rules instead of the link's path.
- A new untracked symbolic link no longer sends the file behind it, possibly outside the project, to the review model.
- Findings already collected are now kept when the app or computer stops in the middle of a review.
- Editing files while a review runs no longer lowers the confidence of its findings.
- A finding that quotes a deleted line is no longer downgraded to low confidence.
- A moved submodule is now listed as skipped because it is a submodule, not as a missing file.
- In a shallow clone, reviewing a commit with no parent is now refused with an explanation instead of reviewing the whole project.
- If the chat meant to fix findings cannot start, they no longer stay marked as being fixed.
- A review agent now stops after 60 minutes and hands in what it found.
- If the final save of a review fails, for example on a full disk, the run now shows the error and stays available.
- After switching projects, the review tab no longer shows the previous project's runs and suggestions.
- When a subfolder of a repository is open, the review now says how many changes outside it were left out.
- When Git fails or times out while counting changes, review now reports the failure instead of "no changes".
- The first commit of a `SHA-256` repository can now be reviewed.

#### MCP, skills and modules

- Servers that need more than 25 seconds to start connect, and `timeoutMs` sets how long to wait.
- A crashing server is restarted once a minute after five quick tries, not without end, and a server comes back after the network was down.
- `npx` from `nvm` or Homebrew is found when Flecten is started from the menu or the Dock.
- Sign-in through Microsoft Entra works without asking for administrator consent.
- Signing in to a server of a project on another computer finishes by itself.
- Invisible characters in tool descriptions no longer reach the model.
- Skills written for Claude work when they limit tools, use optional fields freely or lie in subfolders.
- A `/skill` sent while the agent works runs as a skill, and the model does not start skills meant only for you.
- Modules are updated in place, and the previous version with your edits stays in `.flecten/modules-removed`.
- A module that hangs on start no longer keeps the project closed.
- An MCP widget whose result is over 1 MB now says that it got only the text, instead of showing nothing without explanation.
- Two projects that renew the same MCP sign-in at once no longer force you to sign in again.
- MCP sign-in no longer fails over a trailing slash in the issuer address or the `{tenantid}` template of Microsoft Entra.
- MCP sign-in through Microsoft Entra now returns to `http://localhost`, which its portal accepts; if you registered `127.0.0.1`, add `localhost`.
- MCP tools whose input schema has no `type`, such as an empty one, are no longer dropped.
- MCP sign-in works with a client ID or secret that contains special characters.
- In runs without a window, a question from an MCP server is declined at once instead of waiting ten minutes.
- Hooks with `path` or `pathPrefix` conditions now see the files changed by `apply_patch`, so guard hooks can no longer be bypassed that way.
- `stop` hooks run only when the agent finishes, not when a run is cut off by a limit or an error.
- Temporary copies of modules no longer pile up in `.flecten/module-runtime`.
- No more false "overrides" warnings when linked folders lead to the same skill.
- A slow download from the module catalog no longer blocks other module changes.
- An interrupted module installation no longer leaves a half-written folder that blocks installing it again.
- A second, forced stop now interrupts `stop` and `sessionEnd` hooks.
- On a light palette, `MCP` widgets and summary cards are no longer told that the theme is dark.

#### Memory and Twin

- A forgotten or expired fact can be saved again, and a forgotten one no longer lives on in compacted history.
- Turning Twin off stops it at once.
- Twin learns only from your own words, not from pasted text, other agents or service notes.
- A one-off remark no longer becomes a permanent rule, and old history no longer cancels a newer habit.
- Learning says what it could not read instead of reporting "done".
- A memory given an expiry time that has already passed is now rejected instead of reported as saved.
- Text written by a model, such as a subagent's answer, no longer counts as observed evidence for memory.
- A conversation summary where the model answers with a list no longer falls back to the mechanical summary.
- One invalid lesson from the model no longer discards Twin's whole batch of up to 120 messages.
- After the budget is spent, Twin no longer calls the model to learn a lesson.
- Twin no longer silently skips messages that contain something to mask, such as after the word `password`: it learns from the masked text.
- Twin no longer records failed edits as done when it learns.
- Twin training now scans the selected sources again instead of using the file list of an earlier scan.
- Remarks you make while Twin is training are now learned right away.
- Forgetting a Twin example now also withdraws the pattern that no longer has two sessions behind it.
- Twin now learns from very long messages, keeping their beginning and end, instead of skipping them.
- Twin finds histories moved by `CLAUDE_CONFIG_DIR`, `CODEX_HOME`, `PI_CODING_AGENT_DIR`, `XDG_DATA_HOME` or `HERMES_HOME`.
- Twin is now told to judge only the edits of the chat it follows, not changes you or other chats made.
- When Twin's general rules do not all fit, the newest go first and it is told how many were left out.
- Messages whose Twin lessons did not fit the queue of 100 are no longer marked as learned.
- One remark is no longer learned and paid for twice, once live and once during import.
- Past 240 entries, Twin still sees its earlier conclusions, so it no longer words the same one again.

#### Lines

- Events, deadlines, reminders and tasks survive a restart, and a line learns when its task was cut off or could not start.
- A question asked in the background no longer holds up everything after it.
- When access to GitHub is lost, the settings show the reason.
- A review on GitHub is attached to the commit the line really read.
- One line with damaged files no longer stops the others.
- Approval notifications come in your language.
- A line is no longer told `Done.` when Flamewake's model answered nothing and did nothing: the task is reported as failed.
- When a task a line gave to Flamewake fails on the model, the line gets the reason instead of `The request failed.`
- A line's scheduled reminder or check whose turn fails or is interrupted by a restart now runs again, up to three retries.
- A reply to a plugin channel is no longer silently lost while the plugin process restarts.
- A line's digest, nightly check and watch events are now marked done only after they finish.
- A message that reaches a line just as its turn ends no longer gets a turn where `say` fails.
- Removing a line now names the tasks it could not stop.
- A daily watch missed because the computer was off all day now runs once when it is back, within a week.
- A "waiting for you" card no longer stays after the project process that asked has died.
- All installations of your GitHub App are listed when there are more than a hundred.
- Mentioning a line on GitHub now wakes it whatever letter case you use.
- If a new line's first greeting fails, it is tried again.
- Moving Lines to a server no longer fails when its history holds pictures or other binary files. Update the server too.

#### Phone, server and other computers

- Connecting to a computer over SSH works on Windows again: Flecten said "ssh is not installed" although it was. ([#32](https://github.com/AnnenkovLabs/flecten/issues/32))
- A message sent from the phone during a reconnect is delivered.
- Changing an unrelated remote access setting no longer changes the address of the phone.
- `Enter` on a touch screen starts a new line instead of sending the message.
- Large files and files with long non-Latin names upload from the phone.
- Notifications disappear once you open the chat, and devices you gave up long ago no longer get them.
- Connections work behind an HTTP proxy and with a private root certificate.
- A named tunnel is shown as on only when it is connected, and Tailscale is tried again if it was not ready.
- When the phone loses its network with a chat open, notifications are now lost for at most 40 seconds instead of two minutes.
- A phone notification that fails with a network or server error is sent once more after five seconds.
- Tapping a notification now opens the chat even before the page has been reloaded for the first time.
- On macOS and Windows, a `cloudflared` tunnel left running after a crash is now stopped at the next start of the background service.
- Over a local network on plain `HTTP`, copying text and showing `MCP` widgets now work.
- Over `SSH`, an agent service that was too busy to restart after an update is now asked again on every connection until it restarts.

#### Dictation

- A recording is kept when recognition fails, and you can try again.
- Dictation goes on when the chat starts working, and its text returns to the right draft if you switch chats.
- Providers that do not accept WebM work.
- If the graphics card hangs, recognition moves to the processor after 90 seconds.
- The first words after the click are no longer lost, and a muted microphone is named as the reason.
- A recording that is almost silent is no longer sent to recognition, so it cannot turn into an invented phrase.
- Dictation no longer puts a space between Japanese or Chinese phrases.

#### Flamewake

- After one refused action, the rest of that reply is not carried out, and held keys are released.
- No screenshot is taken when private windows cannot be recognised.
- A wrong new key no longer replaces the working one.
- Dictated text that could not be inserted is shown by the cursor.
- The microphone closes when the screen is locked, and a lost microphone is noticed on Windows.
- On Windows, shortcuts and characters that need `Shift` are typed correctly.
- On macOS, a line with a Windows line break no longer sends a message twice.
- Rotating or replacing a monitor in Hyprland no longer shifts clicks.
- A conversation log cut off in the middle of a character no longer stops Flamewake from starting.
- One unreadable note file no longer crashes Flamewake: it is skipped and the other notes still load.
- A message Flecten did not accept returns to the Flamewake field, and one over 8000 characters is not sent but shows the limit.
- Long speech without pauses is now split after a minute in Flamewake, instead of growing in memory without limit.
- A late check of a replaced key or model no longer changes the status of the one you use now.
- When saving a setting such as the microphone fails, the Flamewake page shows the value really in use.
- A settings file that cannot be read is named with the reason, and Flamewake takes no screenshots until it is readable, instead of using defaults.
- A failed model request in Flamewake is sent once more instead of ending the task, unless it had already started an action or the key was refused.
- One pause between input steps is limited to 60 seconds, so the model can no longer stall a task for days.
- Speech recognised late, after you pressed Stop, no longer starts a task, even if you have already begun talking again.
- When speech recognition cannot keep up, Flamewake closes the microphone after a minute of backlog and says so, instead of queueing sound without limit.
- On Hyprland, a desktop that stops answering no longer freezes Flamewake and its Stop button: the request is given up after 2 seconds.
- A pointer move outside the screen coordinates is refused, instead of being moved to the edge and clicked there.
- On Windows, taskbar windows that have no title can be seen and chosen; they are listed as `untitled`.
- On macOS, Flamewake refuses to type when another window of the same app has the keyboard, if the app reports which window that is.
- On Windows, your window gets the focus back even when Flamewake's input opened a dialog in the program it was working with.
- A click by screenshot coordinates is refused when the window has since moved, closed or been covered.
- On macOS, a screenshot the system never delivers is given up after 5 seconds instead of leaving Flamewake waiting.
- On Windows, a line break split between two parts of the streamed answer no longer presses `Enter` twice.
- The download of speech models can be cancelled, a stalled one is given up after a minute, and a second click no longer starts another.
- Typing while dictated text is being inserted no longer doubles its beginning on macOS or cuts off the rest on Linux.

#### VR

- The approval card shows the whole command, and the plan card shows the plan, not only its title.
- A command reported as failed is no longer carried out later.
- Taking off the headset or opening the system menu pauses the round.
- The computer no longer speaks to an empty room after you leave VR.
- The headset keeps trying to connect if the computer did not answer.
- Correcting one word no longer sends the whole request a second time.
- Text that could not be sent returns to the keyboard.
- A scene that a slow model takes over 30 seconds to write now appears, and giving up on it cancels the request on the computer.
- When the computer does not receive your answer to a card, the card comes back and you can answer again.
- A speech detector that fails to start no longer stops the headset from connecting to the computer.
- A phrase recognised after you switched chats is no longer sent to the new chat: it is put on the keyboard.
- The bell no longer shows the work as stopped when stopping failed, and says so instead.
- The squat counter no longer freezes after a sudden jump in head height.
- With no project open on the computer, the headset asks you to open one instead of connecting forever.
- If speech detection fails to load, the headset stops listening and says so once instead of repeating the error.
- Failing to open another project from the menu no longer closes the connection you already had.

#### Install and updates

- A damaged record of the chat migration no longer keeps a project closed: `Repair and continue` sets it aside and the chats stay in place. ([#25](https://github.com/AnnenkovLabs/flecten/issues/25))
- An update asks before it cuts off chats, commands, terminals or unsaved files.
- On Linux the file is now always called `Flecten-linux-x86_64.AppImage`, so shortcuts survive updates: make yours once more after this one.
- The AppImage starts without `libfuse2`, and later updates download only what changed.
- An update no longer deletes the AppImage when the disk is full.
- After an update the background service starts again on Windows and is replaced on macOS.
- Opening a link to a chat of another project no longer crashes the app at start, and `flecten://` links work with an AppImage.
- The system proxy on Windows and macOS is used by itself.
- A server update waits up to an hour for working agents, and an interrupted one rolls back.
- On Linux, after you delete the AppImage, the background service removes its autostart and exits instead of running on.
- On macOS, when an update fails because Flecten runs from a disk image, the message now tells you to drag it into Applications.
- An idle background service from an incompatible version is now restarted by the app itself, instead of an error naming a command you may not have.

</details>

[All changes since 0.3.0](https://github.com/AnnenkovLabs/flecten/compare/v0.3.0...v0.3.1)

Read this in: [Русский](https://github.com/AnnenkovLabs/flecten/blob/main/docs/changelogs/0.3.1/ru.md) · [Українська](https://github.com/AnnenkovLabs/flecten/blob/main/docs/changelogs/0.3.1/uk.md) · [Español](https://github.com/AnnenkovLabs/flecten/blob/main/docs/changelogs/0.3.1/es.md) · [Português (Brasil)](https://github.com/AnnenkovLabs/flecten/blob/main/docs/changelogs/0.3.1/pt-BR.md) · [日本語](https://github.com/AnnenkovLabs/flecten/blob/main/docs/changelogs/0.3.1/ja.md) · [简体中文](https://github.com/AnnenkovLabs/flecten/blob/main/docs/changelogs/0.3.1/zh-Hans.md)

## 0.3.0

26 декабря 2026 · Beta

**Flecten 0.3.0 Beta: вся внутрянка полностью переписана на Rust, и появилась новая тема Flexure.**

- **Ядро на Rust.** Flecten запускается и отвечает намного быстрее, а памяти занимает примерно в 8 раз меньше: 31 МБ вместо 257 сразу после запуска. Чаты, настройки и модули остались на месте, переносить ничего не нужно.
- **Больше 460 исправленных ошибок.** Мы нашли их, пока переписывали код. Среди них проекты на сетевых дисках (#22), установка по SSH (#23), зависание на экране переноса (#24, #25), свои команды с кириллицей (#26) и бесконечные повторы при ошибке провайдера (#27). Весь список лежит в [`docs/RUST-BUGS.md`](https://github.com/AnnenkovLabs/flecten/blob/main/docs/RUST-BUGS.md).
- **Новая тема Flexure.** Включается в **«Настройки → Темы»**. Она пока очень сырая: что-то может выглядеть криво или меняться от версии к версии.

### 📦 Перед обновлением

- **Linux AppImage и Windows:** обновление прилетит автоматически через канал **Beta**.
- **macOS:** скачай свежий `.dmg` со страницы релиза и перетащи поверх старой версии.
- **Новое ядро руками проверено только на Linux.** На Windows и macOS прошли автоматические тесты. Если что-то сломалось, напиши нам.

[Все изменения относительно 0.2.12](https://github.com/AnnenkovLabs/flecten/compare/v0.2.12...v0.3.0)

## 0.2.12

25 декабря 2026 · Beta

**Flecten 0.2.12 Beta: у агента появился свой браузер, рядом с чатом открываются второй чат, терминал и файлы, голос превращается в текст прямо по ходу речи, серверы MCP подключаются в одно поле, а в проект можно зайти в VR-шлеме.** Ещё чаты открываются в несколько раз быстрее, а запросы разрешений в Lines написаны понятными словами.

### 🔥 Хайлайты релиза

- **Браузер агента.** Он открывает сайты, ищет, заполняет формы и отлаживает страницы, а ты смотришь на это на вкладке **«Браузер»** и в любой момент нажимаешь **«Перехватить управление»**. Для обычных сайтов агент берёт Camoufox на основе Firefox, для разработки твой Chrome с консолью, сетью, стилями и замерами скорости. Если нужен вход, код, капча или оплата, в чате появляется карточка со снимком страницы и кнопкой, а после неё агент продолжает сам.
- **Вкладки рядом с чатом.** Справа открывается второй полноценный чат, терминал, файл с правкой и сохранением, страница Atlas, Git или браузер. Нажми на чате **«Открыть рядом»** или кликни по нему с `Ctrl`. У каждого проекта свой набор вкладок, и он возвращается после перезапуска.
- **Голосовой ввод без интернета.** Слова появляются, пока ты говоришь, а точный текст готов через 0,2-0,7 секунды после остановки. На выбор пять моделей, Flecten проверит компьютер и пометит одну словом **«Рекомендуем»**. На наших 75 записях Parakeet Ultra ошибся в 4,6% слов на русском, 5,3% на украинском и 4,4% на английском.
- **Серверы MCP в одно поле.** Вставь ссылку, команду, JSON из чужой инструкции или файл `.mcpb`, либо просто напиши название. Flecten сам поймёт, что это, и подключит. Сервер, у которого что-то сломалось, стоит сверху с причиной и одной кнопкой, которая это исправляет. Виджеты серверов работают прямо в чате.
- **Flecten в VR.** Подключи Meta Quest в **«Настройки → Удалённый доступ → Подключить шлем»** и зайди в свои проекты как в комнаты. Чаты лежат книгами в библиотеке, окно агента висит перед тобой, а писать можно голосом. Пока агент работает, начинается короткий раунд: кубы, фрукты или приседания.

### 📈 Сводка изменений: Было -> Стало

| Сценарий | До обновления (0.2.11 Beta) | После обновления (0.2.12 Beta) | Что меняется в работе |
| --- | --- | --- | --- |
| Открыть очень длинный чат | Около 1,3 секунды только на чтение | Около 0,14 секунды | Между чатами можно переключаться не дожидаясь загрузки |
| Вернуться в Lines | Около 0,8 секунды | Около 0,26 секунды | Линия открывается почти сразу |
| Сайт с входом или капчей | Агент не мог пройти дальше сам | Карточка в чате, ты делаешь один шаг, агент продолжает | Задача в браузере доходит до конца |
| Два чата одновременно | Переключаться туда и обратно | Оба на экране | Один агент пишет код, второй отвечает на вопросы |
| Диктовка | Текст появлялся после остановки | Слова видны во время речи | Ошибку замечаешь сразу |
| Подключить сервер MCP | Форма с адресом, командой и заголовками | Одно поле и готовый список популярных | Хватает ссылки или названия |
| Запрос разрешения в Lines | Команда без объяснений | Проект, задача, что произойдёт и чем это грозит | Решаешь, не разбирая команду |

### ⚡ Улучшения

#### Браузер агента

- **Пауза и рисование.** Останови страницу, обведи нужное, подпиши и продолжи. Агент получит снимок с пометками и названия элементов под ними.
- **Пароли, коды и ключи входа.** Раздел **«Входы»** хранит пароли, одноразовые коды и passkey, умеет придумать пароль и закрывается своим паролем. Модель вместо паролей видит только их названия, а ты решаешь, спрашивать ли тебя перед каждым входом.
- **Импорт из своего браузера.** Пароли и cookie переносятся для тех сайтов, которые ты отметишь.
- **Несколько аккаунтов.** Профили хранят входы отдельно, поэтому два аккаунта одного сайта работают одновременно.
- **Расширения.** Расширение ставится сразу в Chrome и Firefox, если есть обе версии, и заранее показывает, к чему просит доступ. Агент может открыть браузер и без расширений.
- **История и контакты.** Агент может найти страницу, которую уже открывал, и подставить контакт, не видя его значения. В разделе **«Конфиденциальность»** выбираешь, что скрывать от модели.
- **Капчу агент не решает.** Он показывает её тебе.
- **Меньше токенов.** Поиск нужного места на странице Википедии возвращает модели 7,6 КБ вместо 16.

#### Вкладки и чат

- **Сочетания как в браузере.** `Ctrl+T` открывает новую вкладку с поиском по чатам, файлам и страницам Atlas, `Ctrl+W` закрывает, `Ctrl+Shift+T` возвращает закрытую, `Ctrl+Tab` листает.
- **Терминалы отдельными вкладками.** Если панель открыта на всю ширину, все терминалы стоят на одной странице со списком справа.
- **Карточка чата при наведении.** Задержи курсор на чате в боковой панели и увидишь, что в нём происходит.
- **История сообщений стрелками.** В пустом поле ввода клавиша вверх возвращает прошлые сообщения этого проекта, до 100 штук.
- **Агент может оставить черновик в поле ввода.** Ты правишь его и отправляешь сам.
- **Моноширинный шрифт остался только у кода,** изменений и терминала. Кнопки, поля и отступы по всему приложению выровнены.
- **Настроек стало меньше.** Редкие параметры моделей, провайдеров, хуков, хранения истории и обновлений переехали в файл конфигурации. Всё, что ты уже настроил, продолжает работать. Телеметрия теперь включается одним переключателем.
- **Агент знает больше моделей.** Для ведения других чатов он выбирает из 17 описанных моделей вместо 12.

#### Серверы MCP

- **Популярные серверы и открытый реестр** прямо в поиске, с логотипами и коротким описанием. Из одного JSON добавляется сразу несколько серверов.
- **Разрешения для каждого инструмента:** как в **«Доступе»**, всегда спрашивать или выключить. Видно, какие инструменты только читают, а какие могут что-то изменить.
- **Ключи лежат в системном хранилище,** а не в файле конфигурации.
- **Живые виджеты.** Графики, формы и карточки сервера открываются в чате и разворачиваются на весь экран. Мы открыли 11 официальных серверов с виджетами, не заработала только карта: её поставщик не пускает запросы.

#### Lines

- **Лента по дням.** В ней видно, что линия делала, сколько это стоило за день и какие сообщения она придержала. Кнопка **«Разрешить писать первым»** стоит рядом. Проверки, после которых писать было не о чем, свёрнуты.
- **Отказ с пояснением.** Напиши, что сделать вместо этого, и линия продолжит по-новому.
- **Модель для проверки перед запуском** выбирается отдельно. По умолчанию это модель для небольших задач.

#### Голос

- **Старые движки Vosk и faster-whisper заменены одним.** Он весит около 23 МБ и работает на видеокарте, если драйвер исправен.
- **Пять моделей:** Parakeet Ultra, Cohere Transcribe 2, Cohere Transcribe 2 Nano, Qwen3-ASR 1.7B и Whisper Large v3. У каждой видны размер и доля ошибок на твоих языках, а если модель будет медленной или ей не хватит памяти, об этом написано сразу.
- **Ответы голосом.** Для разговора в шлеме Flecten умеет читать ответы вслух на компьютере или через провайдера. По умолчанию это выключено.

#### VR

- **Зал и библиотека.** Каждый проект стоит за своей дверью, а чаты разложены по полкам: сегодня, прошлая неделя, раньше.
- **Окно компьютера в шлеме.** Нажми **«Показать окно в шлеме»**, выбери окно и работай с ним лучом или пальцами.
- **Раунды в паузах.** Раунд начинается, если агент работает дольше 6 секунд, между раундами 25 секунд отдыха. Кнопки B и Y прерывают его. Музыка настоящая, предметы летят в такт.
- **Приседания перед запросом** можно включить отдельно. После десяти приседаний в проекте открывается хлыст.

### 🛠 Исправления

- **Линия больше не просыпается на каждое событие.** Проверку делала самая дешёвая модель из списка, и если провайдер её не знал, линия запускалась всегда и тратила деньги.
- **Новый ключ сервера MCP начинает работать сразу.** Раньше старая запись в системном хранилище его перекрывала.
- **Оборванная загрузка голосовой модели продолжается с того же места.** Раньше скачанная часть удалялась.
- **Неисправный драйвер видеокарты не ломает диктовку.** Распознавание переходит на процессор.
- **Вывод терминала не превращается в кашу,** если узкую вкладку развернуть на всю страницу.
- **Журнал чата читается быстрее.** До 85% времени уходило на повторное скрытие секретов в уже проверенном тексте.

### 📦 Перед обновлением

- **Linux AppImage и Windows:** С версий `0.1.2` и новее обновление `0.2.12 Beta` прилетит автоматически через встроенный канал **Beta**.
- **macOS:** Скачай свежий `.dmg` со страницы релиза (под Apple Silicon или Intel) и перетащи поверх старой версии.
- **Голосовой ввод на компьютере нужно настроить заново.** Открой **«Настройки → Общее → Голосовой ввод»**, скачай модель и сохрани. Первая подготовка на видеокарте занимает до двух минут. Папку `~/.cache/flecten/voice/models/faster-whisper` можно удалить.
- **Camoufox скачается при первом использовании браузера,** около 180 МБ. В режиме полного доступа агент видит файлы на диске, поэтому задай пароль для раздела **«Входы»**.
- **Для VR нужен Cloudflare или Tailscale,** потому что шлем открывает страницу только по защищённому адресу. Интерфейс в шлеме пока на английском. Ответы голосом на компьютере требуют Python 3.9 или новее и скачивают около 400 МБ.
- **Проверено не всё.** Браузер агента и новую диктовку мы запускали только на Linux, последнюю версию VR в настоящем шлеме ещё не проходили, а вход в серверы MCP не пробовали на настоящих аккаунтах. Начни с проекта, где ошибку легко отменить.
- **Сайты во вкладке рядом с чатом** открывает только браузер агента. На телефоне браузера и вкладок рядом нет.

[Все изменения относительно 0.2.11](https://github.com/AnnenkovLabs/flecten/compare/v0.2.11...v0.2.12)

## 0.2.11

24 декабря 2026 · Beta

**Flecten 0.2.11 Beta: все твои компьютеры в одном окне, чат, который переезжает вместе с кодом, агент, который ведёт другие чаты на разных моделях, вход через ChatGPT, Git и пул-реквесты прямо в чате, планы с комментариями и заново сделанный Atlas.** Ещё агент научился просыпаться по расписанию и находить нужный инструмент среди сотен.

### 🔥 Хайлайты релиза

- **Несколько компьютеров в одном окне.** Добавь компьютер по ссылке или через SSH в **«Настройки → Компьютеры»**, и его папки и чаты появятся рядом с твоими. Агент работает там, где лежит папка: с её файлами, терминалом, Git и ключами моделей. Если связь пропала, окно подключится само и дочитает пропущенное, а отправленная команда не выполнится дважды.
- **Чат переезжает вместе с кодом.** **«Продолжить на другом компьютере»** в меню чата переносит всю историю, вложения, очередь сообщений, ветку и незакоммиченные правки. Ничего не нужно отправлять на GitHub. Если связь оборвётся, перенос продолжится с того же места. Вернёшь чат обратно, и он встанет в ту же папку.
- **Агент ведёт другие чаты.** Он делит большую задачу на части и для каждой открывает отдельный чат на той модели, которая с ней лучше справится. Сильные и слабые стороны моделей описали мы сами по опыту работы, и агент видит эти заметки при выборе и при проверке результата. Такой чат можно открыть, прочитать и написать в него самому. На другом твоём компьютере агент тоже может начать чат, дождаться ответа и принести изменения обратно.
- **Вход через ChatGPT.** Подключи тариф Plus, Pro или Team без API-ключа: появятся модели и голосовой ввод. Остаток пятичасового и недельного лимита виден внизу боковой панели. Можно добавить несколько аккаунтов и выбрать, какой тратить первым: когда лимит закончится, запрос сразу уйдёт на следующий.
- **Git и пул-реквесты в чате.** Кнопка рядом с названием чата предлагает следующий шаг: коммит, отправку, обновление или пул-реквест. Сообщение коммита можно не писать, его составит модель. На вкладке пул-реквеста видны проверки, обсуждения с кусками кода и слияние. Агент читает ревью и логи проверок, отвечает на комментарии и может проснуться, когда проверки закончились или появился конфликт.
- **План, который можно править.** Агент пишет план в файл, а ты выделяешь текст и оставляешь комментарии, правишь его сам или просишь изменить. Работу можно начать здесь, с чистым контекстом или в новом чате на другой модели. Пока план не одобрен, агент ничего не меняет в проекте.
- **Atlas сделан заново.** Слева одно дерево страниц с вложенностью, поиском и корзиной. Текст сразу выглядит оформленным, на диске остаётся обычный Markdown. Сверху панель как в Google Документах, а по `/` открывается меню блоков. Главная показывает последние страницы, доски и вехи со сроками. При переименовании страницы ссылки на неё исправляются сами.

### 📈 Сводка изменений: Было -> Стало

| Сценарий | До обновления (0.2.10 Beta) | После обновления (0.2.11 Beta) | Что меняется в работе |
| --- | --- | --- | --- |
| Проекты на двух компьютерах | Отдельное окно для каждого | Все папки и чаты в одном окне | Сидишь за ноутбуком, а сборка идёт на мощной машине |
| Начал задачу на одном компьютере, продолжаешь на другом | Коммит, отправка и новый чат без истории | Чат переходит вместе с правками | Продолжаешь с того же места |
| Много серверов MCP и навыков | Часть пропадала из-за лимитов | Агент видит названия всех, а описания загружает по мере надобности | Установленное всегда доступно, токенов уходит меньше |
| Долгая команда в фоне закончилась | Чат стоял до твоего сообщения | Агент просыпается и продолжает | Не нужно возвращаться и писать «продолжай» |
| Телефон и несколько компьютеров | Подключение к каждому отдельно | Достаточно подключить к одному | Все чаты и уведомления в одном месте |
| Упавшая проверка на GitHub | Открыть браузер и скопировать лог | Кнопка **«Исправить проверки»** готовит задание агенту | Исправление начинается прямо из чата |

### ⚡ Улучшения

#### Агент и чаты

- **Агент умеет почти всё, что умеешь ты во Flecten.** Он получил 79 новых действий: открывает панели и настройки, ищет по старым чатам, переименовывает, копирует и экспортирует их, меняет модель, показывает расход токенов и деньги. Настройки меняет и чаты удаляет только с твоего подтверждения.
- **Агент работает в твоём терминале.** Он запускает dev-сервер в видимой вкладке, читает вывод и останавливает то, что запустил сам. Во вкладку, где ты что-то печатаешь или уже работает программа, он не пишет.
- **Агент следит за командой** и просыпается на каждой новой строке вывода. Ещё он может прислать уведомление на компьютер и телефон и не давать компьютеру уснуть до 12 часов.
- **Соседние чаты договариваются между собой.** Агент видит, кто ещё работает над проектом, узнаёт, какой чат менял файл или строку, и пишет туда. В чате такое сообщение подписано именем отправителя и не считается твоими словами.
- **Чат в отдельной копии проекта.** При создании чата выбери **«Текущая папка»** или **«Отдельная копия»**, и несколько агентов не будут мешать друг другу. Агент и сам может перейти в копию, а потом вернуть правки в проект. В копии теперь можно делать коммиты, отправлять ветку и открывать пул-реквест.
- **Карточки в ответах.** Агент присылает файлы, показывает замечания ревью и предлагает вынести отдельную задачу в новый чат кнопкой **«Начать»**. Длинный разговор он делит на разделы, их видно на миникарте.
- **Агент помогает с самим Flecten.** Он проверяет провайдеров и серверы MCP, переподключает их, находит и предлагает модули, запускает код-ревью, чистит старые данные после твоего согласия и собирает отчёт об ошибке. Отчёт никуда не отправляется.
- **Агент наводит порядок в Atlas, Twin и словаре:** переносит и восстанавливает страницы, настраивает доски, учит Twin правилу, добавляет термин и пишет линиям.
- **Ячейки Jupyter можно править по одной,** с просмотром изменений и откатом.
- **Одобренный план не теряется** после сжатия чата и перезапуска. Его можно сохранить в Atlas.
- **Расписание и пробуждения.** Попроси агента сделать что-то позже или регулярно, например каждый будний день в девять. Список лежит в **«Настройки → Расписание»** и работает, пока Flecten открыт. Ожидающее пробуждение видно над полем ввода, там же его можно отменить.
- **Навык сам говорит, когда он нужен.** Вместе с метаданными модель пишет одну короткую строку «когда использовать», и агент видит её вместо авторского описания. Файлы навыков не меняются.

#### Компьютеры и телефон

- **Flecten сам выберет компьютер для нового чата.** Он сравнит свободные ядра, память и число работающих агентов и объяснит выбор.
- **Связь сама находит лучший путь.** Дома это локальная сеть, в дороге Tailscale или Cloudflare. Спящий компьютер можно разбудить, а dev-сервер с другого компьютера открыть у себя.
- **Файлы доходят до чата на другом компьютере,** до 25 МиБ каждый. При переносе чата можно взять с собой и файлы вроде `.env`, которые Git пропускает, если они перечислены в `.worktreeinclude`.
- **Простые разрешения выдаются прямо из уведомления** на телефоне. Новое уведомление того же чата заменяет старое, поэтому они не копятся.
- **Поле ввода на телефоне** помещается в одну строку даже на узком экране, кнопки во время работы агента стоят столбиком, а заполненность контекста показывает одно кольцо.

#### ChatGPT и Git

- **Порядок расхода аккаунтов ChatGPT.** Отметь аккаунт **«Тратить первым»**, **«Нейтральный»** или **«Напоследок»**. Внизу можно показать общий остаток всех аккаунтов. Войти через ChatGPT можно и при первом запуске.
- **Git без терминала.** Выбирай файлы для коммита, создавай и меняй ветки, начни вести Git в новой папке. Если шаг не удался, кнопка **«Попросить Flecten исправить»** передаст ошибку агенту.
- **Полный пул-реквест внутри Flecten.** Отвечай в обсуждениях, отмечай их решёнными, перезапускай проверки, обновляй ветку, переводи в черновик и включай автослияние. Чужой пул-реквест открывается из списка или по ссылке, в том числе в отдельной копии. Его состояние видно рядом с чатом в боковой панели.

#### Atlas и доски

- **Редактор блоков.** Блоки можно перетаскивать, дублировать, превращать в другие и отправлять агенту или линии. Таблицы правятся прямо в ячейках, рядом есть оглавление, подстраницы и список страниц, которые ссылаются сюда.
- **Пустая страница предлагает начало:** список задач, план, заметки встречи, доску, холст или веху. Странице можно поставить значок, статус и срок. Файл появляется только после первой правки.
- **Поиск по `Ctrl+K`** показывает недавние страницы и совпадения в тексте и сразу создаёт новую страницу. Удалённое возвращается из корзины.
- **Доски Канбана стали проще.** Задачи добавляются в колонку одну за другой без отдельного окна, на карточке видны веха, приоритет и чат, а название доски правится на месте.

#### Интерфейс

- **Теги без рамок.** Файлы, команды и ссылки одинаково выглядят в поле ввода, сообщениях и ответах. Ссылка на GitHub превращается в значок с номером, при наведении видно название и статус пул-реквеста. При копировании вместо короткого тега вставляется полный путь или адрес. Значки бывают цветными и контурными.
- **Цитаты.** Выделенный кусок ответа или терминала можно вставить в сообщение.
- **Упрощённый вид.** В **«Настройки → Темы»** можно убрать рамки и разделители, это работает с любой темой.
- **Minimalism пересобрана** по цветам, размерам и скруглениям Cursor 3. Полоска «Добавить контекст» исчезла, вместо неё одна кнопка с плюсом.
- **Шапка чата разгружена.** Ветка переехала в меню Git, а редкие действия в **«⋯»**.

#### Flamewake и Lines

- **Flamewake думает любой твоей моделью.** В его настройках можно выбрать провайдера и модель из подключённых во Flecten, отдельный ключ Fireworks больше не обязателен. Подходят модели, которые видят картинки и умеют вызывать инструменты.
- **Flamewake понимает, что ты договорил.** В пробе на коротких английских записях он начинал через **0,42 секунды** тишины вместо 0,70, а после оборванной фразы ждёт до полутора секунд. Для этого скачай в его настройках ещё одну модель на 10 МБ.
- **Flamewake не останавливается, когда ты говоришь.** Он продолжает работу и учитывает твои слова, когда ты закончил фразу. Ещё он лучше узнаёт твои термины, названия проектов и линий.
- **Flamewake помнит прошлый разговор** после перезапуска и продолжает его, только если ты попросишь.
- **Новые линии в Lines сразу могут писать первыми.** Это можно выключить, у старых линий настройка осталась прежней.

#### Скорость и зависимости

- **Все библиотеки обновлены до последних версий,** включая Bun 1.5, Electron 45.8 и Mermaid 13. Известных уязвимостей в зависимостях нет. Движок Flecten запускается примерно за 1,7 секунды вместо 1,9 и занимает примерно на 70 МБ меньше.

### 🛠 Исправления

**Модели и инструменты**

- **Claude через сторонние шлюзы больше не падает с ошибкой 400,** которую Flecten показывал как перегрузку провайдера. Теперь видна настоящая причина ошибки. Новые версии Opus и Sonnet получат правильный запрос сразу после выхода.
- **Чат с Claude не обрывается, если модель отвергла свои прежние рассуждения.** Flecten повторяет запрос без них.
- **Новый сервер MCP посреди чата с Claude не сбрасывает кэш.**
- **Инструменты MCP больше не пропадают.** Раньше терялись большие описания, один из двух инструментов с похожими именами и всё, что шло после четвёртой страницы списка. Локальный сервер с пятью и более страницами не подключался совсем.
- **Опасная команда внутри вычисления больше не проходит незамеченной.** Раньше Flecten не видел `rm -rf`, спрятанный в `$(( ))`.
- **Приватный пул-реквест прикрепляется к сообщению** через твой вход в GitHub CLI.

**Чаты и движок**

- **Агент не обрывается на середине работы, если все окна отключились.** Раньше движок мог остановиться через несколько секунд после потери связи.
- **Команда не теряется, если папка как раз засыпает.** Раньше она могла попасть в закрывающийся процесс и вернуться с ошибкой.
- **Чат в отдельной копии работает именно в ней,** даже если пара Talker и Worker выключена. Раньше он мог править основную папку проекта.
- **Flecten больше не закрывает проект, если другая программа заняла всё слежение за файлами.** Так бывает на Linux, когда редактор открыт на всей домашней папке.
- **Длинное сообщение больше не тормозит каждый ответ.** Раньше Flecten перед каждым запросом к модели заново искал в нём термины из словаря, и на больших вставках это занимало больше секунды.
- **Журнал команды с большим выводом сохраняется целиком.** Раньше Flecten не успевал скрыть в нём секреты, и конец мог пропасть. Теперь обычный текст проверяется в десятки раз быстрее, а журналы почти втрое.
- **Twin больше не зависает в состоянии «учится»** после того, как обучение закончилось.
- **Twin сохраняет свежие правила,** даже если в эту секунду получает опыт из другого проекта.
- **На Windows папка проекта освобождается после закрытия,** а на macOS скрипты агента работают и в папке, открытой через ссылку.

**Интерфейс**

- **Ссылки на файлы в ответах снова открываются.**
- **Код с табуляцией внутри списков и таблицы с табуляцией показываются правильно.** Очень длинный список открывается без зависания: 4000 строк за 0,013 секунды вместо 2,1.
- **Один неудачный файл не отменяет остальные вложения.** Flecten прикрепит всё, что смог, и назовёт причину для каждого пропущенного. Файл, отправленный с телефона повторно, больше не сохраняется дважды.
- **На телефоне открывается нужный раздел настроек,** а не всегда удалённый доступ.
- **Подсказка кнопки не закрывает только что открытое меню.**
- **Поиск в Atlas ищет только по видимому тексту холста,** а не по его служебным данным.

**Flamewake**

- **Flamewake не теряет просьбу,** если ты сказал что-то ещё до того, как он за неё взялся.
- **Смена ключа не обнуляет расход за час,** поэтому лимит больше нельзя случайно превысить.

### 📦 Перед обновлением

- **Linux AppImage и Windows:** С версий `0.1.2` и новее обновление `0.2.11 Beta` прилетит автоматически через встроенный канал **Beta**.
- **macOS:** Скачай свежий `.dmg` со страницы релиза (под Apple Silicon или Intel) и перетащи поверх старой версии.
- **Несколько компьютеров:** на каждом нужна версия 0.2.11. Подключённый компьютер может запускать команды на том, к которому подключён, поэтому добавляй только свои. Автоматическая установка через SSH работает для Linux.
- **Вход через ChatGPT неофициальный.** OpenAI может его закрыть, а несколько аккаунтов могут нарушать её условия.
- **Пул-реквестам нужен GitHub CLI** с выполненным `gh auth login`. В режиме полного доступа агент сливает пул-реквест без вопроса.
- **Агент может просыпаться сам** после фоновой команды или по расписанию, и это тратит токены без твоего сообщения.
- **Flamewake с другой моделью:** если её цена неизвестна или она входит в подписку, почасовой лимит расходов её не считает. Слово «стоп» срабатывает, когда ты закончил фразу, а отсчёт перед необратимым нажатием во время речи продолжается.
- **Навыки:** чтобы у старых навыков появилась строка «когда использовать», нажми **«Настройки → Навыки → Написать метаданные»**.
- **Всё это вышло впервые.** Начни с проекта, где ошибку легко отменить.

[Все изменения относительно 0.2.10](https://github.com/AnnenkovLabs/flecten/compare/v0.2.10...v0.2.11)

## 0.2.10

22 декабря 2026 · Beta

**Flecten 0.2.10 Beta: напарник Lines, который ведёт дела и GitHub без тебя, база знаний и доски Atlas в файлах проекта, управление с телефона, сервер одной командой, генерация картинок через 16 сервисов и голосовой агент Flamewake для рабочего стола.** Ещё в чате появилось единое меню модели, а сжатие длинного разговора больше не блокирует работу.

### 🔥 Хайлайты релиза

- **Lines: напарник, который помнит о делах и пишет первым.** Он живёт в отдельном чате. Создай одну или несколько линий, у каждой своя роль, проекты, память и модель. Линия запускает задачи в песочнице, следит за сборками и расписанием, показывает раздел **«Ждёт вас»** и собирает сводку к твоему возвращению. Рядом с сообщением, которое она прислала сама, есть кнопка **«Почему?»**. Правки дел, наблюдений и применённых изменений можно отменить в течение семи дней.
- **Lines работает с GitHub.** Подключи личное GitHub App, и линия сможет отвечать на упоминания, разбирать упавшие проверки, решать конфликты слияния, готовить черновики pull request и собирать обновления зависимостей в одну сводку. Слияние, публикация релиза и закрытие предупреждений безопасности всегда ждут твоего подтверждения. В основную ветку линия напрямую не пишет.
- **Atlas: заметки, планы, доски и холсты рядом с кодом.** Всё хранится обычными файлами в папке `.atlas/`, поэтому попадает в Git вместе с проектом. Страницу можно прикрепить к сообщению через `[[Название]]`. Если агент хочет изменить твою страницу, сначала ты увидишь его предложение. Atlas отмечает страницы, которые отстали от кода, и показывает незаконченную работу. Старые доски Канбана переносятся сами.
- **Flecten с телефона.** Включи **«Настройки → Удалённый доступ»**, выбери сеть Wi-Fi, Tailscale или Cloudflare и отсканируй QR-код. На телефоне будут те же чаты и проекты, а ещё уведомления, когда агент закончил или ждёт ответа. Каждое устройство можно отключить отдельно. По умолчанию удалённый доступ выключен.
- **Сервер одной командой.** Поставь Flecten на Debian или Ubuntu, и линии продолжат работать при выключенном компьютере. Сервер видит только те проекты, которые ты ему открыл. Задача для выключенного компьютера дождётся его в очереди.
- **Картинки прямо в чате.** Агент создаёт, редактирует и объединяет изображения через **16 сервисов**: OpenAI, Gemini, xAI, FLUX, fal, Replicate, Ideogram, Recraft, Stability AI, локальный ComfyUI и другие. Добавь несколько моделей и напиши своими словами, когда какую использовать. Готовый файл сохраняется в проект и не заменяет существующие.
- **Flamewake: голосовой агент со своим курсором.** Он видит экран, печатает и нажимает кнопки, пока ты работаешь своей мышью. Может надиктовать текст, передать дело линии или начать чат в проекте. Перед необратимым нажатием показывает обратный отсчёт в 5 секунд. По умолчанию Flamewake выключен.

### 📈 Сводка изменений: Было -> Стало

| Сценарий | До обновления (0.2.9 Beta) | После обновления (0.2.10 Beta) | Что меняется в работе |
| --- | --- | --- | --- |
| Компьютер выключен | Вся работа стоит | Линии живут на сервере, задачи для компьютера ждут в очереди | Утром видно, что сделано и что требует решения |
| Агент ждёт разрешения, а тебя нет рядом | Нужно вернуться к компьютеру | Уведомление и ответ с телефона | Работа не простаивает из-за одного вопроса |
| Сжатие длинного чата | Окно могло висеть на «Opening task…» | Чат открыт, сообщения встают в очередь, сжатие можно остановить | Можно читать и писать дальше |
| Модель, уровень рассуждений и скорость ответа | Отдельные элементы управления | Одно меню с избранными моделями | Всё меняется в одном месте |
| Смена модели посреди чата | О повторном чтении истории узнаёшь из расхода | Перед сменой видно, сколько токенов придётся прочитать заново | Можно сначала сжать чат или оставить прежнюю модель |
| Описания навыков для автоподбора | Длинная очередь запросов | Первый запрос прогревает кэш, затем до 16 идут одновременно | Большой набор навыков готовится быстрее |

Точность нажатий Flamewake проверили на **136 кнопках** размером от 10 до 40 пикселей. С выбором точки по всему экрану он попадал в **60%** случаев. Со вторым, приближённым взглядом перед нажатием оценка выросла до **94%**, её считали на 40 из этих кнопок. Одинаковые кнопки рядом друг с другом он всё ещё может перепутать.

### ⚡ Улучшения

- **Вставка сохраняет оформление.** Списки, таблицы, ссылки и выделение из Google Docs и других программ остаются на месте. `Ctrl+B` делает текст жирным, `Ctrl+I` курсивом, а очень большой текст вставляется без задержек.
- **Точное выделение в длинном чате.** Можно выделить любой кусок разговора, даже если он не помещается на экране, и скопировать его целиком.
- **Видно, где начинаются новые сообщения.** В чатах и Lines появилась отметка **«Новое»**.
- **Модель знает о голосовом вводе.** Если заметная часть сообщения надиктована, агент учитывает возможные ошибки в именах, командах и числах.
- **Уровень рассуждений меняется без потери кэша** у поддерживаемых моделей Anthropic и OpenAI через их собственные API. Варианты вроде `opus-high` и `opus-low` собраны в одну модель с выбором уровня.
- **Темы переключаются плавно,** а меню удалённого доступа и раздел «О приложении» получили ровные отступы.
- **UX Overthink держится задачи.** Режим осторожнее добавляет сложные идеи и не уходит в бесконечные проверки. Twin записывает твои предпочтения короткими правилами, которые можно проверить.
- **Анонимный ID телеметрии можно сменить** в разделе «О приложении».

### 🛠 Исправления

- **Полный доступ больше не спрашивает разрешения из-за защиты провайдера.** Раньше она требовала подтверждать команды и правки даже в этом режиме. Секреты по-прежнему скрываются, а твои запреты и контрольные точки действуют.
- **Одна неудачная страница больше не прячет весь Atlas.** Заметка из другого редактора без даты или с ошибкой в шапке открывается вместе с остальными.
- **Сжатие чата не повторяется по кругу.** Исправлены бесконечный цикл, двойное сжатие от двух `/compact`, отказ сжимать только что открытый чат и кнопка Stop, которая не срабатывала.
- **Возврат к старому сообщению учитывает сжатие.** Правка сообщений до и после сводки больше не путает историю.
- **Длинное название модели не сдвигает меню рассуждений.**

### 📦 Перед обновлением

- **Linux AppImage и Windows:** С версий `0.1.2` и новее обновление `0.2.10 Beta` прилетит автоматически через встроенный канал **Beta**.
- **macOS:** Скачай свежий `.dmg` со страницы релиза (под Apple Silicon или Intel) и перетащи поверх старой версии.
- **Полный доступ стал свободнее.** Если ты подключаешь модель через шлюз, которому не доверяешь, выбери другой режим доступа.
- **Flamewake** нужен ключ Fireworks: во время работы туда отправляются снимки экрана, а речь распознаётся на компьютере. Проверяли его на Linux с Hyprland. На macOS и Windows считай его экспериментальным.
- **Lines с GitHub, сервер и удалённый доступ вышли впервые.** Начни с проекта, где ошибку легко отменить.
- **Перенос линий на сервер нельзя отменить из приложения.** Локальная копия остаётся на компьютере, порядок восстановления описан в [документации сервера](https://github.com/AnnenkovLabs/flecten/blob/main/docs/SERVER.md).

[Все изменения относительно 0.2.9](https://github.com/AnnenkovLabs/flecten/compare/v0.2.9...v0.2.10)

## 0.2.9

19 декабря 2026 · Beta

**Flecten 0.2.9 Beta добавляет пять режимов работы агента. Выбирай Flash для коротких задач, Cardinal для поиска причины ошибки или Persistent для долгой работы с проверкой результата.** Twin теперь проверяет работу в фоне и запоминает твои исправления вместе с тем, что изменилось в проекте. Подходящие навыки Flecten подбирает сам.

### 🔥 Хайлайты релиза

- **Пять новых режимов в меню «Сложность» рядом с полем ввода.** В **Cardinal** агент ищет причину проблемы, в **Flash** старается закончить задачу за минимум действий. **UX Overthink** предлагает детали взаимодействия и добавляет их в список задач. В **Crash Test** агент пробует сломать результат на локальных копиях и тестовых данных, исправляет найденные ошибки и рассказывает, что проверил. Выбор сохраняется в чате. Уровень рассуждений модели настраивается отдельно.
- **В Persistent готовый результат проверяет ещё один агент.** Если Twin выключен, отдельный субагент получает твой запрос, отчёт, список изменённых файлов и результаты команд. Он может читать проект и указать, что осталось сделать. Автор получает замечание и продолжает работу. Если новых результатов нет, ты увидишь, с чем проверяющий не согласился. При включённом Twin проверку берёт на себя Twin.
- **Twin видит, что именно ты исправил.** Например, ты попросил уменьшить отступ с 24 до 16 пикселей. Twin может сохранить оба значения вместе с твоей просьбой и видом работы. Чтобы считать предпочтение повторяющимся, ему нужны примеры хотя бы из двух разных чатов. В профиле можно посмотреть и удалить сохранённые примеры.
- **Автоматический подбор навыков.** Пока агент начинает работу, отдельная модель выбирает подходящие навыки по задаче и последним сообщениям. В чате видно, какие навыки добавлены в контекст. В «Настройки → Навыки» можно выбрать модель и попросить её описать, когда нужен каждый навык. Исходные файлы навыков остаются без изменений.

### 📈 Сводка изменений · Было -> Стало

| Сценарий | До обновления (0.2.8 Beta) | После обновления (0.2.9 Beta) | Что меняется в работе |
| --- | --- | --- | --- |
| Каталог из 61 доверенного навыка | Модель видела **19 из 61** | Модель видит **61 из 61** | Навык в конце списка тоже доступен по имени |
| Worker закончил работу, Twin ещё проверяет | Приходилось ждать ответа Twin | Результат сразу появляется в чате | Можно посмотреть работу, пока Twin проверяет её и готовит замечания |
| Агент прислал сокращённый список дел | Пропущенные задачи могли исчезнуть | Открытые пункты остаются до выполнения или отмены | Видно, что ещё предстоит сделать |
| Sprint с целью в 5 минут | По истечении 5 минут работа останавливалась | Агент видит, на сколько превысил время, и продолжает | Можно получить законченный результат. Жёсткий лимит по-прежнему останавливает работу |

Для сравнения каталогов взяли **60 описаний по 2 000 символов** и одно короткое в конце. Размер каталога вырос с **7 917 до 26 001 символа**. Теперь под описания выделено 24 000 символов, длинные сокращаются, а названия сохраняются.

### ⚡ Улучшения под капотом и в интерфейсе

- **Twin может проверить результат во время работы.** Он читает журнал чата и изменения файлов. На Linux и macOS при доступной системной изоляции и разрешённой сети может открыть страницу в установленном браузере на базе Chromium и посмотреть скриншот. На Windows ему доступны чтение и поиск по файлам.
- **В Sprint агент может пропустить автоматические проверки.** Если нужны тесты, сборка или код-ревью, укажи это в задаче.
- **Замечания Twin приходят в тот же чат.** Если после проверки нужна доработка, Twin может запустить её сам. Ход проверки и замечания видны в переписке.
- **Агент учитывает время отправки сообщений.** Он видит местное время, смену даты, паузу между сообщениями и то, сколько уточнение провело в очереди. Субагенты получают оставшееся время основной задачи. В записях памяти агент видит даты создания и последнего изменения.
- **В Persistent видны время работы и затраты.** Если цена модели неизвестна, вместо суммы Flecten показывает расход токенов.

### 🛠 Исправления

- **Агент мог пообещать следующий шаг и остановиться.** После работы с инструментами Flecten напоминает ему продолжить или явно завершить задачу. Через три напоминания подряд без действия или двенадцать за запуск Worker завершает попытку без отметки об успехе.
- **Перевод, проверка разрешений и отчёты субагентов могли падать с HTTP 400.** Для моделей и API с известными ограничениями Flecten теперь выбирает поддерживаемый способ вызова инструмента и проверяет полученный ответ.
- **Движок мог завершиться с ошибкой `EPIPE`, если дочерний процесс закрылся во время записи.** Исправили обработку таких завершений в `batch_exec`, языковых серверах и фоновом сервисе. При необработанной ошибке промиса движок пытается сохранить локальный отчёт `crash.json` перед выходом.

### 📦 Перед обновлением

- **Навыки.** Фоновый подбор включён по умолчанию. Если установлены доверенные пользовательские или проектные навыки, модель подбора может получать последние сообщения и описания навыков. Дополнительные запросы расходуют токены. Отключить их можно в **Настройки → Навыки → Подбирать навыки в фоне**. Полные тексты для создания метаданных отправляются выбранной модели только по твоей команде.
- **Twin.** Библиотека теперь общая для проектов одного профиля. Старые записи переносятся как подсказки, копия предыдущих данных остаётся в `.flecten/twin.json.v2.bak`. При обучении по выбранной истории модель может получить аргументы команд и фрагменты кода. Проверь список источников перед запуском.
- **Linux AppImage и Windows.** Проверь обновления в канале **Beta** или скачай со страницы релиза файл `.AppImage` для Linux либо `.exe` для Windows.
- **macOS.** Скачай `.dmg` для Apple Silicon или Intel и замени предыдущую версию Flecten в папке «Программы».

[Все изменения относительно 0.2.8](https://github.com/AnnenkovLabs/flecten/compare/v0.2.8...v0.2.9)

## 0.2.8

18 декабря 2026 · Beta

**Flecten 0.2.8 Beta даёт тебе прямой доступ к переписке субагентов. Читай их диалоги, уточняй задачу на ходу и ставь отдельных субагентов на паузу.** Убрали встроенные лимиты в 16, 20 и 40 ходов, починили загрузку длинных чатов и добавили просмотр скриншотов с лупой прямо из переписки.

### 🔥 Хайлайты релиза

- **Субагенты могут писать друг другу, а ты можешь ответить обоим во вкладке «Чаты».** Например, один субагент нашёл ошибку на Windows и отправил шаги воспроизведения второму, который пишет тест. Открой их переписку и напиши «Проверьте ещё и запуск без консоли». Оба субагента получат твоё уточнение. Для всех субагентов с разрешённым обменом сообщениями есть **«Общий чат»**.
- **Пауза и продолжение работы отдельного субагента.** Попроси основного агента поставить одного субагента на паузу, прочитать нужные строки его журнала и уточнить задачу. Субагент закончит текущую операцию, приостановится и получит накопившиеся сообщения при возобновлении. Остальные продолжат работу.
- **Убрали фиксированные лимиты ходов и времени у встроенных субагентов.** Раньше **Explore** мог сделать до **16 ходов**, **Review** до **20**, а **Implement** до **40**. Теперь у них нет этих лимитов и общего таймера на **30 минут**. Если время ожидания отчёта истекло, фоновый субагент продолжает работу. Лимиты чата и бюджеты токенов в код-ревью остаются в силе. Для своих субагентов ты можешь сам задать лимиты ходов и токенов.
- **Просмотрщик скриншотов с лупой, как в Discord.** Нажми на метку картинки в отправленном сообщении и включи лупу клавишей `L`, чтобы прочитать мелкий текст ошибки. Листай скриншоты стрелками, увеличивай и перетаскивай изображение мышью, копируй или скачивай оригинал. Даже если удалить исходный файл с диска, сохранённый в чате скриншот откроется снова.

### 📈 Сводка боевых замеров: Было -> Стало

Проверили на одной реальной сессии из **4 983 событий**. Раньше при каждом запросе списка версий сообщений движок пересылал всю переписку. Теперь он отдаёт только сведения о версиях, а при открытии чата загружает историю по частям.

| Сценарий | До обновления (0.2.7 Beta) | После обновления (0.2.8 Beta) | Чистый выигрыш |
| --- | --- | --- | --- |
| Обновление списка версий сообщений | 11 811 453 байта | **640 байт** | **В 18 455 раз меньше данных** за один запрос |
| Восстановление длинного чата | Один ответ превышал лимит в 4 МиБ, загрузка обрывалась | **3 части**, каждая укладывается в лимит | **4 983 из 4 983 событий** совпали с исходной историей |

### ⚡ Улучшения под капотом и в интерфейсе

- **Две попытки исправить ошибочный вызов инструмента.** Если модель вызвала недоступный инструмент или передала повреждённые аргументы, Flecten объяснит ошибку и даст ей повторить ход. Если модель дважды подряд ошиблась в аргументах, Flecten исключит из следующего запроса оба отклонённых шага и попросит выполнить один корректный вызов. Уже сделанные правки файлов сохраняются.
- **Параллельные субагенты в режиме Talker/Worker.** Попроси Talker проверить несколько частей проекта параллельно. Worker может запустить сразу нескольких субагентов по одному поручению и собрать их ответы.
- **11 команд в меню `/` и ещё 28 вариантов ввода.** Напиши `/models sonnet`, чтобы сразу отфильтровать модели, или `/compress tests`, чтобы сжать контекст с акцентом на тестах. `/rollback` откроет список контрольных точек. Что именно откатить, выбираешь ты.
- **Четыре протокола для OpenCode Go и Zen.** Flecten подбирает для каждой модели свой адрес и формат запроса в рамках одного подключения. Поддерживаются OpenAI Chat Completions, OpenAI Responses, Anthropic Messages и Google Gemini. Flecten передаёт своё имя и идентификатор сессии.
- **Красные значки модифицированных моделей.** Варианты Qwen, DeepSeek, GLM и Kimi с пометками вроде `Abliterated` или `Hacker` теперь легче отличить от базовой модели в списке.
- **Состояние задачи и кнопка остановки в заголовке и боковой панели.** Остановить запущенную задачу можно без прокрутки длинного диалога.

### 🛠 Исправления

- **Первое сообщение в новом чате больше не падает с `Conversation is closed`.** Когда открыто много чатов, Flecten освобождает место за счёт неактивных сессий и оставляет работающий чат открытым.
- **При повторном открытии чата исчезли пустые ответы.** Flecten пропускает сообщения, в которых модель оставила только служебный HTML-комментарий.
- **Для записи в память требуется меньше полей.** Для новой записи модель может пропустить тип, приоритет и номер версии. При изменении существующей записи Flecten проверяет версию, чтобы не затереть более свежие данные.
- **Таймер ожидания модели теперь отсчитывает время с последнего события потока.** Пока модель продолжает присылать ответ, таймер обновляется.
- **Защита от зацикливания на одном инструменте.** Если один и тот же вызов 12 раз подряд возвращает одинаковую ошибку, Flecten прерывает цикл.
- **Настройки перестали просить сохранить изменения после простого просмотра.** Повторный выбор того же значения тоже больше не вызывает диалог сохранения.
- **На Windows починили определение процессов и открытых портов** при запуске приложения без консоли.
- **При повторном открытии чата Flecten заново проверяет доверие к изменённым модулям.** Если код модуля поменялся, прежнее разрешение на него больше не действует.
- **Проверка обновлений учитывает системный прокси и хранилище сертификатов.** Встроенный `semver` обновили с **7.7.4 до 7.8.6**. Закрыли [GHSA-rfgr-cjwv-66j6](https://github.com/advisories/GHSA-rfgr-cjwv-66j6), из-за которой специально составленный диапазон версий мог подвесить проверку обновлений. Исправление уже входит в приложение.

### 📦 Перед обновлением

- **Linux AppImage и Windows.** Проверь обновления в канале **Beta** или скачай со страницы релиза свежий `.AppImage` для Linux либо `.exe` для Windows.
- **macOS.** Скачай `.dmg` для Apple Silicon или Intel и замени предыдущую версию Flecten в папке «Программы».
- **OpenCode Go и Zen.** Обнови список моделей в настройках провайдера. Если модели по-прежнему используют старые адреса, добавь провайдера заново из каталога.

[Все изменения относительно 0.2.7](https://github.com/AnnenkovLabs/flecten/compare/v0.2.7...v0.2.8)

## 0.2.7

15 декабря 2026 · Beta

**Перезапускай движок Flecten, не закрывая окно. Смотри прогресс агента прямо в чате и ставь скриншоты рядом с той фразой, к которой они относятся.**

### Главное

- **Демон можно перезапустить из Настроек.** Раньше для перезапуска движка нужно было закрыть приложение. Теперь окно открыто, несохранённый промпт остаётся на месте, а чаты подключаются обратно. После сбоя агент автоматически продолжает только задачи, для которых это безопасно. Если результат команды неизвестен, Flecten не запускает её повторно вслепую.
- **Видно, как продвигается задача.** В чате и боковой панели IDE появилась полоска прогресса. Она показывает оценку по выполненным шагам, а не просто по таймеру. Ожидающие разрешения и вопросы остаются видны и после переключения проекта. Полоску можно скрыть в настройках внешнего вида.
- **Картинки там, где ты их вставил.** Раньше два скриншота уезжали в общий список вложений. Теперь можно поставить первый рядом с описанием проблемы, второй рядом с ожидаемым результатом, и модель получит текст и изображения в том же порядке.
- **Чаты и субагенты могут работать в отдельных Git worktree.** Параллельные задачи могут править один репозиторий, не перезаписывая изменения друг друга в общей рабочей папке.

### Что ещё заметно

- **Кнопки больше не вжимаются при клике.** Меню, диалоги и панели открываются и закрываются плавнее, с учётом системной настройки уменьшения движения. В длинном чате кнопка перехода вниз появляется, когда ниже действительно есть сообщения.
- **Названия моделей сверяются с каталогом независимо от порядка слов.** Например, `Gemini 3.8 Flash` и `Gemini Flash 3.8` могут совпасть, не смешивая соседние версии и варианты.
- **Flecten можно запустить без окна.** Локальный демон `flectend` даёт CLI и локальным клиентам доступ к рабочим сессиям без запуска Electron.

- **Интерактивный терминал не подмешивает служебную строку в твой ввод.** Если ответ приходит с небольшой задержкой, после ввода терминал ждёт свежий вывод вместо того, чтобы сразу показать старый.

### Установка

- **Linux AppImage и Windows:** проверь обновление в канале **Beta** или скачай установщик со страницы релиза.
- **macOS:** скачай DMG под Apple Silicon или Intel.

[Все изменения с 0.2.6](https://github.com/AnnenkovLabs/flecten/compare/v0.2.6...v0.2.7)

## 0.2.6

11 декабря 2026 · Beta

**Flecten 0.2.6 Beta: пересобранный интерфейс Код-ревью с выбором области в два шага и описанием своими словами, обновлённая тема Minimalism на токенах Cursor 3 со встроенным Inter, конструктор цветов темы, тактильная физика карточек в Канбане и десятки мелких улучшений в Настройках и выборе моделей.**

### 🔥 Хайлайты релиза

- **Код-ревью: настройка в два вопроса, шкала изменений и описание области своими словами.**
  **Было:** перед запуском ревью приходилось пробираться через длинный список пресетов, вручную переписывать пути файлов и нажимать отдельную кнопку для подсказок, а в папках без git экран занимали пять неактивных пунктов.
  **Стало:** настройка сведена к двум ясным выборам (**Что проверять** и **На что смотреть**). В git-репозитории работает наглядная шкала истории от последнего релиза до незакоммиченных правок с подсветкой охватываемого участка; рядом живут **Выбор агента** (подсказки областей и линз подгружаются автоматически сразу при открытии вкладки) и поле **Своими словами**, где достаточно описать задачу обычным текстом, а агент сам подберёт нужные файлы и сфокусирует проверку. Вне git-репозитория лишняя шкала вообще не показывается и сразу открывается подбор областей, а глубина проверки переключается тактильным тумблером с наглядной оценкой нагрузки.
- **Тема Minimalism пересобрана на токены Cursor 3 со встроенным шрифтом Inter.** Интерфейс, редактор кода и встроенные HTML-сводки в теме **Minimalism** переведены на целостную палитру в духе Cursor 3 и локально встроенный вариативный шрифт **Inter**: текст стал ровнее и читаемее, исчезла лишняя декоративная рамка режима в композере, а отступы, контраст поверхностей и переходы приведены к единой системе.
- **Своя палитра для каждой темы прямо в Настройках.** В разделе **Темы** появился полноценный выбор цветов (акцент, поверхности, рамка окна) с расчётом контраста на лету и независимым сохранением палитры для каждой темы, плюс быстрый сброс обратно к стандартным значениям.
- **Тактильная физика карточек в Канбане и скользящая подсветка в сайдбаре.** При перетаскивании карточки Канбана теперь живо реагируют на движение с мягкой маятниковой инерцией (с полным уважением к настройке уменьшения движения), а переключение сервисов в левой панели сопровождается плавно скользящей подсветкой.

### 📈 Сводка изменений: Было -> Стало

| Сценарий | До обновления (0.2.5 Beta) | После обновления (0.2.6 Beta) | Что чувствуешь в работе |
| --- | --- | --- | --- |
| Запуск код-ревью по произвольной задаче | Вручную подбирать пути или glob-маски и отдельно запрашивать подсказки | Шкала git-изменений, автозагрузка предложений агента или описание **своими словами** | Старт проверки занимает пару секунд без ручного перечисления файлов |
| Тема Minimalism | Старые токены, системные шрифты, лишняя рамка режима в композере | Токены Cursor 3, встроенный шрифт **Inter** (включая сводки), цельная палитра редактора | Чище типографика и единый визуальный ритм во всём окне |
| Подгонка цветов интерфейса под себя | Только фиксированные цвета встроенных тем | Палитра с живым подбором и контролем контраста отдельно на каждую тему | Можно настроить свой акцент и фон без потери читаемости |
| Работа с Настройками и разделом Модели | Выход из «Провайдеров» всегда кидал в «Общее», кнопка сброса теснила выбор модели, клик по крестику перекрывался заголовком | Возврат в исходный раздел с сохранением прокрутки, аккуратная кнопка сброса над полем, очистка поиска и Esc, исправленный клик закрытия | Никаких лишних скроллов и промахов при настройке моделей и провайдеров |
| Перетаскивание в Канбане и навигация слева | Статичное перемещение карточек и мгновенное переключение подсветки | Маятниковая физика карточек и плавно скользящий индикатор сервисов | Интерфейс ощущается отзывчивым и живым |

### 🛠 Исправления

- **Крестик закрытия Настроек снова нажимается поверх frameless-заголовка окна:** область перетаскивания окна больше не перехватывает клик по кнопке закрытия, а клик по фону вне диалога закрывает окно предсказуемо.
- **Возврат из «Провайдеров» ведёт обратно туда, откуда ты пришёл:** кнопка возврата показывает название предыдущего раздела на выбранном языке интерфейса и восстанавливает позицию прокрутки вместо сброса в начало «Общего».
- **Кнопка сброса наследования больше не сжимает выбор модели:** перенесена аккуратным действием над полем выбора, так что длинные названия моделей и вариантов читаются целиком.
- **Поиск в Настройках и по провайдерам очищается в один клик или по `Escape`:** не нужно выделять и стирать запрос вручную.

### 📦 Перед обновлением

- **Linux AppImage и Windows:** С версий `0.1.2` и новее обновление `0.2.6 Beta` прилетит автоматически через встроенный канал **Beta**.
- **macOS:** Скачай свежий `.dmg` со страницы релиза (под Apple Silicon или Intel) и перетащи поверх старой версии.

[Все изменения относительно 0.2.5](https://github.com/AnnenkovLabs/flecten/compare/v0.2.5...v0.2.6)

## 0.2.5

10 декабря 2026 · Beta

**Flecten 0.2.5 Beta: кинетический харнесс с нулевыми холостыми шагами и неизменным KV-кэшем, полноценная вкладка независимого код-ревью с 7 языками интерфейса, объединённый `bash` + Code Mode `batch_exec` и исправление автообновлений из GitHub Releases.**

### 🔥 Хайлайты релиза

- **Полноценная вкладка независимого код-ревью прямо в рабочем пространстве.** В левой панели рядом с Канбаном и Twin появился раздел **Код-ревью** с двухколоночным интерфейсом (настройка слева, живой запуск или история до 60 запусков справа) и полной локализацией на 7 языков. Выбирай готовый срез с живыми счётчиками строк и файлов (незакоммиченные правки, последний коммит, неотправленные коммиты, ветка от merge-base, изменения с последнего полного релиза, диапазон коммитов, папки/файлы, рабочая сессия агента или весь проект) или запускай фоновые ИИ-подсказки областей, линз и сессий. Комбинируй до 10 встроенных линз (корректность, безопасность, производительность, поддерживаемость, тесты, соответствие задаче, adversarial, доступность, SEO, контракты), рекомендованные и собственные пользовательские линзы, выбирай режим **Single**, **Panel** или **Swarm** (до 3 моделей, до 8 параллельных read-only агентов). Харнесс сам проверяет файлы и цитаты, отсеивает дубли, вычисляет детерминированный скор и честный вердикт (открытые вопросы не блокируют, но и не маскируются под чистый прогон), запоминает решения «Так задумано» и передаёт выбранные замечания агенту на исправление в один клик.
- **Кинетический харнесс: меньше ходов, стабильный KV-кэш и независимый Diff Critic.**
  **Было:** переключение уровня рассуждений в середине диалога меняло префикс промпта и сбрасывало KV-кэш на Anthropic и OpenAI, а правки ждали синхронной диагностики LSP и тратили первый ход на разведку файлов.
  **Стало:** уровень рассуждений закреплён на всю сессию для стабильного кэша; локальный **Zero-Step Preflight** (<150 мс) до первого хода определяет тулчейны, команду проверки и предзагружает упомянутые файлы; LSP-диагностика работает асинхронно между ходами; фоновая **Shadow Verification** заранее запускает тесты после правок; перед завершением задачи срабатывает двухступенчатая проверка (автопрогон тестов за 0 токенов + свежий независимый **Diff Critic** без загрязнения траектории).
- **Три архетипа моделей и автокалибровка форматов правок.** Поведение инструментов и формат редактирования теперь подстраиваются под реальные сильные стороны модели (`frontier-minimal`, `structured-open`, `guided-small`): `edit` для DeepSeek и Python-файлов, `hashline` для GLM/Kimi/Qwen/MiniMax/Grok на JS/TS/Rust и `apply_patch` для GPT-5/6 и Codex. Появилась команда CLI `flecten calibrate <model>` для сохранения откалиброванного профиля.
- **Единый `bash`, усиленный `batch_exec` Code Mode и кликабельные ссылки в Markdown.** Инструменты `bash`, `terminal` и `jobs` сведены в один унифицированный `bash`, а `batch_exec` получил полноценный RPC-мост с блокировками путей, короткими хелперами и точным маппингом ошибок по строкам сниппета. В ответах агента ссылки `flecten://` теперь кликабельны прямо в обычном Markdown, а не только в HTML-сводках.

### 📈 Сводка изменений: Было -> Стало

| Область | До обновления (0.2.4 Beta) | После обновления (0.2.5 Beta) | Что изменилось на практике |
| --- | --- | --- | --- |
| KV-кэш в длинных сессиях с рассуждениями | Переключение `reasoning.effort` по ходу диалога сбрасывало кэш префикса | Постоянный уровень рассуждений на всю сессию + изолированный Diff Critic | Прогретый префикс не сгорает посреди задачи, меньше повторных входных токенов |
| Первый ход и проверка после правок | Агент тратил первые шаги на поиск команд и ждал синхронный LSP на каждом edit | Zero-Step Preflight (<150 мс), асинхронный LSP (<30 мс синхронно) и фоновая Shadow Verification | Быстрее старт правок и мгновенная отдача результатов проверок |
| Контроль качества перед коммитом | Ручной запуск проверок в обычном чате | Встроенная вкладка **Код-ревью** (Single / Panel / Swarm, подсказки, верификация, скор, хэндофф) | Проверенные замечания с точными цитатами и строками без шума и дублей |
| Проверка обновлений через GitHub Releases | Запрос `per_page=15` с потолком 256 КиБ падал с `response is too large` | `/releases/latest` на `stable`, пагинация `per_page=5` (2 МиБ, фолбэк `per_page=1`) и `ETag` на `beta` | Автообновление стабильно работает при любой истории релизов и экономит лимит API |
| Рабочее окно моделей >250K контекста | Жёсткий потолок 140K токенов | Пропорциональное масштабирование 68% (до 650K) | Крупные модели используют реальный объём контекста |

### ⚡ Улучшения под капотом

- **Контурная зачистка инструментов для бенчмарков (`--benchmark`):** Интерактивный режим сохраняет весь десктопный UX, а бенчмарк-режим оставляет компактный набор примитивов под архетип модели и поддерживает экспорт `patch.diff` в Harbor.
- **Юникод в нативном Rust BM25:** Нативный ранжировщик теперь одинаково корректно токенизирует Юникод и идентификаторы с дефисами наравне с TypeScript-фолбэком.
- **Ускоренный CI и кросс-компиляция macOS Intel:** Сборка CI шардирует Electron E2E на 8 потоков, кэширует Rust и кросс-компилирует `macos-x64` без ожидания редких Intel-раннеров.

### 🛠 Исправления

- **Проверка обновлений с GitHub Releases больше не падает с `GitHub releases response is too large.`:** Канал `stable` запрашивает напрямую `/releases/latest`, канал `beta` читает релизы малыми страницами (`per_page=5` с лимитом 2 МиБ, автоматическим откатом на `per_page=1` и пропуском черновиков без даты публикации), кэширует `ETag` (`304 Not Modified`), понятно сообщает о лимитах API (`403`/`429`) и умеет переходить с `beta` на более свежий стабильный релиз, сохраняя строгий лимит 256 КиБ и Ed25519-подпись на метаданных.
- **Динамические инструменты модулей больше не падают с `Unknown tool`:** Вложенный вызов инструментов модулей через `invokeTool` корректно проходит авторизацию без ошибочной проверки по статичному реестру.
- **История пользовательских сообщений и повторное открытие сессий остаются целостными:** Контекст Zero-Step Preflight сохраняется отдельным служебным событием `notice.applied` и не искажает исходный текст сообщения пользователя при реплее, а проверка бинарных файлов в Preflight больше не отфильтровывает текстовые исходники.
- **Кликабельные ссылки `flecten://` работают и в обычном Markdown:** Переход к файлам, панелям и настройкам открывается из любых ответов агента.

### 📦 Перед обновлением

- **Linux AppImage и Windows:** С версий `0.1.2` и новее обновление `0.2.5 Beta` прилетит автоматически через встроенный канал **Beta**.
- **macOS:** Скачай свежий `.dmg` со страницы релиза (под Apple Silicon или Intel) и перетащи поверх старой версии.

[Все изменения относительно 0.2.4](https://github.com/AnnenkovLabs/flecten/compare/v0.2.4...v0.2.5)

## 0.2.4

9 декабря 2026 · Beta

**Flecten 0.2.4 Beta: встроенные канбан-доски с запуском агентных чатов прямо из карточки, точный подсчёт контекста без 2-4x завышения и закалённый KV-кэш по всем провайдерам, единый умный режим рассуждений без лишнего переусложнения, обновлённое шасси интерфейса и чистый продакшн-контур с 0 уязвимостей.**

### 🔥 Хайлайты релиза

- **Канбан-доски задач прямо в рабочем пространстве.** В левой панели появился раздел **Канбан**: создавай несколько досок под все проекты, один проект или выбранный набор проектов, настраивай колонки (`Бэклог`, `В работе`, `Review`, `Done` и свои) и перетаскивай карточки с автоматическим скроллом у краёв экрана. Для широких досок работают панорамирование мышью (перетаскивание левой кнопкой по фону и шапкам колонок, средней кнопкой и горизонтальным скроллом) и мини-карта колонок. Каждая карточка показывает живой статус привязанного чата, оснащена тактильным 3-позиционным тумблером приоритета, ползунком выбора проекта и полноценным встроенным редактором промпта: с `@`-упоминаниями, вложениями и картинками, выбором модели с логотипом, уровня рассуждений, варианта и голосовым вводом, а запуск или переход к диалогу делается одной кнопкой (**Начать чат** / **Открыть чат**).
- **Честный учёт контекста (минус 2-4x завышение) и неубиваемый KV-кэш.** На моделях `Anthropic`, `OpenAI Responses` и `Gemini` подсчёт контекста больше не задваивает служебные данные формата провайдера поверх уже учтённых текста, рассуждений и вызовов инструментов: исчезли преждевременное автосжатие и искусственное урезание выходного бюджета. Отзыв устаревшей памяти переведён на дописываемую инвалидацию без перезаписи старых сообщений; обновление карты репозитория каждые 10 минут, выбор языка ответов агента и динамический блок окружения в хвосте больше не ломают кэшируемый префикс; откаты контекста переживают перезапуск приложения. Дополнительно `OpenRouter Claude` получил второй маркер кэширования на ответах инструментов и TTL `1h`, прямой `OpenAI Responses` - удержание кэша `24h` при TTL `1h`, а все четыре адаптера держат статичные инструменты строго перед динамическими (MCP и отложенными).
- **Умные рассуждения без навязанного аудита и перерасхода токенов.** Системные промпты больше не отправляют агента проверять всю кодовую базу перед тривиальной задачей: одношаговая команда или изолированная правка идут сразу на первом ходу. В слое провайдеров выровнены диалекты рассуждений для `DeepSeek`, `Alibaba/Qwen`, `Z.AI/GLM`, `Moonshot/Kimi`, `OpenRouter`, `MiniMax M2/M3/M4`, `Anthropic Opus 4.5`, `Gemini`, `OpenAI Responses`, а также локальных и корпоративных движков (`NVIDIA NIM`, `vLLM`, `SGLang`, `llama.cpp`). В режиме `Auto` без явно выбранного уровня больше не включается принудительное обдумывание, импорт моделей из каталога не замораживает лимит рассуждений на `1024`, `Talker` по умолчанию не расходует токены на лишние раздумья, а при смене модели уровень рассуждений ограничивается вниз до поддерживаемого, а не задирается вверх.
- **Обновлённое шасси окна и разгруженный сайдбар.** Боковая панель и заголовок окна объединены в единый корпус с вдавленными блоками, а рабочая область справа выделена приподнятым скруглённым листом. В сайдбаре остались ключевые рабочие инструменты (**Канбан** и **Twin**), тогда как «Словарь» и «Модули» переехали в настройки и не занимают место в основном меню.

### 📈 Сводка изменений: Было -> Стало

| Область | До обновления (0.2.3 Beta) | После обновления (0.2.4 Beta) | Что изменилось на практике |
| --- | --- | --- | --- |
| Оценка заполнения контекста (`Anthropic`, `OpenAI Responses`, `Gemini`) | Завышение в **2-4 раза** из-за двойного учёта данных провайдера | **Точный учёт** текста, рассуждений и инструментов без дублей | Исчезли ложные автосжатия и искусственное урезание длины ответа |
| Целостность префикса KV-кэша в длинных сессиях | Сброс при отзыве памяти, обновлении карты репозитория и смене языка | **Дописываемая инвалидация**, стабильный префикс, кэш-маркер `OpenRouter Claude` и `24h` в `OpenAI Responses` | Повторные ходы не пересчитывают префикс заново, меньше лишней оплаты токенов |
| Поведение рассуждений на простых задачах | Лишний обход файлов, принудительный thinking в `Auto`, заморозка бюджета `1024` | **Действие с 1-го хода**, выровненные диалекты и корректное ограничение уровня вниз | Меньше простоя и холостых токенов до первого полезного шага |
| Уязвимости в продакшн-зависимостях (`bun audit`) | Устаревшие `tar` и `dompurify` (в том числе внутри `Monaco IDE`) | **0 известных уязвимостей** на 247 prod-пакетах (остаётся 1 dev-only `moderate` в сборщике) | Закрыта уязвимость `GHSA-25mm-r35j-6hgm` в `tar`, чистый рантайм |

### ⚡ Улучшения и обновление стека

- **Быстрее на каждом HTTP-запросе к провайдерам:** Убраны двойное маскирование секретов и повторный разбор конфигурации провайдера перед каждым запросом.
- **Спокойный проводник IDE и аккуратные фильтры:** В проводнике IDE убран навязчивый баннер частичной индексации (выбор папки проекта полностью сохранён), а плейсхолдер фильтра контекста сокращён во всех 7 языках интерфейса и больше не обрезается.
- **Свежий рантайм, редактор и безопасность (`0` prod-уязвимостей):** Внутри десктопа обновлены `Electron` (`45.5.0 -> 45.6.1`), `Svelte` (`5.59.2 -> 5.60.2`), `Vite` (`8.4.0 -> 8.4.2`), `DOMPurify` (`3.5.0 -> 3.5.1`, плюс принудительное обновление вложенного `dompurify` в `Monaco IDE` с `3.4.17` до `^3.5.1`), `Marked` (`18.4.0 -> 18.4.1`), `Tiptap` (`3.35.1 -> 3.35.2`), `Biome` (`2.6.9 -> 2.6.10`), `minimatch` (`11.0.10 -> 11.0.11`) и `tar` (`7.5.24 -> 8.1.5` с закрытием `GHSA-25mm-r35j-6hgm`). По проверке `bun audit --production` в 247 продакшн-пакетах **0 известных уязвимостей**; в полном аудите остаётся только одна dev-only `moderate` в `glob@7.2.3` внутри `electron-builder` (`GHSA-c6wh-w8c3-cv3g`), не попадающая в приложение. Все обновления уже вшиты в сборку.

### 🛠 Исправления

- **Оценка контекста перестала занижать запас свободных токенов на `Anthropic`, `OpenAI Responses` и `Gemini`:** Датчик контекста и пороги сжатия больше не учитывают данные провайдера повторно поверх текста, рассуждений и вызовов инструментов.
- **Предварительное сжатие истории инструментов не портит историю при пробной проверке и в аварийном режиме:** Пробный прогон перед тёплой суммаризацией больше не меняет сообщения, сжимается только хвостовая пачка вызовов инструментов, а порог не сбрасывается в ноль при аварийном сжатии.
- **Откаты контекста больше не пропадают после перезапуска:** Точки отката корректно сохраняются и восстанавливаются вместе с журналом сессии.
- **Окно контекста и логотип выбранной модели не ломаются в темах `Default` и `Minimalism`:** Выровнены отступы, сетка, кнопка `Compact now` и отображение иконки модели в переключателе, которые раньше корректно работали только в `Obsidian Prism`.
- **Смена модели и импорт из `models.dev` больше не ломают уровень рассуждений:** При переходе на модель с более низким потолком уровень рассуждений подстраивается вниз без ошибок, а импортированные модели не застревают на фиксированном бюджете `1024`.

### 📦 Перед обновлением

- **Linux AppImage и Windows:** С версий `0.1.2` и новее обновление `0.2.4 Beta` прилетит автоматически через встроенный канал **Beta**.
- **macOS:** Скачай свежий `.dmg` со страницы релиза (под Apple Silicon или Intel) и перетащи поверх старой версии.

[Все изменения относительно 0.2.3](https://github.com/AnnenkovLabs/flecten/compare/v0.2.3...v0.2.4)

## 0.2.3

8 декабря 2026 · Beta

**Flecten 0.2.3 Beta: реактивный харнесс (до 15.5x быстрее на повторных ходах и до 16x на горячих путях с нативным Rust-ускорителем), полная система тем с Obsidian Prism и Minimalism, 96 полноцветных логотипов моделей и 8 критических исправлений в ядре Talker/Worker/Twin.** Приложение открывается в разы быстрее, стартовый бандл похудел в 4.6 раза, а длинные агентные прогоны больше не тонут в накладных расходах между ходами.

### 🔥 Хайлайты релиза

- **Турбо-ускорение харнесса, мгновенный старт и встроенный Rust-ускоритель.** Перенесли полный пакет оптимизаций из `perf/harness-10x`, ускорили холодный запуск десктопа и собрали собственный нативный N-API модуль на Rust с автоматическим фолбэком на TypeScript. Повторное сообщение в связке `Talker/Worker` теперь уходит за **87 мс** вместо **1353 мс** (**в 15.5 раза быстрее**), накладные на ход `todo` упали в **10 раз** (`218 мс -> 22 мс`), 100-ходовый прогон с чтением файлов сжался с **20.6 с** до **6.9 с**, а сайдкар стартует параллельно с окном Electron и готов ещё до отрисовки первого кадра.
- **Система тем оформления: Default, Minimalism и Obsidian Prism.** В **Settings -> Themes** появился полноценный выбор тем, который сразу перекрашивает весь интерфейс, Monaco IDE, встроенный терминал и HTML-сводки. **Minimalism** убирает всё лишнее для чистой работы с текстом и кодом, а **Obsidian Prism** включает авторский визуальный режим с WebGL-шейдерами фона, анимированными маскотами-компаньонами, призматической рамкой композера, колбой контекста и студийным стартовым экраном. Онбординг стал пошаговым: при обновлении с `0.2.2` покажется только новый экран выбора темы, без повторной настройки провайдеров и телеметрии.
- **96 полноцветных логотипов моделей по семействам и лабораториям.** В списке выбора моделей больше нет одинаковых иконок агрегаторов: каждая модель показывает свой фирменный знак семейства (Claude, OpenAI/Codex/Sora, Gemini, Gemma, DeepSeek, Grok, Qwen с отдельной злой иконкой для uncensored/abliterated-сборок, Llama, Mistral, Kimi/K2 Horizon, GLM/Z.AI, MiniMax, ERNIE, Hunyuan, Doubao, Xiaomi MiMo, StepFun, Cohere, Nova, Phi, Nemotron и десятки нишевых лабораторий, включая серии без префикса бренда вроде `Fable 5.2`).
- **Выборочная передача вложений с комментариями от Talker к Worker.** Раньше при делегировании задачи Worker видел только текстовый пересказ от Talker, а скриншоты и файлы пользователя оставались в диалоге. Теперь Talker прикладывает к запуску или уточнению Worker конкретные вложения с пояснением, на что именно смотреть, и медиа-артефакты надёжно доезжают до Worker даже после очистки временных файлов.

### 📈 Сводка боевых замеров: Было -> Стало

| Сценарий | До улучшений (0.2.2 Beta) | После улучшений (0.2.3 Beta) | Чистый выигрыш | Во сколько раз круче |
| --- | --- | --- | --- | --- |
| Talker/Worker: повторное сообщение -> запрос ушёл | 1353 мс | **87 мс** | -93.6% задержки | **В 15.5 раза быстрее** |
| Talker/Worker: новый чат -> запрос ушёл | 1512 мс | **305 мс** | -79.8% задержки | **В 5 раз быстрее** |
| Одна сессия: повторное сообщение | 451 мс | **71 мс** | -84.3% задержки | **В 6.4 раза быстрее** |
| Одна сессия: новый чат | 411 мс | **294 мс** | -28.5% задержки | **В 1.4 раза быстрее** |
| Холодный старт сайдкара (бенч харнесса / с предкомпиляцией байткода) | 800-954 мс | **227-452 мс** | -43.5%..-76% времени | **В 1.8-3.7 раза быстрее** |
| Накладные на ход: `todo` / `edit` | 218 мс / 175 мс | **22 мс / 28 мс** | -89.9% / -84.0% | **В 10 / 6 раз быстрее** |
| Накладные на ход: `read` / `bash` / `grep` / `glob` | 133 / 251 / 178 / 256 мс | **41 / 79 / 60 / 110 мс** | -57%..-69% на ход | **В 2.3-3.2 раза быстрее** |
| Прогон на 100 ходов с чтением файлов | 20.6 с | **6.9 с** | -66.5% времени прогона | **В 3 раза быстрее** |
| Стрим залпом (4000 чанков) / CPU сайдкара (200 чанков/с) | 1034 мс / 2.2 с | **241 мс / 0.74 с** | -76.7% / -66.4% CPU | **В 4.3 / 3 раза быстрее** |
| Стартовый JS-бандл UI / Electron `loadURL -> ready-to-show` | 7.31 МБ / 665 мс | **1.59 МБ / 330 мс** | -78.2% веса / -50.4% | **В 4.6 раза легче / в 2 раза быстрее** |
| Горячие пути бэкенда (токенизатор, словарь, BM25, diff) с Rust-модулем | 3.16 с | **195 мс** | -93.8% CPU | **В 16.2 раза быстрее** |

**Главные инженерные победы:**
- **Никакой лишней работы на каждом ходу:** для замороженных чатов пропускаются повторная сборка системного промпта и холостые проверки git, карта репозитория и git-снимки кэшируются с фоновым обновлением, входящие дельты стрима склеиваются в кадры, а индекс сессий пишется в фоне.
- **Мгновенное открытие десктопа:** сайдкар запускается параллельно с Chromium до готовности окна и с предкомпилированным байткодом, каталог из 8000+ моделей не парсится синхронно на старте, доступ к системному хранилищу ключей идёт асинхронным батчем, а тяжёлые экраны (`IDE`, `Twin`, `Settings`) и словари 7 языков подгружаются лениво.
- **Нативный Rust-модуль без накладных расходов моста:** подсчёт токенов, сопоставление терминов словаря, поиск BM25 и генерация diff перенесены в встроенный крейт `flecten-native` с кэшированным индексом словаря и переиспользуемым UTF-8 буфером, сохраняя полную совместимость через TS-фолбэк.

### ⚡ Улучшения

- **Гибкий выбор оболочки (Shell) в настройках терминала:** Вместо ручного ввода пути в **Settings -> Terminal and tools** появился адаптивный выпадающий список с автоопределением установленных оболочек (включая `/etc/shells` на POSIX и `Git Bash` на Windows), режимом «System default» и отдельным полем «Custom...» для нестандартного бинарника.
- **Деактивация навыков (`skill`) по завершении задачи:** Специализированные навыки теперь можно выгружать прямо посреди сессии, чтобы их ограничения на инструменты не мешали дальнейшей работе.
- **Обновлённая документация и живые переводы README на 7 языков:** Удалены устаревшие документы, пересняты все 7 скриншотов в документации и добавлены полноценные переводы главной страницы на украинский, испанский, португальский (Бразилия), японский и упрощённый китайский языки.

### 🛠 Исправления

- **Worker больше не слепнет на файлах, которые уже читал Talker, а `grep` не прячет символы после компакции:** Talker и Worker получили изолированные трекеры прочитанных файлов, поэтому Worker всегда получает реальный код вместо заглушки `unchanged since earlier read`, а при компакции очищается и кэш показанных символов.
- **Скриншоты и файлы пользователя больше не теряются при делегировании Worker'у:** Вложения передаются в сессию Worker'а с комментариями вместо одного текстового пересказа.
- **Аварийная остановка Worker больше не засчитывается как успешное выполнение:** Сбои по бюджету, циклу повторений, блокировке контекста или отсутствию прогресса честно остаются проваленными вместо фиктивного `accepted`, а критерии приёмки больше не закрываются автоматически первым попавшимся `read` или `glob`.
- **`batch_exec` больше не обходит песочницу ОС и права на `shell`:** Скрипты пакетного выполнения теперь запускаются внутри `bubblewrap`/`Seatbelt` с очищенным списком переменных окружения вместо полного `process.env` и корректно скрываются при запрете `shell`.
- **Спекулятивное чтение файлов во время стриминга реально заработало:** Проверка активных `preToolUse`-хуков больше не отключала предзагрузку файлов из-за всегда присутствующего объекта модулей.
- **Осиротевшие субагенты после Stop больше не блокируют повторный запуск Worker на 30 минут:** Жёсткая остановка принудительно завершает всех активных субагентов, а проверка занятости Worker'а больше не держит сессию в ложном deadlock.
- **Навыки с `allowed-tools` больше не запирают сессию навсегда и не протекают в Worker:** Навык можно корректно деактивировать с фиксацией в журнале сессии, а его ограничения изолированы по ролям.
- **Убраны гонки и спам Twin:** Talker теперь дожидается завершения ревью Worker'а без тройного самоотменяемого `final`-ревью, частота чекпоинтов снижена с каждых 2 инструментов до 6 с пропуском пассивных чтений, добавлены жёсткие лимиты на ходы и ревизии, подключена передача изображений в делегирование и починен учёт расходов и восстановления после удаления мёртвой фазы `prepare`.

### 📦 Перед обновлением

- **Linux AppImage и Windows:** С версий `0.1.2` и новее обновление `0.2.3 Beta` прилетит автоматически через встроенный канал **Beta**.
- **macOS:** Скачай свежий `.dmg` со страницы релиза (под Apple Silicon или Intel) и перетащи поверх старой версии.

[Все изменения относительно 0.2.2](https://github.com/AnnenkovLabs/flecten/compare/v0.2.2...v0.2.3)

## 0.2.2

3 декабря 2026 · Beta

**Flecten 0.2.2 Beta: большой раунд закалки надёжности, скорости стриминга и экономии KV-кэша по всему стеку.** Провели глубокий аудит ядра, провайдеров, песочницы, MCP и десктопной оболочки и закрыли **58 скрытых дефектов** (11 критических, 27 высоких, 20 средних), которые могли ломать долгие чаты, вызовы инструментов и интерфейс под нагрузкой, сохранив **0 уязвимостей** в продакшн-зависимостях.

### 🔥 Хайлайты релиза

- **Стабильный KV-кэш в режиме диалога: больше никакого холодного пересчёта контекста.** Раньше в связке Talker/Worker префикс промпта сдвигался от хода к ходу, а открытие меню `/`, фоновое обновление провайдеров или реконнект MCP размораживали кэш сразу во всех открытых чатах. Теперь роли `Talker` и `Worker` фиксируют стабильный префикс, динамические MCP-инструменты вынесены после статических, фоновые обновления больше не сбрасывают кэш, а для OpenAI/Anthropic-совместимых шлюзов отправляется `x-session-id` - повторные ходы реально попадают в горячий KV-кэш.
- **Плавный стриминг длинных ответов без 100% CPU и утечек GPU.** Каждый пришедший токен больше не перепарсивает весь Markdown с нуля: входящие дельты собираются батчером по кадрам экрана (нулевая задержка первого токена, одна перерисовка на кадр), готовые блоки Markdown кэшируются в LRU-кэше на **512 записей**, свёрнутый блок рассуждений вообще не тратит CPU на парсинг, а 3D-Твин перешёл на единый WebGL2-цикл с автоматической паузой вне экрана и честным освобождением GPU-контекста.
- **Gemini 2.5/3 и OpenAI Responses перестали ломать чаты на вызовах инструментов.** Починено совместное сохранение `functionCall` и `thoughtSignature` в Gemini без порчи подписей, а схемы всех встроенных инструментов теперь автоматически очищаются от неподдерживаемых ключей вроде `exclusiveMinimum` и схлопывают корневые `anyOf`/`oneOf`/`allOf` для Gemini, Anthropic и OpenAI. В OpenAI Responses вырезаются висячие блоки рассуждений после обрыва по `max_output_tokens`, добираются пропущенные вызовы из финального ответа и поддержаны `custom_tool_call`.
- **Неубиваемые длинные сессии: Force Stop без битой истории, анти-кирпич компакции и лёгкий журнал.** Принудительная остановка посреди инструмента сразу закрывает прерванный вызов в памяти без вечного `HTTP 400`; компакция подрезает старые гигантские логи ошибок и гарантирует сжатие даже при переполнении контекста; журнал сессий перестал сбрасывать на диск каждый потоковый чанк `tool.output` с `fsync` и держит не более **32 открытых файловых дескрипторов** с LRU-закрытием.

### 📈 Сводка боевых замеров: Было -> Стало

| Метрика | До улучшений (0.2.1 Beta) | После улучшений (0.2.2 Beta) | Чистый выигрыш |
| --- | --- | --- | --- |
| Подтверждённые скрытые дефекты из глубокого аудита ядра и UI | 58 (11 критических, 27 высоких, 20 средних) | **0 (все 58 закрыты + 9 новых тест-наборов)** | **-100% известных тихих сбоев** |
| Парсинг Markdown при стриминге длинного ответа | Полный перепарсинг на каждый токен (`O(N^2)`) | **1 мутация на кадр + кэш 512 блоков** | **Плавный скролл** без 100% загрузки CPU |
| Открытые файловые дескрипторы журналов сессий | Без лимита (риск `EMFILE` на десятках чатов) | **Жёсткий LRU-лимит 32 открытых лога** | **Ноль утечек дескрипторов** при долгой работе |
| Проверка лимита промпта `> 200 000` символов | Тихий сброс черновика и вечное «Thinking» | **Мгновенное предупреждение на 7 языках** | **Черновик сохраняется**, чат не зависает |

### ⚡ Улучшения под капотом

- **Умный стриминг, ретраи и мультимодальность:** Пустые keepalive-комментарии (`: OPENROUTER PROCESSING`), `ping` и пустые дельты больше не обманывают таймер зависания потока; 10-минутный внешний таймаут корректно уходит в ретрай/failover вместо неизвестной ошибки; стримы безопасно закрываются при прерывании; in-stream ошибки лимитов (`429` / `RESOURCE_EXHAUSTED` / `usage_limit_reached`) и `billing_error` классифицируются точно без пустых повторов при нулевом балансе. Для картинок и PDF усилены лимиты Anthropic/OpenRouter Claude (`3.75 MiB` / `1568px`), добавлена защита от неподдерживаемых форматов (`AVIF`), поиск `%PDF-` в первых 1024 байтах и чистый переход с vision-модели на текстовую при failover.
- **Песочница, терминал, файловые инструменты и Shell Rollback:** `bash` в песочнице уважает `timeoutMs` вместо жёсткого лимита 120 с, сохраняет неинтерактивные `PAGER`/`GIT_PAGER`/`GIT_TERMINAL_PROMPT`, `PWD` и мягкий `SIGTERM` перед `SIGKILL`; `bwrap` пропускает отсутствующие опциональные пути и защищает цель симлинка `.env`; macOS Seatbelt открывает доступ к `/opt/homebrew`, `/usr/local` и общим директориям `git worktree`. Встроенный терминал поддержал `fish` и `nushell`, убрал квадратичное сканирование вывода и заклинивание VT100 на незакрытых OSC-последовательностях. Файловые инструменты сохраняют UTF-8 BOM, понимают `~`, учитывают регистронезависимость macOS и короткие пути Windows 8.3, ограничивают память `grep` и не затирают внешние правки пользователя за последние 2.5 с при `/undo`.
- **MCP, субагенты, мультиоконность и атомарные настройки:** Упавшие `stdio` и HTTP MCP-серверы (включая протухший `mcp-session-id` с `HTTP 404`) детектируются и переподключаются автоматически; длинные инструменты с `notifications/progress` продлевают таймаут вместо обрыва на 60 с; вторичный клиент при краше основного процесса сразу отклоняет зависшие запросы вместо 60-секундного ожидания; `secrets.json` и `flecten.config.json` защищены межпроцессной блокировкой и 3-way мерджем.
- **Устойчивость окна Electron и полировка UI:** При краше рендерера или сбое загрузки окно восстанавливается автоматически (до 2 перезагрузок за 30 с) с резервным диалогом «Перезагрузить / Выйти»; геометрия безрамочного окна не даёт шапке уехать за край экрана при отключении монитора; поддержана вставка `JPEG`/`WebP`/`GIF` из буфера обмена; IDE больше не пересканирует дерево файлов после read-only инструментов; добавлена защита IME (`isComposing`) на всех диалоговых полях ввода и восстановление фокуса во вложенных модалках.

### 🛠 Исправления

- **Gemini 2.5/3 + thinking больше не падает с `HTTP 400` на инструментах:** Исправлена порча `thoughtSignature` на шагах с `functionCall` и убран неподдерживаемый `exclusiveMinimum` из схем 7 встроенных инструментов.
- **Force Stop посреди работы инструмента больше не ломает чат до перезапуска:** Прерванные вызовы закрываются сразу в памяти, а активные субагенты корректно останавливаются и не зависают навсегда в статусе «выполняется» после перезапуска.
- **Переполнение контекста на гигантском логе ошибки больше не кирпичит диалог:** Старые большие ошибки сжимаются до компакции, а при переполнении у провайдера гарантированно срабатывает принудительное сжатие.
- **Отмена выхода («Остаться») при несохранённых вкладках IDE больше не убивает агент в фоне:** Остановка сайдкара и очистка перенесены в `will-quit`.
- **Секреты MCP OAuth и параллельные окна больше не затирают ключи и настройки друг друга:** Сохранение секретов и конфига объединяет изменения под файловой блокировкой.
- **Права доступа, пути и файловые системы:** Базовое правило `deny` больше не перебивает более узкий `pathPrefix`; read-only операции `jobs`/`terminal` остаются доступны при `shell: "deny"`; `edit` отказывается молча перезаписывать неоднозначное fuzzy-совпадение; `syncDirectory` больше не падает на FUSE/NFS/WSL/sshfs; `Escape` в открытой модалке не сбивает ввод в композере.

### 📦 Перед обновлением

- **Linux AppImage и Windows:** С версий `0.1.2` и новее обновление `0.2.2 Beta` прилетит автоматически через встроенный канал **Beta**.
- **macOS:** Скачай свежий `.dmg` со страницы релиза (под Apple Silicon или Intel) и перетащи поверх старой версии.

[Все изменения относительно 0.2.1](https://github.com/AnnenkovLabs/flecten/compare/v0.2.1...v0.2.2)

## 0.2.1

1 декабря 2026 · Beta

**Flecten 0.2.1 Beta доводит ощущения от ежедневной работы и надёжность до блеска: установка модулей сжалась до одного тумблера и перетаскивания папки, текст и курсор снова ощущаются живыми, приложение примерило новый фирменный логотип Prism F, а критическая Windows-уязвимость и вся пачка реальных провайдерских и телеметрийных сбоев из первых боевых прогонов закрыты под ноль.**

### 🔥 Хайлайты релиза

- **Модули без лишних шагов: перетащил папку, щёлкнул один тумблер, и всё работает.** Раньше после установки модуля приходилось отдельно подтверждать доверие, отдельно включать и отдельно активировать интерфейс, а локальные папки - вбивать путём вручную. Теперь каждый свежеустановленный модуль появляется выключенным, а один привычный тумблер (в списке, на карточке и в деталях маркетплейса) сразу подтверждает SHA-256 ревизию, запускает модуль и применяет его интерфейс без 2-секундной задержки синхронизации. Локальный модуль можно просто перетащить мышкой во вкладку **Installed**, выбрать через системный диалог папок или кнопку в шапке **Marketplace**, а если ты случайно указал `module.json` или внешнюю папку после распаковки архива, Flecten сам аккуратно найдёт корень модуля.
- **Плавный скользящий курсор и мягкое проявление ответа при стриминге.** Поле ввода получило физический плавный курсор в фирменном акценте с точным выравниванием под плотность экрана: во время набора он мягко скользит за текстом и не мигает, при скролле или смене окна мгновенно встаёт на место, а при системном режиме пониженного движения уступает место стандартному курсору. В ленте диалога вернулось плавное появление новых блоков при стриминге ответа (`opacity` + сдвиг + мягкий фокус) как в обычном Markdown, так и в живых HTML-сводках, без переанимации уже отрисованных абзацев и истории.
- **Новый фирменный логотип Prism F и больше воздуха в шапке.** Иконка приложения (Windows `.ico`, macOS/Linux PNG, фавикон, значок в Twin, стартовом экране и шапке окна) обновлена на новый залитый геометрический знак **Prism F**, а верхняя панель выросла с `48px` до `54px`, чтобы переключатель `Agent / IDE` не упирался в края окна.
- **Полная зачистка уязвимостей в продакшн-зависимостях (`6 -> 0`) и свежий движок.** Обновлён весь ключевой стек внутри установщика: закрыта критическая уязвимость удалённого выполнения команд на Windows в `cross-spawn` (`7.0.6 -> 7.1.2`, `GHSA-ghv9-86vm-4v8m`, актуально для запуска локальных MCP-серверов через `.bat`/`.cmd`) и все 5 предупреждений XSS-санитизации в `dompurify` (`3.4.18 -> 3.5.0` и внутри `monaco-editor` `0.57.0 -> 0.58.0`) - `bun audit --production` полностью чист (0 уязвимостей на 247 пакетах). Пользователям десктопа ничего доставлять не нужно: обновлённые `Electron 45.3.4 -> 45.5.0`, `Svelte 5.57.3 -> 5.59.2`, `Vite 8.3.8 -> 8.4.0`, `Mermaid 12.3.0 -> 12.4.1`, `Marked 18.2.1 -> 18.4.0` и `Tiptap 3.34.0 -> 3.35.1` уже вшиты в сборку.

### 📈 Сводка боевых замеров: Было -> Стало

| Метрика | До улучшений (0.2.0 Beta) | После улучшений (0.2.1 Beta) | Чистый выигрыш |
| --- | --- | --- | --- |
| Известные уязвимости в продакшн-зависимостях | 6 (`1 critical`, `5 low`) | **0 (247 пакетов, чистый аудит)** | **-100% уязвимостей**, включая RCE на Windows |
| Включение модуля с собственным UI | 3 действия + ожидание до 2 с | **1 тумблер, мгновенное применение** | **В 3 раза меньше кликов** без задержки |
| Проверка отсутствующего API-ключа при обновлении провайдера | 13.8 с ожидания сети до ошибки | **Мгновенно (`< 1 мс`)** | **Без холостого зависания** на мёртвом ключе |
| Высота верхней панели вокруг `Agent / IDE` | `48px` (отступы по `5px`) | **`54px` (отступы по `8px`)** | **Чище посадка** без тесноты у краёв |

### ⚡ Улучшения

- **Удобные мелочи в управлении модулями:** В деталях модуля появилась кнопка **Открыть папку** в системном проводнике, переключение UI-интерфейса и режима разработки переведено на аккуратные тумблеры, а все новые подписи переведены на 7 языков (`en`, `ru`, `uk`, `es`, `pt-BR`, `ja`, `zh-Hans`).
- **Более понятный README с первого экрана:** Английская и русская главные страницы репозитория получили короткие человеческие формулировки по каждому блоку (*«While Talker talks with you, Worker works for you»*) и обновлённые векторные баннеры с логотипом **Prism F**.

### 🛠 Исправления

- **Сброс неподдерживаемого уровня рассуждений при смене модели:** Если переключиться на модель без поддержки рассуждений или без ранее выбранного уровня, интерфейс теперь сам сбрасывает настройку в `auto`, сохраняя `max` и остальные уровни там, где модель их поддерживает.
- **Меньше ложных `unknown_tool_call` у моделей:** Имена инструментов теперь очищаются от лишних пробелов и сверяются без учёта регистра до срабатывания ошибки; добавлены привычные алиасы веб-инструментов (`webfetch`, `fetch`, `fetch_url`, `websearch`, `search_web`) и полей делегирования в `worker`.
- **Точная диагностика сбоев провайдеров и `web_fetch` вместо общих ошибок:** Ошибки обнаружения моделей и все отказы `web_fetch` (HTTP-коды, редиректы, таймауты, сеть, ограничения песочницы) теперь возвращают структурированную причину, а при остановке задачи пользователем отменённые вызовы и прерванные стримы больше не маскируются под сбой провайдера или инструмента.
- **Чистые реальные счётчики потоков и отказ от ложных алертов телеметрии:** Стримы Gemini, Anthropic и OpenAI Responses теперь реально считают кадры, байты и вызовы в потоке (исчезли ложные «пустые ответы»); штатное закрытие окна больше не помечается как падение рендерера, пустая команда `stop` не пишет шумное событие, а встроенные инструменты больше не прячутся под меткой модулей.
- **Повторная установка локального модуля после удаления:** Удаление модуля теперь полностью очищает его управляемую папку на диске, поэтому повторная установка больше не падает с ошибкой существующей директории.

### 📦 Перед обновлением

- **Linux AppImage и Windows:** С версий `0.1.2` и новее обновление `0.2.1 Beta` прилетит автоматически через встроенный канал **Beta**.
- **macOS:** Скачай свежий `.dmg` со страницы релиза (под Apple Silicon или Intel) и перетащи поверх старой версии.

[Все изменения относительно 0.2.0](https://github.com/AnnenkovLabs/flecten/compare/v0.2.0...v0.2.1)

## 0.2.0

1 декабря 2026 · Beta

**Flecten выходит из Alpha и переходит в Beta: это самое масштабное обновление за всю историю проекта.** Talker и Worker слились в один бесшовный поток без служебной шелухи, рядом с чатом заработали опциональный режим **Side by Side**, глобальный терминал по `Ctrl+\`` и встроенные просмотрщики медиа/PDF/SQLite/CSV, прямо в поле ввода появился редактор картинок в стиле Telegram, к агенту подключились **18 поисковых сервисов** и отдельная модель для малых задач, живой 3D-Твин переехал прямо на край композера, а ядро получило мощный апгрейд контекста, кэширования, диагностики, мультиоконности и полноценный Headless CLI.

### 🔥 Хайлайты релиза

- **Единый агентный поток, живые статусы и поиск `Ctrl+F` по чату на уровне Chrome.** Исчезло раздвоение между вкладками Talker и Worker: мысли, вызовы инструментов, живой терминал, диффы и таймеры теперь собираются в единый аккуратный блок работы прямо в ленте диалога, а вся внутренняя координация и служебные чекпоинты спрятаны под капот. На длинных задачах Talker раз в 2.5 минуты выдаёт короткий промежуточный статус прямо по ходу работы, HTML-ответы освободились от лишней рамки и сидят органично на канвасе чата, справа появилась вертикальная мини-карта ходов, а `Ctrl+F` (`Cmd+F`) теперь ищет по всему треду с мгновенной подсветкой через браузерный `CSS.highlights` API, автоматическим раскрытием нужных свёрнутых блоков и поиском внутри HTML-сводок.
- **Настоящие диалоги с агентом и живой трекер задач над композером.** Вместо сухой текстовой паузы агент умеет задавать до 4 структурированных вопросов прямо над полем ввода (как с остановкой работы, так и в фоновом режиме, не прерывая исполнение): с шагами, отметкой «Рекомендуется», мультивыбором, комбо «вариант + свой комментарий» и полным управлением с клавиатуры (`1-9`, стрелки, `Space`, `Enter`, `Esc`). Рядом появилась компактная плашка прогресса задач с кольцом-индикатором и раскрывающимся списком шагов, а карточки `apply_patch`, `web_search`, `lsp`, `glob`, `ask`, `todo` и диагностики вместо сырого текста показывают чистые интерактивные детали.
- **Режим Side by Side, выдвижной терминал `Ctrl+\`` и 6 встроенных просмотрщиков в IDE.** В шапке и настройках `Appearance` появилось переключение между привычными вкладками и режимом **Side by Side**: правая панель держит `Changes`, `History`, `Terminal`, субагентов и модули с перетаскиванием вкладок, закрытием средней кнопкой, кнопкой разворачивания на всю ширину и живым терминалом, который не умирает при смене вкладки. В любом экране приложения по `Ctrl+\`` (`Cmd+\`` на любой раскладке) выезжает глобальная панель терминала (`Ctrl+Shift+\`` открывает новую вкладку). Встроенная IDE теперь открывает не только код, но и **изображения/SVG** (с зумом, панорамированием, шахматкой и переключателем `Просмотр / Код`), **PDF** (нативный PDFium), **видео и аудио** (потоковое воспроизведение с перемоткой и скоростью `0.5x-2x`), **SQLite** (read-only дерево таблиц, пагинация и `SELECT`-запросы) и **CSV/TSV** с поиском и сортировкой.
- **Просмотрщик и редактор картинок в стиле Telegram прямо в композере.** Клик по любой прикреплённой картинке открывает просмотр с зумом и полноценный редактор аннотаций: кисть, маркер, стрелки (`Shift` под 45°), прямоугольник и круг (`Shift` 1:1), текст, **цензура/размытие** с 3 уровнями зерна (`Мелко / Средне / Крупно`), ластик, интерактивная обрезка с размером в пикселях, живой кружок курсора, физические хоткеи `1-8`, `E`, `Ctrl+Z` / `Ctrl+Y` (работают на кириллице) и отправка по `Ctrl+Enter`.
- **Вкладка `Web Search` на 18 сервисов + настраиваемая модель малых задач.** В **Settings -> Providers** добавлен переключатель **AI / Web Search** с 18 готовыми поисковиками (Tavily, Exa, Perplexity, Linkup, Parallel, You, Firecrawl, Jina, Kagi, Valyu, Brave, Serper, SerpApi, Google CSE, Bing, Mojeek, SearXNG, DuckDuckGo) и режимом `Custom`, брендовыми иконками, точной настройкой параметров каждого API, встроенной проверкой поиска и выбором поисковика по умолчанию во вкладке `Models`. Там же теперь задаётся быстрая недорогая модель для малых фоновых задач: она автоматически подписывает любую команду в ленте короткой человеческой фразой из 2-5 слов и сама придумывает и уточняет названия чатов (не трогая те, что ты переименовал вручную).
- **Живой 3D-Твин на поле ввода, отдельная модель и ноль искусственных потолков.** Громоздкий верхний баннер убран: теперь 3D-Твин сидит со свешенными ножками прямо на правом крае композера, дышит, моргает, следит за курсором, реагирует на эмоции прогона и **прикрывает глаза лапками**, когда фокус попадает в поле API-ключа (и любопытно подглядывает, если нажать «показать пароль»). У Twin появилась собственная настройка модели в **Settings -> Models**, а все искусственные потолки на число чекпоинтов, правок, ходов и длину вывода сняты: вместо них работает детерминированная 3-уровневая защита от зацикливания.
- **Мультиоконность на одном проекте, новый онбординг, 7 карточек ошибок и Headless CLI.** Открытие одного и того же проекта во втором окне больше не падает с ошибкой блокировки: локальный сокет-брокер подключает дополнительные клиенты за миллисекунды с бесшовным перехватом лидерства при закрытии первого окна. Добавлены чистый двухшаговый онбординг (подключение API и раздельная настройка технической и продуктовой телеметрии) и 7 тематических карточек с маскотом для не-ретраимых ошибок (ключ, права, баланс, лимит контекста, политика контента) с прямой кнопкой решения. Для автоматизации и бенчмарков появился полноценный консольный режим `flecten` (`headless`, `acp`, `rpc`, экспорт `text`/`json`/`stream-json`/`atif`) и адаптер **Harbor**.

### 📈 Сводка боевых замеров: Было -> Стало

| Метрика | До улучшений (0.1.9) | После улучшений (0.2.0 Beta) | Чистый выигрыш |
| --- | --- | --- | --- |
| Описание инструмента `done` в контексте | 873 символа | **370 символов** | **-58%** (в 2.4x компактнее) |
| Описание инструмента `context` в контексте | 929 символов | **432 символа** | **-53%** (в 2.15x компактнее) |
| Описание инструмента `memory` в контексте | 731 символ | **482 символа** | **-34%** (в 1.5x компактнее) |
| Встроенные поисковые сервисы в настройках | 0 (только DuckDuckGo / env) | **18 сервисов + Custom** | **Полноценный веб-поиск из коробки** |
| Типы встроенных просмотрщиков в IDE | 1 (только текст/код) | **6 типов** (код, фото/SVG, PDF, видео/аудио, SQLite, CSV) | **В 6 раз шире** работа с файлами без выхода из IDE |
| Рендер 3D-Твина на малом канвасе | `1x` (`96x96`), пропуски SDF | **`3x` SSAA (`288x288`)**, точный SDF на каждом из 16 шагов | **Чистый контур** без ряби и z-fighting |
| Захват вывода `bash` внутри OS-песочницы | 2 MiB только начало (терялся хвост) | **1 MiB начало + 1 MiB скользящий хвост** | **Стектрейсы в конце сборок** больше не пропадают |
| Скачивание 404 / бинарников в `web_fetch` | Выкачка до 2 MiB в память | **Отмена по заголовкам (0 байт тела)** | **-100% мусорного трафика** на ошибках |
| Лимит и размер картинок в запросе к модели | Без потолка (риск `HTTP 400`) | **Максимум 16 картинок** + провайдерный авторесайз | **Стабильный vision** на длинных диалогах |
| Доставка телеметрии после обновления | `enabled: false`, 0 событий при выходе | **Автомиграция + сброс буфера до 1.5 с** | **100% доставка** стартовых и финальных событий |

### ⚡ Улучшения под капотом, в ядре и в интерфейсе

- **Максимум кэш-хитов и умная компакция контекста:** Системный промпт жёстко разделён на замороженный кэшируемый префикс и динамический хвост с Git-снимком; для Anthropic поддержаны 2-блочный `system` и опциональный `1h` TTL кэша, для OpenRouter Claude - multipart `cache_control`, для reasoning-моделей OpenAI - роль `developer`, для Gemini - склейка соседних `user`-сообщений. Компакция по команде `context(op: "compact")` теперь идёт поверх тёплого KV-кэша без холодного пересчёта и с плавным продолжением работы без лишних пересказов, добавлен `rewind` для отката тупиковых веток, при `context_length_exceeded` включается двухэтапное и чанковое сжатие с сохранением свежего хвоста, а pre-LLM `microcompact` и авто-восстановление рабочего набора (активный `todo` + до 5 рабочих файлов) держат длинные задачи в форме.
- **Быстрый цикл и адаптация под каждую модель:** Компилятор профилей подбирает оптимальный режим под семейство модели: GPT-5+/Codex получают `apply_patch` (сохраняя `write` для новых файлов) и режим **Reasoning Sandwich** (максимум рассуждений на планировании и верификации), Claude/Gemini - `edit`/`write`, а открытые модели (DeepSeek, Qwen, Llama, Mistral, локальные) - точные строковые якоря `Hashline` (`LINE:HH|`). Безопасные чтения (`read`, `grep`, `glob`) запускаются спекулятивно ещё во время стриминга ответа, мутации перешли с глобальной блокировки на пофайловые мьютексы, а 5-сигнатурный анти-застреватель, короткие рефлексии при сериях ошибок и спасение готовых вызовов при обрыве по `max_tokens` не дают агенту буксовать на месте.
- **Прокачка всех инструментов и диагностики:** Появился интерактивный **`lsp`** (поиск определений, ссылок, типов и диагностики по имени символа с автоматическим фолбэком на `tsserver` и поддержкой `clangd`, `svelte`, `zls`, `solargraph`, `intelephense`) и **`batch_exec`** для пакетных JS/TS-скриптов разведки в песочнице с полным соблюдением прав и хуков. В `edit` заработал 9-ступенчатый fuzzy-матчер, в `apply_patch` - инлайновые `@@`-якоря и `*** End of File`, после каждой правки модель мгновенно видит дельту ошибок и чеклист затронутых вызывающих файлов (**Ripple-Effect**), а на старте подгружается компактная карта репозитория (`Repo Map`). В `read` добавлены директории, `.ipynb`, PDF, чтение с конца (`offset < 0`), подсказки Левенштейна при опечатках и дедупликация повторных чтений; `glob` сортирует файлы по свежести (`mtime`), `grep` пропускает lockfile'ы и `*.min.*`, `bash` автоматически ставит неинтерактивные переменные и сворачивает шумный вывод, `terminal` понимает виртуальный VT100-экран и детектирует ожидание ввода, а `web_fetch` чистит HTML в Markdown без регексов.
- **Провайдеро-умное масштабирование картинок (чистый JS, без нативных бинарников):** Встроен лёгкий конвейер на `node:zlib` + `jpeg-js` `0.4.4` с выравниванием под тайлы OpenAI (`512px`), Gemini (`768px`), GPT-5 (`32px`) и Claude (`28px`), коррекцией EXIF-поворота, поддержкой 16-битных PNG, укладкой под лимит Anthropic (`<= 3.75 MB` raw) и кэшем по SHA-256 без изменения оригинальных файлов. Пользователям десктопа ничего доставлять не нужно: всё уже вшито внутрь установщика.
- **Инструкции, временные файлы, хуки и безопасность:** Поддержаны `CLAUDE.local.md`, `@import` и `.flecten/rules/*.md` / `.claude/rules/*.md` с привязкой к путям; агенту из коробки открыт доступ к системной временной папке (`/tmp`, `%TEMP%`), добавлены хуки `postToolUseFailure`, `postCompact` и перезапись `updatedInput`/`updatedOutput`. Закрыты потенциальные векторы атак: действия из HTML-сводок принимаются только по приватному `MessageChannel` от реального клика пользователя, в `web_fetch` закрыт SSRF на локальные и приватные адреса с проверкой редиректов, в macOS Keychain секреты передаются через `stdin` вместо `argv`, а IDE-просмотрщик блокирует чтение `secrets.json` и `.flecten-migration`.
- **Детали интерфейса и 7 языков:** В очереди сообщений появилась кнопка `↑` («Отправить сейчас») для срочной доставки в тред, в Markdown и чате стали кликабельны ссылки на файлы с диапазоном строк (`:50-55`, `#L50`), добавлены «Открыть в файловом менеджере», «Копировать путь» и экспорт чата в Markdown, `ProjectPicker` стал компактным (окно активных проектов за 30 дней без длинных путей), панель композера выровнена по одной линии с мягким ирисовым бликом при фокусе, а переключение между UI модуля и штатным интерфейсом перенесено на `Ctrl+Shift+F12` (`Cmd+Shift+F12`) без плавающей кнопки. Все новые разделы переведены на 7 языков (`en`, `ru`, `uk`, `es`, `pt-BR`, `ja`, `zh-Hans`).

### 🛠 Исправления

- **Доставка телеметрии у обновившихся пользователей и при закрытии приложения:** Исправлены 4 проблемы из `0.1.9`: одноразовая миграция схемы перевела старый автосохранённый `enabled: false` на осознанный выбор, стартовое событие уходит сразу без 15-секундной задержки, закрытие окна даёт агенту до 1.5 с на чистый сброс буфера, а параллельные отправки больше не теряют хвост очереди.
- **Кнопка `Stop` больше не залипает после остановки задачи:** Принудительная остановка теперь корректно гасит фоновые проверки Twin и активную фазу приёмки, сразу возвращая композер в готовое состояние.
- **Поведение Twin: первое лицо, привязка к текущей сессии и отсутствие дублей:** Twin больше не скатывается в третье лицо в инструкциях, при отправке на доработку больше не создаёт пустую сиротскую сессию и не дублирует текст последнего ответа в доказательствах.
- **3D-Твин: правильный поворот к курсору и чистый мех без мерцания:** Исправлена инверсия горизонтального угла (`yaw`), из-за которой Твин отворачивался от курсора, а на малом канвасе устранены рябь и z-fighting на контурах и лапках.
- **Исчезло дублирование блока `Worked · Thought for ...` под ответом:** Отдельный трекер владельца рассуждений гарантирует, что сводка работы всегда остаётся строго над ответом как в живом стриме, так и после перезагрузки чата.
- **Актуализация моделей сразу обновляет список у поля ввода:** `Refresh from API` теперь удаляет пропавшие из API модели, безопасно переключает сломанную активную модель и мгновенно обновляет дропдаун моделей в композере без перезапуска приложения.
- **Переполнение контекста, пустые reasoning-ходы и надёжность провайдеров:** Ошибки переполнения от Anthropic и Gemini теперь корректно запускают автоматическое сжатие контекста; ход модели только с рассуждениями без текста и вызовов больше не завершает задачу молча; `openai-chat` перестал одновременно слать конфликтующие `thinking` и `reasoning_effort`; алиасы инструментов проверяются до ошибки `unknown_tool_call`; состояние `failover` изолировано между параллельными запросами.
- **Права файлов, Windows-переименования и утечки ресурсов:** Правка скриптов через `edit`/`write` больше не сбрасывает права `+x`; `apply_patch` делает `fsync` и корректно меняет регистр имён на Windows; закрытые терминалы и временные папки вложений очищаются без утечек; быстрое переключение проектов защищено от гонок; в связке Talker+Worker починен скачущий `ContextMeter` и `/compact` теперь сжимает контекст полностью.

### 📦 Перед обновлением

- **Linux AppImage и Windows:** С версий `0.1.2` и новее обновление `0.2.0 Beta` прилетит автоматически через встроенный канал **Beta**. При первом открытии после обновления провайдеры сохранятся, а на экране один раз появится короткая настройка раздельной телеметрии.
- **macOS:** Скачай свежий установщик со страницы релиза. Статус платформенных подписей явно указан в файлах релиза.

[Все изменения относительно 0.1.9](https://github.com/AnnenkovLabs/flecten/compare/v0.1.9...v0.2.0)

## 0.1.9

23 ноября 2026 · Alpha

**Flecten 0.1.9 доводит до идеала работу с кастомными провайдерами, агрегаторами и прокси по всем четырём протоколам, добавляет режим «Авто» с объединением нескольких протоколов под одним провайдером и встраивает анонимную zero-PII телеметрию отказов на PostHog EU Cloud с нулём новых зависимостей.** Вставляй в поле адреса хоть целую команду `curl` или голый домен с опечаткой: Flecten сам очистит URL, пропингует живые маршруты, объединит Claude, Gemini и OpenAI-модели одного шлюза в один провайдер с одним ключом и перестанет ронять рабочие модели на нестандартных SSE-ответах.

### 🔥 Хайлайты релиза

- **Режим «Авто» и единый мультипротокольный провайдер.** При добавлении своего сервера больше не нужно угадывать между OpenAI Chat, Responses, Anthropic и Gemini и плодить по 2-3 дубля одного шлюза. Режим **Авто** (теперь выбран по умолчанию) параллельно сканирует модели и лёгким `POST`-пингом на `0` токенов проверяет живые маршруты. Если на одном шлюзе часть моделей живёт на Anthropic, а часть на OpenAI или Gemini, Flecten объединяет их в **один** провайдер с общим ключом и единым списком: Claude автоматически идёт на нативный `/v1/messages`, Gemini на `/v1beta`, остальные на OpenAI Chat/Responses.
- **Умная очистка Base URL прямо при вставке.** Вставляй в поле API URL что угодно из документации или терминала: полную команду `curl https://... -H ...`, переменную окружения `OPENAI_BASE_URL="..."`, Markdown-ссылку, домен без схемы или с опечаткой (`ttps://`, `https:///host`, `/v1/v1`) или полный путь эндпоинта (`/chat/completions`, `/responses`, `/messages`, `:streamGenerateContent`). Flecten сам подставит `https://` (или `http://` для `localhost` и локальных сетей), вычистит мусор, обрежет хвост эндпоинта, использует его как подсказку протокола и сразу покажет превью `Will use ...`.
- **Капитальный ремонт совместимости всех 4 протоколов на 155 реальных HTTP/SSE-запросах.** Проведён живой аудит реального сайдкара на сторонних шлюзах и прокси: вылечены 20+ несовместимостей OpenAI Chat, OpenAI Responses, Anthropic и Gemini, из-за которых харнесс раньше сам валил рабочие модели с ответом `HTTP 200` (на `null`-полях, пустых заглушках `function_call`, повторяющихся именах функций `readread`, параллельных `tool_calls` с `index: 0`, ошибках внутри SSE-стрима и лишних параметрах вроде `tool_choice` при пустом списке инструментов).
- **Нативная анонимная zero-PII телеметрия и диагностика отказов (PostHog EU Cloud).** Встроен легковесный клиент с нулём новых npm-зависимостей и строгим allowlist-фильтром: фиксируются только технические сигналы стабильности (причины сбоев инструментов и провайдеров, `http_status`, TTFT, кэш-хит, краши сайдкара, зависания окна, статусы автообновления). Никогда не уходят промпты, код, пути, имена проектов, домены, секреты и сырые тексты ошибок. В **Settings -> About** появился чистый тумблер включения/выключения с карточкой статуса, анонимным ID (`anon_...`) и кнопкой тестового события; уважаются `DO_NOT_TRACK=1` и `FLECTEN_TELEMETRY=0`.

### 📈 Сводка боевых замеров: Было -> Стало

| Метрика (живой аудит 155 реальных HTTP/SSE-запросов) | До улучшений (0.1.8) | После улучшений (0.1.9) | Чистый выигрыш |
| --- | --- | --- | --- |
| Проблемные модели OpenAI Chat на стороннем шлюзе (`read` + точный ответ) | 0 из 6 моделей | **6 из 6 моделей** | **100% прохождение** вместо отказов |
| Discovery моделей на агрегаторе (OpenAI Chat) | 46 моделей, 0 из 46 с ценами и флагами | **51 модель** (+5 флагманов), **51 из 51** с ценами и флагами | **+5 флагманов** и 100% метаданных |
| Discovery на Anthropic с URL вида `.../v1` | `HTTP 404` (`/v1/v1/models`) + 11 не-чатовых моделей | **`HTTP 200`**, **0** не-чатовых моделей (видео/картинки/эмбеддинги отсеяны) | **Чистый список** с первой попытки |
| Лишние запросы переводчика на встроенные английские инструкции перед стартом | 3 холостых запроса (~6 с задержки) | **0 лишних запросов** | **-6 с** задержки на старте задачи |
| Бюджет токенов на проверку подключения (`Test connection` / `Probe`) | 256 токенов (резал думающие модели) + зависания >55 с | **1024 токена** + быстрый таймаут без ретрай-каскада | **Надёжный тест** даже для reasoning-моделей |
| Чистота исходящих запросов (39 контрольных вызовов) | Лишние `tool_choice`, `prompt_cache_key`, неподписанный `thinking` | **0** лишних параметров и утечек по всем 4 протоколам | **Ноль ложных `HTTP 400`** от строгих API |

### ⚡ Улучшения под капотом и в интерфейсе

- **Обновлённая модалка добавления провайдера:** Поля **API URL** и **API Key** подняты наверх, протокол по умолчанию стоит в **Auto**, при вставке URL сразу показывается итоговый нормализованный адрес, а после добавления уведомление перечисляет объединённые протоколы и число найденных моделей.
- **Умный выбор модели для `Test connection`:** Проверка подключения больше не бьёт в первую попавшуюся по алфавиту модель: приоритет отдаётся активной и чат-моделям с поддержкой `tools`, а при модельной (не провайдерской) ошибке автоматически пробуется запасная модель.
- **Структурированный JSON в Twin:** Решения и извлечение фактов в Twin теперь запрашивают строгий `json_schema` (вместо прозы и лишнего повторного круга) с автоматическим фолбэком, если конкретный прокси возвращает `400`/`422`.
- **Точная классификация ошибок и переводы на 7 языков:** События ошибок ядра и инструментов несут структурированные причины (`unknown_tool`, `mcp_inactive`, `invalid_args`, `sandbox`, `http_status`, `providerCode`, `errno`, `attempts`, `repaired`), а все новые строки провайдеров и телеметрии переведены на 7 языков (`en`, `ru`, `uk`, `es`, `ja`, `pt-BR`, `zh-Hans`).

### 🛠 Исправления

- **Стриминг OpenAI Chat на нестандартных прокси:** Исправлены падения на `null`-полях чанков, вызовах инструментов без `index`, пустых хвостовых кадрах перед `usage`, пустых заглушках `function_call`, раннем `finish_reason: "stop"` до текста, склейке повторяющегося имени функции (`readread`), перезаписи параллельных `tool_calls` с `index: 0` и разными `id`, потере `reasoning` рядом с пустым `reasoning_content: ""` и вызовах инструментов без аргументов.
- **Честные ошибки внутри `HTTP 200` SSE-стрима:** Вместо фальшивого «missing `[DONE]`» и 1-2 минут бесполезных ретраев прокидывается реальное сообщение провайдера и точный класс ошибки; расширено распознавание кодов перегрузки и лимитов агрегаторов (`upstream_rate_limited`, `overloaded_error`, `service_unavailable`).
- **Чистые запросы и парсинг в Anthropic, OpenAI Responses и Gemini:** Убраны `tool_choice`/`toolConfig`/`parallel_tool_calls` при пустом списке `tools`, утечка `prompt_cache_key` на сторонние шлюзы, дубликаты заголовков `Authorization`/`authorization`, отправка `thinking` моделям с `reasoning: false` и реплей неподписанного `thinking` (`signature: ""`); исправлена обработка дельт без `index` и незакрытых `tool_use` в Anthropic, дублей `tool_call` и `response.completed.output` в OpenAI Responses, а также сохранение `functionCall.id`, `reasoningBudget` и обработка `MALFORMED_FUNCTION_CALL` в Gemini.
- **Таймаут тишины стрима и discovery флагманов:** `idleTimeoutMs` теперь масштабируется от пользовательской настройки `transport.timeoutMs` вместо жёстких 60 с; discovery больше не удаляет рабочие флагманы с `maxOutput > context` (аккуратно поджимает `maxOutput` к контексту) и считывает цены `*_per_1m_usd` и флаги возможностей агрегаторов.

### 📦 Перед обновлением

- **Linux AppImage и Windows:** С версий `0.1.2` и новее обновление прилетает автоматически через встроенный канал **Beta**. Для версий `0.1.0` и `0.1.1` нужна однократная ручная установка.
- **macOS:** Скачай свежий установщик со страницы релиза. Статус платформенных подписей явно указан в файлах релиза.

[Все изменения относительно 0.1.8](https://github.com/AnnenkovLabs/flecten/compare/v0.1.8...v0.1.9)

## 0.1.8

23 ноября 2026 · Alpha

**Flecten 0.1.8 переводит встроенную IDE на движок Monaco Editor, приносит многовкладочный терминал с реальным системным шеллом и живыми вкладками агента, учит ИИ-агента действительно предпочитать быстрые встроенные инструменты разведки вместо shell-команд, показывает живые рассуждения Worker прямо в чате и доводит до ума работу на Windows.** Добавились вкладка **Appearance** с шестью живыми ползунками, бесшовный **Continue** без мусорного `/continue` в ленте, 3D-история промптов по стрелкам `↑`/`↓` и два встроенных системных скилла (`self-config` и `convert-plugin`).

### 🔥 Хайлайты релиза

- **Встроенная IDE переехала с CodeMirror 6 на Monaco Editor 0.57 (полный VS Code feel).** Вместо простого текстового редактора внутри Flecten теперь работает движок VS Code с кастомной темой Flecten Dark и подсветкой 45+ языков: плавный курсор и скролл, миникарта (автоскрывается на узких панелях), Sticky Scroll, цветные пары скобок, направляющие отступов, фолдинг на gutter, хлебные крошки с текущим AST-символом функции или класса, мультикурсор (`Alt+Click`, `Ctrl+D`, `Ctrl+Shift+L`), встроенный Find/Replace (`Ctrl+F` / `Ctrl+H`), живая синхронизация сплит-редакторов, мгновенный полнотекстовый поиск по проекту (`%`) с автоматическим пропуском `node_modules` и бинарников, встроенный `GitDiff` и новая нижняя строка состояния (ветка Git, статус сохранения, строка/колонка, число курсоров и выделенных символов, переключение табуляции `2/4`). Убраны лишняя секция `Open Editors` и нижняя плашка, уплотнены шапка и композер правого сайдбара, а тяжёлые фоновые LSP-воркеры намеренно отключены, чтобы файлы открывались мгновенно и без ложных красных подчёркиваний.
- **Многовкладочный Terminal Workbench: настоящий системный шелл + живые PTY-вкладки агента.** Старую одиночную панель сменил полноценный терминальный хаб в стиле VS Code/Cursor: пользовательские вкладки стартуют в твоём настоящем системном шелле (`fish`, `zsh`, `bash`, `nu`, `sh` на Linux/macOS; `pwsh`, `powershell`, `cmd.exe`, Git Bash и WSL на Windows) с автоопределением профилей, полноценным job control (`Ctrl+C`, `Ctrl+Z`, `fg`/`bg`, `vim`, `htop`, `fzf`), поиском по буферу, кликабельными ссылками на файлы с переходом к строке в IDE и мгновенным push-стримингом вместо опроса каждые `150 мс`. Терминалы самого агента (`✦ Terminal ...`) открываются в той же панели как живые вкладки (можно наблюдать в реальном времени и печатать, поддерживаются именованные параллельные вкладки вроде `dev-server` и `tests`), оставаясь при этом в изолированном POSIX-шелле внутри песочницы, чтобы команды моделей не ломались в `fish` и не видели секреты хоста.
- **Агент реально использует быстрые встроенные `grep`, `read` и `glob` вместо `bash` и `terminal`.** Раньше модели по привычке лезли искать код через медленные последовательные shell-команды, теряя параллельность и ранжирование. Теперь тройка разведки (`read`, `grep`, `glob`) поднята единым блоком в начало списка инструментов с честным раскрытием их преимуществ (символьное ранжирование, авто-раскрытие определений, родительские сигнатуры, BM25, прямая готовность к `edit` без повторного `read`), в `grep` появился многострочный поиск (`multiline`), а авторемонт на лету переводит популярные алиасы из других харнессов (`code_search`, `grep_search`, `file_path`, `fixed_strings`, `files_with_matches`, `head_limit`) без ошибок валидации. Параллельно Talker перестал навязывать Worker шаблонные RL-чеклисты верификации в каждом брифе и ставит задачи по существу: вкус, замысел и ощутимый результат.
- **Живые рассуждения Worker прямо в чате + бесшовный `Continue` без `/continue`.** Когда Talker не думает, мысли Worker теперь отображаются в основной ленте `Conversation` в точном хронологическом порядке рядом с вызовами инструментов (с живым превью во время стрима и компактным сворачиванием `Thought for ...` после завершения), а рядом с индикатором активности тикает живой таймер шага: длинные фазы `reasoning: "max"` больше никогда не выглядят зависанием. А нажатие **Continue** теперь действительно продолжает остановленный прогон с того же места, не засоряя ленту фейковым сообщением `/continue`, не ломая список сессий и не подмешивая системный мусор в Twin и память.
- **Вкладка `Appearance` (6 живых ползунков) и 3D-история промптов по стрелкам `↑`/`↓`.** В настройках появился отдельный раздел **Appearance** с мгновенным применением и кнопкой сброса: **Interface scale**, **Text scale** (`75-150%`), **HTML summary scale** (`75-150%`), **Chat width** (`620-1120 px`), **Code text size** (`11-22 px`) и **Terminal font size**. В композере заработала история до 100 прошлых промптов на проект: листай запросы стрелками вверх/вниз с быстрой вертикальной 3D-анимацией (`165 мс` вход / `115 мс` выход, в серии нажатий `125/90 мс`) и сохранением всех `@`-упоминаний файлов.
- **Два встроенных скилла из коробки (`self-config` и `convert-plugin`) с ленивой подгрузкой.** Встроенный `self-config` (6 тематических плейбуков) позволяет агенту самостоятельно разбираться в настройках Flecten, провайдерах, правах, MCP, хуках и диагностике, выдавать кликабельные ссылки `flecten://settings/...` и строго соблюдать запрет на запись ключей открытым текстом. А `convert-plugin` портирует плагины из **Pi**, **Oh My Pi (OMP)**, **OpenCode 1**, **OpenCode 2** и **DeepSeek Harness (DSH)** в нативные модули, скиллы, хуки или сабагенты Flecten, сначала проверяя, нет ли нужной функции в Flecten уже нативно. Справочники подгружаются лениво по запросу и не раздувают системный промпт.

### ⚡ Улучшения под капотом, на Windows и в интерфейсе

- **Большая починка Windows от запуска до ConPTY:** Встроенный агент `flecten-agent.exe` и `bun.exe`/`bun.cmd` находятся регистронезависимо (включая стандартные каталоги установки) и стартуют скрытно (`windowsHide`) без мелькания чёрных консольных окон, а при выходе дерево процессов чисто завершается через `taskkill`, не оставляя зависших блокировок. OS-песочница на Windows по умолчанию выключена во всех режимах доступа до появления нативного AppContainer (на Linux и macOS изоляция остаётся включённой по умолчанию), чтобы команды агента работали из коробки. Исправлены системные переменные в терминале и теневом Git, `.cmd`-хелперы авторизации, поиск реального `python`/`py -3` для локального голоса в обход заглушки Microsoft Store, зарезервированные имена устройств (`CON`, `NUL`, `COM1..9`, `LPT1..9`), case-only переименования в патчах, нормализация `\n -> \r\n` в ConPTY и защита от запуска из `System32` через меню Пуск.
- **Миграция редактора `CodeMirror 6 -> Monaco Editor 0.57.0`:** Вычищены 11 пакетов `@codemirror/*` и `@lezer/highlight`, добавлен единый `monaco-editor 0.57.0` с общим пулом моделей и освобождением памяти при закрытии вкладок. Пользователям десктопа ничего доставлять не нужно: всё уже внутри установщика.
- **Чистая вкладка `Settings > Access` и меньше визуального шума в ленте:** Убран дублирующий блок `Require manual approval`, пункт `Destructive actions` перенесён в общую карточку разрешений, `SavedRules` поднят наверх вкладки, убран дубль переключателя сети в песочнице. У успешно завершённых вызовов инструментов в ленте больше нет лишнего бейджа `Finished` / `Готово`: остаются только время выполнения и стрелка раскрытия.
- **Словарь интернет-культуры и обновлённый `AI slop`:** Встроенный словарь пополнился разделом интернет-культуры (`Brainrot`, `Funk` с поджанрами и ремиксами, `Dreamcore / Liminal music`, `Эдит`), а статья `AI slop` расширена на шаблонный ИИ-дизайн интерфейсов, видео, тексты, музыку и игры, чтобы Talker с полуслова понимал просьбу «сделай без ИИ-слопа».
- **Обновлённые EN/RU README с доступностью для ИИ-агентов и скринридеров:** Свежие скриншоты, парные светлые/тёмные SVG-диаграммы, отдельный акцент на откате команд (не только файлов), подробные `alt`-описания и свёрнутые текстовые эквиваленты всех схем; все новые строки UI переведены на 7 языков.

### 🛠 Исправления

- **Прокрутка вверх в чате больше не лагает и не отпрыгивает обратно вниз:** Убраны конфликты автопривязки к низу ленты и синхронные замеры геометрии на каждый пиксель прокрутки.
- **Ошибка в одной модели провайдера больше не блокирует сохранение настроек:** Пустой `reasoningBudget` в режиме `budget` теперь корректно разрешён как автобюджет (например, у `Qwen 3.7 Max`), отсекаются невалидные отрицательные минимумы, а сбойная модель откатывается к прошлой валидной версии с уведомлением, не запирая кнопку `Save`.
- **Контекстное меню ПКМ в Monaco IDE стало читаемым:** Тёмная тема Flecten проброшена в переменные Shadow DOM редактора, поэтому меню больше не открывается прозрачным.
- **Сверхдлинный reasoning-стрим больше не ломает реплей событий:** Смежные дельты стрима склеиваются при превышении лимита событий на прогон (проверено на реальном стриме `36k+` reasoning-токенов), не вытесняя структурные события шага.
- **Точный `grep` без слепоты BM25 и с поддержкой внешних папок:** Стоп-слова вроде `how`/`to` больше не забивают кандидаты файлами документации, режим `literal: true` строго возвращает только точные совпадения без нечёткого fallback, а поиск во внешних подключённых папках больше не теряет авто-раскрытие определений и трекинг чтений для `edit`.
- **Устойчивый старт при удалённой папке проекта и регистронезависимый `ReadTracker`:** Если прошлый проект пропал с диска или диск отключён, приложение безопасно переключается на рабочий каталог по умолчанию; на Windows правка уже прочитанного файла больше не отклоняется из-за разного регистра пути.

### 📦 Перед обновлением

- **Linux AppImage и Windows:** С версий `0.1.2` и новее обновление прилетает автоматически через встроенный канал **Beta**. Для версий `0.1.0` и `0.1.1` нужна однократная ручная установка.
- **macOS:** Скачай свежий установщик со страницы релиза. Статус платформенных подписей явно указан в файлах релиза.

[Все изменения относительно 0.1.7](https://github.com/AnnenkovLabs/flecten/compare/v0.1.7...v0.1.8)

## 0.1.7

21 ноября 2026 · Alpha

**Flecten 0.1.7 пересобирает архитектуру Talker + Worker, пролечивает 17 глубинных багов рантайма и превращает Twin в настоящего цифрового двойника.** Связка двух агентов освободилась от многоэтажной канцелярии: `Talker` компилирует твой сленг через словарь и память в плотный бриф с дословной цитатой и запускает `Worker` за 1-1.5 секунды, ручное сжатие `compact` выкинуло обязательное открытие страниц и отдельную приёмку критериев, движок переживает сетевые обрывы и `max_tokens` без потери готовых шагов, а **UI** получил вылизанные концентрические отступы, единую сетку моделей, карточный словарь, мгновенно закрывающиеся по повторному клику меню и живой 3D-пузырь Twin с реймарченным мехом на GLSL.

### 🔥 Хайлайты релиза

- **Реактивный дуэт Talker + Worker без анкет и бумажной волокиты.** Раньше простая правка превращалась в эстафету из 8 кругов: восьмиэтажная анкета от Talker, принудительный `context begin` перед первым чтением, отключение параллельности и отдельный ход на закрытие каждого пункта критериев. Теперь `Talker` работает смысловым компилятором (переводит сленг и отсылки через словарь, память и историю в один плотный инженерный бриф с твоей дословной цитатой), `Worker` с нулевой секунды бросается в код, а при финише движок сам привязывает реальные успешные вызовы инструментов к требованиям `tool_result` (и всё равно блокирует завершение без настоящей проверки). На границе законченного большого этапа остаётся один ручной вызов `compact` (или `context` с `op: "compact"`), а короткие задачи закрываются напрямую без единого служебного раунд-трипа.
- **Twin стал твоим боевым клоном в 3D-мехе и больше не стоит шлагбаумом между агентами.** Посреднический слой Twin, тормозивший старт Worker и срывавший задачи из-за твоих уточнений в чате, полностью вырезан. Теперь Twin сидит тихо в фоне как отдельный живой агент (`actor: "twin"`) с базовыми `read`, `grep` и `glob`: он непрерывно впитывает твои реакции, правки и раздражения прямо на лету (`twin.observe`), сверяет обещания из финального саммари с реальным кодом и врывается прямо в тред твоим голосом на чекпоинтах или после халтурного отчёта. Все его сообщения приходят в чат внутри 3D WebGL2-пузыря с реймарченным мехом по контуру, а профильный потолок вырос с 64 до 200 черт.
- **Обучение Twin по 10 харнессам без потолков и с мгновенным стартом.** К девяти источникам добавился **Command Code** (включая полную глобальную и проектную иерархию `.commandcode/taste`), а импортёры теперь вытягивают не только сессии, но и сохранённую память с правилами проектов (`CLAUDE.md`, `AGENTS.md`, `mnemopi.db`, `instruction_entry`, `kilo.db` до 8 GiB, `.flecten/memory.json` и др.), отсекая ветки субагентов, воркеров и системный шум. Искусственные лимиты в 100 сессий / 160 сообщений / 64 000 символов сняты (идут батчи ~120 сообщений / ~80 000 символов с инкрементальным сохранением и защитой от единичных сбоев), добавлены выбор модели обучения, `reasoning` и варианта, предупреждение о расходе API и фоновая лента агентного разбора. 30-40-секундное подвисание перед стартом обучения исчезло за счёт переиспользования просканированных источников, параллельной асинхронной распаковки `.zst` и SQL-фильтрации текста.
- **Тотальная полировка UI: концентрические радиусы, сетка моделей и карточный словарь.** Весь интерфейс выровнен по единой системе геометрии (`outer = inner + padding`), динамические счётчики и таймеры переведены на `tabular-nums`, а проблемные экраны перестроены начисто: в настройках **Models** поля `Model`, `Reasoning level` и `Model variant` встали в ровную сетку без перекосов и ложного ховера всей строки, раздел **Dictionary** (ранее «Memory and dictionary») превратился из стены текста в удобные раскрываемые карточки с превью в 2 строки, бейджами категорий (`+N`), счётчиками вкладок и датой обновления, а все выпадающие меню и поповеры теперь честно закрываются повторным кликом по своей кнопке без повторного открытия при отпускании мыши.

### 📈 Сводка боевых замеров: Было -> Стало

В теории:

| Метрика | До улучшений (0.1.6) | После улучшений (0.1.7) | Чистый выигрыш в % | Во сколько раз круче |
| --- | --- | --- | --- | --- |
| Задержка от твоего сленг-промпта до первого действия в коде | 4 - 7 с (восьмипольная анкета + обязательный старт страницы) | 1 - 1.5 с (плотный смысловой бриф + мгновенный старт Worker) | -78.0% времени на раскачку | **В 4.5 раза быстрее** старт работы |
| Потери токенов на координацию и ручную приёмку | 8k - 15k токенов на анкеты и поштучные отчёты | ~500 токенов (краткий бриф + авто-привязка движком) | -94.0% сервисных токенов | **В 16 раз экономнее** связь агентов |
| Обязательные служебные ходы на страницы и критерии | 2 - 4 обязательных хода (`begin`, `criterion`, `complete`) | 0 ходов у коротких задач, 1 `compact` между большими этапами | -75%..-100% бюрократии | **Короткая задача финалится сразу** |
| Батч `context begin` + разведка файлов | Полностью последовательный: `begin`, затем чтения по одному | `begin` один раз, вся разведка хвостом в параллель | -75.0% последовательных шагов | **В 4 раза плотнее** старт блока |
| Обрыв провайдера на `max_tokens` в пачке вызовов | Весь батч вызовов летел в мусор, ответ только с `reasoning` браковался | Готовые вызовы выполняются, мысль достраивается дальше | +100% полезной работы | **Ноль потерянных шагов** и ложных ошибок |
| Потолок профиля и батчи обучения Twin | 64 черты, 5 000 хэшей; лимит 100 сессий / 160 сообщений / 64k символов | 200 черт, 50 000 хэшей; батчи ~120 сообщений / ~80k без потолка | +212.5% профиля и 0 обрезов | **В 3.1 раза богаче** профиль без потери истории |
| Источники обучения Twin и лаг перед стартом | 9 харнессов (без `kilo.db` >512 МБ и памяти), пауза 30 - 40 с на чтение | 10 харнессов с памятью и Taste + мгновенный старт (< 2 с) | -95.0% паузы перед стартом | **Находит все сессии Kilo** и сразу учится |
| Кодировка и песочница при правке файлов (`edit` / `write`) | `UTF-16` файл перезаписывался как `UTF-8` с битым текстом | Кодировка и `BOM` сохраняются, путь проверяется по симлинкам | -100% битых файлов | **Файл остаётся собой** в любой локали |

### 🧠 Главные инженерные победы под капотом

- **Неубиваемый цикл модели, стримы провайдеров и учёт токенов:** Повторные попытки при сбоях сети теперь выдаются на каждый запрос отдельно, а не один раз на весь запуск приложения. Адаптеры `Anthropic`, `Gemini` и `OpenAI Responses` буферизуют вызовы инструментов до конца шага (не срывая переключение на резервную модель при обрыве на втором действии) и отдают накопленный `usage` даже при аварийном обрыве стрима, а при неудачном повторе запроса откат удаляет временную вставку памяти из истории без дублей.
- **Стойкость к сбоям и честный `/undo` для Talker и Worker:** Talker и Worker делят единый трекер прочитанных файлов `ReadTracker` (Worker сразу правит файлы, которые уже осмотрел Talker), а откат по `/undo` (`checkpoint.restore`) автоматически очищает кеш отпечатков, чтобы не спотыкаться о старые хеши. Готовый `finalResult` выживает через границу компакшина, `deliveredQueueIds` сверяется с `worker.event` в родительском журнале (выполненные команды из очереди не дублируются после отключения света), а команды `jobs.list`, `jobs.stop` и `subagent.stop` корректно гасят дочерних помощников обеих ролей и не плодят дубли записей `task.budget`.
- **Чистая синхронизация истории, веток и эпох состояния:** Эпохи `SessionStatePublisher` теперь строго монотонны, `WorkerView` и `TaskActivity` отбрасывают устаревшие снимки, `scanSession` и `forkSession` работают строго по активной ветке, при открытии чата `events.replay` идёт строго после чтения карточки сессии без окна потери событий, а упавший при отправке промпт откатывается из ленты без сдвига версий сообщений.
- **Строгие границы `edit`, `write`, PTY и дерева процессов:** `write` и `edit` проверяют реальный путь через симлинки и песочницу (`mutationPath` + `sandbox.checkWrite`), асинхронные блокировки записи мгновенно отпускаются при принудительной остановке, поиск маркера завершения команды в терминале привязан к курсору текущей команды `outputSince`, а зависшие дочерние процессы убиваются от листьев к корню группы.
- **Десять импортёров Twin с хирургической фильтрацией:** В обучении отсекаются служебные ветки, внутренние промпты и сабагенты (`Claude subagents/` и `isSidechain`, `Codex parent_thread_id`, `OMP parentSession`, `Command Code isMeta/isAutomated`, `OpenCode parent_id`, `Hermes parent_session_id`, `Flecten _worker` и реплики `actor: "twin"`), а неточные пробелы в цитате больше не обрушивают весь многобатчевый прогон.

### ⚡ Улучшения интерфейса и навигации

- **Обновлённый экран Twin и фон карточек источников:** На экране источников иконки харнессов перестали ютиться в тесных квадратиках и превратились в мягкий градиентный фон левой кромки карточки без перекрытия текста; кнопки **Train Twin** и **Scan sources** выровнены по высоте `40px`; добавлен выбор модели обучения, уровня `reasoning` и варианта с предупреждением о стоимости; убраны лишняя вкладка **Ask Twin**, дропдаун **Training usage**, кнопка **Pause motion** и мешающий тултип при наведении на 3D-персонажа, а блок персонажа стал компактной `sticky`-карточкой и выровнен по сетке сайдбара на одном уровне со **Dictionary** и **Modules**.
- **Вылизанный вид настроек, композера и диалогов:** Вся правая колонка простых контролов (включая **Voice**), тулбар композера, поповер контекста (без белого браузерного ободка у поля ввода), очереди, превью вложений и заголовки карточек приведены к единым отступам, концентрическим скруглениям (`7px` / `8px` / `10px` / `14px`) и контрастным состояниям фокуса.

### 🛠 Исправления

- **Мгновенный старт Talker и нетеряемые ответы:** Буфер результата Worker больше не очищается до успешного ответа Talker, частичный результат при ручной остановке не выбрасывается из-за ранней смены поколения, а на коротких или ошибочных завершениях Worker статус пишется прямо в историю Talker.
- **Честный повторный `stop` и точное состояние сессий:** Повторный `stop` на уже остановленной задаче возвращает честный ответ вместо тишины и не затирает публикацию `stopRequested` для UI; прерванная сессия не закрывается преждевременно, пока жив Worker, и корректно помечается как `run.interrupted` только если действительно возобновлялась.
- **Работа с ошибками на экране Twin и в ленте:** Временная ошибка провайдера на экране Twin автоматически скрывается при переключении вкладок, выходе в чат или перезапуске приложения вместо того, чтобы висеть вечно, а при отказе старта нового сообщения в чате черновой пузырь удаляется из ленты.

### 📦 Перед обновлением

- **Linux AppImage и Windows:** С версий `0.1.2` и новее обновление прилетает автоматически через встроенный канал **Beta**. Для версий `0.1.0` и `0.1.1` нужна однократная ручная установка.
- **macOS:** Скачай свежий установщик со страницы релиза. Статус платформенных подписей явно указан в файлах релиза.

[Все изменения относительно 0.1.6](https://github.com/AnnenkovLabs/flecten/compare/v0.1.6...v0.1.7)

## 0.1.6

19 ноября 2026 · Alpha

**Flecten 0.1.6 снимает искусственные потолки контекста, включает нативный AST/BM25 поисковый контур в 100% датасетном формате, ускоряет поиск в боевой песочнице до 100 раз и переводит агентную работу на прямое действие без бюрократии, холостых чтений и потери KV-кэша.** Talker теперь думает с полноценным `reasoning` выбранной модели и отвечает за `0 мс` после завершения работы Worker, интерактивные HTML-дашборды собираются за треть токенов благодаря декларативной авто-гидратации, а Zero-Loss фильтр терминала и кэш слепков теневого Git сокращают шум и паузы при разработке в 3-3.5 раза.

### 🔥 Хайлайты релиза

- **Снайперский AST/BM25 поиск вместо слепого перебора строк.** Обычный текстовый поиск заваливал агента сотнями совпадений из тестов и документации или возвращал пустоту на запросах из 2-3 слов. Новый контур ранжирования (формулы Semble, Probe и Tilth) раскладывает `camelCase` и `snake_case` на смысловые подтокены, поднимает реальные определения функций, классов и типов в `src/` на самый верх выдачи (`3x-4.5x` буст), пессимизирует тесты и документацию (`0.3x`), гасит шум из одного файла (`0.5^excess`) и для топ-3 найденных определений сразу разворачивает компактное тело функции в родном для весов модели формате `ripgrep`. А если точная регулярка не дала совпадений, нативный предфильтр `ripgrep` + Okapi BM25 за 20-35 мс находит самые плотные точки пересечения терминов по всему репозиторию.
- **Прямой переход `Поиск -> Правка`, умные границы чтения и Tail-Only защита KV-кэша.** Файлы, увиденные агентом в поиске, прочитанные при построчном срезе длинных строк или изученные дочерними сабагентами (`explore` / `implement`), сразу регистрируются в общей памяти прочитанных файлов: агент больше не тратит холостые ходы на повторное чтение перед правкой. При чтении крупных файлов окно автоматически дотягивается на `+-15 строк` до границ целой функции и показывает карту оставшихся символов с точными строками `(Lstart-end)`, при промахе по отступам ошибка сразу содержит 15 эталонных строк вокруг цели, а сессионная дедупликация отсекает повторный показ уже виденных тел функций на хвосте без единой мутации прошлых сообщений и со 100% сохранением KV-кэша.
- **Полное окно контекста (200k-1M), думающий Talker с откликом 0 мс и 100% датасетная чистота.** Сняты искусственные зажимы рабочего окна (`32k` у Talker и `96k` у Worker) и жёсткие потолки на вывод инструментов с делением бюджета на число параллельных вызовов. Файлы, результаты поиска и вывод терминала больше не оборачиваются в синтетические плашки `## Untrusted data` и 15 строк пустых метаданных (обёртка осталась только для реального внешнего мира: веб и внешние серверы), а подсказки словаря добавляются в хвост без поломки KV-кэша (~90% попаданий в кэш провайдера). Talker наследует модель, `reasoning` и `variant` напрямую из выбора пользователя в поле ввода, запускается за `0 мс` после финиша Worker (убран 15-секундный троттлинг), а Worker за `0 токенов` в режиме `peek` мгновенно подсматривает живой диалог с пользователем без лишних запросов к модели.
- **Разблокированный нативный `ripgrep` в песочнице, быстрый теневой Git и сдача этапов за 1 ход.** Поиск кода и файлов при активных правилах безопасности больше не падает в медленный однопоточный обход, а всегда летает на нативном `ripgrep` (25-40 мс вместо 2-10 секунд) с точечной проверкой прав по результатам. Слепки рабочего дерева для `/undo` вокруг терминальных команд переиспользуют горячий кэш предыдущего шага (вдвое меньше пауз Git). Разведка на старте идёт свободно без обязательного открытия страницы, открытие логической страницы объединяется в один батч с первыми действиями, а закрытие всех критериев готовности, завершение страницы и финальный отчёт проходят одним пакетным шагом.
- **Zero-Loss фильтр терминала и декларативные интерактивные HTML-дашборды за 35% токенов.** Вывод команд в терминале честно эмулирует перезапись строки кареткой `\r` (схлопывая прогресс-бары скачивания и сборки в финальную строчку) и при падении тестов сворачивает длинные списки зелёных проверок, сохраняя 100% текста ошибки и стектрейса буква в букву. А финальные интерактивные HTML-отчёты с вкладками, карточками метрик, полосками прогресса и кнопками выбора теперь собираются из коротких однострочных декларативных атрибутов с авто-гидратацией в UI и поддержкой жирного шрифта в обычных ответах Talker.

### 📈 Сводка боевых замеров: Было -> Стало

В теории:

| Метрика | До улучшений | После улучшений (0.1.6) | Чистый выигрыш в % | Во сколько раз круче |
| --- | --- | --- | --- | --- |
| Скорость поиска кода и файлов при активной песочнице | 1 500 - 10 000 мс (однопоточный обход) | 25 - 40 мс (нативный `ripgrep` + пост-фильтр прав) | -98.0% времени ожидания поиска | **В 40-100 раз быстрее** каждый поиск |
| Рабочее окно контекста и параллельные чтения | Зажато до 32k / 96k + деление лимита на батч и срез из середины | Полное окно модели (200k-1M) без деления на батч и без ложных обрезаний | +100%..+500% доступного окна | **В 2.5-6 раз больше** живого кода в памяти |
| Пауза перед ответом Talker после финиша Worker | До 15 000 мс искусственного троттлинга между активностями | 0 мс (мгновенный старт ответа Talker по готовности) | -100% мёртвого ожидания ответа | **Мгновенный отклик** сразу после работы |
| Попадание в провайдерский KV-кэш (Cache Hit Rate) | Сброс префикса из-за вставки словаря 2-м сообщением и мусорных шапок | ~90% попаданий (чистый датасетный формат + словарь в хвосте + Tail-Only дедупликация) | +20%..+35% экономии на обёртках | **В 3.5-5 раз дешевле** входные токены |
| Поисковые шаги до выхода на точку правки | 4 - 6 шагов (шум из `tests/` и пустые ответы на запросах из 2-3 слов) | 1 шаг (определения наверху + авто-тело топ-3 + `rg`-BM25 по подтокенам) | -80.0% холостых поисковых ходов | **В 4-5 раз быстрее** локализация кода |
| Холостые чтения перед правкой и при промахе отступов | Обязательное чтение после поиска/сабагента и 2 хода на ретрай правки | Прямая правка после поиска/сабагента и 15 строк авто-прицела в ошибке | -100% дублирующих чтений перед правкой | **С 3 ходов до 1 хода** на цикл правки |
| Терминальный шум при падении тестов и сборки | 40 - 120 КБ `\r`-прогрессов, шапок метаданных и сотен зелёных проверок | 1 - 2.5 КБ чистого стектрейса и блока падения без потери деталей | -95.0% мусора из вывода терминала | **В 20-40 раз чище** фидбек от тестов |
| Накладные расходы теневого Git (`/undo`) на серию команд | 2 полных сканирования дерева на каждую команду (3-5 с) | Переиспользование горячего слепка между командами с инвалидацией при записи | -50.0% пауз между командами терминала | **В 2 раза быстрее** серии запусков |
| Служебные раунды на логические страницы и сдачу критериев | 5 - 7 одиночных ходов на старт страницы и поштучную сдачу пунктов | Свободная разведка + 1-2 пакетных хода для всех критериев и финала | -71.4% бюрократических раунд-трипов | **В 3.5 раза меньше** служебных шагов |
| Выходные токены на интерактивный HTML-дашборд | 900 - 1 500 токенов ручной вёрстки вкладок, баров и скриптов | 300 - 500 токенов с декларативной авто-гидратацией | -65.0% выходных токенов на вёрстку | **В 2.5 раза быстрее** отрисовка отчёта |
| Страничное и блочное сжатие рабочего контекста сессии | 100k - 120k токенов сырых файлов, дублей, обёрток и логов | 15k - 20k токенов чистого 100% датасетного кода | -83.3% объёма рабочего контекста | **В 5-6 раз легче** окно внимания модели |
| **ОБЩИЙ ИТОГ по скорости, стоимости и точности агента** | Зажатый, зашумлённый конвейер с потерей кэша и бюрократией | Чистый датасетный контекст, думающий Talker, снайперский поиск и 100% KV-кэш | **Комплексное ускорение и сжатие цикла** | **Общий буст работы агента в 3 - 3.5 раза** 🚀 |

### 🧠 Главные инженерные победы под капотом

- **100% родной датасетный формат без выхода из распределения весов (In-Distribution):** Вычищены искусственные обёртки вокруг чтения локальных файлов, поиска и терминала, а также обрезка файлов из середины, из-за которой модели теряли структуру кода. Вся математика ранжирования, Okapi BM25, выравнивание срезов по границам функций и дедупликация работают прозрачно, отдавая модели канонический вид `path:line: код` и `N: строка`.
- **Полноценное мышление Talker и бесшовный мост с Worker:** Talker больше не принуждается к отключённому размышлению (`reasoning: "none"`), умеет настраивать уровень размышлений в настройках моделей и запускает Worker без хрупких падений на перефразированных ограничениях пользователя, а Worker видит весь живой чат за 0 токенов.
- **Параллельное чтение без глобальной пробки:** Вызовы чтения и поиска в одном батче с правками больше не выстраиваются в общую блокирующую очередь позади пишущих инструментов, а сабагенты напрямую делятся прочитанными файлами с родительским Worker.
- **Неубиваемая сдача критериев после подруливания (`steer`) и ревизий Twin:** История проверок больше не стирается в ноль при уточнении задачи на ходу, система принимает как нативные провайдерские, так и внутренние идентификаторы вызовов (плюс резолв по имени инструмента или последней проверке) и сама выводит список доступных успешных проверок прямо в напоминании.

### 🛠 Исправления

- **Авто-прицел на 15 строк при промахе в `edit`.** Если агент ошибся в отступах или окружающих строках, текст ошибки сразу возвращает 15 реальных пронумерованных строк файла вокруг ближайшего совпадения, позволяя закрыть правку следующим же ходом без повторного вызова `read`.
- **Устранение мёртвых петель при сдаче задачи после `steer`.** Исправлена ошибка, из-за которой после вмешательства пользователя или ревизии Twin стиралась таблица результатов инструментов и перезаписывались идентификаторы вызовов, что приводило к отклонению валидных проверок.
- **Стабильность миграции хранилища и платформенных проверок на Windows и macOS.** Повышена надёжность восстановления прерванной миграции хранилища, очистки временных директорий на Windows и проверки упакованных сборок.

### 📦 Перед обновлением

- **Linux AppImage и Windows:** С версий `0.1.2` и новее обновление прилетает автоматически через встроенный канал **Beta**. Для версий `0.1.0` и `0.1.1` нужна однократная ручная установка.
- **macOS:** Скачай свежий установщик со страницы релиза. Статус платформенных подписей явно указан в файлах релиза.

[Все изменения относительно 0.1.5](https://github.com/AnnenkovLabs/flecten/compare/v0.1.5...v0.1.6)

## 0.1.5

18 ноября 2026 · Alpha

**Обновлённый агентный харнесс Flecten тратит в 3.52 раза меньше незакэшированных токенов, ошибается в 4.33 раза реже и позволяет живо общаться с Talker прямо во время работы Worker.** Интерактивные HTML-ответы передают твой выбор обратно в диалог в один клик, а обновление встроенного ядра и десктопной оболочки закрыло критические RCE, 1-day и XSS/MITM-векторы и ускорило холодный старт.

### 🔥 Хайлайты релиза

- **Живой диалог с Talker без остановки Worker.** Больше не нужно сидеть перед спиннером или жать Stop, чтобы уточнить деталь: пиши напрямую Talker, пока Worker выполняет тяжёлую задачу в фоне, или откладывай сообщения через **Queue** на следующий этап. Если у самого Worker возникнет вопрос по задаче, он сначала спросит Talker по уже обсуждённому контексту чата, не дёргая тебя по пустякам.
- **Интерактивные HTML-ответы с прямой обратной связью.** Визуальные отчёты, таблицы, карточки вариантов и дашборды внутри чата перестали быть статичной картинкой: кликай по вариантам прямо в отчёте, чтобы прикрепить выбор к следующему сообщению или отправить решение агенту мгновенно одной кнопкой.
- **Кратное ускорение и удешевление агентной работы.** Залповая разведка файлов, сквозные якоря в многофайловых патчах, липкий кэш провайдера и пакетное ведение списка задач радикально сократили число холостых шагов, стоимость прогона и количество сбоев на сложных инженерных задачах.

### 📈 Сводка боевых замеров: Было -> Стало

Мы провели 24 чистых прогона на модели `gpt-6.2-sol` (12 на базовой версии и 12 на обновлённом харнессе) через параллельный шлюз с защитой от превышения лимитов.

В теории:

| Метрика | До улучшений (База) | После улучшений | Чистый выигрыш в % | Во сколько раз круче |
| --- | --- | --- | --- | --- |
| Незакэшированные токены на прогон | 268 090 токенов | 76 171 токен | −71.6% мусорных входных токенов | **В 3.52 раза меньше оплаты** за свежие токены |
| Общие входные токены на задачу | 351 375 токенов | 127 755 токенов | −63.6% нагрузки на контекст | **В 2.75 раза легче** контекстное окно |
| Доля попадания в кэш (Cache Hit Rate) | 23.7% в среднем | 40.4% (в пике до 78.1%) | +70.5% к эффективности кэширования | **В 1.7 раза чаще** попадаем в горячий кэш |
| Лишние шаги агента (Turns на задачу) | 11.08 ходов | 7.67 ходов | −30.8% лишних шагов | **В 1.45 раза быстрее** финиш по раундам |
| Ошибки и затыки инструментов | 3.25 сбоя на прогон | 0.75 сбоя на прогон | −76.9% трения инструментов | **В 4.33 раза меньше** сбоев и откатов |
| Стабильность прохождения 3 из 3 (`pass^3`) | 0.0% | 25.0% (на сложных задачах 100%) | +25 процентных пунктов надёжности | **С нуля до железобетонного** прохождения |
| Средний балл по критериям (Check Score) | 48.6% | 58.3% | +20.0% к глубине решения | **Качественнее закрывает** краевые случаи |
| Сжатие статического системного промта | 20 463 токена | 14 266 токенов | −30.3% постоянного балласта | **Экономит токены** на каждом первом ходе |

### 🧠 Главные инженерные победы сессии

- **Смерть холостых шагов и очередей чтений:** За счёт включения параллельных вызовов на уровне транспорта и перевода агента на залповую разведку мы превратили 16 унылых шагов чтения по одному файлу в 2 плотных хода, где модель видит всю картину сразу.
- **Атомарные правки без поломок:** Патчер научился сквозным контекстным якорям. До этого 100% попыток накатить многофайловый патч падали с ошибками, заставляя модель метаться и переписывать файлы целиком. Теперь сбои патчей упали до нуля.
- **Липкий кэш провайдера:** Добавление заголовков привязки сессии и вынос динамических переменных окружения в хвост промта зафиксировали первые 14 000 токенов неподвижными. Кэш взлетел с 23% до 78% на связных этапах.
- **Снятие бюрократии:** Списки задач и критерии приёмки теперь создаются и закрываются едиными пакетами в одно касание вместо десятка пустых согласовательных ходов.

### 🛡 Зачистка RCE, 1-day и побегов из песочницы: что и с какой версии обновили

Мы обновили вшитый рантайм агента, десктопный движок Chromium/Electron, санитайзер HTML и цепочку сборки, закрыв свежие критические и 1-day уязвимости:

| Компонент | Было (0.1.4) | Стало (0.1.5) | Какие RCE / 1-day / критические уязвимости закрыты | Что изменилось у тебя на практике |
| --- | --- | --- | --- | --- |
| **Встроенное ядро агента (Bun)** | `1.4.2` | `1.4.4` | **CVE-2026-111497 (Memory Corruption / RCE-примитив в Brotli):** запись за границы буфера (out-of-bounds write) в C-декодере Brotli при распаковке любого HTTP-ответа с `Content-Encoding: br` через `fetch()`.<br>**GHSA-26q8-h657-pf84 (High, TLS MITM):** вырезаны 8 скомпрометированных сертификатов `eMudhra / emSign`, чьи приватные ключи утекли в паблик и позволяли перехватывать и подменять любой HTTPS-трафик.<br>**GHSA-cf8x-9m69-3gg3 (High, Header Accordions DoS):** закрыта 1-day атака QPACK-амплификации в HTTP/3, где один пакет в 20 КБ вешал CPU на 100% или выжирал 2 ГБ RAM. | Агент защищён от подмены HTTPS-трафика провайдеров и эксплойтов при чтении сжатых веб-ответов. Сам бинарник ядра стартует быстрее (до первого статуса ~`1044 мс`), а движок JavaScriptCore и `Bun.SQL` тратят до 48% меньше CPU. |
| **Десктопная оболочка (Electron / Chromium / V8 / Node)** | `Electron 45.0.0`<br>(`Chromium 156.0.8078.47`, `Node 24.22.1`) | `Electron 45.3.4`<br>(`Chromium 156.0.8078.100`, `V8 15.6.75.57`, `Node 24.22.3`) | **RCE через обход File System Access (`#55329`):** закрыта дыра, позволявшая обойти блоклист и записать исполняемый пейлоад напрямую в `.git/hooks` или сетевые UNC-шары гипервизора (`vmware-host`, `vboxsvr`, `psf`) для выполнения произвольного кода при следующем `git`-действии.<br>**65+ 1-day бэкпортов безопасности Chromium, V8, Skia, Dawn и ANGLE (`#55491`, `#55708`, `#55747`):** закрыты Use-After-Free (UAF) в `MediaStream`, `WebMediaPlayerMS` и `PostMessageSupport` (эксплойты памяти рендерера), баги JIT-компилятора V8 (`Maglev` / `TurboFan` / `Turboshaft`), подмена origin через `about:blank` и скомпрометированные сертификаты `eMudhra` (`#55742`). | Любой внешний контент, отчёты и предпросмотры рендерятся в пропатченной песочнице Chromium без риска тихой записи в `.git/hooks` твоего репозитория. Убрана утечка памяти при контекстных кликах и ускорен локальный `net.fetch()`. |
| **Санитайзер HTML и рендер чата (DOMPurify, Marked, Mermaid, TipTap)** | `dompurify 3.4.17`<br>`marked 18.1.1`<br>`mermaid 12.2.0`<br>`@tiptap/* 3.33.0` | `dompurify 3.4.18`<br>`marked 18.2.1`<br>`mermaid 12.3.0`<br>`@tiptap/* 3.34.0` | **GHSA-qm7q-q8h9-jg8q (DOMPurify XSS / Arbitrary JS Execution):** обход `SAFE_FOR_TEMPLATES` через вложенные `<form>` и осиротевшие закрывающие теги, когда после очистки и повторного парсинга `innerHTML` осколки текста склеивались обратно в боевой шаблон `{{constructor.constructor(...)()}}`, плюс закрыто загрязнение белого списка тегов через хуки. | Полная защита от выполнения вредоносного JS, когда модель анализирует чужие репозитории, дампы или логи с XSS-пейлоадами и выводит их в чат, Markdown, Mermaid-схемы или интерактивные HTML-карточки. |
| **Сетевой стек, упаковка и компилятор (Undici, Minimatch, Tar, Vite, TS)** | `undici 7.30.1`<br>`minimatch 11.0.8`<br>`tar 7.5.22`<br>`vite 8.3.5`<br>`typescript 6.0.3` | `undici 7.30.2`<br>`minimatch 11.0.9`<br>`tar 7.5.23`<br>`vite 8.3.8`<br>`@typescript/native 7.0.2` | **CVE-2026-116592 / GHSA-mqg3-3v4r-cm32 (High, CVSS 7.4 в Undici):** отравление HTTP-кэша и утечка приватных ответов через промежуточные редиректы (обход неполного патча `CVE-2026-109829`).<br>**GHSA-cf2h-pxjq-68xw, GHSA-c859-jr93-m5j4, GHSA-hqmv-qgp3-jx75 (Minimatch):** исчерпание памяти в кэше паттернов и обход экранирования.<br>**Supply-chain защита CI:** все 5 внешних GitHub Actions (`checkout v7.0.1`, `setup-bun v2.2.0`, `cache v6.1.0`, `upload-artifact v7.0.2`, `download-artifact v8.0.2`) намертво прибиты по SHA-хэшам коммитов. | **Пользователям десктопа ничего ставить вручную не нужно:** ускоренный и защищённый движок уже вшит внутрь установщика. А для тех, кто собирает Flecten из исходников (`Bun 1.4.4+`, `Node.js 22.12+`), проверка типов через нативный компилятор `TypeScript 7.0.2` ускорилась **в 6 раз (`11.32 с -> 1.89 с`, −83.3% времени)**. |

### ⚡ Улучшения интерфейса и навигации

- **Контекстная пластика и морфинг кнопок.** В композере кнопка **Send -> Stop -> Continue** плавно меняет контур на месте через `MorphIcons` и всегда остаётся под курсором, пока слева от неё раскрываются **Queue** и **Steer**. Размытие фона в диалогах плавно нарастает и уходит, а меню раскрываются ровно от своей кнопки.
- **Свободный порядок проектов и мгновенный архив чатов.** Перетаскивай папки проектов в боковой панели в удобном порядке, а старые ветки открывай из отдельного компактного выдвижного списка, не разворачивая длинное дерево истории всего проекта.
- **Каменная стабильность фокуса и контролов.** Меню выбора модели, модальные окна настроек, тултипы и кнопки композера больше не дёргают вёрстку и не теряют фокус клавиатуры при быстрых повторных кликах или смене состояния задачи.

### 🛠 Исправления

- **Защита от оборванных вызовов и умные подсказки при правках.** Если поток провайдера обрывается на лимите токенов посреди вызова пишущего инструмента, Flecten блокирует повреждённую запись до изменения файла. При несовпадении фрагмента в `edit` агент сразу получает точную подсказку (например, о случайно захваченных номерах строк) и исправляет вызов за один ход.
- **Строгая изоляция чатов при параллельной работе.** Живые уточнения для Talker, сообщения из очереди и клики в интерактивных HTML-отчётах жёстко привязаны к своему чату и не пересекаются при быстром переключении между активными задачами.

### 📦 Перед обновлением

- **Linux AppImage:** С версий `0.1.2` и новее обновление прилетает автоматически через встроенный канал **Beta**. Для версий `0.1.0` и `0.1.1` нужна однократная ручная установка.
- **Windows и macOS:** Скачай свежий установщик со страницы релиза, если твоя текущая сборка ещё не обновляется изнутри приложения. Статус платформенных подписей явно указан в файлах релиза.

[Все изменения относительно 0.1.4](https://github.com/AnnenkovLabs/flecten/compare/v0.1.4...v0.1.5)

## 0.1.4

November 17, 2026 · Alpha

**Inspect Worker progress, blockers, and verification evidence in real time while a task is running.** Talker and Worker can now run on separate models, with all role costs aggregated into a single per-chat total.

### ✨ New

- **Dedicated Worker activity feed.** Open the `Worker` tab to inspect executed commands, errors, and permission prompts. Every task checklist item shows whether it is resolved and why, separating runtime-verified command outputs from model self-assessment. Refining the task prompts Worker to re-verify which completed items still hold.
- **Per-role model configuration.** Configure separate models for the primary agent, Talker, Worker, subagents, and vision helper in **Models**. The composer model picker sets the active chat's executor, letting Talker stay on a fast lightweight model while Worker handles heavy execution.
- **Unified per-chat spend counter.** Total chat cost aggregates Talker turns, Worker execution, subagents, Twin, and auxiliary calls across restarts. When a provider omits usage receipts, the UI explicitly marks the total as incomplete.
- **Provider secret protection.** Known API key and password formats are replaced with reversible placeholder tags before context leaves the machine, while file writes and shell commands require confirmation. The provider's own connection API key is still sent to authenticate requests. See [Provider Protection](https://github.com/AnnenkovLabs/flecten/blob/v0.1.4/docs/PROVIDER-PROTECTION.md).
- **Artifact-backed build verification.** Agents can declare expected output archives or reports for a command; Flecten verifies file existence, size bounds, and optional checksums before marking the check green.

### ⚡ Improvements

- **Seamless chat and draft restoration.** Relaunching reopens the last active chat. Unsent text, `@` mentions, and attachment lists persist independently per chat and workspace.
- **Crash-resilient Worker state.** Worker persists partial progress, its last confirmed action, and stop reasons across crashes. When a remote Linux job disconnects, Flecten inspects remote process state before re-running it.
- **Compact completed stages.** Finished Worker pages compress into structured summaries with outcomes and evidence links for subsequent model turns while archiving full transcripts on disk. Nested directory instructions load on demand as files inside them are touched.
- **Chunked reads for large files and directories.** The `read` tool can resume mid-line on very long lines, the file explorer warns when directory listings are truncated, and terminal/background-job scratch files stay scoped to their chat.
- **Sharper keyboard navigation for menus and tooltips.** Closing a menu restores focus cleanly; tooltip copy is selectable and dismisses on `Esc`.
- **Interruptible Twin training.** Disabling Twin mid-import halts ingestion immediately while preserving traits already learned and keeping Twin disabled across restarts.

### 🛠 Fixes

- **Windows:** Fixed a first-launch directory-creation hang and a false storage-migration conflict when Windows resolved the same path via 8.3 short names and full names.
- **macOS:** Fixed SSH agent socket connections (including symlinked sockets) and restricted remote jobs strictly to required connection credentials.
- **Providers:** Quota exhaustion on one model no longer blocks switching to sibling models with remaining quota. Truncated OpenAI Chat tool-call streams no longer execute incomplete commands.
- **Persistence and permissions:** Event-log, config, and queue write failures now surface immediately. Session grants no longer leak into forked chats or survive security policy edits.

### 📦 Before Updating

- **Windows and Linux AppImage:** Versions `0.1.2`+ update automatically via the built-in **Beta** channel. Versions `0.1.0` and `0.1.1` require a one-time manual install.
- **macOS:** Download the Intel or Apple Silicon installer manually until Apple Developer ID signing is configured.
- **First launch with existing `.liquid` data:** Flecten verifies and migrates chats, attachments, memory, and checkpoints from `.liquid` to `.flecten` behind a dedicated confirmation screen while leaving original files untouched on disk. Interrupted migrations resume cleanly, and any conflicts display the exact backup paths.

[Full diff from 0.1.3](https://github.com/AnnenkovLabs/flecten/compare/v0.1.3...v0.1.4)

## 0.1.3

November 15, 2026

**Message branching, per-chat model selection, and stricter Twin learning.** Edit prior prompts without losing earlier branches, tailor models per conversation, and scale the desktop UI to fit your display.

### Edit and Branch Conversations

- **Edit prior messages directly in the composer.** Modify prompt text and attachments to branch the conversation from any point while keeping your unsent bottom draft separate and intact.
- **Switch freely between conversation branches.** Version switchers on edited messages restore the full downstream branch across restarts and feed the selected branch to the model.
- **Reuse persisted attachments across edits.** Keep, remove, or add files when editing a message; existing attachments hydrate from session storage even if the original source file was deleted from disk.
- **Locked history during active execution.** Editing and branch switching remain disabled while a run is in flight so active model context never mutates mid-turn.

### Per-Chat Model Selection

- **Independent model, reasoning, and variant per chat.** Switching tasks restores each chat's chosen model without altering global defaults for new chats; in-flight requests finish on the model that started them.
- **Generation-free model metadata lookup.** Adding or editing a model populates capabilities, context limits, and supported parameters from provider APIs and the built-in catalog without spending tokens on test completions.
- **Optional hourly model auto-refresh.** Enable automatic catalog refresh per provider while preserving manual capability overrides by default (with opt-in overwrite); edits saved while a refresh is in flight take precedence.
- **Offline provider setup.** Save provider URLs and API keys without a live connectivity check, then configure models manually with explicit wire-protocol selection.
- **Stricter model identity matching.** Catalog resolution accounts for canonical IDs and fine-tuned derivatives while preserving version/checkpoint distinctions and prioritizing live provider API metadata.

### More Reliable Twin Learning

- **Schema- and quote-verified trait updates.** Twin accepts raw or fenced JSON, validates every field, and verifies exact source quotes against real user messages so truncated completions or hallucinated quotes never corrupt the persona profile.
- **Atomic profile updates.** Traits, revisions, and processed-message cursors commit only after durable disk writes succeed, allowing re-imports to retry failed batches cleanly.
- **Stale-update protection on cancel or workspace switch.** Late model responses or polling ticks after disabling Twin or switching projects are discarded, and empty imports report explicitly when no new messages exist.

### Workspace Ergonomics

- **Interface zoom from 75% to 125%.** Scales typography, controls, and thread layout immediately via window profile settings, with one-click reset to `100%`.
- **Quick profile rename and settings in the sidebar.** Edit your profile name directly from the sidebar footer, with header settings fallback when the sidebar is collapsed or in IDE mode.
- **Expanded technical dictionary.** Added categories covering models, agents, benchmarks, MCP, web, CSS, infrastructure, mobile platforms, and product terms; remote updates extend built-in entries without overwriting project-local definitions.
- **Clean-slate module marketplace.** Removed bundled demo modules and implicit repository seeding while retaining custom HTTPS catalog feeds and installed-package management.

### Installation and Updates

**Linux AppImage and Windows builds on `0.1.2` can update in-app via the Beta channel** using the pinned Ed25519 key. Versions `0.1.0` and `0.1.1` still require a one-time manual upgrade, and macOS installs remain manual pending Apple Developer ID signing.

[Full diff from 0.1.2](https://github.com/AnnenkovLabs/flecten/compare/v0.1.2...v0.1.3)

## 0.1.2

November 15, 2026

**Signed GitHub updates, multi-project sidebar navigation, and unified access controls.** Streamlines everyday workspace switching and establishes Ed25519-verified auto-updates for subsequent alpha builds.

### Signed Updates from GitHub

- **Automatic alpha discovery on `beta`.** Default update channel is now `beta`, checking 10 seconds after launch and every 4 hours thereafter with exponential backoff on network errors.
- **Non-disruptive background downloads.** Updates download with live progress without interrupting active runs; apply via one-click restart or automatically on quit.
- **Pre-download Ed25519 verification.** Channel manifests are signed in CI and verified against a build-pinned Ed25519 public key, binding version, byte size, and SHA512 checksum before any installer runs. Unsigned or tampered metadata is rejected.
- **Configurable update source and behavior.** Choose channel, GitHub repository or custom HTTPS feed, auto-check, auto-download, and install-on-quit in **About**, applied immediately without restarting.
- **Downgrade protection.** Channel switches never install an older version over a newer build, even when validly signed.
- **Retroactive install-on-quit.** Toggling install-on-quit after an update has already been downloaded and verified applies immediately to the cached installer without re-downloading.

### Projects and Tasks in the Sidebar

- **Start immediately without picking a folder.** Launching without a workspace opens an isolated `projectless` directory inside the profile, keeping chats, attachments, and memory separate from code repositories.
- **Multi-project sidebar.** Switch across saved folders and their threads from one tree, restoring the last workspace on restart; removing a folder from the sidebar leaves its files and session logs untouched on disk.
- **Single-instance focus handoff.** Launching a second app instance focuses the existing window and exits before mutating the project index.
- **Explicit workspace trust.** Entering a new folder prompts for trust (`trusted` vs `untrusted`), disabling project-local executable extensions when untrusted while keeping built-in tools working.
- **Unified global desktop profile.** Providers, models, permissions, sandbox rules, and extensions now live in one profile config, migrating legacy per-project settings non-destructively while honoring explicit `FLECTEN_CONFIG` overrides.

### Unified Access and Approvals

- **Access mode selector.** Switch among `Agent`, `Confirm`, and `Full access` to coordinate permission rules and OS sandboxing while keeping custom path rules, protected paths, and mandatory human checkpoints intact.
- **Chat-scoped external folder grants.** Approving an external directory updates both tool authorization and OS sandbox writable roots for the active chat without prompting per file, re-checking revocations prior to execution.
- **Docked approval cards above the composer.** Pending approvals in both Agent and IDE modes display target actions, reasons, and decision buttons above the input, recording receipts in history and resuming execution cleanly.
- **Consolidated Access settings.** Permissions, saved rules, mandatory checkpoints, and sandbox configuration now share the **Access** tab (with legacy sandbox deep links routed automatically).

### Smoother Run Control

- **One-click Continue from the composer.** Resume stopped runs via the `Continue` button or by pressing Send on an empty input while keeping normal message send behavior when text or attachments are present.
- **Debounced run-state transitions.** Guarded transitions across `Stop`, `Force stop`, and `Continue` prevent accidental double-click races, and late responses remain bound to their originating chat and run epoch.

### Build-Once Release Pipeline

- **Parallel CI verification and packaging on `main`.** Releases promote pre-built, smoke-tested artifacts without rebuilding or re-running E2E suites at publish time.
- **Commit-bound release integrity.** Publishing verifies CI provenance, version tags, Ed25519 signatures, file sizes, and checksums; network retries resume draft uploads without overwriting published assets.

### Before Installing

**Upgrade manually once from `0.1.0` or `0.1.1` to `0.1.2`.** Earlier builds lack the pinned Ed25519 verification key and cannot accept signed auto-updates. From `0.1.2` onward, Linux AppImage and Windows builds update in-app on the **Beta** channel (explicitly selected **Stable** channels do not auto-switch). macOS installers remain unsigned and require manual installation until Apple Developer ID certificates are configured.

[Full diff from 0.1.1](https://github.com/AnnenkovLabs/flecten/compare/v0.1.1...v0.1.2)

## 0.1.1

November 14, 2026

**Shared cross-project settings, interactive Twin training, and Windows/runtime reliability fixes.**

### Configure Once Across Projects

- **Global provider and model profile.** Providers, API keys, and model selections persist across workspaces in the shared app profile while permissions, sandbox settings, MCP servers, hooks, and extension trust stay project-scoped.
- **Non-destructive config migration.** First launch imports existing provider settings and destination-bound keys without deleting legacy files; explicit `FLECTEN_CONFIG` paths continue to run isolated.

### Live Twin Training

- **Interactive phrase cards during history import.** Twin tracks, catches, and reacts to real redacted snippets from imported chats continuously across batches without resetting the WebGL scene.
- **Core-driven training progress.** Progress counters reflect verified backend ingestion (`100%` appears only on completion), supporting pause, cancel, and `prefers-reduced-motion`.
- **Ephemeral redacted previews.** Training card snippets strip known secrets before rendering and are never persisted into the Twin persona file.

### Stable Scroll, Timers, and Thread State

- **Smart streaming auto-follow.** Virtualized message loading no longer breaks bottom auto-follow, while scrolling up detaches cleanly so incoming tokens and dynamic HTML summary resizes never yank your reading position down.
- **Preserved reading anchors across long threads.** Search highlights and deferred height measurements no longer shift scroll position when switching chats.
- **Accurate elapsed and reasoning timers.** Active timers tick continuously while awaiting completions, reconstruct exact durations from event timestamps on chat reopen, and freeze once finished.
- **Reliable HTML summary updates.** Fixed stale iframe rendering when a replacement HTML document had greater or equal byte length.
- **Isolated Mermaid SVG IDs.** Multiple Mermaid diagrams in the same thread now namespace their internal SVG defs so markers and arrows never collide across messages.
- **Chat-isolated late IPC replies, single-shot modal focus restore, and atomic queue item removal** (in-flight messages can no longer be deleted mid-send).

### Startup, Recovery, and Tooling Hardening

- **Windows:** Fixed startup hang when the secrets file is absent; added bounded 1-second atomic-rename retries under transient file locks; preserved quoted paths/special characters in `cmd.exe` commands, background jobs, and hooks; framed ConPTY command completion with explicit exit codes across `cmd.exe` and PowerShell; canonicalized 8.3 short vs long paths inside sandbox checks while flushing attachments via syncable file descriptors; normalized path separators for nested `.gitignore` rules in `glob` and `grep`.
- **Studio approvals:** Bound `Allow once` confirmations to exact request IDs so brief reads and writes resume reliably.
- **Tolerant JSONL recovery:** New events append cleanly on a fresh line after a truncated tail record, preserving last-run state and interruption markers during index rebuilds.
- **Epoch-scoped sidecar stdio and lock handling:** Restarted sidecars ignore late output from superseded processes, and workspaces locked by another window surface the error once instead of crash-looping.
- **Process-tree and Git shadow cleanup:** macOS run cancellation tracks detached child processes via environment markers, and app shutdown awaits background shadow-Git indexing and checkpoint pruning before releasing workspace locks.
- **Terminal output retention and post-checkpoint cancellation:** Fixed lost leading command output after ANSI stripping or scrollback trimming, and re-checked `AbortSignal` immediately after checkpoint creation so cancelled `write`, `edit`, `apply_patch`, `delete`, and `move` calls abort before mutating files.
- **Provider rate-limit metadata, SSE line endings, and MCP redirect safety:** Surfaced HTTP status, reset timestamps, and quota headers to adapters; supported split `LF`/`CR`/`CRLF` boundaries in SSE streams; blocked cross-redirect MCP request forwarding while closing SSE streams on handler errors.

### Leaner Model Context

- **Focused system prompts.** Removed duplicated tool-schema field prose and unused prompt templates while preserving role boundaries, trust rules, and completion contracts.
- **Removed built-in `git` and `lsp` tools (18 built-in tools total).** Git runs directly via terminal tools, and legacy `lsp` config sections strip cleanly during migration.

### Releases and Packaging

- **Automated GitHub Pre-releases.** CI drafts release notes from `CHANGELOG.md`, runs verification and builds, and attaches Linux, Windows, and dual-architecture macOS (`x64` + `arm64`) installers, blockmaps, SBOMs, and checksums (leaving failed builds as unpublished drafts).

### Before Updating

Flecten remains in alpha. In-app auto-updates require Ed25519-signed channel metadata plus Apple Developer ID signing on macOS; shipping an installer alone does not imply auto-update signing is active.

[Full diff from 0.1.0](https://github.com/AnnenkovLabs/flecten/compare/v0.1.0...v0.1.1)

## 0.1.0

November 13, 2026

**First public alpha of Flecten:** a desktop coding harness pairing a Bun sidecar core, Svelte 5 UI, and Electron shell (incorporating all prior pre-release work).

### Workspace

- Unified Agent and IDE modes per task with CodeMirror editor, diff viewer, run history, interactive terminal, and dirty-buffer protection during agent edits.
- Split Talker and Worker roles over a shared event log, alongside Twin user-preference modeling, project memory, and technical term dictionary.
- Four provider protocols (OpenAI Chat Completions, OpenAI Responses, Anthropic Messages, and Gemini) with catalog import, connectivity probes, auth refresh, and model failover.
- Seven UI locales, sandboxed live HTML summaries, copyable code blocks, Mermaid diagrams, and line-numbered file previews.
- Voice dictation via cloud API or offline `Vosk` / `faster-whisper`, plus image, PDF, and audio attachments.

### Long-Running Execution and Recovery

- Concurrent session pool, persistent message queue, mid-run steering, background shell jobs, and independent subagent tabs.
- Durable `events.jsonl` log, crash recovery across sidecar/window restarts, and content-addressed attachments surviving compaction, queuing, and chat forks.
- Structured Worker context pages and archives, token/cost/wall-clock budgets, and bounded tool outputs linked to full disk logs.
- Git-independent file and shell checkpoints with `/undo`, portable session exports, retention policies, and trash.
- Virtualized long threads with history search, preserved reading anchors, and streaming auto-follow.

### Extensions and Security

- Agent Skills, MCP over `stdio` and Streamable HTTP with OAuth PKCE, elicitation forms, and resource catalogs, plus hot-loadable SDK modules.
- SHA-256 content trust for extensions (invalidated automatically on package mutation) and durable replay of skill `allowed-tools` restrictions.
- Layered PermissionEngine, OS sandboxing, interactive approvals, and `failClosed` hooks; subagents can never escalate beyond parent permissions.
- Pre-log and pre-IPC secret redaction (including cross-chunk stream boundaries) plus project- and destination-bound credentials.
- Atomic writes for configs, queues, and caches, paired with redacted diagnostic bundles and opt-in counter telemetry.

### Packaging and CI

- Renamed to Flecten (`flecten.config.json`, `FLECTEN_*` env vars, `flecten-agent` binary) with legacy-name migration compatibility.
- Linux AppImage, macOS DMG/ZIP, and Windows NSIS installers with packaged smoke tests, SBOMs, and SHA checksums.
- Ed25519-signed update manifests verifying version, SHA512, and installer byte size, rejecting unsigned feeds.
- Cross-platform CI across Linux, macOS, and Windows enforcing an 85% line-coverage gate, docs-as-code checks, and visual regression at 1480x940 and 1180x640.

[0.1.0 source tree](https://github.com/AnnenkovLabs/flecten/tree/v0.1.0)
