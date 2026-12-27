import { FRESH_LOOK_AGENT } from "../../../shared/fresh-look";
import { stepText } from "./browser/steps";
import type { MessageKey } from "./i18n/catalogs";
import { t } from "./i18n.svelte";
import { mcpCall, mcpLabel } from "./mcp/app-names";
import type { AgentToolCall, IconName, RunAction, ThreadItem } from "./types";

const TOOLS: Record<string, { label: MessageKey; icon: IconName; field?: string }> = {
  wake_me_later: { label: "Set a wake-up", icon: "clock", field: "reason" },
  schedule_create: { label: "Scheduled a task", icon: "clock", field: "title" },
  schedule_list: { label: "Looked at the schedule", icon: "clock" },
  schedule_update: { label: "Changed a schedule", icon: "clock", field: "id" },
  schedule_delete: { label: "Deleted a schedule", icon: "trash", field: "id" },
  schedule_run: { label: "Ran a schedule", icon: "clock", field: "id" },
  monitor_command_output: { label: "Started watching", icon: "terminal", field: "description" },
  read: { label: "Read file", icon: "file", field: "path" },
  media_read: { label: "Watched a recording", icon: "film", field: "path" },
  see_what_user_has_open: { label: "Looked at the window", icon: "layers" },
  window_open_pane: { label: "Opened a pane", icon: "panel-right-open", field: "pane" },
  window_close_pane: { label: "Closed a pane", icon: "panel-right-close" },
  window_sidebar: { label: "Toggled the sidebar", icon: "panel-left" },
  window_open_chat: { label: "Opened a chat", icon: "chat", field: "chatId" },
  window_open_settings: { label: "Opened settings", icon: "settings", field: "page" },
  show_in_file_manager: { label: "Showed in the file manager", icon: "folder-open", field: "path" },
  open_in_external_editor: { label: "Opened in the editor", icon: "edit", field: "path" },
  notify_user: { label: "Sent a notification", icon: "bell", field: "message" },
  write_draft_in_prompt_input: { label: "Wrote a draft for you", icon: "edit", field: "text" },
  appearance_read: { label: "Looked at the appearance", icon: "appearance" },
  appearance_change: { label: "Changed the appearance", icon: "appearance" },
  settings_read: { label: "Read settings", icon: "settings", field: "section" },
  settings_change: { label: "Changed a setting", icon: "settings", field: "setting" },
  worktree_enter: { label: "Moved to its own copy", icon: "branch", field: "name" },
  worktree_leave: { label: "Returned to the project folder", icon: "branch" },
  worktree_list: { label: "Looked at the copies", icon: "branch" },
  worktree_apply: { label: "Brought in a copy's work", icon: "branch", field: "id" },
  worktree_remove: { label: "Removed a copy", icon: "trash", field: "id" },
  plan_start: { label: "Started planning", icon: "tasks", field: "reason" },
  plan_write: { label: "Wrote the plan", icon: "tasks", field: "section" },
  plan_submit: { label: "Sent a plan", icon: "tasks", field: "title" },
  notebook_edit: { label: "Edited a notebook", icon: "edit", field: "path" },
  write: { label: "Write file", icon: "edit", field: "path" },
  edit: { label: "Edit file", icon: "edit", field: "path" },
  apply_patch: { label: "Apply patch", icon: "edit" },
  // Legacy tools retained for rendering historical session transcripts cleanly.
  delete: { label: "Delete file", icon: "trash", field: "path" },
  move: { label: "Move file", icon: "edit", field: "to" },
  git: { label: "Git", icon: "branch", field: "operation" },
  todo: { label: "Update checklist", icon: "tasks" },
  agent_chat: { label: "Agent chat", icon: "brain", field: "id" },
  chats: { label: "Agent chat", icon: "chat", field: "title" },
  task: { label: "Subagent", icon: "brain", field: "prompt" },
  generate_image: { label: "Create picture", icon: "image", field: "prompt" },
  grep: { label: "Search file contents", icon: "search", field: "pattern" },
  glob: { label: "Find files", icon: "search", field: "pattern" },
  ask: { label: "Ask a question", icon: "tasks", field: "question" },
  ask_talker: { label: "Ask Talker", icon: "tasks", field: "question" },
  web_fetch: { label: "Read web page", icon: "file", field: "url" },
  web_search: { label: "Search the web", icon: "search", field: "query" },
  lsp: { label: "Code intelligence", icon: "search", field: "path" },
  terminal: { label: "Terminal", icon: "terminal", field: "command" },
  bash: { label: "Run command", icon: "terminal", field: "command" },
  jobs: { label: "Background jobs", icon: "terminal", field: "id" },
  skill: { label: "Use skill", icon: "spark", field: "name" },
  tool_search: { label: "Looked for tools", icon: "search", field: "query" },
  // Chats saved before `tool_search`.
  tool_catalog: { label: "External tools", icon: "server", field: "query" },
  module: { label: "Modules", icon: "layers", field: "name" },
  worker: { label: "Worker", icon: "brain", field: "task" },
  context: { label: "Context compacted", icon: "layers", field: "summary" },
  done: { label: "Complete task", icon: "check", field: "summary" },
  memory: { label: "Project memory", icon: "brain", field: "query" },
  module_search: { label: "Search modules", icon: "layers", field: "query" },
  module_suggest: { label: "Suggested modules", icon: "layers", field: "reason" },
  module_install_folder: {
    label: "Installed a module from a folder",
    icon: "layers",
    field: "path",
  },
  send_file: { label: "Sent files", icon: "file" },
  suggest_new_chat: { label: "Suggested a chat", icon: "chat", field: "title" },
  report_findings: { label: "Reported findings", icon: "search" },
  mark_chapter: { label: "Started a chapter", icon: "tasks", field: "title" },
  chat_search: { label: "Searched the chats", icon: "search", field: "query" },
  chat_rename: { label: "Renamed a chat", icon: "edit", field: "title" },
  chat_fork: { label: "Forked a chat", icon: "branch" },
  chat_export: { label: "Exported a chat", icon: "download" },
  chat_delete: { label: "Deleted chats", icon: "trash" },
  chat_change_model: { label: "Switched the model", icon: "brain", field: "model" },
  chat_tokens_and_cost: { label: "Checked chat usage", icon: "gauge" },
  chats_working_nearby: { label: "Checked who else is working", icon: "chat" },
  message_another_chat: { label: "Wrote to a chat", icon: "chat", field: "message" },
  who_changed_file: { label: "Checked who changed", icon: "clock", field: "path" },
  user_terminal_tabs: { label: "Listed terminal tabs", icon: "terminal" },
  user_terminal_read: { label: "Read your terminal", icon: "terminal", field: "tab" },
  user_terminal_run: { label: "Ran in your terminal", icon: "terminal", field: "command" },
  user_terminal_stop: { label: "Stopped a terminal tab", icon: "stop", field: "tab" },
  connector_status: { label: "Checked connectors", icon: "server" },
  connector_reconnect: { label: "Reconnected a connector", icon: "refresh", field: "id" },
  connector_sign_in: { label: "Started a sign-in", icon: "key", field: "id" },
  connector_list_resources: { label: "Listed resources", icon: "server", field: "server" },
  storage_usage: { label: "Measured storage", icon: "gauge" },
  storage_cleanup: { label: "Cleaned up storage", icon: "trash", field: "what" },
  keep_awake: { label: "Set keep awake", icon: "clock" },
  atlas_move: { label: "Moved a page in Atlas", icon: "edit", field: "to" },
  atlas_delete: { label: "Deleted a page from Atlas", icon: "trash", field: "path" },
  atlas_list_trash: { label: "Looked in the Atlas trash", icon: "trash" },
  atlas_restore: { label: "Restored a page in Atlas", icon: "undo", field: "id" },
  atlas_link_chat: { label: "Linked the chat to a page", icon: "chat", field: "path" },
  atlas_edit_board: { label: "Set up a board", icon: "kanban", field: "path" },
  atlas_card_delete: { label: "Deleted a card", icon: "trash", field: "id" },
  atlas_unfinished: { label: "Checked unfinished work", icon: "tasks" },
  atlas_list_proposals: { label: "Checked proposals", icon: "tasks" },
  flecten_status: { label: "Checked Flecten", icon: "info" },
  models_list: { label: "Listed models", icon: "brain", field: "query" },
  provider_test: { label: "Tested a provider", icon: "server", field: "model" },
  review_start: { label: "Started a code review", icon: "review", field: "focus" },
  review_results: { label: "Read the review results", icon: "review", field: "id" },
  twin_list_rules: { label: "Read the Twin rules", icon: "brain", field: "query" },
  twin_teach: { label: "Taught Twin a rule", icon: "brain", field: "rule" },
  twin_forget: { label: "Made Twin forget a rule", icon: "brain", field: "id" },
  lines_list: { label: "Listed lines", icon: "lines" },
  lines_send_message: { label: "Wrote to a line", icon: "lines", field: "line" },
  dictionary_add: { label: "Added a dictionary term", icon: "book", field: "term" },
  list_slash_commands: { label: "Listed commands", icon: "terminal" },
  report_problem: { label: "Prepared diagnostics", icon: "info" },
  browser_open: { label: "Opened the browser", icon: "browser", field: "url" },
  browser_go: { label: "Opened a page", icon: "browser" },
  browser_look: { label: "Looked at the page", icon: "eye", field: "find" },
  browser_read: { label: "Read the page", icon: "file", field: "find" },
  browser_act: { label: "Used the page", icon: "browser" },
  browser_tabs: { label: "Managed browser tabs", icon: "layers", field: "url" },
  browser_shot: { label: "Took a picture of the page", icon: "image" },
  browser_login: { label: "Signed in", icon: "key", field: "username" },
  browser_close: { label: "Closed the browser", icon: "x" },
  browser_script: { label: "Ran a script on the page", icon: "terminal", field: "code" },
  browser_console: { label: "Read the console", icon: "terminal", field: "find" },
  browser_network: { label: "Read network requests", icon: "wifi", field: "find" },
  browser_mock: { label: "Mocked requests", icon: "server" },
  browser_emulate: { label: "Changed the emulation", icon: "phone", field: "device" },
  browser_styles: { label: "Inspected styles", icon: "brush", field: "ref" },
  browser_performance: { label: "Measured performance", icon: "gauge" },
  browser_memory: { label: "Inspected memory", icon: "gauge" },
  browser_audit: { label: "Audited the page", icon: "review" },
};

const OPERATIONS: Record<string, Record<string, MessageKey>> = {
  lsp: {
    diagnostics: "Check diagnostics",
    definition: "Find definition",
    references: "Find references",
    hover: "Inspect symbol",
    documentSymbol: "List file symbols",
    workspaceSymbol: "Search symbols",
    implementation: "Find implementations",
  },
  terminal: {
    run: "Run command",
    write: "Send terminal input",
    read: "Read terminal output",
    resize: "Resize terminal",
    kill: "Stop terminal",
    list: "List terminals",
  },
  jobs: {
    list: "List background jobs",
    submit: "Submit remote job",
    status: "Check job status",
    output: "Read job output",
    wait: "Wait for job",
    stop: "Stop job",
  },
  worker: {
    start: "Start worker",
    steer: "Send worker instruction",
    status: "Worker status",
    stop: "Stop worker",
  },
  memory: {
    topics: "Memory topics",
    list: "Browse memory",
    read: "Read memory",
    sources: "Memory sources",
    save: "Save memory",
    forget: "Forget memory",
    reconcile: "Update memory",
  },
  tool_catalog: {
    list: "Browse external tools",
    search: "Search external tools",
    activate: "Activate external tools",
  },
  chats: {
    models: "Compared models",
    start: "Started a chat",
    list: "Looked at the chats",
    read: "Read a chat",
    send: "Wrote to a chat",
    answer: "Answered a chat",
    stop: "Stopped a chat",
    apply: "Brought in a chat's work",
  },
  git: {
    status: "Git status",
    diff: "Review changes",
    log: "Commit history",
    show: "View commit",
    branch: "Git branches",
  },
};

/** The project's `github` tool. Its Lines namesake keeps the plain name for other operations. */
const GITHUB: Record<string, { label: MessageKey; numbered?: MessageKey }> = {
  view: { label: "Read pull request", numbered: "Read pull request #{0}" },
  list: { label: "Listed pull requests" },
  diff: { label: "Read pull request diff", numbered: "Read diff of #{0}" },
  logs: { label: "Read check logs", numbered: "Read check logs of #{0}" },
  create: { label: "Opened a pull request" },
  update: { label: "Updated pull request", numbered: "Updated pull request #{0}" },
  comment: { label: "Commented on pull request", numbered: "Commented on #{0}" },
  reply: { label: "Replied in a review thread", numbered: "Replied in a thread of #{0}" },
  review: { label: "Reviewed pull request", numbered: "Reviewed #{0}" },
  rerun: { label: "Ran checks again", numbered: "Ran checks of #{0} again" },
  merge: { label: "Merge pull request", numbered: "Merge pull request #{0}" },
  watch: { label: "Watching pull request", numbered: "Watching pull request #{0}" },
  unwatch: { label: "Stopped watching pull request", numbered: "Stopped watching #{0}" },
};

function own<T>(values: Record<string, T>, key: string): T | undefined {
  return Object.hasOwn(values, key) ? values[key] : undefined;
}

export function toolArgs(value: unknown): Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : {};
}

export function textArg(args: Record<string, unknown>, key: string): string {
  return typeof args[key] === "string" ? args[key] : "";
}

function firstLine(text: string): string {
  const line = text.split("\n")[0]?.trim() ?? "";
  return line;
}

function shortUrl(raw: string): string {
  try {
    const url = new URL(raw);
    const path = url.pathname === "/" ? "" : url.pathname;
    return `${url.hostname}${path}`;
  } catch {
    return raw;
  }
}

function patchPathsFromArg(patch: string): string[] {
  const paths: string[] = [];
  for (const line of patch.split("\n")) {
    const trimmed = line.trim();
    for (const prefix of ["*** Update File: ", "*** Add File: ", "*** Delete File: "]) {
      if (trimmed.startsWith(prefix)) {
        const target = trimmed.slice(prefix.length).trim();
        if (target) paths.push(target);
      }
    }
  }
  return paths;
}

export function toolName(name: string, args: unknown = {}, resultData?: unknown): string {
  const mcp = own(TOOLS, name) ? undefined : mcpCall(name, resultData);
  if (mcp) return mcpLabel(mcp);
  const input = toolArgs(args);
  if (name === "task") {
    const agent = textArg(input, "agent");
    const roles: Record<string, MessageKey> = {
      explore: "Researcher",
      implement: "Developer",
      review: "Reviewer",
      [FRESH_LOOK_AGENT]: "Fresh look",
    };
    const role = own(roles, agent);
    return agent ? t("Subagent: {0}", [role ? t(role) : agent]) : t("Subagent");
  }
  if (name === "ask") {
    const list = Array.isArray(input.questions) ? input.questions : [];
    return list.length > 1 ? t("Ask questions") : t("Ask a question");
  }
  const operation = textArg(input, "operation") || textArg(input, "op");
  const github = name === "github" ? own(GITHUB, operation) : undefined;
  if (github)
    return github.numbered && typeof input.number === "number"
      ? t(github.numbered, [input.number])
      : t(github.label);
  const operations = own(OPERATIONS, name);
  const label = (operations ? own(operations, operation) : undefined) ?? own(TOOLS, name)?.label;
  return label ? t(label) : name ? t("Tool: {0}", [name]) : t("Preparing action");
}

export function presentationIcon(name: string, args: unknown = {}, resultData?: unknown): IconName {
  if (!own(TOOLS, name) && mcpCall(name, resultData)) return "attachment";
  if (name === "github" && own(GITHUB, textArg(toolArgs(args), "operation"))) return "pull";
  return own(TOOLS, name)?.icon ?? "server";
}

/** The first step of a `browser_act` call in words; refs mean nothing to a person. */
function firstStep(steps: unknown): string {
  const first = toolArgs(Array.isArray(steps) ? steps[0] : undefined);
  const action = textArg(first, "do");
  if (!action) return "";
  const subject = ["text", "key", "url"].map((key) => textArg(first, key)).find(Boolean);
  // The request to the person already is a whole sentence.
  if (action === "handoff" && subject) return firstLine(subject);
  const words = stepText({ do: action });
  return subject ? `${words}: ${firstLine(subject)}` : words;
}

export function toolSubject(call: AgentToolCall): string {
  const args = toolArgs(call.args);
  if (call.name === "bash" || call.name === "terminal") {
    return firstLine(textArg(args, "command") || textArg(args, "id"));
  }
  if (call.name === "apply_patch") {
    const paths = patchPathsFromArg(textArg(args, "patch"));
    if (paths.length === 1) return paths[0] ?? "";
    if (paths.length > 1) return `${paths[0]} (+${paths.length - 1})`;
    return "";
  }
  if (call.name === "lsp") {
    const path = textArg(args, "path");
    const symbol = textArg(args, "symbol");
    const query = textArg(args, "query");
    const line = typeof args.line === "number" ? args.line : undefined;
    if (query) return query;
    if (symbol && path) return `${symbol} · ${path}`;
    if (path && line !== undefined) return `${path}:${line}`;
    return path;
  }
  if (call.name === "ask") {
    const questions = Array.isArray(args.questions) ? args.questions : [];
    const first = questions[0];
    if (typeof first === "object" && first !== null) {
      const record = first as Record<string, unknown>;
      const header = typeof record.header === "string" ? record.header : "";
      const question = typeof record.question === "string" ? record.question : "";
      return header || firstLine(question);
    }
    return firstLine(textArg(args, "question"));
  }
  if (call.name === "todo") {
    const items = Array.isArray(args.items) ? args.items : [];
    const active = items.find(
      (entry) =>
        typeof entry === "object" &&
        entry !== null &&
        (entry as { status?: unknown }).status === "in_progress",
    ) as { content?: unknown } | undefined;
    if (typeof active?.content === "string") return active.content;
    const first = items[0] as { content?: unknown } | undefined;
    return typeof first?.content === "string" ? first.content : "";
  }
  if (call.name === "github" && own(GITHUB, textArg(args, "operation")))
    return firstLine(
      textArg(args, "title") ||
        textArg(args, "check") ||
        textArg(args, "query") ||
        textArg(args, "body"),
    );
  if (call.name === "web_fetch") return shortUrl(textArg(args, "url"));
  if (call.name === "browser_go") return shortUrl(textArg(args, "url") || textArg(args, "to"));
  if (call.name === "browser_act") return firstStep(args.steps);
  if (call.name === "memory")
    return textArg(args, "query") || textArg(args, "summary") || textArg(args, "id");
  if (call.name === "worker") return textArg(args, "task") || textArg(args, "message");
  if (call.name === "skill") {
    const name = textArg(args, "name") || textArg(args, "need");
    const resource = textArg(args, "resource");
    return resource ? `${name}: ${resource}` : name;
  }
  if (call.name === "glob") {
    const pattern = textArg(args, "pattern");
    const path = textArg(args, "path");
    if (path && pattern && pattern !== "*") return `${pattern} in ${path}`;
    return pattern || path;
  }
  if (call.name === "task") return textArg(args, "prompt");
  if (call.name === "move") {
    const from = textArg(args, "from");
    const to = textArg(args, "to");
    return from && to ? `${from} -> ${to}` : from || to;
  }
  if (call.name === "tool_search" && Array.isArray(args.names))
    return [textArg(args, "query"), ...args.names].filter(Boolean).join(", ");
  const field = own(TOOLS, call.name)?.field;
  return field ? firstLine(textArg(args, field)) : "";
}

export function toolState(action: RunAction): MessageKey | undefined {
  if (!action.tool) return undefined;
  if (action.state === "interrupted") return "Interrupted";
  if (action.state === "cancelled") return "Stopped";
  if (action.failed) return "Failed";
  if (action.running) return "Running";
  return action.state === "succeeded" ? undefined : "Queued";
}

export function applyToolExplanation(
  explanations: Map<string, string>,
  actions: ReadonlyMap<string, RunAction>,
  items: readonly ThreadItem[],
  callId: string,
  explanation: string,
): boolean {
  if (!explanation) return false;
  explanations.set(callId, explanation);
  for (const item of items) {
    if (item.kind === "approval" && item.approval.callId === callId) item.explanation = explanation;
  }
  const action = actions.get(callId);
  if (!action) return false;
  action.explanation = explanation;
  return true;
}
