//! `SKILL.md`: its frontmatter, its body and what is wrong with them.

use std::path::Path;

use fl_base::{strings, utf16};
use fl_proto::skills::SkillTrust;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::frontmatter::{check, lenient, split};

/// The largest `SKILL.md` or resource that is read.
pub const MAX_SKILL_BYTES: u64 = 256 * 1024;

/// Where a skill comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SkillSource {
    Builtin,
    User,
    Project,
}

/// An installed skill. The field order is part of the revision hash.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Skill {
    pub name: String,
    pub description: String,
    pub location: String,
    pub directory: String,
    pub source: SkillSource,
    pub trust: SkillTrust,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub argument_hint: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub compatibility: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allowed_tools: Option<Vec<String>>,
    /// `disable-model-invocation`: the model is not offered it, only the user starts it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub user_only: bool,
}

impl Skill {
    /// Whether the catalog and the background choice may name it to a model.
    pub(crate) fn offered_to_model(&self) -> bool {
        self.trust == SkillTrust::Trusted && !self.user_only
    }

    /// The tools the skill limits a session to; empty for no limit.
    pub fn allowed(&self) -> &[String] {
        self.allowed_tools.as_deref().unwrap_or_default()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DiagnosticLevel {
    Warning,
    Error,
}

/// Something wrong with a skill or its folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillDiagnostic {
    pub level: DiagnosticLevel,
    pub source: String,
    pub message: String,
}

impl SkillDiagnostic {
    pub(crate) fn warning(source: &str, message: impl Into<String>) -> Self {
        Self {
            level: DiagnosticLevel::Warning,
            source: source.into(),
            message: message.into(),
        }
    }

    pub(crate) fn error(source: &str, message: impl Into<String>) -> Self {
        Self {
            level: DiagnosticLevel::Error,
            source: source.into(),
            message: message.into(),
        }
    }
}

/// What a `SKILL.md` holds; `skill` and `body` are absent when it cannot be used.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ParsedSkill {
    pub skill: Option<Skill>,
    pub body: Option<String>,
    pub diagnostics: Vec<SkillDiagnostic>,
}

/// The names that skills written for Claude use, with ours. A model that edits by patch has
/// `apply_patch` in the place of `edit` and `write`.
const CLAUDE_TOOLS: [(&str, &[&str]); 14] = [
    ("Read", &["read"]),
    ("Write", &["write", "apply_patch"]),
    ("Edit", &["edit", "apply_patch"]),
    ("MultiEdit", &["edit", "apply_patch"]),
    ("NotebookEdit", &["notebook_edit"]),
    ("Bash", &["bash"]),
    ("Grep", &["grep"]),
    ("Glob", &["glob"]),
    ("LS", &["glob"]),
    ("WebFetch", &["web_fetch"]),
    ("WebSearch", &["web_search"]),
    ("TodoWrite", &["todo"]),
    ("Task", &["task"]),
    ("AskUserQuestion", &["ask"]),
];

/// The names in an `allowed-tools` line, separated by spaces or commas. The pattern after a name,
/// as in `Bash(git add:*)`, is left out: a skill limits tools here, not their arguments.
pub fn parse_allowed_tools(value: &str) -> Option<Vec<String>> {
    let mut depth = 0_u32;
    let parts = value.split(|c: char| {
        match c {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            _ => {}
        }
        depth == 0 && (c == ',' || strings::is_space(c))
    });
    let mut tools: Vec<String> = Vec::new();
    for part in parts {
        let name = part.split_once('(').map_or(part, |(name, _)| name);
        let claude = CLAUDE_TOOLS.iter().find(|(claude, _)| *claude == name);
        let ours = claude.map_or_else(|| vec![name], |(_, ours)| ours.to_vec());
        for tool in ours {
            if !tool.is_empty() && !tools.iter().any(|known| known == tool) {
                tools.push(tool.to_owned());
            }
        }
    }
    (!tools.is_empty()).then_some(tools)
}

fn is_spec_name(name: &str) -> bool {
    name.split('-').all(|part| {
        !part.is_empty()
            && part
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
    })
}

/// Reads a `SKILL.md`; problems that do not stop it from working are warnings.
pub fn parse_skill_file(
    text: &str,
    location: &str,
    directory: &str,
    source: SkillSource,
    trust: SkillTrust,
) -> ParsedSkill {
    let failed = |diagnostics| ParsedSkill {
        diagnostics,
        ..ParsedSkill::default()
    };
    let Some((front, body)) = split(text) else {
        let message = "SKILL.md needs YAML frontmatter between --- lines";
        return failed(vec![SkillDiagnostic::error(location, message)]);
    };

    let mut diagnostics = Vec::new();
    let raw = match serde_norway::from_str::<Value>(front) {
        Ok(raw) => raw,
        Err(error) => {
            let raw = lenient(front);
            if check(&raw).is_err() {
                let message = format!("cannot parse SKILL.md frontmatter: {error}");
                return failed(vec![SkillDiagnostic::error(location, message)]);
            }
            let message =
                format!("YAML is invalid; loaded scalar fields with the lenient fallback: {error}");
            diagnostics.push(SkillDiagnostic::warning(location, message));
            raw
        }
    };
    let front = match check(&raw) {
        Ok(front) => front,
        Err(issues) => {
            let issue = |(path, message)| {
                SkillDiagnostic::error(location, format!("frontmatter {path}: {message}"))
            };
            return failed(issues.into_iter().map(issue).collect());
        }
    };

    let directory_name = Path::new(directory)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let name = &front.name;
    let mut warn = |message: String| {
        diagnostics.push(SkillDiagnostic::warning(location, message));
    };
    if !is_spec_name(name) {
        warn(format!(
            "name \"{name}\" violates the Agent Skills name format; loading it anyway"
        ));
    }
    if utf16::len(name) > 64 {
        warn("name exceeds the 64 character specification limit".into());
    }
    if utf16::len(&front.description) > 1024 {
        warn("description exceeds the 1024 character specification limit".into());
    }
    if *name != directory_name {
        warn(format!(
            "name \"{name}\" does not match directory \"{directory_name}\"; loading it anyway"
        ));
    }

    ParsedSkill {
        skill: Some(Skill {
            name: front.name,
            description: front.description,
            location: location.to_owned(),
            directory: directory.to_owned(),
            source,
            trust,
            version: front.version,
            argument_hint: front.argument_hint,
            compatibility: front.compatibility,
            allowed_tools: front.allowed_tools.as_deref().and_then(parse_allowed_tools),
            user_only: front.user_only,
        }),
        body: Some(strings::trim(body).to_owned()),
        diagnostics,
    }
}
