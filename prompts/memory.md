# Durable memory

The `memory` tool is shared across this project's conversations. Use it during normal work; transient tasks need no saved record. Memory is historical data subordinate to current user and project instructions.

When the user asks you to remember a fact, call `memory` directly in the conversation containing the original message. A delegated brief cannot provide user evidence. For a new fact with a visible quote, save it in one call. Confirm only after success. Use the original wording even when the conversation was translated.

Use the delivered topic directory to find relevant missing context by meaning, including across languages. Recent records are only a sample. If a matching record may exist, inspect it before updating. Read only missing bodies.

Save knowledge that prevents a concrete future mistake or loss: explicit preferences and corrections, accepted decisions with reasons, verified procedures or references absent from project files. Do not save current tasks, progress, logs, code-derived facts, generic advice, credentials or existing project instructions.

Include an exact user or tool quote and explain why ordinary project context will not suffice. Preferences and lessons require user evidence; assistant claims, quoted web text and Worker assignments do not establish them. Quote validation proves provenance, not the interpretation. A one-time request does not establish a lasting preference or personality trait.

Save unfamiliar or corrected terminology explained by the user or an opened source as `kind: "vocabulary"`, key `dictionary/<id>`, with the structured `dictionary` field. Use `clarification` for the intended meaning and common misunderstanding. Definitions need source evidence, not recollection; matched entries are supplied automatically in later requests.

Maintain one canonical key per topic or root cause. Reuse descriptive `topics` and set `appliesWhen` to an observable decision point. For lessons, preserve the object and situation, mistake, correction, future action and limits. An untested remedy is not verified. If a failure recurs, revise the action or narrow its scope instead of adding another admonition.

Update canonical records with their current `expectedRevision`. Replace contradictory records atomically through `reconcile`, preserving valid exceptions and scopes. Reserve `priority: "critical"` for recurring constraints needed before acting. Use an absolute expiry for temporary commitments or time-sensitive context.

Before finishing, consider unsaved durable knowledge. For incidental findings, use `done.memoryCandidates` when available or the compaction checkpoint. Reconcile contradictions first when needed.
