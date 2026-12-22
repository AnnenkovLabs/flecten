# Flamewake pipe protocol

`flectend` starts `flecten-flamewake` without a window. The wire schemas live in [shared/flamewake.ts](../../shared/flamewake.ts). Standard input carries Ask objects. Standard output carries Tell objects. Each message is one UTF-8 JSON object followed by a newline. Writers serialize whole lines and flush each one. Logs, panics and a single warning per invalid input line go to standard error. Invalid lines are ignored. End of input means `quit`.

The data directory contains a `running` file with a loopback port and token. If another copy answers the show request with `ok`, the new process emits a localized `state` with `state: "needs"` and exits with code 3. The existing engine emits `show`.

## Engine to daemon

| type | fields | when |
|---|---|---|
| `hello` | `system` linux, macos, windows, `version`, `settings`, `mics`, `needs` | answer to `ready`, and after every change of settings |
| `state` | `state`: off, listening, thinking, working, waiting, needs; `text` for needs | changes |
| `level` | `value` 0..1 | 30 per second while the microphone is open |
| `heard` | `firm`, `loose`, `done` | while the user speaks. All empty: nothing is heard any more |
| `said` | `id`, `text`, `kind`: task, dictation, typed, line, `at` Unix ms, `from` for line | finished words and tasks from lines. Older talk is sent the same way after `ready`, oldest first |
| `act` | `said`, `id`, `text` what it does, `state`: now, done, failed, cancelled, `why` | each action, again when its state changes |
| `answer` | `said`, `text` | Flamewake answers in words |
| `fuse` | `text`, `left`, `total` seconds | the countdown. `left` 0 means it is over |
| `notes` | `items` | after `ready` and every change |
| `spent` | `hour`, `limit` in US dollars | changes |
| `check` | `what`, `ok`, `text` a sentence for the user, empty when there is nothing to add to a plain `check`, `progress` 0..1 | answer to `check` and `fix`, several times while something is loading |
| `study` | `text`: what it is looking at right now, one sentence in the user's language | while it gets to know the user. `notes` grows meanwhile, `check` with `what` = `study` ends it |
| `show` | | bring the page to the front |
| `pass` | `id`, `to`, `text` | daemon only, hand work to a named project or line |
| `finished` | `task`, `ok`, `text` | daemon only, one result or reason per task |

`hello.needs` lists `key`, `ears`, then the platform requirements in setup order. Linux adds `plugin`. macOS adds `accessibility`, `screen` and `microphone`. Windows adds none. Use `check` for readiness.

`settings`: `{"key": true|false, "lang": "ru"|"uk"|"en", "usd_per_hour": 3, "private": ["bitwarden"], "terms": ["Anogram"], "talk_key": "ControlRight", "mic": null|"name", "calm": false, "met": false}`. The key itself is never sent to the page.

## Page to engine through the daemon

| type | fields |
|---|---|
| `ready` | send `hello`, `notes`, past conversation, `spent` and `state` |
| `say` | `text` typed by the user |
| `talk` | `on`, whether to listen |
| `stop` | same as Escape twice |
| `clear` | forget the current talk and start a new one |
| `note` | `old`, `new`: edit. Empty `new` forgets, empty `old` adds |
| `set` | `name`, `value` as in `settings`. `key` takes a string, changes memory only and triggers a `check` reply |
| `check` | `what`: `key`, `ears`, or an id of `needs` (`plugin`, `accessibility`, `screen`, `microphone`). `all` answers every one that matters on this system |
| `fix` | `what`, one requirement, excluding `all`. `ears` downloads the speech models |
| `study` | get to know the user: which programs and sites they use. `stop` ends it |
| `home` | `on`, whether the page is in front and ordinary answers should stay there |

## Daemon to engine only

| type | fields |
|---|---|
| `flecten` | `lines` and `projects`, arrays of names available to `pass` |
| `passed` | `id` of the handoff, `ok`, `text`. A refusal starts a turn |
| `told` | `from`, `text`. Append news and ensure a turn reads it |
| `task` | `id`, `from`, `text`. Queue work until idle |
| `drop` | `id`. Withdraw queued or active work with `finished`, false, `Taken back.` |
| `quit` | return `finished`, false, `Flamewake was turned off.` for every open task and exit |
