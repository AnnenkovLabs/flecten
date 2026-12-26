//! One function per command of the window that reads servers.

use std::path::{Path, PathBuf};

use fl_base::paths::{home_dir, project_paths};
use fl_base::{Error, Result, task};
use fl_config::{McpServerConfig, parse_mcp_server_config};
use fl_mcp::mcp_target;
use fl_proto::mcp::{
    McpCatalog, McpDraft, McpDraftServer, McpFound, McpFoundServer, McpKind, McpServerDetail,
};
use serde_json::{Value, json};

use crate::edit::server_detail;
use crate::runtime::ExtensionRuntime;
use crate::setup::{
    DraftContext, detect_mcp, found_servers, installed, mcp_catalog, open_bundle, same_server,
};

/// Where MCP bundles and saved widget pages live.
pub fn mcp_data_folder(cwd: &Path) -> PathBuf {
    let profile = fl_base::env::product("PROFILE");
    let profile = profile
        .as_deref()
        .map(str::trim)
        .filter(|path| !path.is_empty());
    profile.map_or_else(|| project_paths(cwd).flecten, PathBuf::from)
}

/// The address or command of a draft, without what a saved server would hide. A draft with a
/// placeholder address may not parse; then it shows without its query.
fn draft_target(draft: &McpDraft) -> String {
    let (raw, server) = match &draft.server {
        McpDraftServer::Remote { url, headers } => {
            let bare = url.split(['?', '#']).next().unwrap_or_default();
            (
                bare.to_owned(),
                url::Url::parse(url)
                    .ok()
                    .map(|_| json!({ "url": url, "headers": headers })),
            )
        }
        McpDraftServer::Local {
            command, args, env, ..
        } => {
            let words: Vec<&str> = std::iter::once(command)
                .chain(args)
                .map(String::as_str)
                .collect();
            (
                words.join(" "),
                Some(json!({ "command": command, "args": args, "env": env })),
            )
        }
    };
    server
        .and_then(|server| parse_mcp_server_config(server).ok())
        .map_or(raw, |server| mcp_target(&server))
}

/// The MCP commands of a workspace.
pub struct McpService {
    pub(crate) runtime: ExtensionRuntime,
}

impl McpService {
    pub fn new(runtime: ExtensionRuntime) -> Self {
        Self { runtime }
    }

    pub(crate) fn saved(&self, id: &str) -> Result<McpServerConfig> {
        let server = self.runtime.config().mcp.servers.get(id).cloned();
        server.ok_or_else(|| Error::invalid(format!("Unknown MCP server \"{id}\"")))
    }

    /// The id of the saved server this draft already is.
    pub(crate) fn added_as(&self, draft: &McpDraft) -> Option<String> {
        let config = self.runtime.config();
        let found = config
            .mcp
            .servers
            .iter()
            .find(|(_, server)| same_server(draft, server));
        found.map(|(id, _)| id.clone())
    }

    fn mark(&self, mut draft: McpDraft) -> McpDraft {
        draft.added = self.added_as(&draft).or(draft.added);
        draft
    }

    pub async fn status(&self) -> Result<Value> {
        self.runtime.sign_ins().await;
        self.runtime.status()
    }

    pub async fn search(&self, query: &str) -> McpCatalog {
        let mut catalog = mcp_catalog(query).await;
        catalog.entries = catalog
            .entries
            .into_iter()
            .map(|draft| self.mark(draft))
            .collect();
        catalog
    }

    /// Drafts of pasted text.
    pub fn detect_text(&self, text: &str) -> Vec<McpDraft> {
        let shell = self.runtime.shell();
        let mut context = DraftContext::new(&installed, shell.as_ref());
        detect_mcp(text, &mut context)
            .into_iter()
            .map(|draft| self.mark(draft))
            .collect()
    }

    /// The draft of an extension file.
    pub async fn detect_file(&self, path: &str) -> Result<Vec<McpDraft>> {
        let path = Path::new(path);
        let extension = path
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase);
        if !path.is_absolute() || !matches!(extension.as_deref(), Some("mcpb" | "dxt")) {
            return Err(Error::invalid("Choose an .mcpb or .dxt file."));
        }
        let target = mcp_data_folder(self.runtime.cwd()).join("mcp-bundles");
        Ok(vec![self.mark(open_bundle(path, &target).await?)])
    }

    pub(crate) async fn scan(&self) -> Result<Vec<crate::setup::FoundApp>> {
        let (cwd, shell) = (self.runtime.cwd().to_owned(), self.runtime.shell());
        let work =
            Box::new(move || Ok(found_servers(&cwd, &home_dir(), &installed, shell.as_ref())));
        task::blocking("mcp-found", work).await
    }

    pub async fn found(&self) -> Result<Vec<McpFound>> {
        let apps = self.scan().await?.into_iter();
        Ok(apps
            .map(|found| McpFound {
                app: found.app,
                servers: found
                    .servers
                    .iter()
                    .map(|draft| McpFoundServer {
                        id: draft.id.clone(),
                        kind: match draft.server {
                            McpDraftServer::Remote { .. } => McpKind::Remote,
                            McpDraftServer::Local { .. } => McpKind::Local,
                        },
                        target: draft_target(draft),
                        added: self.added_as(draft).is_some(),
                    })
                    .collect(),
            })
            .collect())
    }

    pub fn detail(&self, id: &str) -> Result<McpServerDetail> {
        Ok(server_detail(id, &self.saved(id)?))
    }
}
