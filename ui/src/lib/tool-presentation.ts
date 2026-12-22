import { FRESH_LOOK_AGENT } from "../../../shared/fresh-look";
import type { MessageKey } from "./i18n/catalogs";
import { t } from "./i18n.svelte";
import type { AgentToolCall, IconName, RunAction, ThreadItem } from "./types";

const TOOLS: Record<string, { label: MessageKey; icon: IconName; field?: string }> = {
  read: { label: "Read file", icon: "file", field: "path" },
  write: { label: "Write file", icon: "edit", field: "path" },
  edit: { label: "Edit file", icon: "edit", field: "path" },
  apply_patch: { label: "Apply patch", icon: "edit" },
  // Legacy tools retained for rendering historical session transcripts cleanly.
  delete: { label: "Delete file", icon: "trash", field: "path" },
  move: { label: "Move file", icon: "edit", field: "to" },
  git: { label: "Git", icon: "branch", field: "operation" },
  todo: { label: "Update checklist", icon: "tasks" },
  agent_chat: { label: "Agent chat", icon: "brain", field: "id" },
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
  tool_catalog: { label: "External tools", icon: "server", field: "query" },
  module: { label: "Modules", icon: "layers", field: "name" },
  worker: { label: "Worker", icon: "brain", field: "task" },
  context: { label: "Context compacted", icon: "layers", field: "summary" },
  done: { label: "Complete task", icon: "check", field: "summary" },
  memory: { label: "Project memory", icon: "brain", field: "query" },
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
  git: {
    status: "Git status",
    diff: "Review changes",
    log: "Commit history",
    show: "View commit",
    branch: "Git branches",
  },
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

export function toolName(name: string, args: unknown = {}): string {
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
  const operations = own(OPERATIONS, name);
  const label = (operations ? own(operations, operation) : undefined) ?? own(TOOLS, name)?.label;
  return label ? t(label) : name ? t("Tool: {0}", [name]) : t("Preparing action");
}

export function presentationIcon(name: string): IconName {
  return own(TOOLS, name)?.icon ?? "server";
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
  if (call.name === "web_fetch") return shortUrl(textArg(args, "url"));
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
