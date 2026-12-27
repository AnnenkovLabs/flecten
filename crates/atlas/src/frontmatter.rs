//! The YAML header of a page: read with fallbacks, rewritten without touching the rest.

use std::path::Path;

use fl_base::json::JsonObject;
use fl_base::{Error, Result, time};
use fl_proto_services::atlas::{AtlasAuthor, AtlasFrontmatter};
use serde_json::{Value, json};

use crate::yaml;

/// A text divided at its header.
pub struct SplitPage<'a> {
    pub fields: JsonObject,
    /// The header lines, each with its line ending.
    pub yaml: &'a str,
    pub eol: &'static str,
    pub body: &'a str,
}

/// Divides a text into header fields and body. A text without a header is all body.
pub fn split_page(text: &str) -> Result<SplitPage<'_>> {
    // Some editors put a byte order mark before the header.
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let eol = if text.starts_with("---\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let start = 3 + eol.len();
    if !(text.starts_with("---") && text.get(3..start) == Some(eol)) {
        return Ok(SplitPage {
            fields: JsonObject::new(),
            yaml: "",
            eol,
            body: text,
        });
    }
    let mut end = start;
    while end < text.len() {
        let next = text[end..].find('\n').map(|at| end + at);
        let line = &text[end..next.unwrap_or(text.len())];
        if line.trim_end() == "---" {
            let yaml = &text[start..end];
            let body = next.map_or("", |lf| &text[lf + 1..]);
            return Ok(SplitPage {
                fields: mapping(yaml)?,
                yaml,
                eol,
                body,
            });
        }
        let Some(lf) = next else { break };
        end = lf + 1;
    }
    Err(Error::invalid("Unclosed Atlas frontmatter"))
}

fn mapping(yaml: &str) -> Result<JsonObject> {
    let value: Value = serde_norway::from_str(yaml)
        .map_err(|error| Error::invalid(format!("Atlas frontmatter: {error}")))?;
    match value {
        Value::Null => Ok(JsonObject::new()),
        Value::Object(map) => Ok(map),
        _ => Err(Error::invalid("Atlas frontmatter is not a mapping")),
    }
}

const KNOWN: [&str; 12] = [
    "title",
    "icon",
    "type",
    "author",
    "created",
    "updated",
    "tags",
    "status",
    "due",
    "milestone",
    "sources",
    "sessions",
];

fn valid(key: &str, value: Option<&Value>) -> bool {
    let Some(value) = value else {
        return !matches!(key, "title" | "created" | "updated");
    };
    let text = |max: usize| {
        value
            .as_str()
            .is_some_and(|text| text.chars().count() <= max)
    };
    let list = |items: usize, max: usize| {
        value.as_array().is_some_and(|list| {
            list.len() <= items
                && list
                    .iter()
                    .all(|item| item.as_str().is_some_and(|s| s.chars().count() <= max))
        })
    };
    match key {
        "title" => text(200) && value != "",
        "icon" => text(16),
        "type" => value
            .as_str()
            .is_some_and(|kind| ["page", "spec", "plan", "milestone", "note"].contains(&kind)),
        "author" => value == "user" || value == "agent",
        "tags" => list(40, 60),
        "status" => text(40),
        "milestone" => text(200),
        "sources" => list(50, 400),
        "sessions" => list(200, 200),
        _ => value.is_string(),
    }
}

fn author_name(author: AtlasAuthor) -> &'static str {
    author.as_str()
}

/// A page as it is shown: its header completed from the file itself.
pub struct FilePage {
    pub meta: AtlasFrontmatter,
    pub body: String,
    /// False when the header could not be read or a field had to be replaced.
    pub valid: bool,
}

fn stem(path: &str) -> &str {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.strip_suffix(".md")
        .filter(|stem| !stem.is_empty())
        .unwrap_or(name)
}

/// Pages come from any editor, so a missing or invalid field falls back to the file.
pub fn file_page(path: &str, file: &Path, text: &str) -> Result<FilePage> {
    let (found, body, mut ok) = match split_page(text) {
        Ok(page) => (page.fields, page.body, true),
        Err(_) => (JsonObject::new(), text, false),
    };
    let stat = std::fs::metadata(file).map_err(|error| Error::file("read", file, error))?;
    let modified = stat
        .modified()
        .map_err(|error| Error::file("read", file, error))?;
    let created = stat.created().unwrap_or(modified);
    let mut defaults = JsonObject::new();
    defaults.insert("title".into(), json!(stem(path)));
    defaults.insert("created".into(), json!(time::iso(time::epoch_ms(created))));
    defaults.insert("updated".into(), json!(time::iso(time::epoch_ms(modified))));
    if path
        .rsplit_once('/')
        .is_some_and(|(folder, _)| folder == "flamewake")
    {
        defaults.insert("type".into(), json!("note"));
    }
    let mut fields = defaults.clone();
    fields.extend(found);
    for key in KNOWN {
        if valid(key, fields.get(key)) {
            continue;
        }
        ok = false;
        match defaults.get(key) {
            Some(value) => drop(fields.insert(key.into(), value.clone())),
            None => drop(fields.shift_remove(key)),
        }
    }
    let meta = AtlasFrontmatter::parse(Value::Object(fields))
        .map_err(|issue| Error::invalid(issue.to_string()))?;
    Ok(FilePage {
        meta,
        body: body.to_owned(),
        valid: ok,
    })
}

/// Splices only the managed top-level fields, keeping comments, spelling and line endings.
fn patch(yaml: &str, eol: &str, mut changes: Vec<(&str, Value)>) -> String {
    let mut output = String::new();
    let mut replacing = false;
    let mut lines: Vec<&str> = yaml.split(eol).collect();
    lines.pop();
    for line in lines {
        let trimmed = line.trim_start();
        let top = !trimmed.is_empty()
            && !trimmed.starts_with('#')
            && trimmed == line
            && !line.starts_with("- ");
        if top {
            let key = line
                .find(':')
                .filter(|&at| at > 0)
                .map_or("", |at| line[..at].trim_end());
            let bare = [('"', '"'), ('\'', '\'')]
                .iter()
                .find_map(|&(a, b)| key.strip_prefix(a)?.strip_suffix(b))
                .unwrap_or(key);
            let found = changes
                .iter()
                .position(|(name, _)| *name == key)
                .or_else(|| changes.iter().position(|(name, _)| *name == bare));
            replacing = found.is_some();
            if let Some(at) = found {
                let (_, value) = changes.remove(at);
                output.push_str(&format!("{key}: {}{eol}", yaml::flow(&value)));
            }
        }
        if !replacing || trimmed.is_empty() || trimmed.starts_with('#') {
            output.push_str(line);
            output.push_str(eol);
        }
    }
    for (key, value) in changes {
        output.push_str(&format!("{key}: {}{eol}", yaml::flow(&value)));
    }
    output
}

/// What a rewrite changes beside the dates and the author.
#[derive(Default)]
pub struct PageEdits<'a> {
    pub sessions: Option<&'a [String]>,
    pub body: Option<&'a str>,
    pub milestone: Option<&'a str>,
}

/// `text` with its header brought up to date for a write by `author`.
pub fn write_page(
    path: &str,
    text: &str,
    author: AtlasAuthor,
    previous: Option<&AtlasFrontmatter>,
    edits: PageEdits<'_>,
) -> Result<String> {
    let page = split_page(text)?;
    let now = time::now_iso();
    let mut changes = vec![("updated", json!(now))];
    if !page.fields.contains_key("title") {
        let title = previous.map_or_else(|| stem(path), |meta| &meta.title);
        changes.push(("title", json!(title)));
    }
    let field = |key: &str| page.fields.get(key).and_then(Value::as_str);
    if previous.is_none_or(|meta| field("author") != Some(author_name(meta.author))) {
        let author = previous.map_or(author, |meta| meta.author);
        changes.push(("author", json!(author_name(author))));
    }
    if previous.is_none_or(|meta| field("created") != Some(&meta.created)) {
        let created = previous.map_or(now.as_str(), |meta| &meta.created);
        changes.push(("created", json!(created)));
    }
    if let Some(sessions) = edits.sessions {
        changes.push(("sessions", json!(sessions)));
    }
    if let Some(milestone) = edits.milestone {
        changes.push(("milestone", json!(milestone)));
    }
    let eol = page.eol;
    let header = patch(page.yaml, eol, changes);
    let result = format!(
        "---{eol}{header}---{eol}{}",
        edits.body.unwrap_or(page.body)
    );
    let fields = split_page(&result)?.fields;
    if let Some(key) = KNOWN.iter().find(|key| !valid(key, fields.get(**key))) {
        return Err(Error::invalid(format!(
            "Invalid Atlas frontmatter field: {key}"
        )));
    }
    Ok(result)
}
