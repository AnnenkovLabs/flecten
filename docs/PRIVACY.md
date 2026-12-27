# Privacy and Observability

This document specifies what Flecten stores locally, how to delete or export it, and what data leaves the machine.

## Local Storage

- `.flecten/sessions/<id>/events.jsonl`: session event log, including raw user messages stored verbatim.
- `.flecten/sessions/<id>/logs/`: full redacted tool outputs.
- Session attachments: copies of submitted images, PDFs, audio, and text attachments stored with mode `0600`. Events store metadata references rather than inline base64 so sessions can reopen or fork even if the original source file is deleted.
- `.flecten/sessions/<id>/pages/N.md`: context compaction pages (`Changed`, `Where`, `Rules`, `Next`, `Risks`).
- `.flecten/checkpoints/`: pre-image and post-image file snapshots.
- `~/.flecten/skill-cards.json`: skill metadata written at the user's request, and the model last used for it.
- `.flecten/diagnostics/`: bounded operational log, counters, recent errors, crash reports, and user-generated diagnostics bundles.
- `.flecten/sessions/exports/` and `.flecten/exports/`: explicit user-initiated session exports.
- `.flecten/mcp-apps/` (or the desktop profile): copies of opened MCP widget pages, removed with their server.
- Backend secret store: provider API keys, MCP server keys and client secrets, and MCP OAuth tokens stored in the OS keychain or a mode-`0600` fallback file; the renderer receives only `isSet` and source metadata.

All project paths live under the workspace root, and the core never uploads these files automatically.

## Deletion and Export

Deleting a session from the UI (`sessions.delete` with `confirm: true`) moves its directory to `.flecten/trash/` so accidental deletions can be recovered manually until expired. `retentionDays`, `maxSessions`, and `trashDays` under `sessions` in the config file control this: retention archives old completed sessions without touching active, interrupted, or queued tasks, while trash purges entries past `trashDays`.

**Export history** (`sessions.export`) writes a private mode-`0700` export bundle under `.flecten/exports/` containing redacted `events.jsonl` plus copied session attachments, published atomically with symlinks rejected. Exported bundles survive deletion of the source session, are never transmitted over the network, and remain on disk until deleted manually.

## Redaction

Core redaction rules live in `crates/base/src/redact.rs`, with structured diagnostics wrappers in `crates/observability/src/redact.rs`:

- Strings are scrubbed for known API key prefixes, `Bearer` tokens, `api_key=`, `api-key:`, AWS/Google/GitHub credentials, JWTs, and PEM blocks.
- Object keys matching `apiKey`, `authorization`, `cookie`, `headers`, `password`, `token`, `secret`, and their variants are replaced wholesale with `"[redacted]"`.
- Streaming redaction runs before shared event listeners, live UI updates, and replay buffers, and again before writing `logs/`, `pages/N.md`, crash reports, and diagnostics bundles. Separate stream buffers for `stdout`, `stderr`, assistant text, and reasoning hold partial chunks across boundaries so split secrets cannot leak, and configured secret values are scrubbed regardless of token format.
- Object traversal depth is bounded and circular references are tagged safely.

## Crash Reports

If a workspace runtime encounters an unhandled promise rejection, it allows up to two seconds to save a local report in `.flecten/diagnostics/crash.json` before exiting with an error.

`buildCrashReport` captures error name, message, code, stack trace, `traceId`, `sessionId`, app version, and recent log lines after running stack traces and messages through redaction. Provider keys and auth headers are never included.

## Diagnostics Bundle

`buildDiagnosticsBundle` collects:

- app version, Git commit, and OS platform;
- workspace, config, session, log, and diagnostics paths with `$HOME` collapsed to `~`;
- sanitized provider metadata (name, protocol, host, and env-var name, omitting `apiKey`, `headers`, and request bodies);
- recent redacted errors;
- config structure (field keys and value types only, without values).

Generate a bundle via **Settings > About** (which reveals the local output path and copies a summary) or via CLI: `bun scripts/diagnostics.mjs --out <path> --format directory|tar`, which asks the agent in `dist/` for it. Operational counters and trace IDs stay in a bounded local log excluding prompts and tool outputs. Review the bundle for sensitive filenames or paths before sharing; generating a bundle transmits nothing on its own.

## Privacy Boundaries

- **Flamewake** processes speech on the computer. While working, it sends screen images to the provider of its model: Fireworks, or the Flecten provider you chose in its settings. Its notes are searchable in personal Atlas and readable by Lines. Connected clients, including paired devices, can receive transcribed text.
- **Lines** sees what you press and open in Flecten while **Lines sees what you do in Flecten** is on (the default) and at least one line exists. The UI sends the names of activated controls, screens, shown errors and run states to the local runtime, which keeps the last 200 per device in memory. With your next message to a line, at most the 15 since the previous one go to that line's model and are saved with the message in its journal. An error shown to you can be sent to the line's model on its own. Typed or pasted text, contents of messages, files, terminal and browser previews, selections and password fields are never collected. Control names that come from your content, such as chat titles or file names, are cut at 80 characters. Turning the switch off collects nothing. See [Lines](LINES.md#reactions-and-flecten-itself).
- **Voice input**: microphone capture starts only on explicit button press, buffers audio in memory without writing audio files or logs, and places transcribed text in the composer draft until sent. Pressing `Escape` or **Cancel** releases the microphone and aborts any active request or local recognition process. Recordings cap at 90 seconds:
  - **Provider API mode**: sends up to 2.9 MB of audio (16 kHz WAV) to `/audio/transcriptions` on the configured `voice.provider` (defaulting to the active provider) using its credentials and network settings.
  - **On this computer**: converts audio in memory to 16 kHz mono PCM16 WAV (max 2,900,044 bytes) and pipes it via `stdin` to a local process that uses no network, with zero cloud fallback.
  - **Engine & model setup**: **Pick a model** downloads the engine from GitHub and **Download** the model from Hugging Face, exposing standard HTTP download metadata (IP address, file name) without ever sending user audio. To recommend a model, Flecten reads the system languages, keyboard layouts, memory and graphics card; they stay on this computer. Cache locations and cleanup are documented in [VOICE.md](VOICE.md).
- **Twin** stores cases in the profile's shared library. The project retains its own source choices and switch. On migration, the previous project state stays in `.flecten/twin.json.v2.bak`. Training on selected histories can send messages and surrounding actions, including command arguments and code excerpts, to the configured model. Review the sources before starting an import. See [Twin](TWIN.md).
- **Skill selection**: after each message, recent conversation text with secrets redacted and the names, descriptions, and metadata of installed skills go to the configured selection model. It is skipped for protected providers and when no user or project skill is installed; `skills.scout.enabled: false` turns it off. Writing metadata sends full skill texts to the model the user picks, only after they start it.
- Automated redaction is defense-in-depth and does not replace human review before sharing a diagnostics bundle.
- File checkpoints follow their own lifecycle independent of session deletion.
- **Telemetry**: anonymous usage, reliability, and performance telemetry is enabled by default (`telemetry.enabled: true`, with independent `telemetry.diagnostics: true` and `telemetry.usage: true` categories) and sent via PostHog EU Cloud (`https://eu.i.posthog.com`) in personless mode (`$process_person_profile: false`) under a random `anon_<uuid>` ID stored in the desktop profile (`telemetry-id.json`). Delete that file while Flecten is closed to get a new random ID on the next start, so later events do not share an identifier with earlier ones. Events already sent keep the old ID. First-run onboarding lets you keep all telemetry on, switch off technical diagnostics (`diagnostics`) or feature usage (`usage`) independently, or disable telemetry altogether. **Settings > About** turns telemetry on or off; the two categories are separate in the config file. You can also turn it off by setting `DO_NOT_TRACK=1` or `FLECTEN_TELEMETRY=0` (automated headless, smoke, CI, and test runs disable telemetry automatically). Events carry only app version, OS/arch, startup and run timings, token/cache counts, subsystem health summaries (MCP server readiness counts, skill diagnostic counts, sandbox availability, provider test/probe status, hook failures, Worker acceptance criteria counts, background job exit status, turn resets, translation failures, and classified UI/shell/command/tool failure codes without raw error messages), crash codes, and high-level screen/feature usage, and never include prompts, model outputs, source code, file or folder paths, custom provider/MCP names, credentials, or personal details. Local `DiagnosticsRuntime` files stay on disk even when telemetry is turned off.
- Searching for an MCP server sends the search words to `registry.modelcontextprotocol.io`, and only when you search. The first results show their pictures, which are downloaded from the publisher's site or GitHub avatar. A connected server's picture comes from the server or from its site. Logos of well-known services ship with the app.
- Explicit user/agent actions connect to configured LLM providers, MCP servers, `web_fetch`/`web_search` targets, configured image generation services (the prompt and the input pictures of that call), the public GitHub PR API, the model catalog, the release update feed, and voice model hosts; OAuth flows open the browser only after explicit user consent and store tokens in the backend secret store.

## Agent browser

The agent browser keeps sign-ins, passwords, contacts, extensions and visited pages on this computer, in the folder `browser` of the profile. Passwords and sign-ins are encrypted. Flecten sends none of it to its own servers. What a model provider receives: the text and pictures of the pages the agent looks at, with passwords and one-time codes always replaced and usernames and contacts replaced by default. The visited sites see an ordinary browser on your network address.

Flecten contacts these services for it: GitHub for the Camoufox download, and the Chrome Web Store and Mozilla when you or the agent look for, install or update an extension. See [BROWSER.md](BROWSER.md).
