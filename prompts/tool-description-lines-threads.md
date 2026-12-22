Your ledger of everything open that matters to the person: what they owe, what others owe them, and what you promised. The runtime wakes you when a thread you owe falls due or reaches its `wakeAt`, and when a task linked to a thread finishes.

- `list` shows open threads; `get` shows one in full.
- `upsert` adds a thread, or updates the one with that `id`: send `id` and only the fields that change, everything else stays. An empty `due` or `wakeAt` clears it. Look for an existing thread with the same outcome first, closed ones included, and update it instead of adding a second. Keep `id` stable: lowercase words joined by hyphens.
- Record a thread in the same turn whenever you say you will come back, check later, or tell them when something happens. `source.quote` is your exact words from that `say`, or the exact words of whatever the thread came from.
- `waitingOn`: `person`, `lines` (you owe it), `other`, or null. Name exactly who or what in `notes`.
- `due` only from their words, a date in a source, or your own promise. Full dates, their time zone, never an invented time.
- `close` with `done` only when the outcome is confirmed at its source, or `cancelled` with the reason. A draft, a thanks, or someone saying it is fixed proves nothing.
- `hand_off` gives a thread to another line, with a note that lets it pick the thread up without this conversation. Its tasks go with it. Use it when the thread belongs to that line's role or projects.
