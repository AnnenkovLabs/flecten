# Several computers

Flecten can show the folders and chats of all your computers in one window. The agent always runs on the computer that has the folder, with the files, model keys and settings of that computer. The window you look at only sends commands and receives events.

Each computer needs its own Flecten. The [daemon](DAEMON.md) of the computer you sit at keeps a connection to every added one. The added computer accepts it through the listener of [remote control](REMOTE.md).

## Add a computer

Open **Settings, Computers**.

**With a link.** On the other computer open **Settings, Remote access**, turn it on, press **Pair a device** and copy the link. Paste it here. A link works once and expires in five minutes. Any route works: the local network, Tailscale or Cloudflare.

**Over SSH.** Enter what you would type after `ssh`, for example `studio` or `alex@192.168.1.20`. Names from `~/.ssh/config` are suggested. Flecten calls your own `ssh`, so keys, agents, jump hosts and ports from that file apply. It never asks for a password and never accepts a new host key for you: connect once in a terminal first. Over SSH Flecten:

1. looks for Flecten on that computer;
2. offers to install it into `~/.local/share/flecten` when there is none (Linux x64 and arm64, no administrator rights, checked against the SHA-256 sums of the release);
3. starts the daemon when it is not running, and turns on the listener at `127.0.0.1` without any public tunnel;
4. pairs, and reaches the listener through an SSH tunnel from then on.

After a restart of either computer the connection returns by itself. A daemon there that was busy when Flecten updated it goes on in the old version, and every later connect asks it to restart again.

## Several ways to one computer

An added computer tells the addresses its listener answers at: the local network, Tailscale, Cloudflare. Flecten remembers them next to the way you added it, tries them side by side and uses the best one that answers: this machine, the local network, Tailscale, SSH, the internet. When a better way appears, for example you came home, the connection moves over to it and running chats notice nothing. **Settings, Computers** shows every way and which one is in use.

- A learned address has to prove that it is that computer before it receives the device secret. The proof is a keyed answer to a random question, so a stranger at a reused address gets nothing.
- A secret that was exchanged over HTTPS or SSH never travels over plain HTTP.
- On plain HTTP someone inside the same network can still listen in or stand in between. Use Tailscale, Cloudflare or SSH where you do not trust the network.

**Wake** appears for a computer that is off and was last reached over the local network. It sends a Wake-on-LAN packet, which the other computer has to allow in its firmware and system settings.

## Work

- The row above the project list chooses whose folders you see: all computers, this one, or another. Folders of other computers carry its name.
- The name next to the chat title says where the agent runs. Terminal, files, Git and changes belong to that computer too.
- When the same repository exists on two computers, a new chat can start on either: open the branch menu on the new chat screen. **Let Flecten choose** there picks the computer with the most free power when you send, and says which one and why. It counts free cores, free memory, agents at work and whether your model is connected there. How often a computer is picked is set in its row in the settings.
- **Folder on another computer** in the project menu opens a folder there that Flecten has not seen yet.
- Pictures and files you attach are sent to that computer, up to 25 MiB each.
- A notice appears when a chat elsewhere waits for a decision or finishes.
- A [phone or browser](REMOTE.md) paired with this computer sees the folders and chats of all of them, through this one.
- **Open a dev server** in the row of a computer lists the programs that listen there. **Open** makes one reachable at `localhost` here, for this computer only.
- Settings of a folder on another computer are the settings of that computer. Appearance, themes, remote access and the list of computers belong to this window.

## Move a chat

**Continue on another computer** in the menu of a chat moves it with everything it needs: the whole history, attachments, queued messages, the branch, commits that were never pushed, staged and unstaged changes and new files. Nothing has to be pushed first, and the two computers do not need to know each other: this one carries the chat between them.

Where it lands:

- in the folder it once left, if nobody changed that folder since;
- otherwise in its own [working copy](SANDBOXES.md) of the project there, on the same branch when that branch is free, or on a new `flecten/` branch;
- in a new folder in `~/Flecten` when the project is not on that computer.

Files that Git ignores stay. Those listed in `.worktreeinclude`, such as `.env`, are offered in the dialog, all switched off. Running terminals and background processes do not travel, and the agent is told so.

At any moment one copy of the chat can work. The old one stays readable and shows where the chat went. A lost connection pauses the move, and it continues where it stopped, also after a restart. You can cancel until the chat has arrived. If the other computer disappears at the very end, **Take the chat back** returns it at once; should the copy there turn out to have arrived, it is closed as soon as that computer is back.

A chat cannot move while it runs, during a merge or rebase, with submodule work that exists only here, with changed Git LFS files whose content is only here, or above 2 GB.

## Let the agent use other computers

The agent can start chats on your other computers with the same tool it uses for chats here. Ask for it in your own words, for example "run the full test suite on studio". The chat there gets a working copy of the code as it is now, uncommitted changes included. The agent here hears when it finishes or asks something, and can bring its changes back as uncommitted changes.

A chat started this way never has more rights than the chat that started it, runs only in a trusted folder, and starts no further chats. Its approvals come to you, in this window or on the phone.

## When the connection is lost

The agent keeps working as long as that computer is on. The window keeps what it shows, reconnects by itself (at once, then after about 1, 2, 4, 8, 15 and every 30 seconds, and at once after sleep or when you return to the window) and receives the missed events in order. If the other daemon restarted meanwhile, the chat is read again. Folders of a computer that is off stay in the list from the last connection.

The connections to computers and to a server take the proxy of `HTTPS_PROXY` or `HTTP_PROXY` (an `http://` proxy) unless `NO_PROXY` names the address, and trust the certificate authorities of the system. Without these variables, HTTP requests on Windows and macOS take the system proxy, except to this computer and the local network; the live WebSocket connections read only the variables.

Work continues without you only while Flecten runs on that computer. Turn on [background operation](REMOTE.md#background-service) there to close its window. A computer added over SSH already runs without one.

## Remove

**Remove** forgets the computer here and deletes this device there. Chats and files stay on it. You can also revoke this computer from the list of devices on the other one; it then shows as removed here and does not reconnect.

## What is stored

`<profile>/computers/computers.json` holds names and addresses, `secrets.json` the device secrets, `pc_<id>.json` the last list of folders and chats, and `moves/` the state of every move. A package on its way lies in `<profile>/moves/` on both computers until the move ends. All have mode 0600. Protect the profile and its backups: a device secret gives the same access as a paired phone.

## Limits

- Kanban boards and Lines work with the folders of this computer. Lines on another machine are the [server](SERVER.md).
- After a move Git LFS files are pointers until you run `git lfs pull`, and submodules need `git submodule update --init`.
- The list of programs to open is not available on Windows.
- Both computers need a Flecten that knows this feature. An older one is shown as too old.
