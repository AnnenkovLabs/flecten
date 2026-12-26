# Tool schema variants

These files are the source of the tools a model sees: edit them by hand. `<name>.json` is the default.

| File | Selected when |
|---|---|
| `read.text-only-model.json` | the model does not accept images (`focus` is offered, for the vision model) |
| `edit.json` / `edit.hashline.json` | the model profile's edit format: `hashline` adds `hashEdits` and a hint to the description |
| `done.no-memory.json` | the run has no project memory |
| `memory.subagent.json` | a subagent (read-only memory) |
| `github.subagent.json` | a subagent |
| `github.lines.json`, `github.lines-scout.json` | a Lines voice with GitHub, and its watch run (reading half) |
| `module.inspection.json` | the Talker of a conversation |
| `*.twin.json` | Twin (`bash` only when an OS sandbox exists) |
| `*.lines.json` | a Lines voice, where it differs from the app tool; tools only Lines has carry no suffix |
| `*.lines-scout.json` | a Lines watch run |
| `task.with-roles.json` | the app appends the role catalog: built-in roles here, plus user and project definitions |
| `generate_image*.json` | only when image models are configured; the model list and `model` enum come from settings (one and two example models) |
| `tool_search*.json` | the listing of waiting tools follows the registry and the model's `toolsWaitUpTo` |
| `skill.json` | `name` is an enum of installed skill names (`example-skill` here); no tool when none |
| `mcp__example__*.json` | a connected MCP server with resources or prompts; the prompt enum lists its prompts |

Also derived at run time, without a file of their own:

- `chats`: the description ends with `modelNotesText(config)` for the connected models (none here).
- `batch_exec` fallback inner tools (`read`, `grep`, `glob`, `edit`, `write`, `apply_patch`, `lsp`, `bash`) use the same specs as the built-ins; only the inner `bash` timeout differs.
- Tools of external MCP servers and of modules come from those servers.

`schemas/model/` holds the other schemas a model sees. `page-summary*.json` and `subagent-result.*.json` are
JSON Schema inlined in prompt text; `permission_verdict.json`, `translation_result.json` and
`provider-probe.read.json` are tool specs; `twin_extraction.json` is the answer format of what Twin
learns. User subagent definitions bring their own result schema.
