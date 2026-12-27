//! Kinds of subagents from files of the user and of the project.

use std::collections::HashMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use fl_base::fs::read_text;
use fl_base::paths::resolve;
use fl_base::strings::trim;
use fl_base::{Error, Result, json};
use fl_events::subagent::{SubagentBudget, SubagentSource, SubagentSpec};
use fl_proto::Issue;
use serde_json::{Value, json};

use super::registry::duplicate_definition;
use super::schema::issues;

/// Size limit of one definition file.
pub const MAX_SUBAGENT_DEFINITION_BYTES: u64 = 256 * 1024;

const RESULT_INSTRUCTION: &str =
    "Return only JSON with a non-empty \"summary\" string; add any role-specific fields you need.";

/// The result of a kind from a file: a `summary`, and any other field.
pub fn generic_result_schema() -> Value {
    fl_base::json::from_str(&fl_base::schema!("model/subagent-result.generic.json"))
        .expect("a schema of the repository")
}

/// A definition file that cannot be used, and why.
#[derive(Debug, Clone)]
pub struct BrokenDefinition {
    /// The kind it would define.
    pub id: String,
    pub path: String,
    pub message: String,
}

impl BrokenDefinition {
    fn new(id: &str, path: &Path, reason: &str) -> Self {
        let path = path.display().to_string();
        Self {
            id: id.to_owned(),
            message: format!("subagent definition {path}: {reason}"),
            path,
        }
    }
}

#[derive(Debug, Default)]
pub struct Definitions {
    pub specs: Vec<SubagentSpec>,
    pub broken: Vec<BrokenDefinition>,
}

/// Reads `<name>.md` and `<name>.json` from each folder, sorted by path. A wrong file is set aside
/// with its reason, so that it costs its own kind and nothing else. Blocks.
pub fn load_subagent_definitions(directories: &[PathBuf]) -> Result<Definitions> {
    let mut found = Definitions::default();
    let mut seen: HashMap<String, String> = HashMap::new();
    for directory in directories {
        for (path, stem) in files_in(directory, &mut found.broken)? {
            let shown = path.display().to_string();
            let spec = match read_definition(&path) {
                Ok(spec) if spec.id == stem => spec,
                Ok(spec) => {
                    let reason = format!("name \"{}\" must match file name \"{stem}\"", spec.id);
                    let broken = BrokenDefinition::new(&stem, &path, &reason);
                    found.broken.push(broken);
                    continue;
                }
                Err(reason) => {
                    let broken = BrokenDefinition::new(&stem, &path, &reason);
                    found.broken.push(broken);
                    continue;
                }
            };
            if let Some(previous) = seen.get(&stem) {
                let message = duplicate_definition(&stem, previous, &shown).message;
                found.broken.push(BrokenDefinition {
                    id: stem,
                    path: shown,
                    message,
                });
                continue;
            }
            seen.insert(stem, shown);
            found.specs.push(spec);
        }
    }
    Ok(found)
}

/// The definition files of a folder with their names. Other files are left alone.
fn files_in(
    directory: &Path,
    broken: &mut Vec<BrokenDefinition>,
) -> Result<Vec<(PathBuf, String)>> {
    let root = resolve(directory);
    let entries = match fs::read_dir(&root) {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(Error::file("read", &root, error)),
    };
    let mut files = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|error| Error::file("read", &root, error))?;
        let path = entry.path();
        let name = entry.file_name();
        let Some(stem) = name.to_str().and_then(definition_name) else {
            continue;
        };
        // Links are refused, so a definition never comes from outside the folder.
        let info = entry
            .metadata()
            .map_err(|error| Error::file("read", &path, error))?;
        if !info.is_file() {
            broken.push(BrokenDefinition::new(stem, &path, "must be a regular file"));
            continue;
        }
        if info.len() > MAX_SUBAGENT_DEFINITION_BYTES {
            let reason = format!("exceeds {MAX_SUBAGENT_DEFINITION_BYTES} bytes");
            broken.push(BrokenDefinition::new(stem, &path, &reason));
            continue;
        }
        files.push((path, stem.to_owned()));
    }
    files.sort();
    Ok(files)
}

fn definition_name(file: &str) -> Option<&str> {
    let stem = file
        .strip_suffix(".md")
        .or_else(|| file.strip_suffix(".json"))?;
    is_kebab_case(stem).then_some(stem)
}

fn is_kebab_case(name: &str) -> bool {
    let word = |word: &str| {
        !word.is_empty()
            && word
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
    };
    name.split('-').all(word)
}

/// Reads one file; the error is the reason alone.
fn read_definition(path: &Path) -> std::result::Result<SubagentSpec, String> {
    let text = read_text(path, MAX_SUBAGENT_DEFINITION_BYTES).map_err(|error| error.message)?;
    let markdown = path.extension().is_some_and(|extension| extension == "md");
    let (mut fields, body) = if markdown {
        let (yaml, body) =
            frontmatter(&text).ok_or("Markdown needs YAML frontmatter between --- lines")?;
        let fields = serde_norway::from_str::<Value>(yaml)
            .map_err(|error| format!("invalid YAML: {error}"))?;
        (fields, Some(trim(body)))
    } else {
        (
            json::parse(&text).map_err(|error| format!("invalid JSON: {}", error.message))?,
            None,
        )
    };
    check(&mut fields, markdown)?;
    let prompt = body
        .or_else(|| fields["systemPrompt"].as_str())
        .unwrap_or_default();
    if prompt.is_empty() {
        return Err("system prompt body is required".to_owned());
    }
    let tools = if markdown {
        "allowed-tools"
    } else {
        "allowedTools"
    };
    let text = |name: &str| fields[name].as_str().map(str::to_owned);
    let name = text("name").unwrap_or_default();
    Ok(SubagentSpec {
        id: name.clone(),
        name,
        description: text("description").unwrap_or_default(),
        system_prompt: format!("{prompt}\n\n{RESULT_INSTRUCTION}"),
        allowed_tools: read(&fields[tools])?,
        provider: text("provider"),
        model: text("model"),
        permissions: read(&fields["permissions"])?,
        budget: budget(&fields["budget"]),
        result_schema: generic_result_schema(),
        ignores_unknown_fields: false,
        isolated: fields.get("isolation").is_some(),
        source: Some(SubagentSource::Definition),
        source_path: Some(path.display().to_string()),
    })
}

fn read<T: serde::de::DeserializeOwned>(value: &Value) -> std::result::Result<T, String> {
    fl_base::json::read(value.clone()).map_err(|error| error.to_string())
}

/// Zero turns or tokens mean no limit.
fn budget(value: &Value) -> SubagentBudget {
    let count = |name: &str| {
        value[name]
            .as_f64()
            .map(|count| count as u64)
            .filter(|n| *n > 0)
    };
    SubagentBudget {
        max_turns: count("maxTurns"),
        max_tokens: count("maxTokens"),
        max_cost: value["maxCost"].as_f64(),
        max_wall_clock_ms: None,
    }
}

/// Splits a Markdown file into its YAML and its body.
fn frontmatter(text: &str) -> Option<(&str, &str)> {
    let line = |text: &'_ str| -> Option<usize> {
        if text.starts_with("\r\n") {
            Some(2)
        } else {
            text.starts_with('\n').then_some(1)
        }
    };
    let rest = text
        .strip_prefix('\u{feff}')
        .unwrap_or(text)
        .strip_prefix("---")?;
    let rest = &rest[line(rest)?..];
    rest.match_indices("\n---").find_map(|(at, mark)| {
        let after = &rest[at + mark.len()..];
        let body = if after.is_empty() {
            after
        } else {
            &after[line(after)?..]
        };
        let yaml = &rest[..at];
        Some((yaml.strip_suffix('\r').unwrap_or(yaml), body))
    })
}

/// Trims the texts of a definition and checks it.
fn check(fields: &mut Value, markdown: bool) -> std::result::Result<(), String> {
    for (key, field) in fields.as_object_mut().into_iter().flatten() {
        // The name is an identifier: white space in it is a mistake.
        if key != "name" {
            trim_texts(field);
        }
    }
    let mut found: Vec<Issue> = Vec::new();
    if fields["name"]
        .as_str()
        .is_some_and(|name| !is_kebab_case(name))
    {
        found.push(Issue {
            path: "name".to_owned(),
            message: "name must be kebab-case".to_owned(),
        });
    }
    found.extend(issues(&definition_schema(markdown), fields).map_err(|error| error.message)?);
    if found.is_empty() {
        return Ok(());
    }
    let found: Vec<String> = found
        .into_iter()
        .map(|Issue { path, message }| {
            format!(
                "{}: {message}",
                if path.is_empty() { "(root)" } else { &path }
            )
        })
        .collect();
    Err(found.join("; "))
}

fn trim_texts(value: &mut Value) {
    match value {
        Value::String(text) => *text = trim(text).to_owned(),
        Value::Array(items) => items.iter_mut().for_each(trim_texts),
        Value::Object(fields) => fields.values_mut().for_each(trim_texts),
        _ => {}
    }
}

fn definition_schema(markdown: bool) -> Value {
    let text = json!({"type": "string", "minLength": 1});
    let count = json!({"type": "integer", "minimum": 0});
    let tools = if markdown {
        "allowed-tools"
    } else {
        "allowedTools"
    };
    let mut schema = json!({
        "type": "object",
        "properties": {
            "name": {"type": "string"},
            "description": {"type": "string", "minLength": 1, "maxLength": 4096},
            "model": text,
            "provider": text,
            tools: {"type": "array", "items": text, "minItems": 1},
            "permissions": {"type": "array", "items": {
                "type": "object",
                "properties": {
                    "action": {"type": "string", "enum": [
                        "read", "write", "shell", "network", "mcp", "skill", "external_path"
                    ]},
                    "tool": text,
                    "pathPrefix": text,
                    "policy": {"type": "string", "enum": ["deny", "auto", "ask", "allow"]},
                    "note": text,
                },
                "required": ["action", "policy"],
                "additionalProperties": false,
            }},
            "budget": {
                "type": "object",
                "properties": {
                    "maxTurns": count,
                    "maxTokens": count,
                    "maxCost": {"type": "number", "exclusiveMinimum": 0},
                },
                "additionalProperties": false,
            },
            "isolation": {"const": "worktree"},
        },
        "required": ["name", "description", tools, "permissions"],
        "additionalProperties": false,
    });
    if !markdown {
        schema["properties"]["systemPrompt"] = text;
        schema["required"] = json!(["name", "description", tools, "permissions", "systemPrompt"]);
    }
    schema
}
