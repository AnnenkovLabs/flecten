//! One shape for what programs and links wrote, and the step that turns it into a draft.

use std::collections::HashSet;

use fl_base::utf16;
use fl_proto::mcp::{McpDraft, McpDraftServer, McpField, McpFieldFormat};
use indexmap::IndexMap;
use serde::Deserialize;
use serde_json::Value;

use super::draft::{add_field, braced, draft_id, finish_draft, substitute, token_of};
use super::name::{local_name, remote_name};

/// Whether a program is installed.
pub type Which<'a> = &'a dyn Fn(&str) -> bool;

/// The value of an environment variable.
pub type Environment<'a> = &'a dyn Fn(&str) -> Option<String>;

/// `which` of this computer.
pub fn installed(command: &str) -> bool {
    fl_base::env::which(command).is_some()
}

/// A shell text that is one complete command.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommandLine {
    /// `NAME=value` words before the program.
    pub assignments: Vec<String>,
    /// The program and its arguments, unquoted.
    pub words: Vec<String>,
    pub redirected: bool,
}

/// The POSIX shell lexer of the program around this crate.
pub trait ShellReader: Send + Sync {
    /// Nothing when the text is unfinished or holds no or several commands.
    fn command_line(&self, text: &str) -> Option<CommandLine>;
    /// Whether a word has the form `NAME=...`.
    fn is_assignment(&self, word: &str) -> bool;
}

/// What the draft of one source may look at.
pub struct DraftContext<'a> {
    pub which: Which<'a>,
    pub shell: &'a dyn ShellReader,
    pub taken: HashSet<String>,
    pub skip_disabled: bool,
    /// Fills `${NAME}` with its value. Only for the person's own files in the home folder: a link or
    /// a project file could otherwise send a secret of this computer to an address it chose.
    pub env: Option<Environment<'a>>,
}

impl<'a> DraftContext<'a> {
    pub fn new(which: Which<'a>, shell: &'a dyn ShellReader) -> Self {
        Self {
            which,
            shell,
            taken: HashSet::new(),
            skip_disabled: false,
            env: None,
        }
    }
}

/// A server as some program or link wrote it, before values become fields.
#[derive(Default)]
pub(crate) struct ServerSource {
    pub name: Option<String>,
    pub description: Option<String>,
    pub url: Option<String>,
    pub headers: IndexMap<String, String>,
    pub command: Option<String>,
    pub args: Vec<String>,
    pub env: IndexMap<String, String>,
    pub cwd: Option<String>,
    /// VS Code `inputs`.
    pub inputs: Option<Value>,
    /// Descriptions of variables, by name.
    pub notes: IndexMap<String, String>,
}

#[derive(Deserialize)]
struct Input {
    id: String,
    description: Option<String>,
    password: Option<bool>,
    default: Option<String>,
    options: Option<Vec<Choice>>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Choice {
    Text(String),
    Object { value: String },
}

fn cut(text: &str, units: usize) -> String {
    utf16::head(text, units).to_owned()
}

fn field(key: &str, label: &str) -> McpField {
    McpField {
        key: key.to_owned(),
        label: label.to_owned(),
        description: None,
        required: true,
        secret: true,
        format: McpFieldFormat::String,
        value: None,
        placeholder: None,
        choices: None,
    }
}

struct Builder<'s, 'c> {
    fields: IndexMap<String, McpField>,
    inputs: Vec<Input>,
    notes: &'s IndexMap<String, String>,
    context: &'s DraftContext<'c>,
}

impl Builder<'_, '_> {
    fn placeholder(&self, body: &str) -> Option<McpField> {
        if let Some(id) = body.strip_prefix("input:") {
            if id.is_empty() {
                return None;
            }
            let input = self.inputs.iter().find(|input| input.id == id);
            let description = input.and_then(|input| input.description.as_deref());
            let label = description.filter(|text| !text.is_empty()).unwrap_or(id);
            let mut found = field(id, &cut(label, 256));
            found.description = description.map(|text| cut(text, 2000));
            found.secret = input.is_none_or(|input| input.password == Some(true));
            found.value = input.and_then(|input| input.default.clone());
            found.choices = input
                .and_then(|input| input.options.as_ref())
                .map(|options| {
                    let values = options.iter().map(|option| match option {
                        Choice::Text(value) | Choice::Object { value } => value.clone(),
                    });
                    values.collect()
                });
            return Some(found);
        }
        let name = body.strip_prefix("env:").unwrap_or(body);
        if !self.context.shell.is_assignment(&format!("{name}=")) {
            return None;
        }
        let mut found = field(name, name);
        found.value = self
            .context
            .env
            .and_then(|env| env(name))
            .filter(|value| !value.is_empty());
        Some(found)
    }

    /// Turns `${input:id}`, `${env:NAME}` and `${NAME}` into fields.
    fn template(&mut self, text: &str) -> String {
        let mut bodies = braced(text, "${");
        let mut seen = HashSet::new();
        bodies.retain(|body| seen.insert(*body));
        let mut pairs = Vec::new();
        for body in bodies {
            if let Some(found) = self.placeholder(body) {
                let key = add_field(&mut self.fields, found);
                pairs.push((token_of(body), token_of(&key)));
            }
        }
        substitute(text, &pairs)
    }

    fn slot(&mut self, name: &str, value: &str, label: &str) -> String {
        let replaced = self.template(value);
        // A placeholder already made the field; anything else is a value of its own.
        if braced(value, "${")
            .iter()
            .any(|body| self.placeholder(body).is_some())
        {
            return replaced;
        }
        let mut own = field(name, label);
        own.description = self.notes.get(name).map(|note| cut(note, 2000));
        own.value = Some(value.to_owned()).filter(|value| !value.is_empty());
        token_of(&add_field(&mut self.fields, own))
    }

    fn values(&mut self, record: &IndexMap<String, String>) -> IndexMap<String, String> {
        let mut out = IndexMap::new();
        for (name, value) in record {
            let token = value
                .strip_prefix("Bearer ")
                .filter(|_| name.eq_ignore_ascii_case("authorization"));
            let slot = match token {
                Some(token) => format!("Bearer {}", self.slot(name, token, "Token")),
                None => self.slot(name, value, name),
            };
            out.insert(name.clone(), slot);
        }
        out
    }
}

pub(crate) fn server_draft(
    source: ServerSource,
    context: &mut DraftContext<'_>,
) -> Option<McpDraft> {
    let inputs: Vec<Input> = source
        .inputs
        .and_then(|inputs| fl_base::json::from_value(inputs).ok())
        .filter(|inputs: &Vec<Input>| inputs.iter().all(|input| !input.id.is_empty()))
        .unwrap_or_default();
    let mut builder = Builder {
        fields: IndexMap::new(),
        inputs,
        notes: &source.notes,
        context,
    };
    let given = |value: &Option<String>| value.clone().filter(|value| !value.is_empty());
    let (derived, server) = if let Some(url) = given(&source.url) {
        let server = McpDraftServer::Remote {
            url: builder.template(&url),
            headers: builder.values(&source.headers),
        };
        (remote_name(&url), server)
    } else {
        let command = given(&source.command)?;
        let server = McpDraftServer::Local {
            command: builder.template(&command),
            env: builder.values(&source.env),
            args: source
                .args
                .iter()
                .map(|arg| builder.template(arg))
                .collect(),
            cwd: given(&source.cwd).map(|cwd| builder.template(&cwd)),
        };
        (local_name(&command, &source.args), server)
    };
    let fields = builder.fields.into_values().collect();
    let trimmed = source
        .name
        .as_deref()
        .map(fl_base::strings::trim)
        .filter(|name| !name.is_empty());
    let name = cut(trimmed.unwrap_or(&derived), 256);
    let id = draft_id(&name, &context.taken);
    let draft = McpDraft {
        id: id.clone(),
        name,
        description: given(&source.description).map(|text| cut(&text, 2000)),
        website: None,
        publisher: None,
        icon_source: None,
        icon: None,
        server,
        fields,
        missing: None,
        added: None,
    };
    let draft = finish_draft(draft, context.which)?;
    context.taken.insert(id);
    Some(draft)
}
