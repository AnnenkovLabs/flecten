//! `manifest.json` of an `.mcpb` or `.dxt` file and the draft it describes.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use fl_base::paths::{home_dir, resolve};
use fl_base::{Result, utf16};
use fl_proto::mcp::{McpDraft, McpDraftServer, McpField, McpFieldFormat};
use indexmap::IndexMap;
use serde::Deserialize;

use super::draft::{draft_id, finish_draft, substitute, token_of};
use super::source::Which;
use super::zip::bad;

#[derive(Deserialize, Default)]
struct Launch {
    command: Option<String>,
    args: Option<Vec<String>>,
    env: Option<IndexMap<String, String>>,
}

#[derive(Deserialize, Default)]
struct McpLaunch {
    #[serde(flatten)]
    base: Launch,
    platform_overrides: Option<IndexMap<String, Launch>>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Scalar {
    Flag(bool),
    Number(f64),
    Text(String),
}

impl Scalar {
    fn text(&self) -> String {
        match self {
            Self::Flag(flag) => flag.to_string(),
            Self::Number(number) => number.to_string(),
            Self::Text(text) => text.clone(),
        }
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum DefaultValue {
    One(Scalar),
    Many(Vec<Scalar>),
}

#[derive(Deserialize)]
struct Choice {
    #[serde(rename = "type")]
    kind: String,
    title: Option<String>,
    description: Option<String>,
    required: Option<bool>,
    default: Option<DefaultValue>,
    sensitive: Option<bool>,
}

#[derive(Deserialize)]
struct Author {
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum ServerType {
    Node,
    Python,
    Binary,
    Uv,
}

#[derive(Deserialize)]
struct ServerPart {
    #[serde(rename = "type")]
    kind: ServerType,
    entry_point: String,
    mcp_config: Option<McpLaunch>,
}

#[derive(Deserialize)]
struct Compatibility {
    platforms: Option<Vec<String>>,
}

#[derive(Deserialize)]
pub(crate) struct Manifest {
    manifest_version: Option<String>,
    /// The name of `manifest_version` in older `.dxt` files.
    dxt_version: Option<String>,
    pub name: String,
    display_name: Option<String>,
    #[expect(dead_code, reason = "required by the format")]
    version: String,
    description: String,
    author: Author,
    homepage: Option<String>,
    icon: Option<String>,
    server: ServerPart,
    user_config: Option<IndexMap<String, Choice>>,
    compatibility: Option<Compatibility>,
}

/// The name of this system as manifests write it.
pub(crate) fn platform() -> &'static str {
    if cfg!(windows) {
        "win32"
    } else if cfg!(target_os = "macos") {
        "darwin"
    } else {
        "linux"
    }
}

impl Manifest {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let manifest: Self = fl_base::json::from_slice(bytes).map_err(bad)?;
        let version = manifest
            .manifest_version
            .as_ref()
            .or(manifest.dxt_version.as_ref());
        if version.is_none_or(String::is_empty) {
            return Err(bad("no manifest version"));
        }
        if manifest.name.is_empty() {
            return Err(bad("no name"));
        }
        Ok(manifest)
    }

    pub fn supports_this_system(&self) -> bool {
        let platforms = self
            .compatibility
            .as_ref()
            .and_then(|c| c.platforms.as_ref());
        platforms.is_none_or(|list| list.iter().any(|name| name == platform()))
    }

    fn launch(&self) -> Result<(String, Vec<String>, IndexMap<String, String>)> {
        let config = self.server.mcp_config.as_ref();
        let base = config.map(|config| &config.base);
        let over = config
            .and_then(|c| c.platform_overrides.as_ref())
            .and_then(|o| o.get(platform()));
        let command = over
            .and_then(|o| o.command.as_ref())
            .or_else(|| base.and_then(|b| b.command.as_ref()));
        let mut env = base.and_then(|b| b.env.clone()).unwrap_or_default();
        env.extend(over.and_then(|o| o.env.clone()).unwrap_or_default());
        if let Some(command) = command.filter(|command| !command.is_empty()) {
            let args = over
                .and_then(|o| o.args.clone())
                .or_else(|| base.and_then(|b| b.args.clone()));
            return Ok((command.clone(), args.unwrap_or_default(), env));
        }
        if !matches!(self.server.kind, ServerType::Uv) {
            return Err(bad("no command to start the server"));
        }
        let entry = self.server.entry_point.clone();
        let args = vec![
            "run".into(),
            "--directory".into(),
            "${__dirname}".into(),
            entry,
        ];
        Ok(("uv".into(), args, env))
    }

    /// The server of the unpacked extension in `folder`.
    pub fn draft(&self, folder: &Path, which: Which<'_>) -> Result<McpDraft> {
        let (command, args, env) = self.launch()?;
        let home = home_dir();
        let text = |path: PathBuf| path.to_string_lossy().into_owned();
        let separator = std::path::MAIN_SEPARATOR_STR.to_owned();
        let dirname = text(folder.to_owned());
        let known: Vec<(String, String)> = [
            ("${__dirname}", dirname.clone()),
            ("${HOME}", text(home.clone())),
            ("${DESKTOP}", text(home.join("Desktop"))),
            ("${DOCUMENTS}", text(home.join("Documents"))),
            ("${DOWNLOADS}", text(home.join("Downloads"))),
            ("${/}", separator.clone()),
            ("${pathSeparator}", separator),
        ]
        .into_iter()
        .map(|(token, value)| (token.to_owned(), value))
        .collect();
        let used = |token: &str| {
            std::iter::once(&command)
                .chain(&args)
                .chain(env.values())
                .any(|t| t.contains(token))
        };
        let mut fields = Vec::new();
        let mut all = known.clone();
        for (key, option) in self.user_config.iter().flatten() {
            let token = format!("${{user_config.{key}}}");
            if !used(&token) {
                continue;
            }
            // With `multiple` the person gives one value, used as one argument.
            let value = match &option.default {
                Some(DefaultValue::One(value)) => Some(value),
                Some(DefaultValue::Many(values)) => values.first(),
                None => None,
            };
            let label = option
                .title
                .as_deref()
                .filter(|title| !title.is_empty())
                .unwrap_or(key);
            fields.push(McpField {
                key: key.clone(),
                label: utf16::head(label, 256).to_owned(),
                description: option
                    .description
                    .as_deref()
                    .map(|d| utf16::head(d, 2000).to_owned()),
                required: option.required.unwrap_or_default(),
                secret: option.sensitive.unwrap_or_default(),
                format: match option.kind.as_str() {
                    "directory" => McpFieldFormat::Folder,
                    "file" => McpFieldFormat::File,
                    "number" => McpFieldFormat::Number,
                    "boolean" => McpFieldFormat::Boolean,
                    _ => McpFieldFormat::String,
                },
                value: value.map(|value| substitute(&value.text(), &known)),
                placeholder: None,
                choices: None,
            });
            all.push((token, token_of(key)));
        }
        let fill = |value: &str| substitute(value, &all);
        let mut program = fill(&command);
        // A program shipped inside the extension is written relative to its folder.
        if !Path::new(&program).is_absolute() && program.contains('/') {
            program = text(resolve(&folder.join(&program)));
        }
        if cfg!(windows) && Path::new(&format!("{program}.exe")).exists() {
            program.push_str(".exe");
        }
        let shown = self
            .display_name
            .as_deref()
            .filter(|name| !name.is_empty())
            .unwrap_or(&self.name);
        // Only a file of the extension itself.
        let icon = self
            .icon
            .as_deref()
            .filter(|icon| !icon.is_empty())
            .and_then(|icon| {
                let picture = resolve(&folder.join(icon.trim_start_matches('/')));
                (picture.starts_with(folder) && picture != folder).then(|| text(picture))
            });
        let draft = McpDraft {
            id: draft_id(&self.name, &HashSet::new()),
            name: utf16::head(shown, 256).to_owned(),
            description: Some(utf16::head(&self.description, 2000).to_owned())
                .filter(|d| !d.is_empty()),
            website: self
                .homepage
                .as_deref()
                .filter(|h| !h.is_empty())
                .map(|h| utf16::head(h, 2048).to_owned()),
            publisher: Some(utf16::head(&self.author.name, 256).to_owned()),
            icon_source: icon,
            icon: None,
            server: McpDraftServer::Local {
                command: program,
                args: args.iter().map(|arg| fill(arg)).collect(),
                env: env
                    .iter()
                    .map(|(key, value)| (key.clone(), fill(value)))
                    .collect(),
                cwd: Some(dirname),
            },
            fields,
            missing: None,
            added: None,
        };
        finish_draft(draft, which).ok_or_else(|| bad("the server does not fit the limits"))
    }
}
