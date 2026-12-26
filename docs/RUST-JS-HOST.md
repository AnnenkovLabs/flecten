# The JavaScript helper

The core is a Rust program. The code of users is JavaScript: scripts of `batch_exec`, Twin and Lines plugins, and modules. So is Playwright, which drives the pages of the agent browser. Both run in `flecten-js`, a small Bun program in `js/`. The core starts it only when there is such code to run or a browser to open.

## Building and finding it

`bun run build:js` compiles `js/main.ts` to `dist/flecten-js` (`scripts/build-js.ts`); `bun run build:agent` does the same together with the core. The release puts it beside the core, and so does the copy for the background service of an AppImage.

`fl_base::js` finds the helper in this order: the path in `FLECTEN_JS`, `flecten-js` beside the running program, and `js/main.ts` of the repository through `bun` for a development build.

## Modes

| Command | Runs | Speaks |
| --- | --- | --- |
| `--script-host <file>` | one script, which has the pipes for itself | what the caller of the script agreed with it |
| `--module-host <entry>` | `runtime.entry` of a module | MCP on stdio; the core connects to it as to any MCP server |
| `--platform-host` | `platform.entry` of a module | the protocol of the platform host below |
| `--browser-host` | the browsers of all chats of a runtime | the protocol of the browser host below |

An error at the start goes to standard error with keys removed, and the exit code is 1. `--module-host` reads `FLECTEN_MODULE_NAME`, `FLECTEN_MODULE_VERSION`, `FLECTEN_WORKSPACE` and `FLECTEN_MODULE_ROOT`, and runs the cleanup of the module once when its input closes or on `SIGTERM` and `SIGINT`.

## The platform host

One process serves one loaded revision of one module. It starts when a trusted project has an enabled module with `platform`: for `scope: "project"` before the first chat, for `scope: "session"` when a chat activates the module. Its working folder is the workspace, and `entry` lies in a private copy of the module. A process that ends by itself is started again before the next turn.

Both sides send JSON-RPC 2.0 messages, one JSON object on each line of standard input and output. Each side numbers its own requests, so an `id` is always read together with its direction. Everything the module prints goes to standard error. The core skips a line that is not a message.

### Answers

A result is `{ "value": ... }`, or `{ "stream": true }` when the answer is a stream. The stream is named by the `id` of the request it answers. The receiver takes one item at a time with `stream.next`, so a slow reader slows the source down.

An error is `{ "code": -32000, "message": "...", "data": { "code": "...", "ref": 7 } }`. The core numbers the errors it sends in `ref` and keeps the last 64. A module that throws such an error on sends the `ref` back, and the core goes on with the original error. An error of the module itself has no `data` and gets the code `module_failed`.

### Requests of the core

| Method | Parameters | Value |
| --- | --- | --- |
| `open` | `apiVersion` (1), `module`, `entry`, `workspace`, `moduleRoot`, `sessionId` for a session platform | `registrations`: a list of `service`, `signature`, `mode` (`provide`, `replace`, `wrap`); `requirements`: signature by service |
| `call` | `registration` (index in that list), `input`, `live` | the output of the service, or a stream |
| `provider.stream` | `id` of the request of the module that brought a provider of its own, `request` | a stream of model events |
| `stream.next` | `id` of a request that the module answered with a stream | `value`, or `done: true`, directly in the result |
| `close` | none | nothing; runs the cleanup |

`live` has what a call carries beside its input:

| Field | Meaning |
| --- | --- |
| `provider` | `id` and `model` of the provider of the run |
| `context` | `sessionId`, `callId`, `cwd`, `logDir` and `tools`, the names of the active tools |
| `tool` | `name`, `description`, `parameters`, `source` and `mutating` of the called tool |
| `budget` | why the run has used up its limit |
| `stopped` | the run should finish its step and stop |

### Requests of the module

| Method | Parameters | Value |
| --- | --- | --- |
| `next` | `call`, `input`, `emit`, `provider` | the answer of the step below |
| `require` | `service`, `signature`, `call`, `input`, `emit`, `provider` | the answer of a service of the harness or of another module |
| `provider.stream` | `call`, `request`, `rateLimit` | a stream of model events from the provider of the run |
| `tool.run` | `call`, `name`, `args`, `id` | a tool result; the call has the same permission checks as one of the model |
| `stream.next` | `id` of a request that the core answered with a stream | `value`, or `done: true` |

`call` is the `id` of the running `call`. `require` may leave it out, for work outside a call. `next` for a model leaves out `input` when the request goes on unchanged, which saves sending the conversation again. `emit: true` says that events should come back to the module, and `provider` (`id`, `model`) that the module brought its own; without them the core uses those of the run.

### Notifications

| Method | Direction | Parameters | Meaning |
| --- | --- | --- | --- |
| `cancel` | both | `id` of a request of the sender, `reason` | aborts it; the answer still comes |
| `stream.return` | both | `id` of a request of the sender | the reader left the stream |
| `stop` | both | `id` of a request of the sender | an agent run should finish its step and stop |
| `emit` | both | `id` of a request of the receiver, `event` | an event of the agent loop, without `sessionId` |
| `progress` | from the module | `id` of the `call`, `text` | the tool call is alive, with text for its card |
| `budget` | from the core | `id` of the `call`, `text` | the run has just used up its limit |
| `rateLimit` | both | `id` of the `provider.stream`, `attempt`, `delayMs` | the provider waits before it tries again |

### Contracts

The JSON of the built-in services is that of the Rust types in `crates/ports/src/services.rs`.

| Contract | Input | Output |
| --- | --- | --- |
| `harness.storage@1` | `StorageRequest` | the value of the operation |
| `harness.agent@1` | `AgentServiceInput` | `LoopResult` with the whole conversation |
| `harness.model@1` | `ModelServiceInput` | a stream of `ModelEvent` |
| `harness.compact@1` | `CompactServiceInput` | `CompactServiceOutput` |
| `harness.tool@1` | `ToolServiceInput` | `ToolResult` |

A contract of a module (`defineService(id, input, output)`) has the JSON schemas of both sides as its signature. Two modules fit when id and signature are the same. The helper checks input and output with the schemas of the module.

`js/platform/adapters.ts` turns this JSON into the arguments that module authors know (`js/platform-sdk.ts`): `next(messages, options)` with an `AbortSignal`, `context.tools`, `emit` and a provider with `stream`.

### Unloading

A module is unloaded when it is switched off, loses its trust, gets a new revision or its chat closes. New calls go to the new state at once. The old process stays until its last call or stream ends:

1. The core sends `close`. The helper aborts the `signal` of the module, ends its streams and runs the cleanups of `effect`, last one first. Errors come back together as `Module X cleanup failed: ...`.
2. The core closes standard input. The helper waits at most 5 seconds for setups of `effect` that still go on, cleans up after them and exits.
3. A cleanup that takes longer than 30 seconds, or a process that does not exit within 6 more, is killed. The private copy of the module is deleted after that.

The helper goes the same way when its input closes because the core has died.

### Limits

- Only the documented fields of `LoopOptions` and `ToolContext` exist in the helper. Live objects of the core other than those above do not cross.
- A `budgetExhausted` function that a wrapper changes before `next` stays in the helper: the step below keeps the limit of the run.
- Module code has the rights of the user. The process keeps a crash away from the core and is not a sandbox.

## The browser host

One process of `js/browser` has the browsers of all chats of a runtime, one browser context for each chat. The crate `fl-browser` starts it when a chat first opens a browser, and ends it when no chat has had a browser for five minutes. It keeps one Chrome and one Camoufox, and one more of each for browsers without extensions, and stops one that nobody has used for five minutes.

The helper has the pages, the control that person and agent hand each other, and the pictures for the window. The core has the vault, the profiles, the history, the programs and extensions, the approvals and the words around a tool. The helper never sees the vault: it asks for the one login, passkey or set of sign-ins that it needs at that moment. Nothing secret goes into arguments, the environment or standard error.

Messages, answers, errors, `cancel` and `stream.next` are those of the platform host; `fl_base::js::Peer` and `js/platform/peer.ts` are shared. An error that the helper made gets the code `browser_failed`, and `BrowserReply`, `BrowserState`, `BrowserCommand` and `BrowserDrawing` are the types in `crates/browser/src/reply.rs` and `shared/browser.ts`.

### Requests of the core

| Method | Parameters | Value |
| --- | --- | --- |
| `browser.open` | `sessionId`, `mode`, `openedBy`, `extensions`, `profile` (`id`, `name`) | `notes`; the chat must have no browser yet |
| `browser.arrive` | `sessionId`, `url` or nothing to stay | `url`, `note`, `error`, `navigations`, `notices` |
| `browser.call` | `sessionId`, `name` (`go`, `look`, `read`, `act`, `tabs`, `shot`, `login`), `args`, `folder` for downloads | `BrowserReply`; pictures as `mimeType` and `data` in base64 |
| `browser.devtools` | `sessionId`, `tool` (`script`, `console`, `network`, `mock`, `emulate`, `styles`, `performance`, `memory`, `audit`), `args`, `folder` | `url` with `text`, or with `body` in base64 for the body of a response |
| `browser.pane` | `sessionId`, `command`: a `BrowserCommand` about the page | the answer for the window |
| `browser.hold` | `sessionId` | waits while the person has control; `since`, `from` and `timedOut`, or nothing when it did not have to wait |
| `browser.report` | `sessionId`, `from`, `changes` | `url` and `page` as the model reads it, or nothing when the browser was closed |
| `browser.drawing` | `sessionId` | `drawing` and `marked`, once, or nothing |
| `browser.close` | `sessionId`, `discard` to keep no sign-ins | nothing |
| `browser.cookies` | `sessionId`, `cookies` | nothing |
| `browser.forget` | `sites` | nothing; every open browser forgets them |
| `extension.set` | `id`, `extension` (`id`, `name`, `path`) or nothing to unload it | nothing |
| `extension.runtimeId` | `id` | the id that the running Chrome gave it, or nothing |
| `close` | none | nothing; saves the sign-ins and closes every browser |

### Notifications of the core

| Method | Parameters | Meaning |
| --- | --- | --- |
| `engine.progress` | `id` of the `engine` request, `name`, `received`, `total` | a download goes on |
| `engine.retire` | none | the add-ons changed: Camoufox ends as soon as nobody uses it |
| `browser.step` | `sessionId`, `step` or null | what the agent does right now |
| `browser.notice` | `sessionId`, `text` | a line for the next result |
| `browser.profile` | `id`, `name` | a profile has a new name |

### Requests of the helper

`call` is the `id` of the running `browser.call`. Only the logins that `logins` gave to a call can be used by it.

| Method | Parameters | Value |
| --- | --- | --- |
| `engine` | `kind` (`chrome`, `camoufox`), `extensions` | `path`, `addons`, `extensions`, and `problem` when the installed ones cannot be read; the program is downloaded first when it is missing |
| `signIns` | `profile` | the storage state of Playwright |
| `signIns.keep` | `profile`, `seeded`, `current` | nothing |
| `logins.known` | `site` | `id`, `username`, `passkeys` and `profile` of each login |
| `logins` | `call`, `site`, `profile` | `logins` without secrets, `profiles`: name by id |
| `logins.approve` | `call`, `login` | nothing; an error when the person refuses |
| `logins.secret` | `call`, `login`, `kind` (`password`, `code`) | the value, after `logins.approve`; the core keeps it from every model from then on |
| `logins.newPassword` | `call`, `site`, `username` | a strong password |
| `logins.save` | `site`, `username`, `password`, `profile` | nothing |
| `logins.offer` | `site`, `username`, `password` | `site` and `update`, or nothing when it is saved or not wanted |
| `logins.neverOffer` | `site` | nothing |
| `passkeys.create` | `options`, `origin`, `profile` | the credential in the JSON form of WebAuthn |
| `passkeys.sign` | `options`, `origin`, `login` | the same; the code of an error is the name of a `DOMException` |

An error with the code `vault_locked` means that the vault waits for its password: a browser then opens without sign-ins and says so.

### Notifications of the helper

| Method | Parameters | Meaning |
| --- | --- | --- |
| `alive` | `id` of a request of the core | it waits for the person and is not stuck |
| `browser.state` | `state`, `navigations` | a new `BrowserState` |
| `browser.frame` | `sessionId`, `pageId`, `data` | a JPEG picture of the page in base64, while someone watches |
| `browser.visited` | `sessionId`, `url`, `title`, `by` | for the history |
| `logins.sent` | `sessionId`, `site`, `username`, `password` | the person signed in, so the core keeps the password from every model |
| `engine.closed` | none | no Camoufox with add-ons runs any more |

### The end

`close` has 15 seconds; then the core closes standard input, and a process that has not exited 6 seconds later is killed. When the helper dies, each of its browsers becomes `failed` with "The browser stopped.", running calls fail with the same words, and the next `browser_open` starts a new helper. When the core dies, standard input ends: the helper closes the browsers within 5 seconds, without saving, and exits. A Chrome or Camoufox whose helper was killed ends with its pipe.
