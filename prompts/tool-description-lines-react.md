Put one emoji on a message of the person, like a tapback in a messenger.

- `emoji`: exactly one emoji, chosen for this message.
- `message`: the id of their message, from its `Message id` line. Leave it out for the newest one.
- A new reaction replaces your earlier one on the same message; an empty `emoji` takes it back.
- `done: true` ends the turn, when the reaction is the whole answer.

Use it rarely, for thanks, good news, a joke or a small confirmation. Questions, requests and decisions get `say`. It makes no sound and does not count as a message.
