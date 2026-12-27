# Remote control

Remote control lets a paired browser use the same chats and workspaces as the desktop. The agent, files, terminal and model credentials stay on the computer. The browser can issue workspace commands, including commands that run tools. Pair only devices you trust with that access. The same listener lets [another computer](COMPUTERS.md) show the folders and chats of this one.

## Start

Turn on remote control in desktop settings. Remote control starts off, and a Cloudflare quick tunnel is the default route for new profiles. By default the browser listener runs at `http://127.0.0.1:4318` on the computer itself. If the port is busy, free it or set `port` in `<profile>/remote/config.json` while the daemon is stopped.

You can also manage an existing [daemon](DAEMON.md) from a terminal. Use `--profile <dir>` to select the desktop profile if it differs from the CLI default.

```sh
flecten host remote enable
flecten host remote status
flecten host remote pair
flecten host remote devices
flecten host remote revoke dev_0123456789abcdef
flecten host remote disable
```

A local build needs `bun run build:ui`. The daemon reads `FLECTEN_UI_DIR` when set. Otherwise it serves `ui/dist` from the checkout or the unpacked application resources. A missing build returns HTTP 503 on the home page. The API remains available.

The VR page lives at `/vr/`. A request to `/vr` redirects to it with HTTP 308. The listener serves the directory's own `index.html` and serves the bundled WebAssembly, ONNX and JavaScript modules with their corresponding content types.

Paired browsers can open `GET /api/share` as a WebSocket using the same device cookie and matching origin required by workspace sockets. Each text frame of up to 64 KiB, including JSON WebRTC signaling, is forwarded to every other share socket of the same profile. On open and close the daemon sends `{ "type": "peers", "count": n }` to all connected share sockets. A profile can have up to eight share sockets. Revoking a device closes its connections.

## Choose a route

| Route | When to use it | Exposure |
|---|---|---|
| LAN | Both devices are on a trusted private network. Open a listed IPv4 address. | Binds all IPv4 interfaces. Plain HTTP exposes codes, cookies and traffic to anyone who can intercept the connection. Avoid public Wi-Fi and port forwarding. |
| Tailscale | Install Tailscale on both devices and sign in to the same network. Allow Serve on the computer. | HTTPS on port 8443. Tailnet access rules apply. Flecten manages the Serve mapping on that port. |
| Cloudflare | Use a quick tunnel for a temporary address or a named tunnel for a stable hostname. Configure the named tunnel origin as the local browser listener, then enter its hostname and token in settings. | The HTTPS address is public and access to workspaces requires pairing. Cloudflare terminates TLS. Only one tunnel mode runs at a time. |

If `cloudflared` is not installed, Flecten automatically downloads version `2026.12.2` from [Cloudflare's GitHub releases](https://github.com/cloudflare/cloudflared/releases/tag/2026.12.2), verifies the download's SHA-256 digest and keeps the executable at `<profile>/remote/bin/cloudflared-2026.12.2` (`.exe` on Windows). The quick tunnel gives you a public `https://*.trycloudflare.com` address. When the tunnel restarts, the address changes and devices must pair again at the new address. Changing LAN, Tailscale or keep awake leaves the tunnel running.

## Pair and revoke

Create a code in the desktop app or with `host remote pair`. Scan the QR code or open one of the links. With no active route, open the local address and enter the code manually. Codes work once, expire in five minutes and ignore case, spaces and dashes. Creating a sixth code drops the oldest. Keep links and screenshots private. The code travels in the URL fragment until the browser exchanges it.

Each browser gets a separate device entry. Signing out removes its entry. Revoke a lost device from desktop settings, another paired browser or the CLI. Revocation closes its sockets and event streams immediately. Disabling remote control stops access and keeps the list for the next time you enable it.

## Your other computers

A phone or a browser paired with one computer also works in the folders and chats of the [computers](COMPUTERS.md) that one has added. Pick the computer above the project list. Commands, uploads and pictures pass through the paired computer, so only it needs to be reachable from the phone. **Settings, Computers** works there too; on a phone it adds by link only, and adding over SSH or removing a computer is left to a larger screen.

`POST /api/workspaces` with `location` (the id of an added computer) opens a folder that computer lists. `GET /api/projects` stays the local list. A device of kind `computer` gets 403 for such a folder: added computers do not chain. While the paired computer is reachable, the last known folders and chats of an offline computer stay listed. The browser keeps no copy of its own.

## VR headset

The VR page puts you at a table with the agent in the browser of a Meta Quest headset.

1. Turn on remote control, then turn on Cloudflare or Tailscale. Immersive VR runs only at a secure (HTTPS) address, so a plain HTTP address on the local network does not work in the headset.
2. In desktop settings, Remote access, choose **Connect a headset**. The window shows the address, the pairing code, a QR code and the full link.
3. In the headset, open Browser, enter the address and press **Enter VR**. Type the code on the keyboard at the table. Opening the full link instead pairs the headset without typing.

The stand on the table opens everything else: a new chat, the projects Flecten already knows, chat history with search, rename, copy and delete, the model and its thinking level, the work mode, access and context. Access applies to all projects, as on the computer. A folder Flecten has never opened has to be opened on the computer once.

**Share a window with the headset** opens `/vr/share.html` on the computer in its default browser, already paired with a fresh code. Pick the window there. The picture goes straight from the computer to the headset over WebRTC with no relay server, so both must be on the same network.

Talking needs speech recognition, and the teammate's voice needs spoken answers. Both are under [Settings, General](VOICE.md), and the VR card says when one of them is not set up.

## Notifications and power

Allow notifications in a paired browser on HTTPS. Approval requests and questions from the Worker or a subagent open the parent chat. Flecten reports success or failure when the parent finishes and its Worker is idle. This includes the Talker's final reply after delegation. Twin runs stay silent.

Each encrypted payload includes the project name, chat title and a link containing the workspace path and session id. If the chat has no title, the first 60 characters of the first prompt can appear on the lock screen. The push service sees the endpoint and delivery metadata. Flecten skips automatic notifications while the desktop is active and skips devices showing a live workspace. A test notification goes to all subscribed devices.

Chats on added computers notify from the paired computer, from what those report: a finished or failed run, and a new approval or question. A chat another chat started only asks for approvals, and a task of a line never does. A notice waits until the computer's folder list shows the chat. The first report after connecting notifies nothing, and after more than two minutes without the link only what still waits for you is sent. A notification is tagged by chat and kind, so a repeat replaces the earlier one. Browsers keep tags per address: a phone paired with both computers gets one notification from each.

An approval notification offers **Allow once** and **Deny** where the browser supports notification actions. The tap posts `{computer?, project, sessionId, approvalId, allow}` to `POST /api/answer`. The daemon accepts only an approval it offered in a notification and that is still open, and sends `approval.respond` with `allow_once` or `deny`. Approvals that only a person may decide or that carry a destructive risk have no actions. When the answer is refused the chat opens.

Keep awake defaults to on. Every 30 seconds Flecten checks whether a workspace is busy. It asks the OS to prevent sleep until 60 seconds after the last busy check. This requires `systemd-inhibit` on Linux, `caffeinate` on macOS or PowerShell on Windows. A laptop can still go to sleep when its lid is closed.

## Background service

Enable background operation to keep work running when the desktop closes. Change this setting when all workspaces are idle. The desktop reconnects to a user service with `always` retention. Linux uses `~/.config/systemd/user/flectend.service`, macOS uses `~/Library/LaunchAgents/dev.flecten.flectend.plist`, and Windows uses the `Flecten\flectend` logon task. The service uses the same agent path across restarts. Turning the setting off removes the service and returns control to the desktop.

On Linux, the AppImage copies the agent and browser UI to `<profile>/runtime/` for the background service, updates them when the app version changes and removes them when you turn off background operation. The app notes the path of its AppImage there. A service that starts and finds the file gone removes itself from autostart and exits, keeping your data; the next start of the app sets it up again.

After an update on macOS, Windows or an AppImage, the app restarts an older background service once it is idle.

## Trust boundary

The browser listener is separate from the bearer-protected management API. Only saved projects and the profile's standalone chat folder can be opened remotely. All paired devices share the profile's workspace privileges. There are no read-only roles.

The browser stores a 30-day `HttpOnly`, `SameSite=Strict` cookie. HTTPS adds `Secure`. The daemon stores a SHA-256 digest of the device secret and rejects devices idle for over 30 days. After a day the next authenticated request renews the cookie. More than ten failed exchanges from a peer in a minute block pairing from that peer for a minute. A proxy can share this limit across users.

Every non-GET request and every WebSocket upgrade requires an Origin whose host and port match the request. Only loopback peers can supply `X-Forwarded-Host` and `X-Forwarded-Proto`. Configure any local proxy to replace those headers. Trust local processes accordingly. Protect the profile and its backups, especially `remote/secrets.json` and the push subscriptions in `remote/devices.json`.
