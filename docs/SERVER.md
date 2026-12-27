# Server

A Flecten server is a headless `flectend` on a machine that stays on, such as a small VPS. Your lines live there, so they keep watching, working and answering while your computer sleeps. Your computer and phone link to it. Code that lives on your computer stays there: the server reaches it only through the link, only while the computer is online, and only in the projects you share.

## Install

The installer adds `bubblewrap` and `git` when they are missing and stops if the machine cannot run the sandbox. On Ubuntu releases that restrict user namespaces it adds an AppArmor profile for `bwrap`.

On a Debian or Ubuntu machine with systemd, x64 or arm64, as root:

```bash
curl -fsSL https://github.com/AnnenkovLabs/flecten/releases/download/v<version>/server.sh | sudo bash
```

`install/server.sh` downloads `flecten-server-<version>-linux-<arch>.tar.gz` from the release over https (TLS 1.2 or newer) and checks its SHA-256 against `SHA256SUMS.txt` before unpacking it to `/opt/flecten`. `--domain` and `--version` are checked for plain names, and the public address found for the sslip.io name must be an IPv4 address. It creates the `flecten` user without a shell or home folder, writes `flectend.service` (`flecten-agent host start --server --profile /var/lib/flecten`, `Restart=always`, a sandboxed unit: `ProtectSystem=strict` with only `/var/lib/flecten` writable, no capabilities, private `/tmp` and devices, `UMask=0077`), and installs a pinned Caddy at `/opt/flecten/caddy` as `flecten-caddy.service`, with its own user, its admin interface off and its data in a private folder. Running the script again on an installed server is safe: it replaces the files and restarts like `--update`, and never touches `/var/lib/flecten`. Caddy gets a certificate for `https://<host>` and proxies it to `127.0.0.1:4318`. The host is `--domain <name>` when given, otherwise `<ip-with-dashes>.sslip.io` from the public IPv4 address of the machine. Ports 80 and 443 must be open.

The script prints the address, a pairing code, and the command to get another code. Releases are Pre-releases during the Beta, so `--version <x.y.z>` pins a version when `latest` has none.

### Update and uninstall

```bash
curl -fsSL https://github.com/AnnenkovLabs/flecten/releases/download/v<version>/server.sh | sudo bash -s -- --update
curl -fsSL https://github.com/AnnenkovLabs/flecten/releases/download/v<version>/server.sh | sudo bash -s -- --uninstall
```

`--update` builds the new `/opt/flecten` beside the old one, swaps the two folders (putting the old one back if that fails) and restarts the daemon with `host restart`. `/var/lib/flecten` and `/etc/flecten` are not touched. The daemon refuses while chats, background commands or terminals work; the script then says so and asks again every 15 seconds, for 60 minutes. When the time is over it stops with an error: the new files are in place, the old daemon keeps running, and nothing is cut off. Run `--update` again later, or end the work yourself with `systemctl restart flectend`. Only a daemon that does not answer is restarted through systemd. `--update` refuses to run on a machine without Flecten. `--uninstall` removes the services and `/opt/flecten`, and keeps `/var/lib/flecten` (lines, cloned projects, credentials) unless you add `--purge`, which only goes with `--uninstall`.

## Pair your computer

Choose Server in Flecten on your computer, then paste the address and the code. The daemon exchanges the code for a device secret of kind `computer`, keeps it in `<profile>/link/secrets.json` (mode `0600`) and opens `wss://<server>/api/link`. The server lists the device as a computer in its device list; revoking it closes the link and the desktop shows `refused`. One link per computer. The address must be `https`; `http` is accepted for loopback only.

The link sends a ping every 25 seconds and reconnects after 1, 2, 4, 8 and then 30 seconds. `link.state` reports `none`, `connecting`, `online`, `offline` or `refused`.

## Pair your phone

Create a pairing code on the server (`sudo -u flecten /opt/flecten/flecten-agent host remote pair --profile /var/lib/flecten`) and open the address on the phone. The server is a normal [remote control](REMOTE.md) host, with the listener always on.

## Sharing projects

Nothing is shared by default. `link.share` names the local projects the server may use. The server can then send only the commands in `LINK_CALLS` (`shared/server.ts`): `run`, `steer`, `stop`, `status`, `sessions.list`, `sessions.get`, `sandboxes.create`, `sandboxes.list`, `sandboxes.apply`, `approval.respond`, `question.respond`, `atlas.unfinished` and `events.replay`. Anything else, or any path outside the shared list, is answered with "Not allowed". A call times out after 60 seconds. A task a line starts runs on your computer with that computer's permissions, approvals and sandboxes.

## Cloning on the server

```bash
sudo -u flecten /opt/flecten/flecten-agent host clone https://github.com/owner/repo --profile /var/lib/flecten
```

`host clone <git url> [--name <name>]` (or the `server.clone` command from the desktop) clones into `<profile>/projects/<name>` with the system `git` and saves the folder as a server project. `git` must be able to reach the repository by itself: put a deploy key or a credential helper under the `flecten` user. Prompts are disabled. `server.remove` deletes a clone once its workspaces are idle.

## Model credentials

The server needs its own provider credentials. `server.providers.copy` copies the API-key providers you name from your computer; sign-ins (OAuth) are not copied and must be done on the server. `server.state` lists which providers have credentials.

## What runs where

| On the server | On your computer |
|---|---|
| Lines: chat, memory, threads, tasks, plugins, watches, scouts, the digest, GitHub | Your projects, and the tasks a line starts in them |
| Server projects (clones) and their tasks | The desktop and its settings |
| The personal Atlas space of the server, shown as the third space "Server" | The local Atlas spaces |

Changes in the Server space reach the desktop as `atlas.changed` with `space` `server`; that space is never a folder on this computer.

While linked, the desktop shows the Lines home and the server projects of the server as workspaces with `location: "server"`, and no Lines home is opened locally. Commands reach the server as `forward` frames, answers as `result`, messages as `push`. When the link closes, the desktop reopens its local home.

## When the computer is offline

A line that delegates to a project of an offline computer gets a task in the state `queued`, with the reason "Waiting for <computer> to come online" and the same note in its thread. `tasks status` says so, and `stop` removes it. When the computer reconnects, queued tasks start in the order they were created and wake the line as usual. Events of tasks that are running when the link drops resume for sessions started since the computer's daemon last started.

## Moving your lines to the server

`link.migrate` sends `<profile>/lines/**` and the personal Atlas `lines/**` pages to the server in chunks of at most 500,000 characters and 2000 files. The server writes them to `<server profile>/import-staging`, not into its own `lines/`. With the last chunk the computer announces how many files there are and one SHA-256 over their paths and bytes. The server computes the same from what it received. Only if both match does it stop its lines, move its own `lines/` and `atlas/lines/` aside as `lines.before-import-<date and time>` (nothing is deleted), put the new folders in place, record `migratedAt` and start the lines. The computer then asks the server to resume the lines, because linking had paused them, and only after that renames `<profile>/lines` to `<profile>/lines.moved-<date and time>`. A second migration is refused while the server has lines.

The move cannot be undone from the app. If it breaks before the server confirmed (the link drops, a file arrives changed, the server refuses), the staging folder is removed, nothing is renamed on either side, the local lines stay as they were and the move can be repeated. The personal Atlas pages are copied, not moved: `<profile>/atlas/lines/` stays in place.

### Restore the local backup by hand

`lines.moved-<date and time>` is the complete local copy at the moment of the move and Flecten never deletes it. To go back to lines on this computer:

1. Disconnect from the server (`link.disconnect`, or Settings, Server) and quit Flecten, so that the daemon is not running.
2. In the profile folder (the one that holds `link/` and `lines/`), rename the `lines` folder that Flecten created after the disconnect, if there is one, to `lines.empty`.
3. Rename `lines.moved-<date and time>` to `lines`.
4. Start Flecten. The lines come back as they were. Chats written on the server after the move are not in the backup; they stay on the server in `/var/lib/flecten/lines`.

## Limits

- Linux with systemd only; the server serves one person.
- The server reaches a computer only while it is online; there is no store-and-forward for your files.
- Cloning has no GitHub App credentials yet.
- Pre-release versions are not `latest` on GitHub: use `--version` until the first stable release.
- Moving back from a server to a computer is not supported.
