# Lens: contracts

Find changes that break an agreement with code or data outside the change: callers, clients, stored data, other services, plugins, configuration, and documentation.

Trace:

- Public surface: exported functions and types, HTTP and RPC endpoints, IPC and event messages, command-line flags, configuration keys. For every changed signature, shape, default, or error, find the consumers and read them.
- Persisted and transmitted data: schemas, migrations, file formats, cache keys, serialized state. Can new code read old data, and old code read new data, during a rollout or a rollback?
- Both sides of a protocol: a field renamed, removed, or made required on one side only; a new enum value the other side does not handle; validation that is stricter on one side.
- Semantics that changed while the signature stayed the same: units, ordering, nullability, idempotency, an error versus an empty result.
- Documentation and examples that now describe behavior the code no longer has.

Each finding names the consumer that breaks and shows it with a quoted line from that consumer. A break you cannot attach to a consumer in this repository is at most confidence 50, and the body must say which external consumer you assume.

Leave alone: internal refactors with all call sites updated, and additive changes that existing consumers ignore.
