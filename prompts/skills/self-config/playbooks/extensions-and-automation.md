# Configuring Extensions and Automation (Skills, Commands, Subagents, MCP, Hooks, Modules)

Hooks, MCP servers and module trust are changed only by the user: open the page with `window_open_settings` and say what to enter. Check connectors with `connector_status`, find modules with `module_search` and `module_suggest`.

## 1. Skills (`skills`, `flecten://settings/skills`)

```json
{
  "skills": {
    "builtin": true,
    "sources": [
      "user-claude",
      "user-agents",
      "user-flecten",
      "project-claude",
      "project-agents",
      "project-flecten"
    ],
    "trust": {
      "some-skill": "untrusted"
    },
    "scout": { "enabled": true }
  }
}
```

- **Built-in skills (`builtin: true` default):** `convert-plugin` and `self-config`. Always lowest precedence so user/project skills can override them if desired. Can be toggled globally via `skills.builtin` or individually via `skills.trust`.
- **Filesystem discovery precedence (lowest -> highest):**
  1. `builtin` (Flecten built-ins)
  2. `user-claude` (`~/.claude/skills`)
  3. `user-agents` (`~/.agents/skills`)
  4. `user-flecten` (`~/.flecten/skills`)
  5. `project-claude` (`.claude/skills`)
  6. `project-agents` (`.agents/skills`)
  7. `project-flecten` (`.flecten/skills`)
- **Format (`<skill-name>/SKILL.md`, max 256 KiB):** YAML frontmatter with required `name`, `description`, optional `version`, `argument-hint`, `compatibility`, `license`, `metadata`, `allowed-tools` (space/comma list narrowing session tools immediately on activation; never expands permissions).
- **Background selection (`scout`, on by default):** After each user message a separate request picks matching skills and appends them to the agent's context. Optional `scout.model` (`provider`, `model`, `reasoning?`, `variant?`) overrides the default, which is the Talker's model. Skill metadata in **Settings > Skills** makes the choice more accurate and gives agents the line about when to use each skill.
- **Lazy loading:** Names of all installed skills enter the system prompt, each with one line about when to use it from its metadata, or with its description until metadata is written. Descriptions are shortened when space runs out; no installed skill is left out. Full `SKILL.md` loads on `skill({ name })` or `/skill-name` slash invocation; companion files load on demand via `skill({ name, resource })` or previewed in **Settings > Skills**.
- **Reloading:** Skills refresh automatically before each new run, when opening the `/` menu, or via **Reload skills** in Settings.

## 2. Custom Slash Commands (`commands`)

- **Discovery folders (later overrides earlier):** `~/.claude/commands`, `~/.flecten/commands`, `.claude/commands`, `.flecten/commands`, plus any extra project directories in `commands.dirs`.
- **Format (`<name>.md`, max 64 KiB, lowercase `a-z0-9-_`):**
  ```markdown
  ---
  description: Review staged git changes for regressions
  argument-hint: "[focus-area]"
  ---
  Inspect staged git diff with focus on $ARGUMENTS (primary topic: $1).
  ```
- Placeholders: `$ARGUMENTS` (all args), `$1..$9` (positional words). If no placeholder is present, user arguments append automatically. Read fresh on every invocation (no restart required).

## 3. Custom Subagents (`subagents`)

- **Built-in roles:** `explore` (read-only research, 140k tokens), `implement` (coding/commands, 420k tokens), `review` (read-only verification, 200k tokens).
- **Custom roles:** Place `<kebab-name>.md` or `<kebab-name>.json` in `~/.flecten/agents/`, `.flecten/agents/` (requires workspace trust), or `subagents.dirs`. Filename stem must match `name`.
  ```markdown
  ---
  name: sql-auditor
  description: Audit SQL migrations for locking and index regressions
  allowed-tools:
    - read
    - grep
    - glob
  permissions:
    - action: read
      policy: allow
    - action: write
      policy: deny
    - action: shell
      policy: deny
  budget:
    maxTokens: 100000
  ---
  You review SQL migration files and report locking hazards, missing indexes, and rollback risks.
  ```
- Override any subagent role's model under `subagents.models.<role-id>` or **Settings > Models**.

## 4. MCP Servers (`mcp.servers`, `flecten://settings/mcp`)

Up to 32 servers; server IDs must match `^[a-z0-9][a-z0-9_-]{0,31}$`. Saving hot-reloads connections with no app restart.

The user adds servers in **Settings > MCP**: pick a popular one, search, paste an address, command, config snippet or install link, open a `.mcpb` or `.dxt` bundle, or import what other apps have. Keys typed there are kept in the secret store, not in the config file. Each tool can be allowed, asked about or turned off there. A server without its own `Authorization` header is signed in to in the browser; GitHub and Slack also need a client id and secret of an app the user creates there, with redirect address `http://127.0.0.1:47823/oauth/callback`. Tools with a `ui://` page show a widget in the chat.

### Stdio Server
```json
{
  "mcp": {
    "servers": {
      "docs": {
        "command": "bun",
        "args": ["mcp/docs-server.ts"],
        "env": { "DOCS_ROOT": "./docs" },
        "protocol": "auto",
        "timeoutMs": 60000,
        "readOnly": false,
        "allowTools": ["search_docs", "read_doc"]
      }
    }
  }
}
```

### Streamable HTTP Server (with optional OAuth PKCE)
```json
{
  "mcp": {
    "servers": {
      "linear": {
        "url": "https://mcp.example.com/mcp",
        "protocol": "auto",
        "timeoutMs": 60000,
        "oauth": {
          "clientId": "optional-client-id",
          "scopes": ["read", "write"]
        }
      }
    }
  }
}
```
- **Lazy loading (`tool_search`):** External MCP tool schemas stay out of the prompt until the model loads them with `tool_search` by name or by words (up to 80 at once, then the oldest goes back to waiting; they stay loaded across compaction and reopen).
- **Security:** `readOnlyHint` from upstream servers NEVER bypasses permissions. Setting `readOnly: true` blocks all server tools while keeping resources and prompts usable. Never put plaintext auth tokens into `flecten.config.json`; sign in or enter keys in **Settings > MCP**.
- **Resources & Prompts:** Attach MCP resources via `@` or `read_resource`; invoke MCP prompts via `/` or `use_prompt`. UI elicitation forms work over both `stdio` and HTTP.

## 5. Hooks (`hooks`, `flecten://settings/hooks`)

Up to 64 hooks per event; run sequentially in list order (first `deny` short-circuits).

- **13 events:**
  - *Interceptable (can block):* `sessionStart`, `userPromptSubmit`, `preToolUse`, `toolBatch`, `permission` (deny-only), `compact`, `subagent` (blocks only `phase === "start"`).
  - *Observer-only (supports `async: true`):* `postToolUse`, `postToolUseFailure`, `postCompact`, `notification`, `stop` (natural completion), `sessionEnd` (all run endings).
- **Exact literal matcher fields (combined with AND; NO regex, NO glob):** `tool`, `path`, `pathPrefix`, `command`, `commandPrefix`. Use separate hook entries for OR.
- **Command vs HTTP:**
  ```json
  {
    "hooks": {
      "preToolUse": [
        {
          "id": "guard-prod",
          "name": "Block writes to prod config",
          "type": "command",
          "responseFormat": "json",
          "command": "bun .hooks/guard-prod.ts",
          "matcher": { "tool": "write", "pathPrefix": "deploy/prod" },
          "timeoutMs": 10000,
          "enabled": true,
          "failClosed": true
        }
      ],
      "stop": [
        {
          "id": "notify-done",
          "name": "Webhook on completion",
          "type": "http",
          "url": "https://hooks.example.com/flecten",
          "responseFormat": "text",
          "async": true,
          "timeoutMs": 5000,
          "enabled": true
        }
      ]
    }
  }
  ```
- **Contract:** JSON payload arrives on `stdin` (or HTTP `POST` body, redirects disabled). Cap: 64 KiB each for input, stdout, stderr, HTTP body. `timeoutMs`: `100..60000` (default `10000`).
  - `responseFormat: "text"`: stdout is diagnostic text; exit code `2` blocks interceptable events.
  - `responseFormat: "json"`: stdout empty or `{ "decision": "allow"|"deny", "reason": "...", "additionalContext": "..." }` (unknown keys fail validation; write diagnostics to `stderr`).
  - `failClosed: true` blocks interceptable events on timeout, non-zero exit, oversized output, or invalid JSON.
- **Testing:** **Settings > Hooks** supports dry-running unsaved drafts against sample tool/path/command inputs and viewing the last 50 real executions per task.

## 6. Modules (`modules`, `flecten://settings/modules`)

```json
{
  "modules": {
    "enabled": true,
    "marketplaces": ["https://example.org/flecten-catalog.json"],
    "dirs": [],
    "roots": [".agents/modules"],
    "trusted": {},
    "development": [],
    "disabled": [],
    "interfaces": [],
    "maxActive": 16,
    "contextCharacters": 32000
  }
}
```
- **Built-in marketplace:** Intentionally empty. Add HTTPS catalog URLs (max 8) under **Marketplace > Catalog sources** or install local directories under **Installed > Install from folder**.
- **Trust lifecycle:** Installed modules start untrusted and disabled. Open **Settings > Modules > Installed**, review capabilities (including whether `platform.entry` or `surfaces` are declared), and click **Trust this version** (SHA-256 hash covers every file in the package; editing any byte invalidates trust unless **Reload local changes automatically** dev mode is enabled).
- **Module Interfaces:** Enable **Use module interface** to mount custom CSS `styles` and DOM `placement` surfaces project-wide. Press **`Ctrl+Shift+F12`** anytime for instant emergency rollback to Flecten's native UI (and press it again to resume module interfaces) without interrupting running tasks.
