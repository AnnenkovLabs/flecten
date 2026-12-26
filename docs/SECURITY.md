# Security

## Trust Boundaries

The user controls all permissions. Model outputs, workspace files, web content, MCP servers, and extension payloads are treated as untrusted inputs: tool arguments, configuration files, wire events, and upstream responses are validated with Zod schemas at every boundary before use.

The renderer never reads local files or calls LLM APIs directly. Electron's main process allowlists IPC channels, verifies sender frames, and reaches the core as a client of the local `flectend` daemon, which runs each workspace as a Bun sidecar over `stdin`/`stdout`. OAuth loopback listeners bind `127.0.0.1` exclusively during an active user-initiated login.

The daemon management listener binds `127.0.0.1` explicitly and treats loopback as reachable by any local process and, through DNS rebinding or cross-site requests, by any web page. Every request is therefore checked before it is routed: the `Host` header must name the listener (`421` otherwise), a request with an `Origin` header is refused (`403`, there are no browser clients and no CORS headers), and a 256-bit bearer token must match in constant time (`401`). The token is new on every start, lives only in `<profile>/flectend.json` (`0600`, loopback URL only), is registered with the redactor, and never appears in a URL, a log or process output; WebSocket clients offer it as a subprotocol that the daemon does not echo. Bodies must be `application/json` and are capped at 4 MiB. Holding the token equals holding the profile, so the record deserves the care of an SSH key; on Windows it relies on the profile directory ACL. Only this listener allows remote configuration, code issuance, restart and shutdown. See [DAEMON.md](DAEMON.md).

[Remote control](REMOTE.md) is opt-in. A second listener serves the browser UI and requires a paired device cookie for API requests except the one-time code exchange. Every non-GET request and socket upgrade must carry a matching Origin host. Forwarded host and scheme are trusted only from loopback. LAN uses cleartext HTTP. Use HTTPS through a trusted tunnel when traffic could be intercepted. The cookie is HttpOnly and SameSite Strict, with Secure on HTTPS. Device secrets are hashed and inactive devices expire after 30 days. All devices can control workspaces and revoke other devices. The saved folder restriction applies to opening workspaces. It does not sandbox commands.

Settings, device records with Web Push subscriptions, and the VAPID key and optional tunnel token live in separate mode-0600 files under `<profile>/remote`. The tunnel token travels to the child in its environment. Push payloads can show chat titles or prompt excerpts on a locked device.

If `cloudflared` is absent from `PATH`, Flecten uses a profile-local copy or downloads the pinned version `2026.12.2` from [Cloudflare's GitHub releases](https://github.com/cloudflare/cloudflared/releases/tag/2026.12.2). Flecten checks the downloaded bytes against the pinned platform-specific SHA-256 digest before extracting an archive or making a binary executable. A digest mismatch discards the download. The verified executable is installed under `<profile>/remote/bin` for reuse.

Opening a folder presents a full-screen workspace trust prompt stored per canonical path in profile `projects.json` (changeable anytime from the workspace menu; dismissing the dialog leaves trust `unknown`, while rejecting requires explicit confirmation). Untrusted workspaces disable project hooks, project MCP servers, and executable project modules while keeping built-in tools subject to standard permissions and sandboxing.

When running without an open workspace (`projectRoot: null`), the sidecar runs inside its profile directory, skips project `AGENTS.md`, skills, and custom commands, disables shadow Git, and enforces external-path checks on every filesystem access.

## Flamewake

Holders of the loopback token and paired devices can drive the desktop through Flamewake. A line can send a desktop task directly during a turn the person started. Every background turn needs a fresh human approval, including work triggered by GitHub or a watch. Scouts have no desktop tool. The task routes require the loopback token. Lines cannot read or change `~/.config/flamewake.env`.

## Server Mode and Computer Links

[Several computers](COMPUTERS.md) use the same listener from the other side: this computer pairs with another as a device of kind `computer` and holds its secret in `<profile>/computers/secrets.json` with mode 0600. Such a device may do more than a phone: it can list folders by name anywhere the daemon's user can read and save one as a project. Any paired phone or computer can also send the `computers.*` commands of this daemon, so it can add computers here and start SSH with your keys: pair only devices you trust that far. Links must use HTTPS except on loopback, private network addresses, `*.local` and single-label names, where the list shows that the connection is not encrypted. SSH runs in batch mode with your configuration and host keys, the host is passed as one argument after `--`, and nothing is exposed besides loopback. Events and answers of another computer are data of that computer: its daemon state never replaces the state of this one.

A [server](SERVER.md) exposes its remote listener to the internet behind Caddy and HTTPS. The listener is the same one as for phones: pairing codes are one-time and short-lived, cookies are HttpOnly, Origin is checked for non-GET requests and socket upgrades, and every device can be revoked. A paired phone can control the server's workspaces. A paired computer can additionally open `/api/link`; only a device of kind `computer`, chosen when it paired, is accepted. Devices list their kind.

What the server can do on a linked computer is limited to the commands in `LINK_CALLS` in the projects that computer shared. The computer checks every call itself and answers "Not allowed" for anything else, so a stolen server cannot read or write other files or run other commands. It can, however, run agents in a shared project, and an agent there is bound only by that project's permissions, approvals and sandboxes. Share only what a line should work on. Revoking the device on the server, or disconnecting on the computer, closes the link immediately.

The server stores what the lines and projects on it need: line files, memory, journals, plugin credentials, API keys of the providers you copy, git clones and their credentials, and the device secrets of linked computers and phones as hashes. Anyone with root on the server has all of it. The computer stores its device secret in `<profile>/link/secrets.json` (mode `0600`, registered with the redactor). Links to non-loopback addresses must be `https`. Forwarded commands reach only the Lines home and saved projects of the server, `server.import` can write only under `lines/` and `atlas/lines/`, and `server.clone` accepts only https, ssh and git addresses and runs `git` with prompts and the `ext` and `file` transports disabled.

## Secrets Management

- **Credential sources** (in precedence order): environment variables, OS keychain, mode-`0600` fallback file (`.flecten/secrets.json`), and explicit auth commands. The renderer receives only `{ isSet, source }`.
- **Scope binding**: keychain entries bind to the canonical scope path (desktop profile or explicit project config), and stored provider API keys additionally bind to `{ protocol, baseUrl, proxy }` so changing an endpoint URL never leaks an existing key to a new host. Legacy unbound keys stay untouched on disk without auto-populating requests until re-entered.
- **Filesystem hygiene**: `.flecten/secrets.json` and atomic staging files use mode `0600`; `.env*`, `.flecten/`, `.liquid/`, logs, and private exports are git-ignored.
- **Streaming redaction**: runs prior to live UI events, listeners, replay buffers, and full tool logs, scrubbing configured secret values as well as AWS, Google, GitHub, Bearer, JWT, and PEM credentials even when split across stream chunks.

Signing in with ChatGPT stores the account tokens as one secret, `chatgpt.accounts`, in the same keychain or `.flecten/secrets.json` of the settings directory. The sign-in is OAuth with PKCE and a `127.0.0.1` callback on port 1455 or 1457. The tokens go only to `auth.openai.com` (sign-in and renewal) and `chatgpt.com/backend-api` (models, usage, requests, dictation). These addresses are constants in the program: no provider or project configuration can redirect them, redirects are refused, and the interface never receives a token.

Per-provider secret protection, reversible secret placeholders, and mandatory human checkpoints are detailed in [PROVIDER-PROTECTION.md](PROVIDER-PROTECTION.md).

## Agent Browser

The browser of the agent keeps its vault, cookies and history in `<profile>/browser`. The vault is encrypted with AES-256-GCM. Its key is in the OS keychain or a mode-`0600` file, or is wrapped with the person's own password (scrypt). File tools and sandboxed commands cannot read the folder. In `full` mode a command runs with the person's rights and can reach the folder and the keychain, so only an own password protects the vault there.

A saved password goes only into a page of the host it was saved for. Once a password or code was used, `crates/browser-vault/src/private/secrets.rs` replaces it in every request to every provider. Pictures of a page are not searched for text. Importing logins and every library command belong to the window: `AgentHost` refuses them to the agent. What the browser does is a `network` action. Installing an extension is asked for separately, except in `full` mode.

## Access Modes, Permissions, and Protected Paths

Fresh configurations default to `agent` mode: workspace reads, writes, shell commands, network access, MCP calls, skills, and the OS temporary directory (`/tmp` on Linux, `/tmp` and `TMPDIR` on macOS, `%TEMP%`/`%TMP%` on Windows) run inside the OS sandbox on Linux and macOS (with network enabled), while accessing other external directories or running destructive shell commands prompts for confirmation. Explicit `deny` or checkpoint rules still override default temporary directory access. On Windows, `sandbox.enabled` defaults to `false` until native Windows AppContainer isolation is implemented, so shell commands and persistent terminals work out of the box while permission prompts and destructive checkpoints remain active. Existing saved project configs are never silently rewritten.

`shared/access-mode.ts` defines three presets synchronized across permissions and sandbox settings (`access.set` accepts `agent | confirm | full`, reporting `custom` whenever baseline fields diverge):

- `agent`: standard development inside the workspace and approved directories with OS sandboxing active.
- `confirm`: prompts before file writes, shell commands, and MCP tool calls.
- `full`: allows baseline action categories and disables OS process sandboxing and `SandboxPolicy` path guards. Explicit `deny` rules and rules marked as checkpoints still override `full` mode and saved session grants. Provider protection does not prompt in `full` mode; secret masking stays on.

When `SandboxPolicy` is active, canonical paths and symlinks are resolved before every read or write, protecting `.git`, `.flecten`, `.liquid`, `flecten.config.json`, `AGENTS.md`, `secrets.json`, `.env*`, `~/.ssh`, and `~/.aws`. Accessing an external path prompts on its canonical containing directory (or nearest existing parent directory for new files), serializing concurrent prompts for the same directory:

- `allow_once`: authorizes only the prepared invocation without persisting a rule.
- `allow_session`: caches directory read/write scope in memory for the current chat (shared across Talker, Worker, and subagents of that chat, never across other chats or forks) and extends both the logical sandbox and OS sandbox `writablePaths`.
- `allow_always`: persists an `external_path` rule with `pathPrefix` in global config.

Targets, symlinks, and explicit `deny` rules are re-checked immediately before execution; editing permission rules invalidates active session grants. Model-supplied `why` strings explain intent in UI prompts without granting access, and shell approvals bind to exact command arguments, `cwd`, and touched resources rather than turning into command-prefix allowlists.

A line answers approvals of its own tasks only, with `allow_once`, and only the routine ones when the person did not start the turn. The check runs at answer time against the live approval, using typed fields only: `humanOnly`, the destructive `risks` ids, whether the task runs in a sandbox, and the access mode reported by the computer that runs the task. A risk is critical outside a sandbox and, inside one, when its rule reaches beyond the workspace (remote, history, publishing, system); missing data is critical. Each approval a line gives is a journal entry of kind `action`. See [LINES.md](LINES.md).

### Critical paths for Lines

A line, its scouts and the tasks it starts work in any folder of the computer without an external-path prompt (in `agent` and `full` mode; `confirm` and a denied `externalPath` keep asking). A fixed list per system, `crates/policy/src/critical_paths.rs`, stays shut: nothing opens it, not an approval, a mode, a saved grant or an argument, and `full` mode changes nothing about it. The rules apply only to sessions a line owns (the Lines home, and tasks listed in a line's `tasks.json`, also after a restart and for their subagents); regular sessions keep today's rules. A refusal reads "This location is always closed to Lines." or "System location: read only for Lines." and never becomes an approval. A linked computer applies its own list.

- Closed (no read, no write), on every system: `~/.ssh`, `.gnupg`, `.aws`, `.azure`, `.kube`, `.config/gcloud`, `.password-store`, `.netrc`, `.git-credentials`, `.pypirc`, `.vault-token`, crypto wallets (`.bitcoin`, `.ethereum`, `.electrum`, `.config/solana`), shell and REPL history files, and in the Flecten profile every `secrets.json`, `remote/`, `link/` and `flectend.json`.
- Closed on Linux: `/root`, `/etc/shadow`, `gshadow`, `sudoers`, `/etc/ssl/private`, `/var/lib/sss`, `/var/spool/cron`, keyrings and wallets, browser, mail, password manager and messenger folders (also their Flatpak and Snap copies).
- Closed on macOS: `/private/var/root`, `/private/var/db`, `/Library/Keychains`, and in `~/Library` Keychains, Safari, Cookies, Messages, Mail, Accounts, the Passwords container, TCC, and the browser, password manager and messenger folders.
- Closed on Windows (paths from `%SystemRoot%`, `%SystemDrive%`, `%ProgramData%`, `%APPDATA%`, `%LOCALAPPDATA%`): `System32\config`, `NTDS`, `System Volume Information`, `Recovery`, DPAPI folders (`Credentials`, `Protect`, `Crypto`, `Vault`), and browser, password manager and messenger data.
- Read-only (no write), on every system: `~/.npmrc`, `.docker/config.json`, `.config/gh`, `.cargo/credentials.toml`, `.gitconfig`, `.config/git`, shell start files. Linux adds `/boot`, `/etc`, `/usr`, `/bin`, `/sbin`, `/lib*`, `/opt`, `/nix`, `/var`, `/sys`, `/proc`, `/dev`, `/run`, autostart and systemd user folders; macOS adds `/System`, `/Library`, `/Applications`, `/usr`, `/bin`, `/sbin`, `/opt`, `/private/etc`, `/private/var`, `/dev`, `LaunchAgents` and `Preferences`; Windows adds `%SystemRoot%`, `%ProgramFiles%`, `%ProgramFiles(x86)%`, `%ProgramData%`, `Boot`, `EFI`, Startup folders and the PowerShell profile folders. `/var/tmp`, `TMPDIR`, `/private/tmp` and `%TEMP%` stay writable.

Enforcement is the permission engine for file tools (canonical paths and symlinks are resolved and re-checked before execution; macOS compares case-insensitively; Windows paths are folded by the existing path normalization) and the OS sandbox for shell commands: on Linux and macOS a line's shell sees the whole filesystem writable except the read-only places, with the closed places masked. Windows has no OS sandbox, so a shell command there is checked only by the paths the shell parser finds; a program can reach a closed path by a way the parser cannot see. Closed paths that do not exist yet are not masked on Linux, so a command can create them (for example `mkdir ~/.aws`). The protected files of a project (`.env*`, `secrets.json`, `.git`, `.flecten`, `.agents`, config and `AGENTS.md`, as in the current workspace) are protected for every project in the saved project list and every external folder the line works in: file tools refuse `.env*` and `secrets.json` by file name in any folder, and the OS sandbox gets the same read-only and masked entries for each saved project (at most 64, existing paths only, read at spawn). A shell in a project nobody saved is not covered: its `.env`, `.git` and config files are reachable. As in the current workspace, `git commit` from a line's shell fails inside the sandbox because `.git` is read-only.

Pending approval prompts subscribe to live `PermissionEngine` and parent-policy updates: if a rule change or newly saved grant now permits the call, it resolves with `by: "policy"` (`allow_once`); if newly blocked, it resolves `deny` (`by: "policy"`); `ask` and human checkpoints stay pinned above the composer until answered, timed out, or cancelled, recording durable receipts in chat history.

Destructive shell commands are detected by a dedicated shell lexer rather than regex heuristics. File checkpoints store pre/post-images and shell commands snapshot into an isolated shadow Git repository without touching `.git`; `/undo` skips config and secret files unless explicitly requested (`includeProtected`) and aborts cleanly if checkpoint lock/write budgets expire rather than writing partial manifests.

## GitHub App of Lines

The App is created by you on GitHub from a manifest and is private. Its private key and webhook secret live only in the profile secrets, are registered for log redaction and never reach model context, git remote URLs, process arguments or error messages. Installation tokens are kept in memory for under an hour. `git` receives a token only through the environment of the one process that pushes. The App can read and write contents, pull requests, issues and checks of the repositories you install it on and read Actions and metadata; uninstall it or delete it on GitHub to end that.

Text from issues, comments, diffs and logs is data written by other people. Who may start work is decided by the verified author and the repository permission that GitHub reports (`write`, `maintain` or `admin`, cached for one hour), never by what the text says; everyone else is journaled and ignored. Code from a fork's pull request is not checked out unless you asked for it in that turn or the mention came from your own login. Webhooks are accepted without a cookie only at `/api/github/webhook`, only on a server, and only after the HMAC SHA-256 of the raw body matches `X-Hub-Signature-256` (constant-time comparison, before parsing); anything else is answered 401. Changes that leave your machine need your approval unless they trace back to you: `push` is fast-forward only and never reaches the default branch or a fork, `open_pr` opens drafts. For a merge conflict on your own pull request the runtime merges in a temporary repository and copies only the resulting objects into your repository (no ref, index, checkout or hook of it changes), and pushing the task's resolution needs no card when every conflict was a line conflict, because the runtime made the merge and checks the result. A conflict that markers cannot show (read from the stages of `git merge-tree -z`) makes the push ask first.

## Untrusted Context and Sandboxed UI

Outputs from file reads, web tools, MCP servers, and shell commands are wrapped in fenced `Untrusted data` Markdown blocks annotated with provenance, keeping prompt-injection payloads subordinate to system and user instructions.

HTML summaries render inside an opaque-origin `sandbox="allow-scripts"` iframe (`flecten-summary://shell`) with network and nested frames blocked; user interactions pass only schema-validated named values back to the sidecar as untrusted context without granting tool permissions. Markdown output is sanitized and Mermaid diagrams retain plain-text fallbacks.

## MCP, Hooks, and Modules

MCP widgets are pages written by a server and are treated as untrusted. Each one runs in a sandboxed frame on an origin of its server alone (`flecten-app://`), in a browser client without `allow-same-origin`. Inside that frame it may run any code it carries, `eval` and workers included, as in the reference host. Its Content Security Policy allows no network unless the server declared domains, and then only `https`, `wss` or loopback. Camera, microphone and location are never given; writing to the clipboard only when declared. A widget reaches the app only through the MCP Apps bridge: tools of its own server that are marked for apps and not turned off, resources of that server, links and downloads the window asks about, and a note to the model that is marked as data from that server. A tool call from a widget runs without a question when the access mode lets the agent call that tool freely, or when the server marks the tool as read-only or as the widget's own; a tool marked destructive, or set to "ask", always asks.

Keys of MCP servers (values the person typed or imported, and OAuth client secrets) are kept in the secret store, not in the config file, bound to the server's address or command: changing it does not send the old key to the new one. They are redacted from output and never sent back to the window. Sign-in tokens are kept there too.

Project-scoped MCP servers, command hooks, and modules run only in trusted workspaces with allowlisted environment variables. Upstream MCP `readOnlyHint` annotations grant no privileges to the agent. MCP servers default to a `60s` (`60000` ms) request timeout and `allowTools` narrows what a server may offer; see [EXTENSIONS.md](EXTENSIONS.md).

Command and HTTP hooks default to a `10s` (`10000` ms) timeout up to a `60s` (`60000` ms) maximum, capping `stdin`/`stdout`/`stderr` at 64 KiB. Hooks with `failClosed: true` (mandatory in strict mode) block interceptable events on errors, timeouts, or malformed JSON, while async observer hooks cannot undo completed operations ([HOOKS.md](HOOKS.md)).

Modifying any byte of a trusted module invalidates its SHA-256 trust immediately on the next boundary ([MODULES.md](MODULES.md)). Child subagents execute under the strict intersection of their own permissions, parent permissions, and active parent skill `allowedTools`, rejecting any call that would require interactive approval.

## Process Isolation and Resource Guards

`bash`, background `jobs`, and persistent PTYs share a process-tree monitor tracking RSS memory, process count, and open ports, killing the entire tree on stop or timeout:

- **Linux**: `bubblewrap` OS sandbox (when installed), `procfs` + `prlimit`, and inherited process-scope markers tracking descendants across `setsid`/reparenting (verified in headless Electron E2E across `SIGKILL`).
- **macOS**: `Seatbelt` (`sandbox-exec`) when available, plus `ps` RSS and `lsof` socket ownership.
- **Windows**: Bun `1.5.0` ConPTY, `no-orphans` kill-on-close Job Object, async CIM snapshots validated by Zod (halting on malformed telemetry rather than reporting zeroes), and `taskkill /T` (per-command AppContainer and resource Job Objects are not wired in yet; native Windows/macOS acceptance remains tracked separately from Linux CI).

Missing OS sandbox binaries are surfaced explicitly in `status`. `grep`'s JS regex fallback runs inside a cancellable worker thread with a hard deadline to prevent ReDoS stalls, and `read` bounds long-line buffering while rejecting FIFOs and device files.

## Auditability, Session Grants, and SSH

Logs and diagnostics stay local under `.flecten/`, anonymous PostHog telemetry excludes prompts, paths, code, and credentials with opt-out and `DO_NOT_TRACK=1` / `FLECTEN_TELEMETRY=0` controls ([PRIVACY.md](PRIVACY.md)), new dependencies require decision-log entries, `bun audit` runs in CI, and auto-updates verify pinned Ed25519 signatures plus SHA-512 installer hashes before user-triggered installation ([RELEASE.md](RELEASE.md)).

Durable `allow_session` resolutions record canonical scope/request hashes, owner session, and policy epoch in `approval.resolved`: replay restores grants only within that exact chat and policy epoch, never across new chats, forks, or legacy unhashed events.

SSH resource analysis inspects local key/config flags, redirections, command substitutions, and local `ProxyCommand` arguments while treating remote `argv` as an opaque payload; scoped SSH preflight forwards only the live `SSH_AUTH_SOCK` and verified target `known_hosts` entries into guarded calls without exposing private keys or `~/.ssh`.
