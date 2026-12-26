# Playbook 5: String-Heuristic Slop and Prompt-Patching (`P5`)

Static lint (`scripts/rules/rules.mjs`) already bans `RegExp` literals and `new RegExp()`. Coding agents immediately try to bypass that rule with `.includes()` chains on free-form text, 25-line prompt lectures in `prompts/*.md`, Rube Goldberg wrapper layers, or cardboard mock tests written to pass the 85% coverage gate.

## Rules

### `P5.1` Regex-ban evasion via substring heuristics in control flow
- **Slop pattern:** Driving retries, failover, error classification, tool routing, completion detection, intent parsing, or security checks using `.includes()`, `.startsWith()`, `.endsWith()`, `.indexOf()`, `.split()`, or hardcoded keyword lists against free-form prose, model output, user prompts, or upstream human-readable error strings (e.g., `error.message.toLowerCase().includes("rate limit")` when an HTTP status code, provider error `code`/`type`, or typed error class is available).
- **Allowed exceptions:** Exact comparisons against documented wire-protocol literals/prefixes (`flecten://`, MIME prefixes, canonical model family tokens in `model_identity` metadata lookup where API/request IDs are never rewritten) and pure display labels on which zero runtime behavior branches.
- **Required replacement:** Drive behavior exclusively through Zod schemas, structured status/error codes, AST/lexer parsers (`crates/policy/src/shell/`), typed state machines, or explicit structured model output.

### `P5.2` Prompt-patching runtime invariants
- **Slop pattern:** Fixing a runtime bug or missing boundary check by appending `"IMPORTANT: DO NOT..."`, ban checklists, or verbose procedural lectures into `prompts/*.md` (`ARCHITECTURE.md` Invariants 1-2: prompt reminders do not count as guarantees).
  - Double penalty: verbose warning checklists permanently inflate token cost on every turn and trigger RLVR overthinking spirals on simple tasks.
- **Required replacement:** Enforce invariants deterministically in TypeScript (`ToolRegistry.prepare`, `PageRuntime`, `PermissionEngine`, `SessionState` transitions, Zod schemas) and keep prompt copy minimal, positive, and structural.

### `P5.3` Multi-layer ceremony and pass-through abstractions
- **Slop pattern:** Introducing interfaces with a single implementation, factory-of-factory wrappers, config flags nobody asked for, or 5-stage classifier/router/critic sub-pipelines where one transparent loop or direct helper in the existing module solves the problem (`ponytail` simplicity ladder).
- **Required replacement:** Reuse existing project ports/utilities first, then standard library / Bun / platform primitives, then the shortest direct code at the root cause.

### `P5.4` Silent stubs and unmarked shortcuts
- **Slop pattern:** Replacing a requested algorithm, recovery path, or validation check with a toy fallback, hardcoded return value, or swallowed `catch {}` without surfacing failure or marking deliberate bounded simplifications.
- **Required replacement:** Deliver the real implementation; if a deliberate simplification has a known scaling or platform limit, document the exact limit and upgrade trigger in code with `// ponytail: <limit>; <when to upgrade>`.

### `P5.5` Cardboard mock tests gaming the 85% coverage gate
- **Slop pattern:** Writing unit tests that mock the module's own core collaborators and assert only that the mock was called or returned canned data, or relaxing an existing assertion, snapshot, lint baseline (`scripts/rules/baseline.json`, `regex-allowlist.json`), or CI gate to turn a red check green.
- **Required replacement:** Exercise the real production path against real temp directories, local mock wire servers, or real git repos so deleting or inverting the production branch makes the test fail.
