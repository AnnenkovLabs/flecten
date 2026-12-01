# Logical pages and context compression

Logical page compaction replaces arbitrary percentage-based truncation with manual checkpoints at logical-block boundaries. Execute a cohesive logical block (such as implementing and verifying one feature, module, or stage) directly with working tools, keeping working files and prompt cache warm across reads, edits, and verification.

When to compact:
- Call `context` with `op: "compact"` (or tool alias `compact`, with optional `focus`) right after finishing and verifying a self-contained logical block before moving on to the next stage of a multi-part task.
- Do not open pages beforehand and do not compact after every single tool call; for short single-block tasks, finish directly without an extra compaction step.
- When you call `context` with `op: "compact"` without inline report fields, the harness removes that tool call from your visible context and injects instructions for writing the structured page summary directly on the warm context, then archives the full transcript to disk and replaces active history with the compact continuation.
- You may also supply inline `summary`, observed `evidence`, and `next` (plus optional `findings`, `openRisks`, `result`, or `finalResult` when the whole task is complete) to checkpoint in a single call.
- After compaction, use `context` (`list`, `read`, or `search`) to inspect archived details on demand.
