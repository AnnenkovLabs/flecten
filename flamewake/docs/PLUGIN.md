# How the Linux body talks to the Hyprland plugin

Requests go through the normal Hyprland request socket (`$XDG_RUNTIME_DIR/hypr/$HYPRLAND_INSTANCE_SIGNATURE/.socket.sock`), one connection per request, the text `flamewake <op> <arguments>`. The answer is `ok`, data, or `refused busy`, `refused gone`, `refused moved`, `refused locked`, `refused unsupported`. `key` and `text` can also answer `later`: ask the same again after 50 ms, an old X11 program is still reading the new keymap. One `text` request carries at most 48 characters. Coordinates are global logical pixels with decimals. Keys and buttons are evdev codes.

| Request | Meaning |
|---|---|
| `hello` | `flamewake 4` |
| `windows` | JSON array, topmost first: `id, app, title, x, y, w, h, visible, mine, user, agent` |
| `point <id or 0> <x> <y>` | move the agent's pointer. 0: whatever is visible at that point, including panels and menus. An id: that window or its menus, even when covered |
| `wake <id>` | a window on a desktop that is not shown paints for the next 10 s. `asleep` when it did not before: its picture is fresh a moment later. `point`, `key` and `text` do the same for their window |
| `bring <id>` | a window on a desktop that is not shown comes to the active workspace of the user, floating, where it covers their active window least, and the answer is `refused moved`: its place and size are new. `ok` when it was visible already. The focus of the user does not change |
| `nudge <dx> <dy>` | relative motion to the window under the agent's pointer. Moves the agent's pointer too, unless the program has locked it |
| `button <code> <0 or 1>` | press or release. A press moves the agent's keyboard to that window |
| `wheel <dx> <dy>` | notches |
| `key <code> <0 or 1>` | to the window with the agent's keyboard |
| `text <base64 of UTF-8>` | types it. A new line is the Enter key, a tab is the Tab key |
| `follow` | the agent's keyboard goes to the surface that has the user's keyboard |
| `chord <modifier mask> <code>` | runs the user's own desktop shortcut for these keys. Mask: 1 Shift, 4 Control, 8 Alt, 64 Meta |
| `release` | lets go of everything held, gives the user's window its focus back, the agent has no keyboard afterwards |
| `talkkey <code>` | which key is the talk key |

Window ids are Hyprland's stable ids, the same number that `ext_foreign_toplevel_handle_v1.identifier` carries (check its text format in Hyprland's `ForeignToplevel.cpp`).

Events come through the event socket (`.socket2.sock`) as `flamewake>>stop`, `flamewake>>talk,1`, `flamewake>>talk,0`, `flamewake>>locked,1`, `flamewake>>locked,0`.

## Behaviour the plugin guarantees

- The user's focus, pointer, modifiers, layout and clipboard never change because of the agent.
- `refused busy`: the target belongs to the program where the user's keyboard is, and the user pressed a key less than 800 ms ago; or the user holds a mouse button in it. `follow` and typing after it obey the same rule.
- Programs keep one focus for all their windows. When the agent's keyboard is in another window of the program the user is in, and the user presses a key, the user's window gets the focus back before that key arrives.
- A window that opens as a result of the agent's input within 3 s belongs to the agent: floating, no focus on opening, keeps rendering on hidden workspaces, placed where it covers the user's active window least. It gets the agent's keyboard when a `chord` opened it or the agent has none. `mine` is true for it and for windows its process opens later.
- The talk key: pressed alone for longer than 150 ms, `talk,1`, on release `talk,0`. Two short presses within 400 ms keep it on until the next short press, or until the screen locks: then `talk,0` follows `locked,1`, and the key does nothing while locked. Other keys pressed with it: it is a normal modifier and no talk event is sent. The key itself still reaches programs.
- Two presses of Escape within 400 ms: everything held by the agent is released at once inside the plugin, then `stop` is sent. Escape still reaches programs.
- A menu that takes the user's keyboard within 3 s of a `chord`, such as a program launcher, gets the agent's keyboard too.
- While a session lock or a password prompt layer holds the keyboard exclusively, all input is `refused locked`.
- If no request came for 10 s while something is held, it is released.
