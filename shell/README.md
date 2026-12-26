# Shell

Electron 45 desktop shell: window lifecycle, preload bridge, custom protocol, and the connection to the `flectend` daemon.

## Commands

```bash
bun run app:dev   # Vite + Electron
bun run app       # build UI and launch Electron
bun run app:shot  # capture window screenshot to a temp file
```

## Layout

```text
main.mjs           window lifecycle, flecten:// protocol, IPC, screenshots
agent-bridge.mjs   finds or starts the daemon, attaches to the selected workspace
daemon-client.mjs  discovery record, owned daemon start, workspace open over HTTP
daemon-link.mjs    one WebSocket to a workspace with resume from the last cursor
workspace-lease.mjs keeps a background workspace attached until it reports idle
workspace-waits.mjs projects parked approval and question counts for the sidebar
preload.cjs        sole window.desktop bridge for window controls and agent commands
```

## UI Loading

- In dev, the window loads `FLECTEN_DEV_URL` from Vite.
- In production, the window loads `flecten://app/index.html`.
- The custom protocol serves files strictly inside `ui/dist`; path traversal returns 404.
- Responses read via `readFile`, working transparently inside packaged `asar` archives.

## Security

- `contextIsolation: true`, `nodeIntegration: false`, `sandbox: true`.
- `preload.cjs` exposes narrow operations including `control(action)`, `agent.send(command)`, `agent.onEvent(listener)` and `restartHost()`. Only the trusted window can request a restart; it cannot supply a command, token or target address.
- The main process validates every window action and command type against an explicit allowlist.
- Core runs in separate processes (the `flectend` daemon and one runtime per workspace) with no access to Electron APIs.
- The daemon token is read from the `0600` discovery record and sent as a WebSocket subprotocol or an `Authorization` header, never in a URL; it is not exposed to the renderer.
- Popups and external navigation outside the app are blocked.
- Content Security Policy is enforced in `ui/index.html`.

## Boundaries

The shell manages the OS window, static UI assets, and its connection to the core. It knows nothing about Twin, tools, context budgets, or pages. Any harness logic inside `main.mjs` is a boundary violation.

The shell is a client of the daemon ([docs/DAEMON.md](../docs/DAEMON.md)). With a live daemon in its profile it attaches to it; otherwise it starts one with `host start --owned`, which stops when the app closes its stdin. A lost core is reported to the window as `agent.exit`. On a planned restart (socket close `1012`), the bridge waits for the original starter to publish its replacement rather than racing it with a second service. The window reconnects with `hello`, not by resending pending commands.

The core is `flecten-agent host start`: `dist/flecten-agent` in a checkout, `resources/flecten-agent` in a package. `FLECTEN_AGENT_BIN` names another one. In dev, `scripts/dev-desktop.mjs` builds `dist/flecten-agent`, rebuilds it after an edit in `crates/`, `js/` or `schemas/`, and restarts the daemon through its API ([docs/RUST.md](../docs/RUST.md#while-you-work)).

Electrobun remains the long-term production shell target per ADR-003; Electron serves as the shipping shell packaged via `electron-builder.yml`.
