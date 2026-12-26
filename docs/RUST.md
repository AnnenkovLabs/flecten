# Rust core

The harness core is a Cargo workspace in `crates/`. It builds one binary, `flecten-agent`, which speaks the newline-delimited JSON of [PROTOCOL.md](PROTOCOL.md) to the Electron shell and serves as the `flectend` daemon. The shell and the Svelte UI stay in TypeScript.

## Layers

| Layer | Crates | Holds |
| --- | --- | --- |
| Ground | `base`, `text`, `proto`, `proto-services`, `events` | Files, locks, redaction, time, text algorithms, wire and disk types |
| Contracts | `config`, `ports` | Settings, and every trait that one subsystem needs from another |
| Subsystems | providers, tools, store, exec, policy, mcp, ... | One subsystem per crate |
| Agent | `agent-context`, `tool-exec`, `delegation`, `loop`, `session` | The model loop and the life of a session |
| Product | conversation, twin, review, lines, daemon, ... | Features built on sessions |
| Assembly | `app`, `daemon`, `agent` | Wiring only |

Arrows point down. When a lower crate needs something from a higher one, the lower side uses a trait from `ports` and the assembly injects the implementation.

## Fast builds

An edit must reach a running agent in seconds. Four rules keep it that way:

1. **Boxed futures and `dyn` traits between crates.** Rust generates the body of an `async fn` in the crate that polls it. A public async function therefore moves its compile time into every caller and finally into the binary. Traits and command handlers that cross crates return `BoxFuture`. No public generic functions, no `impl Trait` in public signatures.
2. **Small files.** A module is the unit that LLVM compiles again. Soft limit 300 lines, hard limit 500.
3. **Types live low, logic lives wide.** `proto*` and `events` hold data only: everything rebuilds after them. Logic goes to the crate of its subsystem.
4. **No new procedural macros and no heavy dependencies.** Derive only what is used. Dependencies come from `[workspace.dependencies]`.

Prompts load through `prompt!("path.md")`: debug builds read `prompts/` from disk at every use, so a prompt edit needs no build; release builds embed the file.

## Conventions

- Errors: one type, `fl_base::Error { code, message, .. }`, and `fl_base::Result<T>`. `code` is what other code decides on; never match on message text.
- Cancellation: `fl_base::Abort`, a cancellation token that carries a typed reason, has children, and combines with timeouts. Every long operation takes one.
- Dropping a future stops it. Where work must finish after its caller stops waiting, spawn it with `fl_base::task::spawn`.
- Shared state: `Arc` with `std::sync::Mutex` for short sections; `tokio::sync::Mutex` only when a lock is held across `await`. Never hold a std lock across `await`.
- JSON: `serde_json` with preserved key order. Numbers that TypeScript kept as `number` and that can be fractional serialize through `fl_base::json::js_f64`, so `1.0` is written as `1`. A type is read with `fl_base::json::{read, from_value, from_str}`: serde writes the code of a type anew for each deserializer, so calling those of `serde_json` for the same type makes the program larger. `serde_json::from_str` is right for a `Value` and for borrowed or very large input.
- Lengths and offsets that reach the model, a budget, a hash or the wire count UTF-16 units: `fl_base::utf16`.
- Unknown keys: a tolerant schema ignores them, a strict one uses `deny_unknown_fields`, a loose one keeps them in a flattened map.
- `schemas/` is the source of every schema a model sees: `schemas/tools/<name>.json` holds the name, the description and the parameters of a tool, `schemas/model/` the formats of its answers. Nothing generates these files; change them by hand together with the struct that reads the arguments. Arguments are checked against the schema and then deserialized. [VARIANTS.md](../schemas/tools/VARIANTS.md) says when a variant is used.
- Nothing but the binary writes to stdout. No `println!`, no `unwrap` on input or IO.
- JavaScript runs only in `flecten-js` (`js/`), a small Bun program started on demand for modules, `batch_exec` scripts, Twin scripts, local speech recognition (`--voice-host`) and the pages of the agent browser (`--browser-host`).

## While you work

`bun run app:dev` opens the app and keeps the core built. It watches `crates/`, `js/`, `schemas/` and `Cargo.toml`. After an edit it builds the dev profile into `dist/`, and the daemon of the app restarts on the new build; the window stays open. A running task is not interrupted: the restart waits until it has ended. When the build fails, the errors of the compiler are in the terminal and the running agent stays as it is. An edit in `prompts/` needs neither a build nor a restart.

An app that uses the background service runs the program of that service, not this build.

## Commands

```bash
cargo check -p fl-<crate>
cargo test -p fl-<crate>
bun run check:rust         # clippy and tests of all crates; a test program may take 5 minutes
bun run build:agent        # release build of the core and flecten-js in dist/
bun run build:agent --dev  # the same with the dev profile
```
