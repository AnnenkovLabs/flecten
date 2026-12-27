# Daemon (`flectend`)

`flectend` is the headless core of Flecten: one background process per settings profile that serves project folders over a local HTTP API. The desktop app is one of its clients. It finds the daemon of its profile or starts one, and talks to it the same way the `flecten host` commands and any other local client do.

The daemon carries no harness logic. It supervises one runtime process per open folder and moves the JSON documents of [PROTOCOL.md](PROTOCOL.md) between that runtime and its clients, so the command and event tables there apply unchanged to every transport.

```text
desktop app ──┐
flecten host ─┼─ HTTP, SSE, WebSocket ─ flectend ─┬─ runtime (folder A) ─ JSONL pipe
other client ─┘      127.0.0.1 + token            └─ runtime (folder B) ─ JSONL pipe
```

## Model

- **Daemon.** One per settings profile, guarded by `<profile>/flectend.lock`. It is a mode of the agent binary (`flecten-agent host start`), not a second executable.
- **Workspace.** A folder the daemon serves. Its id is `ws_` plus the first 16 hex digits of the SHA-256 of the canonical path, so the same folder always has the same address.
- **Runtime.** The harness of one workspace: a child process that speaks the sidecar JSONL protocol on its pipes. A crash or a runaway run stays inside that child, and the daemon and the other workspaces keep answering.
- **Client.** Anything that holds the token: the desktop shell, the CLI, a script. Clients of one workspace share its events; a reply goes only to the client that asked.

## Running it

```bash
flecten host start                    # serve the profile until stopped
flecten host start --port 4317       # fixed loopback port instead of a free one
flecten host status [--json]          # daemon, retention, open workspaces
flecten host remote computer [--no-code] # enable loopback remote control if off, print port, code and version as JSON
flecten host send '{"type":"status"}' # one command to the workspace of the current folder
flecten host tail                     # live events of that workspace as JSON lines
flecten host close                    # stop the workspace of the current folder
flecten host restart                  # replace the service, keep the desktop open
flecten host stop                     # stop the daemon and every runtime
```

`--profile <dir>` selects the profile (default: `FLECTEN_PROFILE`, then `~/.flecten`), `--cwd <dir>` selects the folder for `send`, `tail` and `close`, and `--projectless` treats the folder as a chat without a project. The same commands work as `flecten-agent host ...` on the packaged binary. Exit codes: `0` success, `1` failure, `2` a command line that cannot be read.

On start the daemon prints one line on stdout and nothing else:

```json
{ "type": "daemon.ready", "name": "flectend", "pid": 4242, "url": "http://127.0.0.1:4317", "profile": "/home/dev/.flecten" }
```

The line carries no secret. Diagnostics and runtime stderr go to stderr with secrets redacted.

## Discovery

A client finds the daemon through `<profile>/flectend.json`, written atomically with mode `0600` after the listener is up and removed on a graceful stop:

```json
{
  "name": "flectend",
  "pid": 4242,
  "url": "http://127.0.0.1:4317",
  "token": "<64 hex characters>",
  "protocolVersion": 1,
  "version": "0.2.6",
  "epoch": "3f97b041a4c7cea5",
  "startedAt": "2026-12-13T15:36:37.000Z",
  "owned": false
}
```

A record is trusted only if it parses, names `flectend`, and points at `http://127.0.0.1:<port>` with no path, query or credentials: a client sends its token to that address. A record without an answering daemon is stale, and the next start replaces it. A daemon that answers with another `protocolVersion` may be doing someone's work. The desktop app asks an older one to restart, which it does only when idle; while it is busy, and when it is newer than the app, the app says so and leaves it running. The command line only reports it.

## Loopback security

Binding to loopback is not an identity boundary: any local process and, through DNS rebinding or a cross-site request, any web page can reach a loopback port. Every request therefore passes three checks before it is routed, so a caller without the token learns nothing about routes or state:

1. **Host.** The `Host` header must be `127.0.0.1:<port>` or `localhost:<port>`. A rebound DNS name fails with `421`.
2. **Origin.** A request with an `Origin` header is refused with `403`. The API has no browser clients, so no page is a legitimate caller and no CORS header is ever sent.
3. **Token.** `Authorization: Bearer <token>` must match, compared in constant time. A WebSocket client that cannot set headers offers the subprotocol `flecten.bearer.<token>` next to `flecten.v1`; the daemon answers only `flecten.v1` and never echoes the token.

The token is 256 random bits, new on every start, stored only in the `0600` record and registered with the redactor. It never appears in a URL, a log line or the `daemon.ready` line. Request bodies must be `application/json`, which keeps HTML form posts out, and are capped at 4 MiB. The listener binds `127.0.0.1` explicitly, never a wildcard address.

What the token grants is everything the profile can do, including running commands in the served folders. Treat `flectend.json` like an SSH key. On Windows the record relies on the profile directory ACL; the `0600` mode is a POSIX guarantee.

## API

All paths are under `/v1`. Successful answers are JSON; refusals are problem details (see [Problems](#problems)).

| Method and path | Purpose | Answer |
|---|---|---|
| `GET /v1/hello` | Handshake: versions, capabilities, limits | `name`, `version`, `protocolVersion`, `epoch`, `pid`, `startedAt`, `owned`, `retain`, `capabilities`, `limits` |
| `GET /v1/remote` | Browser listener settings, routes and devices | `RemoteState` |
| `PATCH /v1/remote` | Apply `RemoteSettingsPatch` | `RemoteState` without credentials |
| `POST /v1/remote/pairings` | Create a single-use code and links | `RemotePairing` |
| `DELETE /v1/remote/devices/:id` | Revoke a device | `RemoteState` |
| `POST /v1/remote/presence` | Report desktop focus | `ok` |
| `POST /v1/remote/test-push` | Notify subscribed devices | `sent` |
| `GET /v1/remote/events` | Initial state and changes as `remote.state` | `text/event-stream` |
| `POST /v1/restart` | Replace an idle host if `capabilities.restart` is true | `202` and `ok` on acceptance; `409` if busy |
| `POST /v1/shutdown` | Stop the daemon and every runtime | `202` and `ok` |
| `GET /v1/flamewake` | Loopback only. Engine and pending desktop tasks | `status`, `error`, `state?`, `tasks` |
| `POST /v1/flamewake/tasks` | Loopback only. Give the desktop a task with `lineId`, `from`, `text` | `id` |
| `DELETE /v1/flamewake/tasks/:id` | Loopback only. Ask the engine to drop a task | `{}` |
| `GET /v1/workspaces` | Open workspaces | `workspaces` |
| `POST /v1/workspaces` | Open a folder, or return the workspace that serves it. Body: `cwd` (absolute path), `projectless?` | `workspace` |
| `DELETE /v1/workspaces/:id` | Stop the runtime and end every stream of the workspace | `ok` |
| `POST /v1/workspaces/:id/commands` | Send one command and wait for its `response` | the `response` document of the runtime |
| `GET /v1/workspaces/:id/events` | Event stream as server-sent events | `text/event-stream` |
| `GET /v1/workspaces/:id/socket` | Bidirectional stream as a WebSocket. Query: `client?`, `after?` | `101` |
| `POST /v1/workspaces/:id/uploads`, `GET /v1/workspaces/:id/protocol/:rest` | Only for a folder of another computer: passed to the same endpoint of its daemon | as on the browser listener |

A `workspace` object:

```json
{
  "id": "ws_04b874e025cd4e69",
  "cwd": "/home/dev/project",
  "projectless": false,
  "state": "running",
  "clients": 1,
  "cursor": 128,
  "bootCursor": 96,
  "pid": 4310
}
```

`state` is `starting` until the runtime reports its first `status`, then `running`; `stopped` when no runtime is alive; `locked` when another Flecten process holds the project. `cursor` is the newest message of the workspace, and `bootCursor` is the position just before the first message of the current runtime start.

`GET /v1/hello` names what the daemon can do, so a client checks capabilities instead of guessing from the version:

```json
{
  "name": "flectend",
  "version": "0.2.6",
  "protocolVersion": 1,
  "epoch": "3f97b041a4c7cea5",
  "pid": 4242,
  "startedAt": "2026-12-13T15:36:37.000Z",
  "owned": false,
  "retain": "always",
  "capabilities": { "transports": ["http", "sse", "websocket"], "resume": true, "restart": true, "remote": true },
  "limits": { "maxCommandBytes": 4194304, "replayEntries": 5000, "replayChars": 16777216 }
}
```

## Browser listener

`capabilities.remote` advertises [remote control](REMOTE.md). The optional second listener serves the built UI on GET outside `/api/`. Browser requests use a device cookie. Non-GET methods and WebSocket upgrades require a matching Origin host. The management API remains loopback-only.

| Method and path | Purpose |
|---|---|
| `POST /api/pair` | Exchange `code` and optional `label` for a cookie and `device` |
| `GET /api/session`, `POST /api/logout` | Read `RemoteSession` or revoke this browser and clear its cookie |
| `GET /api/devices`, `DELETE /api/devices/:id` | List or revoke devices |
| `PUT /api/push`, `DELETE /api/push` | Set or remove the caller's Web Push subscription |
| `GET /api/projects` | Saved folders and standalone chat |
| `GET /api/workspaces`, `POST /api/workspaces` | List workspaces or open a saved folder |
| `POST /api/workspaces/:id/commands` | Send one workspace command |
| `GET /api/workspaces/:id/events`, `GET /api/workspaces/:id/socket` | Same streams as loopback. The client id defaults to the device id. The socket accepts `flecten.v1` and consumes visibility frames. |
| `POST /api/workspaces/:id/uploads` | Raw body up to 25 MiB with `Content-Type` and `X-File-Name`. Returns an absolute `path`. |
| `GET /api/workspaces/:id/protocol/:scheme/:rest` | Desktop media, summary shell and module frame documents |
| `GET /api/computer` | Only for a device of kind `computer`: a WebSocket with the `hello`, saved folders and activity of this computer (`ComputerFrameSchema`); answers `ping` |
| `GET /api/computer/folders?path=` | Only for a device of kind `computer`: folders inside `path`, or inside the home folder |
| `POST /api/computer/projects` | Only for a device of kind `computer`: remember the existing folder `path` as a project |

## Server mode

`host start --server` runs the daemon as a [Flecten server](SERVER.md). The profile defaults to `/var/lib/flecten` for root and `~/.flecten-server` otherwise. The remote listener is always on at `127.0.0.1:4318` (`remote/config.json` can change the port), retention is `always`, the machine is not kept awake and no tunnel is started. Behind the server's HTTPS proxy it also serves `GET /api/link`, a WebSocket that only a device of kind `computer` may open. `host clone <git url> [--name <name>]` clones a repository into `<profile>/projects/<name>` and saves it with `location: "server"`.

| Loopback path | Purpose |
|---|---|
| `GET /v1/server`, `GET /v1/server/computers` | `ServerState` of a server, and its linked computers with `online` and their shared projects |
| `POST /v1/server/command` | One `server.*` command on a server, or any command forwarded to the server when this computer is linked |
| `POST /v1/server/calls` | `{project, command}`: one call to a linked computer, refused unless the command is in `LINK_CALLS` and the project is shared |
| `GET`, `POST`, `DELETE /v1/link` | `ServerLinkState` of this computer, connect with `{url, code}`, disconnect |
| `GET /v1/link/projects`, `PUT /v1/link/shared`, `POST /v1/link/migrate` | Server projects, the shared local projects, and the move of the local lines to the server |
| `POST /v1/computers/led` | How a runtime of this computer leads chats on added computers: one `op` of `crates/computers/src/led_wire.rs` (list computers, relay a command, carry a code package, keep `computers/led.json`) |

A workspace opened with `location: "server"` is served through the link by the daemon of the computer; its runtime is the link.

`location` of a workspace may also be the id of an added computer (`pc_` and 16 hex digits): the daemon opens the folder on that computer and relays its workspace socket, resuming from the last cursor after a lost network. Such a workspace keeps `retain: clients` on this computer.

## Commands

A command is the JSON object of [PROTOCOL.md](PROTOCOL.md). Before it reaches a runtime the daemon checks only the envelope: an object, a `type` listed in `shell/agent-commands.json`, a string `requestId` when one is present. The runtime validates every field again at its own boundary.

Over HTTP, `POST .../commands` returns the `response` of the runtime as its body. The daemon adds a `requestId` when the caller gave none, and the runtime answers every correlated command exactly once, including `run` and `hello`, whose results arrive as events. The request fails with `504` after 120 seconds without a response and with `502` when the runtime exits first.

Over a WebSocket the client sends `{"command":{...}}` frames and receives the `response` on the same connection, in order with the events.

## Streams

Both stream transports carry the same messages in the same order and open with a `stream.hello`:

```json
{ "type": "stream.hello", "protocolVersion": 1, "epoch": "3f97b041a4c7cea5", "cursor": 128, "resumed": false }
```

- **Server-sent events.** Each event is `id: <epoch>-<n>`, `event: message` and one JSON document as `data`. A comment line every 15 seconds keeps idle timers and proxies from closing a quiet stream.
- **WebSocket.** Frames from the daemon are `{"cursor":N,"message":{...}}`; stream control (`stream.hello`, `stream.error`) has no cursor. A frame the daemon cannot read is answered with `stream.error` and the connection stays open.

**Cursors.** Flamewake levels, live transcription and countdowns have no cursor or replay entry. Every replayable message has a cursor from one sequence shared by the whole daemon, written as `<epoch>-<n>`. The epoch names the daemon instance, so a position from an earlier daemon can never be mistaken for a current one.

**Repeated commands.** A client that lost its connection before the answer to a command may send the same frame again with `"again": true`. The daemon ignores it when that `requestId` already came over a socket of the workspace (it remembers the last 5,000), so a command cut off by the network runs once, whether it is still at work or its answer is already on the stream. The browser page does this with every command that has no answer yet, after a connection that resumed; when the stream cannot resume, those commands fail on the page instead.

**Resume.** A client continues after a drop by sending its last cursor: `Last-Event-ID` (or `?after=`) for SSE, `?after=` for a WebSocket. The daemon keeps the most recent 5,000 messages or 16 million characters of each workspace. It either replays everything after the cursor and says `resumed: true`, or says `resumed: false` with a `reason` and the client reloads state with `hello`, `sessions.get` and `events.replay`. A replay with a hole in it is never sent.

| `reason` | Meaning |
|---|---|
| `invalid_cursor` | The cursor is not `<epoch>-<n>` |
| `epoch_changed` | The cursor belongs to an earlier daemon instance |
| `cursor_expired` | The retained messages no longer reach back to the cursor |

**Replies.** A `response` is stored with the id of the client that asked (`?client=`, letters, digits, `_` and `-`). It is delivered, and replayed after a reconnect under the same id, only to that client.

**Slow readers.** The daemon never waits for a reader. A client that falls too far behind is disconnected and resumes from its cursor.

**Joining.** A client that wants what a starting runtime has already said attaches with `after=<epoch>-<bootCursor>`; a client that joins a working runtime attaches without a cursor and asks for state. The desktop shell does the first for `state: "starting"` and the second otherwise, so a window never replays stale events of a long-lived runtime.

## Restart without closing the window

Use **Settings > About > Restart service** or `flecten host restart`. This replaces the process, not just its listener. It is not a force stop or an update installer. All workspaces must be idle. If any runtime is still starting, cannot confirm its state, has pending work, a running terminal, an approval or an active review, the host refuses the request and releases the other workspaces. Finish or stop that work before retrying.

The authenticated request accepts no replacement command, profile or credentials. A `202` is not readiness. The original starter keeps its owner connection and starts a fresh executable once the old listener and lock are released. The new daemon keeps the retention mode, configured port and running folder identities, including projectless mode. Each replacement is a direct child of the same starter. Closing an owning app still stops the service; a separately launched service remains independent.

A planned replacement closes workspace sockets with code `1012`. Clients rediscover the profile and verify a different PID and epoch through the authenticated handshake. They must not replay old commands or cursors into the new epoch. The CLI waits up to 30 seconds for the new host. The desktop keeps the window and draft, and waits for workspace `status` before enabling Send. If reconnection fails, **Retry** requests a fresh connection without submitting the draft.

## Flamewake

The daemon uses `FLECTEN_FLAMEWAKE` if set. Otherwise it looks for `flecten-flamewake` beside its executable or in the repository's `dist/` when running from source. Windows uses `.exe`. Server mode and builds without the engine report `missing`. The switch defaults to off and lives in `<profile>/flamewake.json` (mode `0600`). When enabled, the engine starts with the daemon, uses the profile's Fireworks key, or the provider and model chosen in its settings, and writes notes to `<profile>/atlas/flamewake/`. The daemon sends `quit` on shutdown and allows five seconds before killing the child. Unexpected exits use the workspace restart policy. Exit code 3 or exhaustion leaves it `failed` until enabled again.

The daemon answers `flamewake.state`, `flamewake.enable` and `flamewake.ask` over WebSocket and HTTP in every workspace, including on paired devices, without starting a workspace runtime. Only connected loopback streams count toward `home`. For HTTP, use the same `client` query parameter on the event stream and the command. The first active page turns home on and the last one leaving turns it off.

The child exchanges JSON lines on stdin and stdout under `shared/flamewake.ts`. The daemon sends `ready` once per start and keeps `flecten` up to date with line names and local projects. A `pass` becomes a personal message in a line or a new session with project defaults. The engine receives `passed` and, for a project, later `told` messages about pending questions, approvals and completion. A `finished` result wakes the requesting line. Outstanding desktop tasks fail when the engine stops.

With a chosen model, the engine sends each request as `think` and the daemon runs it through the provider layer of the profile, so provider keys never reach the engine. Every snapshot starts with `models`, the connected models that accept images and tools.

## Lines home

Unless `lines.enabled` is false in the config, the daemon opens `<profile>/lines` as the Lines home workspace: at startup when the profile already has `lines/lines.json` (and always in server mode), otherwise on the first Lines command a client sends, so a profile that never used Lines has no extra workspace and the daemon can still go idle. It always uses `retain: always`, whatever `--retain` says, is restarted by the usual policy, carries `lines: true` in `GET /v1/workspaces` and `/api/workspaces`, and its runtime gets `FLECTEN_LINES=1`. The home is listed first, as "Lines", by `projects.list` and `/api/projects` and cannot be removed.

The daemon observes every relayed message, as for remote notifications, and sends the home `lines.event` commands for tasks Lines started (finished, failed, approval, question) and for incidents in any workspace when a line has `incidents` on: a Worker watchdog incident with no recovery within 90 seconds, a running session silent for 10 minutes while not waiting for the person, a runtime the restart policy gave up on, and a provider failure. It sends at most one incident per session and kind every 10 minutes. See [Lines](LINES.md).

## Workspace lifetime

Retention decides how long a runtime lives, per daemon (`--retain`):

- `always` (default for `flecten host start`): a runtime works until its workspace is closed or the daemon stops, with or without clients. A runtime that exits on its own is started again after 1, 2, 4, 8 and 15 seconds; 30 seconds of stable operation resets the sequence, and after the last attempt the runtime stays down until a command asks for it.
- `clients` (default for a daemon owned by the desktop app): a runtime stops when its last client lets go. A client that closes its WebSocket with code `1000` lets go on purpose and the runtime stops at once; a connection that just drops has 10 seconds to come back. If the runtime is busy when they end (a running chat, a pending approval or question, a job), it keeps working and is asked again every 10 seconds, so it stops only once it is idle.

Switching folders or opening a separate chat is not a stop request. The desktop keeps its existing connection to a busy workspace in the background. It checks the runtime's idle state before releasing that connection, so ordinary navigation never cancels a running chat, approval, job or review. The sidebar refreshes after the old workspace has written its index. Returning to a live workspace requests fresh status and reattaches to the original run without submitting the prompt again. Closing the app still releases its connections.

In both modes a stopped runtime starts again on the next command, and its clients learn about an unexpected exit from `agent.exit`. A project locked by another Flecten process (`project_locked`) is not retried in a loop: it starts again only on `hello`, `run` or a new `POST /v1/workspaces`, and other commands are refused with the lock message.

A daemon started with `--owned` belongs to the process that started it: it stops when that process closes the daemon's stdin, so a crash of the owner never leaves a core behind. The desktop app starts its daemon this way.

A close code of `1001` from the daemon means the workspace was closed or the daemon is stopping.

## Problems

Refusals are RFC 9457 problem details with `content-type: application/problem+json`. Clients branch on `code`, never on the text:

```json
{ "type": "about:blank", "title": "Unauthorized", "status": 401, "code": "unauthenticated", "detail": "a valid bearer token is required" }
```

A refusal of `POST /v1/link` also carries `reason`, one of `bad_address`, `unreachable`, `tls`, `bad_code`, `version` or `refused` (see `link.connect` in [PROTOCOL.md](PROTOCOL.md)).

| Code | Status | Condition |
|---|---|---|
| `misdirected_request` | 421 | `Host` does not name this listener |
| `origin_forbidden` | 403 | Loopback received an Origin or a browser request failed its Origin check |
| `unauthenticated` | 401 | Invalid bearer token or missing, invalid or expired device cookie |
| `not_found` | 404 | No such route |
| `method_not_allowed` | 405 | The route exists for another method |
| `unsupported_media_type` | 415 | The body is not `application/json` |
| `invalid_json` | 400 | The body does not parse |
| `invalid_workspace` | 422 | `cwd` is not an absolute path of an existing directory |
| `workspace_conflict` | 409 | The folder is already open in the other project mode |
| `workspace_not_found` | 404 | No workspace has this id |
| `invalid_command` | 422 | The command envelope is malformed or its `type` is unknown |
| `command_refused` | 409 | The workspace is closed or locked, or the `requestId` is already in flight |
| `command_timeout` | 504 | The runtime sent no `response` in time |
| `runtime_exited` | 502 | The runtime exited before it answered |
| `invalid_client` | 422 | `client` is not a valid id |
| `upgrade_required` | 426 | The socket path was requested without a WebSocket upgrade |
| `upgrade_failed` | 400 | The WebSocket upgrade could not complete |
| `shutting_down` | 503 | The daemon is stopping and accepts no new work |
| `invalid_remote` | 422 | Invalid settings, pairing, presence or subscription body |
| `invalid_pairing` | 401 | Wrong, expired or spent code |
| `pair_rate_limited` | 429 | More than ten failed attempts per peer in a minute |
| `remote_disabled` | 409 | Pairing requested while disabled |
| `project_forbidden` | 403 | Folder or mode outside saved projects |
| `invalid_upload` | 422 | Invalid file name or missing content type |
| `too_large` | 413 | Browser request exceeds its size limit |
| `internal` | 500 | An unexpected failure |

`bun scripts/docs-check.mjs` compares this table with `ProblemCode` in `crates/daemon-core/src/problem.rs` in both directions.

## Desktop app

The Electron shell (`shell/agent-bridge.mjs`) reads the discovery record of its profile. With a live daemon it attaches to it; without one it starts `flecten-agent host start --owned --profile <userData> --open <folder>` and waits for `daemon.ready`. It then opens the selected folder, uses one WebSocket per attached workspace with the token as a subprotocol, and passes foreground commands and messages between the window and the daemon. If the socket drops while the daemon lives, the shell reconnects once from its last cursor; when the stream cannot continue it reports `agent.exit` and the window reconnects as it does after a core restart. Restart uses a separate trusted IPC action. The renderer never receives the discovery token.

## Interrupted tasks

Transport recovery and task recovery are distinct. A reconnect does not resend the prompt. At startup the runtime checks the selected journal branch for an interrupted Talker or Worker. With `sessions.autoResume` enabled, valid configuration and project trust, eligible runs continue at most once, subject to `sessions.maxConcurrent`. A second crash during that continuation requires review.

A user stop, terminal failure, pending approval or question, unfinished tool call, uncertain job, orphaned subagent, damaged history or ambiguous role requires review rather than background execution. Completed runs stay completed. An ordinary session command, a branch change or deletion supersedes that session's pending recovery. This policy uses the journal, not an assumption that an external action can safely be repeated.

## Scope

The optional user service owns the daemon independently of the desktop. HTTPS terminates at the configured proxy. Devices share workspace permissions. Webhook ingress is unsupported.
