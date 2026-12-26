# Playbook 3: Tool Contract and Ergonomic Integrity (`P3`)

Models only know a tool through its wire JSON Schema and `prompts/tool-description-*.md`. When a coding agent adds 20 fields to a schema, hides mandatory checks inside `run()`, or strips fields in normalization, unit tests passing full mock payloads stay green while real models burn 3+ turns failing to call the tool.

## Rules

### `P3.1` Hidden runtime requirements behind permissive schemas
- **Slop pattern:** Exposing a broad multi-operation JSON Schema where only `operation` (or `op`) is marked `required`, while `run()` or an internal command parser rejects the call for omitting `kind`, `priority`, `expectedRevision`, or sub-options that had safe defaults (real incident: `memory` `save` exposed 21 fields with `required: ["operation"]`, then threw `Invalid option` on missing `priority`/`kind`/`expectedRevision`).
- **Required replacement:**
  - For creation/common calls, supply safe deterministic defaults (`kind`, `priority`, revision `0` on new keys) so the shortest natural call succeeds on the first try.
  - Where an operation genuinely requires specific parameters (such as `expectedRevision` when overwriting an existing record, or `outcome` on `context complete`), validate in `prepare` before execution and return an error message that explicitly names every missing or invalid field.

### `P3.2` Normalization or `ToolRegistry.prepare` stripping valid arguments
- **Slop pattern:** Adding a field to a tool's description, prompt, or `run()` handler while omitting it from the Zod/JSON Schema or repair normalizer, causing `prepare` to silently delete user/model-supplied fields (real incidents: `ask`, `todo`, and interactive `bash` options stripped or ignored silently).
- **Required replacement:** Trace every field across all 4 layers: (1) `schemas/tools/<name>.json` -> (2) `crates/provider-protocols/src/schema.rs` wire conversion -> (3) `crates/tool-util/` + `ToolRegistry.prepare` -> (4) the tool. Every advertised field must arrive intact at `run()`, and unsupported mode combinations (such as batch output-file assertions in `interactive: true` `bash`) must fail explicitly in `prepare` rather than being silently ignored.

### `P3.3` Strict-mode provider incompatibilities (`null`, `[{}]`, coercions)
- **Slop pattern:** Writing schemas or pre-validators that crash when a provider in `strictTools` mode sends explicit `null` for omitted optional fields (real incident: `module list` and `memory save` failing under strict schemas), when Chat Completions wraps tool arguments in a single-element array `[{ "path": "a.ts" }]`, or when a model sends `"50"` for an integer or Markdown-wrapped paths.
- **Required replacement:** Ensure every tool call traverses the shared deterministic repair pipeline (`crates/tool-util/`) before schema rejection: unwrap single-element `[{}]` objects (still rejecting multi-element arrays so calls are never silently dropped), strip `null` and `{}` placeholders from optional fields, and coerce unambiguous scalars/aliases (`read_file -> read`, `file_path -> path`).

### `P3.4` Noisy repair lectures and unpersisted repaired arguments
- **Slop pattern:**
  1. Scolding the model in tool output (`"Input repair: renamed file_path to path..."`) after a call was already repaired and executed cleanly, wasting context tokens and distracting the model.
  2. Executing `run()` with repaired arguments while writing the raw broken arguments into `events.jsonl`, causing `replayMessages` to lose `context` page state or `tool_catalog` active MCP tools on the next turn or chat reopen.
- **Required replacement:** Keep `repaired: true` strictly as internal diagnostic metadata when execution succeeds (surface actionable errors only when auto-repair cannot recover), and persist the canonical repaired tool call to history/replay.

### `P3.5` Prompt vs `available_tools` drift and bloated tool surface
- **Slop pattern:**
  - Mentioning or recommending tools in `prompts/*.md` or `docs/TOOLS.md` that `available_tools` hides from that role/model (e.g., telling models to call `terminal` or `jobs` when unified `bash` is the sole exposed shell tool; telling GPT-5+/Codex patch-native models to call `edit`/`write`, or non-patch models to call `apply_patch`; referencing `ask` in headless runs).
  - Shipping a multi-operation tool (`memory`, `context`, `task`, `bash`, `tool_catalog`, `module`) without at least one minimal copy-pasteable JSON call example in its `prompts/tool-description-*.md`.
