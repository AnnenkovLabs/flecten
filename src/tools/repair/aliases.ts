export const NAME_ALIASES: Record<string, string> = {
  read_file: "read",
  readfile: "read",
  write_file: "write",
  writefile: "write",
  edit_file: "edit",
  editfile: "edit",
  str_replace: "edit",
  search: "grep",
  search_files: "grep",
  code_search: "grep",
  grep_search: "grep",
  grep_files: "grep",
  ripgrep: "grep",
  rg: "grep",
  find: "glob",
  find_files: "glob",
  file_search: "glob",
  exec: "bash",
  shell: "bash",
  shell_command: "bash",
  run_command: "bash",
  execute: "bash",
  apply_diff: "apply_patch",
  patch: "apply_patch",
  finish: "done",
  complete: "done",
  task_done: "done",
  compact: "context",
  compact_page: "context",
  todowrite: "todo",
  todo_write: "todo",
  update_plan: "todo",
  question: "ask",
  ask_user: "ask",
  request_user_input: "ask",
  request_user_input_async: "ask",
  webfetch: "web_fetch",
  fetch: "web_fetch",
  fetch_url: "web_fetch",
  websearch: "web_search",
  search_web: "web_search",
};

export const PRIMARY_FIELD: Record<string, string> = {
  read: "path",
  write: "path",
  edit: "path",
  apply_patch: "patch",
  grep: "pattern",
  glob: "pattern",
  bash: "command",
  done: "summary",
};

export const FIELD_ALIASES: Record<string, Record<string, string[]>> = {
  read: {
    path: [
      "file_path",
      "filePath",
      "filepath",
      "filename",
      "target_file",
      "absolute_path",
      "absolutePath",
    ],
    offset: ["start_line", "startLine", "line", "from_line"],
    limit: ["lines", "count", "maxLines", "num_lines"],
  },
  write: {
    path: [
      "file_path",
      "filePath",
      "filepath",
      "filename",
      "target_file",
      "absolute_path",
      "absolutePath",
    ],
    content: ["text", "body", "contents", "fileContent", "data"],
    why: ["reason"],
  },
  edit: {
    path: [
      "file_path",
      "filePath",
      "filepath",
      "filename",
      "target_file",
      "absolute_path",
      "absolutePath",
    ],
    oldString: ["old_string", "oldText", "old_text", "old", "old_str", "from"],
    newString: ["new_string", "newText", "new_text", "new", "new_str", "to"],
    why: ["reason"],
    replaceAll: ["replace_all", "all"],
  },
  grep: {
    pattern: ["query", "regex", "search", "q", "expression", "text"],
    path: [
      "directory",
      "dir",
      "folder",
      "searchPath",
      "search_path",
      "file",
      "file_path",
      "filePath",
    ],
    glob: ["include", "filter", "file_pattern", "file_glob", "fileGlob"],
    literal: ["fixed_strings", "fixedStrings"],
    caseSensitive: ["case_sensitive"],
    multiline: ["multi_line"],
    context: ["context_lines", "contextLines"],
    filesWithMatches: ["files_with_matches"],
    maxResults: ["max_results", "limit", "head_limit", "max_count", "maxCount"],
  },
  glob: {
    pattern: ["query", "glob", "expression", "search", "include"],
    path: ["directory", "dir", "folder", "searchPath", "search_path"],
    maxResults: ["max_results", "limit"],
  },
  bash: {
    op: ["operation", "action"],
    command: ["cmd", "shell", "script", "commandLine", "command_line"],
    cwd: ["workdir", "working_directory", "workingDirectory", "dir", "directory"],
    timeoutMs: ["timeout_ms", "timeoutMS", "timeout"],
    id: ["job_id", "jobId", "session_id", "sessionId", "terminal_id", "terminalId"],
    input: ["stdin", "text"],
    interactive: ["pty"],
  },
  done: {
    summary: ["message", "result", "text"],
    evidence: ["proofs", "checks", "verification"],
  },
  apply_patch: {
    patch: ["diff", "content", "changes", "patchText", "patch_text"],
    why: ["reason"],
  },
  todo: {
    items: ["todos", "tasks", "plan", "steps"],
  },
  lsp: {
    op: ["operation", "action"],
    path: ["file", "file_path", "filePath"],
  },
  terminal: {
    op: ["operation", "action"],
    command: ["cmd", "script"],
    cwd: ["workdir", "working_directory", "workingDirectory", "dir", "directory"],
    timeoutMs: ["timeout_ms", "timeoutMS", "timeout"],
  },
  jobs: {
    op: ["operation", "action"],
    command: ["cmd", "script"],
    cwd: ["workdir", "working_directory", "workingDirectory", "dir", "directory"],
  },
  context: {
    op: ["operation", "action"],
  },
  memory: {
    operation: ["op", "action"],
  },
  worker: {
    operation: ["op", "action"],
    task: ["brief", "prompt", "instructions"],
    message: ["text"],
  },
  criterion: {
    operation: ["op", "action"],
  },
  module: {
    operation: ["op", "action"],
  },
  task: {
    agent: ["subagent", "role", "type", "typeName"],
    prompt: ["task", "instructions", "description"],
  },
  ask: {
    background: ["async", "non_blocking", "nonBlocking"],
  },
};

export const PATH_KEYS = new Set(["path", "cwd", "from", "to", "file_path", "filePath"]);

/** Operation-aware field aliases for tools whose discriminated variants use distinct text fields. */
export function fieldAliasesFor(
  toolName: string,
  value: Record<string, unknown>,
): Record<string, string[]> {
  const base = FIELD_ALIASES[toolName] ?? {};
  if (toolName !== "worker") return base;
  const op = value.operation ?? value.op ?? value.action;
  if (op === "steer") {
    return {
      operation: ["op", "action"],
      message: ["prompt", "text", "instructions"],
      task: ["brief"],
    };
  }
  return base;
}

export function resolveToolAlias(
  name: string,
  known: ReadonlySet<string>,
): { name: string; note?: string } {
  if (known.has(name)) return { name };
  const alias = NAME_ALIASES[name] ?? NAME_ALIASES[name.toLowerCase()];
  if (alias && known.has(alias)) {
    return {
      name: alias,
      note: `The tool \`${name}\` is called \`${alias}\` here; this call ran as ${alias}. Call \`${alias}\` directly next time.`,
    };
  }
  return { name };
}
