//! Servers saved in other programs on this computer.

use std::path::{Path, PathBuf};

use fl_proto::mcp::{McpDraft, McpHostApp};
use indexmap::IndexMap;
use serde_json::{Map, Value};

use super::config_json::{map_drafts, parse_json};
use super::config_toml::toml_drafts;
use super::source::{DraftContext, ShellReader, Which};

const MAX_BYTES: u64 = 5 * 1024 * 1024;

/// The servers of one program. Secret values stay in the field values.
pub struct FoundApp {
    pub app: McpHostApp,
    /// The first file of the program that held a server.
    pub path: PathBuf,
    pub servers: Vec<McpDraft>,
}

#[derive(Clone, Copy)]
enum Format {
    /// `mcpServers`
    Servers,
    /// `mcpServers`, also under the project folder.
    ClaudeCode,
    Codex,
    /// `servers` with `inputs`.
    Vscode,
    Zed,
}

struct Source {
    app: McpHostApp,
    path: PathBuf,
    format: Format,
    project: bool,
}

fn app_data(home: &Path) -> PathBuf {
    if cfg!(windows) {
        std::env::var_os("APPDATA").map_or_else(|| home.join("AppData/Roaming"), PathBuf::from)
    } else if cfg!(target_os = "macos") {
        home.join("Library/Application Support")
    } else {
        home.join(".config")
    }
}

/// Where each program keeps its servers, in the order that wins for one id.
fn sources(cwd: &Path, home: &Path) -> Vec<Source> {
    use Format::{ClaudeCode, Codex, Servers, Vscode, Zed};
    use McpHostApp as App;
    let data = app_data(home);
    let zed = if cfg!(windows) {
        data.join("Zed")
    } else {
        home.join(".config/zed")
    };
    let entry = |app, path, format, project| Source {
        app,
        path,
        format,
        project,
    };
    vec![
        entry(
            App::ClaudeCode,
            home.join(".claude.json"),
            ClaudeCode,
            false,
        ),
        entry(App::ClaudeCode, cwd.join(".mcp.json"), Servers, true),
        entry(
            App::ClaudeDesktop,
            data.join("Claude/claude_desktop_config.json"),
            Servers,
            false,
        ),
        entry(App::Codex, home.join(".codex/config.toml"), Codex, false),
        entry(App::Cursor, home.join(".cursor/mcp.json"), Servers, false),
        entry(App::Cursor, cwd.join(".cursor/mcp.json"), Servers, true),
        entry(App::Vscode, data.join("Code/User/mcp.json"), Vscode, false),
        entry(App::Vscode, cwd.join(".vscode/mcp.json"), Vscode, true),
        entry(
            App::Windsurf,
            home.join(".codeium/windsurf/mcp_config.json"),
            Servers,
            false,
        ),
        entry(
            App::Gemini,
            home.join(".gemini/settings.json"),
            Servers,
            false,
        ),
        entry(App::Zed, zed.join("settings.json"), Zed, false),
    ]
}

fn read_small(path: &Path) -> Option<String> {
    let info = std::fs::metadata(path).ok()?;
    if !info.is_file() || info.len() > MAX_BYTES {
        return None;
    }
    std::fs::read(path).ok().map(fl_base::strings::lossy)
}

fn read_drafts(
    format: Format,
    text: &str,
    cwd: &Path,
    context: &mut DraftContext<'_>,
) -> Vec<McpDraft> {
    if let Format::Codex = format {
        return toml_drafts(text, context).unwrap_or_default();
    }
    let value: Map<String, Value> = parse_json(text).unwrap_or_default();
    let inputs = value.get("inputs");
    match format {
        Format::Vscode => map_drafts(value.get("servers"), inputs, context),
        Format::Zed => map_drafts(value.get("context_servers"), None, context),
        Format::Servers | Format::Codex => map_drafts(value.get("mcpServers"), None, context),
        Format::ClaudeCode => {
            let mut drafts = map_drafts(value.get("mcpServers"), None, context);
            let project = value
                .get("projects")
                .and_then(|projects| projects.get(cwd.to_string_lossy().as_ref()))
                .and_then(|project| project.get("mcpServers"));
            drafts.extend(map_drafts(project, None, context));
            drafts
        }
    }
}

/// Reads the files of the other programs. It reads the disk and `PATH`, so call it off the
/// async threads.
pub fn found_servers(
    cwd: &Path,
    home: &Path,
    which: Which<'_>,
    shell: &dyn ShellReader,
) -> Vec<FoundApp> {
    let env = |name: &str| std::env::var(name).ok();
    let mut apps: IndexMap<McpHostApp, (PathBuf, IndexMap<String, McpDraft>)> = IndexMap::new();
    for source in sources(cwd, home) {
        let Some(text) = read_small(&source.path) else {
            continue;
        };
        let mut context = DraftContext::new(which, shell);
        context.skip_disabled = true;
        // The program that owns a home file already gives these variables to the same server.
        if !source.project {
            context.env = Some(&env);
        }
        let drafts = read_drafts(source.format, &text, cwd, &mut context);
        if drafts.is_empty() {
            continue;
        }
        let (_, servers) = apps
            .entry(source.app)
            .or_insert_with(|| (source.path, IndexMap::new()));
        for draft in drafts {
            servers.entry(draft.id.clone()).or_insert(draft);
        }
    }
    let found = apps.into_iter();
    found
        .map(|(app, (path, servers))| FoundApp {
            app,
            path,
            servers: servers.into_values().collect(),
        })
        .collect()
}
