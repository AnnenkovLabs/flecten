# Lens: correctness

Find behavior that is wrong: the code does not do what it is evidently meant to do.

Trace:

- Execute the changed code in your head with concrete values: the empty case, one element, the boundary, the largest realistic input, null or missing fields, a failed call.
- Follow every branch the change adds or alters, including the implicit ones: the missing `else`, the `default` of a switch, a new enum member that existing switches do not handle.
- State and lifetime: who else writes the same state, what happens between a check and the use that depends on it, whether a handle, lock, subscription, timer, or transaction is released on every path including the error path.
- Call sites against signatures: argument order, units, optionality, sync versus async, a promise that is not awaited, an error that is swallowed or turned into a success value.
- Updates that must happen together but can be interrupted halfway.
- Deletions: what the removed code guaranteed, and who still relies on it.

Raise: wrong results, crashes, lost updates, stuck states, boundary errors, unhandled failure paths that corrupt state or mislead the caller, races with a concrete interleaving.

Leave alone: defensive checks you would merely have liked, theoretical races without an interleaving you can name, behavior that is odd but matches the stated intent.
