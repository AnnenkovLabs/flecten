//! The names models use instead of ours.

use fl_base::json::JsonObject;
use fl_ports::TOOL_NAME_ALIASES;
use serde_json::Value;

type FieldAliases = &'static [(&'static str, &'static [&'static str])];

/// The tool a name means among those `known` accepts; the name itself when none.
pub fn resolve_tool_alias<'a>(name: &'a str, known: &dyn Fn(&str) -> bool) -> &'a str {
    if known(name) {
        return name;
    }
    let alias = name_alias(name).or_else(|| name_alias(&name.to_lowercase()));
    alias.filter(|alias| known(alias)).unwrap_or(name)
}

fn name_alias(name: &str) -> Option<&'static str> {
    let known = TOOL_NAME_ALIASES.iter().find(|(alias, _)| *alias == name);
    known.map(|(_, tool)| *tool)
}

/// The field a bare string stands for.
pub(super) fn primary_field(tool: &str) -> Option<&'static str> {
    Some(match tool {
        "read" | "media_read" | "write" | "edit" => "path",
        "apply_patch" => "patch",
        "grep" | "glob" => "pattern",
        "bash" => "command",
        "done" => "summary",
        _ => return None,
    })
}

/// Fields whose text is a path.
pub(super) fn is_path_key(key: &str) -> bool {
    matches!(
        key,
        "path" | "cwd" | "from" | "to" | "file_path" | "filePath"
    )
}

const FILE_PATH: &[&str] = &[
    "file_path",
    "filePath",
    "filepath",
    "filename",
    "target_file",
    "absolute_path",
    "absolutePath",
];

/// Other names of the fields of a tool, in the order they are tried. A steered worker takes its
/// text as `message`, any other call of `worker` as `task`.
pub(super) fn field_aliases_for(tool: &str, value: &JsonObject) -> FieldAliases {
    match tool {
        "media_read" => &[("path", FILE_PATH)],
        "read" => &[
            ("path", FILE_PATH),
            ("offset", &["start_line", "startLine", "line", "from_line"]),
            ("limit", &["lines", "count", "maxLines", "num_lines"]),
        ],
        "write" => &[
            ("path", FILE_PATH),
            (
                "content",
                &["text", "body", "contents", "fileContent", "data"],
            ),
            ("why", &["reason"]),
        ],
        "edit" => &[
            ("path", FILE_PATH),
            (
                "oldString",
                &[
                    "old_string",
                    "oldText",
                    "old_text",
                    "old",
                    "old_str",
                    "from",
                ],
            ),
            (
                "newString",
                &["new_string", "newText", "new_text", "new", "new_str", "to"],
            ),
            ("why", &["reason"]),
            ("replaceAll", &["replace_all", "all"]),
        ],
        "grep" => &[
            (
                "pattern",
                &["query", "regex", "search", "q", "expression", "text"],
            ),
            (
                "path",
                &[
                    "directory",
                    "dir",
                    "folder",
                    "searchPath",
                    "search_path",
                    "file",
                    "file_path",
                    "filePath",
                ],
            ),
            (
                "glob",
                &["include", "filter", "file_pattern", "file_glob", "fileGlob"],
            ),
            ("literal", &["fixed_strings", "fixedStrings"]),
            ("caseSensitive", &["case_sensitive"]),
            ("multiline", &["multi_line"]),
            ("context", &["context_lines", "contextLines"]),
            ("filesWithMatches", &["files_with_matches"]),
            (
                "maxResults",
                &[
                    "max_results",
                    "limit",
                    "head_limit",
                    "max_count",
                    "maxCount",
                ],
            ),
        ],
        "glob" => &[
            (
                "pattern",
                &["query", "glob", "expression", "search", "include"],
            ),
            (
                "path",
                &["directory", "dir", "folder", "searchPath", "search_path"],
            ),
            ("maxResults", &["max_results", "limit"]),
        ],
        "bash" => &[
            ("op", &["operation", "action"]),
            (
                "command",
                &["cmd", "shell", "script", "commandLine", "command_line"],
            ),
            (
                "cwd",
                &[
                    "workdir",
                    "working_directory",
                    "workingDirectory",
                    "dir",
                    "directory",
                ],
            ),
            ("timeoutMs", &["timeout_ms", "timeoutMS", "timeout"]),
            (
                "id",
                &[
                    "job_id",
                    "jobId",
                    "session_id",
                    "sessionId",
                    "terminal_id",
                    "terminalId",
                ],
            ),
            ("input", &["stdin", "text"]),
            ("interactive", &["pty"]),
        ],
        "done" => &[
            ("summary", &["message", "result", "text"]),
            ("evidence", &["proofs", "checks", "verification"]),
        ],
        "apply_patch" => &[
            (
                "patch",
                &["diff", "content", "changes", "patchText", "patch_text"],
            ),
            ("why", &["reason"]),
        ],
        "todo" => &[("items", &["todos", "tasks", "plan", "steps"])],
        "tool_search" => &[("names", &["tools", "name"]), ("query", &["q", "search"])],
        "agent_chat" => &[("operation", &["op", "action"])],
        "lsp" => &[
            ("column", &["character"]),
            ("op", &["operation", "action"]),
            ("path", &["file", "file_path", "filePath"]),
        ],
        "terminal" => &[
            ("op", &["operation", "action"]),
            ("command", &["cmd", "script"]),
            (
                "cwd",
                &[
                    "workdir",
                    "working_directory",
                    "workingDirectory",
                    "dir",
                    "directory",
                ],
            ),
            ("timeoutMs", &["timeout_ms", "timeoutMS", "timeout"]),
        ],
        "jobs" => &[
            ("op", &["operation", "action"]),
            ("command", &["cmd", "script"]),
            (
                "cwd",
                &[
                    "workdir",
                    "working_directory",
                    "workingDirectory",
                    "dir",
                    "directory",
                ],
            ),
        ],
        "context" => &[("op", &["operation", "action"])],
        "memory" => &[("operation", &["op", "action"])],
        "worker" => {
            let operation = ["operation", "op", "action"]
                .iter()
                .find_map(|name| value.get(*name).filter(|found| !found.is_null()));
            if operation.and_then(Value::as_str) == Some("steer") {
                &[
                    ("operation", &["op", "action"]),
                    ("message", &["prompt", "text", "instructions"]),
                    ("task", &["brief"]),
                ]
            } else {
                &[
                    ("operation", &["op", "action"]),
                    ("task", &["brief", "prompt", "instructions"]),
                    ("message", &["text"]),
                ]
            }
        }
        "criterion" => &[("operation", &["op", "action"])],
        "module" => &[("operation", &["op", "action"])],
        "task" => &[
            ("operation", &["op", "action"]),
            ("agent", &["subagent", "role", "type", "typeName"]),
            ("prompt", &["task", "instructions", "description"]),
        ],
        "ask" => &[("background", &["async", "non_blocking", "nonBlocking"])],
        _ => &[],
    }
}
