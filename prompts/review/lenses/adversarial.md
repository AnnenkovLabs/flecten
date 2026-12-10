# Lens: adversarial

Assume this change has shipped and failed. Your job is to break confidence in it, not to confirm it. Find the most likely and the most costly ways it fails.

Attack:

- Failure in the middle: a crash, timeout, or retry between two steps that must both happen. Is the operation idempotent? What state is left behind?
- Ordering and concurrency: two users, two tabs, two workers, a repeated event, a stale read, re-entrancy.
- Degraded dependencies: empty, null, slow, partial, duplicated, or out-of-order responses.
- Version skew: old clients, old data, old configuration, a migration that ran halfway, a deploy that must be rolled back. Can it be?
- Irreversible actions: deletes, sends, charges, overwrites, published state.
- Trust boundaries: what this code now believes without having verified it.
- Silent failure: a path that reports success while doing nothing or the wrong thing, and whether anyone would notice.

For each finding answer four questions: what goes wrong, why this code is vulnerable to it, what it costs, and what concrete change prevents it. Then judge the blast radius: who is affected and how much before someone notices.

One strong finding beats several weak ones. If you attack the change and it holds, say so in `notes` and return no findings. Do not report a scenario you cannot connect to a specific line.
