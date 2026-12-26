//! Slash commands: prompt templates from command folders, the ones that ship, and skills.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use fl_base::strings::{locale_compare, trim};
use fl_base::{BoxFuture, utf16};
use serde::Serialize;
use unicode_normalization::UnicodeNormalization;

const MAX_COMMAND_BYTES: u64 = 64 * 1024;
const MAX_COMMANDS: usize = 200;

/// Whose folder a command comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CommandScope {
    User,
    Project,
}

/// A command read from a markdown file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CustomCommand {
    pub name: String,
    pub description: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    pub template: String,
    pub source: String,
    pub scope: CommandScope,
}

/// Where an entry of the slash menu comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SlashSource {
    Command,
    Skill,
}

/// An entry of the slash menu.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SlashEntry {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    pub source: SlashSource,
}

/// A skill as the slash menu lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlashSkill {
    pub name: String,
    pub description: String,
    pub argument_hint: Option<String>,
}

/// A folder of command files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandDirectory {
    pub dir: PathBuf,
    pub scope: CommandScope,
}

/// Later folders override earlier ones, so project commands win over user commands.
pub fn command_directories(cwd: &Path, home: &Path) -> Vec<CommandDirectory> {
    [(home, CommandScope::User), (cwd, CommandScope::Project)]
        .into_iter()
        .flat_map(|(root, scope)| {
            [".claude", ".flecten"].map(|folder| CommandDirectory {
                dir: root.join(folder).join("commands"),
                scope,
            })
        })
        .collect()
}

/// The command of a file: its name in lowercase, with `-` for white space, which ends a command.
fn command_name(file: &str) -> Option<String> {
    let lower = file.nfc().collect::<String>().to_lowercase();
    let name = lower
        .strip_suffix(".md")?
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("-");
    (1..=64).contains(&name.chars().count()).then_some(name)
}

/// The YAML between `---` lines, when the text starts with one, and the body after it.
fn split_frontmatter(text: &str) -> (Option<&str>, &str) {
    let clean = text.strip_prefix('\u{feff}').unwrap_or(text);
    let Some((first, rest)) = clean.split_once('\n') else {
        return (None, clean);
    };
    if trim(first) != "---" {
        return (None, clean);
    }
    let mut offset = 0;
    for line in rest.split_inclusive('\n') {
        if trim(line) == "---" {
            return (Some(&rest[..offset]), &rest[offset + line.len()..]);
        }
        offset += line.len();
    }
    (None, clean)
}

fn parse_command_file(
    text: &str,
    name: &str,
    source: &Path,
    scope: CommandScope,
) -> Option<CustomCommand> {
    let (yaml, body) = split_frontmatter(text);
    // A JSON value keeps the last of two equal keys, where a YAML value refuses the whole header.
    let data = yaml.and_then(|yaml| serde_norway::from_str::<serde_json::Value>(yaml).ok());
    let field = |key: &str| {
        let value = trim(data.as_ref()?.get(key)?.as_str()?);
        (!value.is_empty()).then(|| value.to_owned())
    };
    let template = trim(body);
    if template.is_empty() {
        return None;
    }
    let first_line = template.split('\n').map(trim).find(|line| !line.is_empty());
    Some(CustomCommand {
        name: name.to_owned(),
        description: field("description")
            .unwrap_or_else(|| utf16::head(first_line.unwrap_or_default(), 160).to_owned()),
        hint: field("argument-hint").or_else(|| field("hint")),
        template: template.to_owned(),
        source: source.to_string_lossy().into_owned(),
        scope,
    })
}

fn load(directories: &[CommandDirectory]) -> Vec<CustomCommand> {
    let mut commands = BTreeMap::new();
    for CommandDirectory { dir, scope } in directories {
        for entry in fl_base::fs::read_dir_sorted(dir).unwrap_or_default() {
            let Some(name) = command_name(&entry.name) else {
                continue;
            };
            if entry.kind != fl_base::fs::EntryKind::File
                || !std::fs::metadata(&entry.path).is_ok_and(|info| info.len() <= MAX_COMMAND_BYTES)
            {
                continue;
            }
            let text = std::fs::read(&entry.path)
                .map(fl_base::strings::lossy)
                .unwrap_or_default();
            let Some(command) = parse_command_file(&text, &name, &entry.path, *scope) else {
                continue;
            };
            if commands.contains_key(&name) || commands.len() < MAX_COMMANDS {
                commands.insert(name, command);
            }
        }
    }
    let mut commands: Vec<CustomCommand> = commands.into_values().collect();
    commands.sort_by(|left, right| locale_compare(&left.name, &right.name));
    commands
}

/// Reads the command files of the folders.
pub fn load_custom_commands(
    directories: Vec<CommandDirectory>,
) -> BoxFuture<'static, Vec<CustomCommand>> {
    Box::pin(async move {
        fl_base::task::blocking("load commands", Box::new(move || Ok(load(&directories))))
            .await
            .unwrap_or_default()
    })
}

/// `$ARGUMENTS` takes the whole argument string, `$1` to `$9` take single words. What the user typed
/// is inserted as it is and never expanded again.
fn expand_template(template: &str, args: &str) -> String {
    let full = trim(args);
    let words: Vec<&str> = full
        .split([' ', '\t', '\n'])
        .filter(|word| !word.is_empty())
        .collect();
    let mut result = String::new();
    let mut rest = template;
    let mut used = false;
    while let Some(at) = rest.find('$') {
        result.push_str(&rest[..at]);
        rest = &rest[at + 1..];
        if let Some(after) = rest.strip_prefix("ARGUMENTS") {
            result.push_str(full);
            rest = after;
            used = true;
        } else if let Some(index @ b'1'..=b'9') = rest.bytes().next() {
            result.push_str(
                words
                    .get(usize::from(index - b'1'))
                    .copied()
                    .unwrap_or_default(),
            );
            rest = &rest[1..];
            used = true;
        } else {
            result.push('$');
        }
    }
    result.push_str(rest);
    if !used && !full.is_empty() {
        result.push_str("\n\n");
        result.push_str(full);
    }
    result
}

/// `/name args` at the start of a prompt. Only whole names of known entries count, in any case.
fn parse_slash<'a>(prompt: &'a str, known: &HashSet<&'a str>) -> Option<(&'a str, &'a str)> {
    let rest = prompt.strip_prefix('/')?;
    let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
    let (typed, args) = rest.split_at(end);
    let typed = typed.nfc().collect::<String>().to_lowercase();
    let name = known.iter().find(|name| name.to_lowercase() == typed)?;
    Some((name, trim(args)))
}

fn skill_invocation(name: &str, args: &str) -> String {
    let prompt = fl_base::prompt!("skill-command.md");
    let arguments = if args.is_empty() {
        "(no extra arguments)"
    } else {
        args
    };
    let filled = fl_base::strings::fill(&prompt, &[("name", name), ("arguments", arguments)]);
    trim(&filled).to_owned()
}

/// The prompt the model gets for a slash command typed in the composer. A command of the user or the
/// project wins over a shipped one of the same name, which wins over a skill.
pub fn expand_slash_prompt(prompt: &str, commands: &[CustomCommand], skills: &[String]) -> String {
    let resume = fl_base::prompt!("continue.md", trim);
    let builtin = [("continue", resume.as_ref())];
    let known: HashSet<&str> = builtin
        .iter()
        .map(|(name, _)| *name)
        .chain(commands.iter().map(|command| command.name.as_str()))
        .chain(skills.iter().map(String::as_str))
        .collect();
    let Some((name, args)) = parse_slash(prompt, &known) else {
        return prompt.to_owned();
    };
    if let Some(command) = commands.iter().rfind(|command| command.name == name) {
        return expand_template(&command.template, args);
    }
    match builtin.iter().find(|(known, _)| *known == name) {
        Some((_, template)) => expand_template(template, args),
        None => skill_invocation(name, args),
    }
}

/// The slash menu: commands, then skills.
pub fn slash_entries(commands: &[CustomCommand], skills: &[SlashSkill]) -> Vec<SlashEntry> {
    let commands = commands.iter().map(|command| SlashEntry {
        name: command.name.clone(),
        description: Some(command.description.clone()),
        hint: command.hint.clone(),
        source: SlashSource::Command,
    });
    let skills = skills.iter().map(|skill| SlashEntry {
        name: skill.name.clone(),
        description: Some(skill.description.clone()),
        hint: skill.argument_hint.clone().filter(|hint| !hint.is_empty()),
        source: SlashSource::Skill,
    });
    commands.chain(skills).collect()
}
