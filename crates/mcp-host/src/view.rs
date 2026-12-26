//! What the window shows of servers, skills and their texts.

use fl_base::json::JsonObject;
use fl_base::{Error, Result};
use fl_mcp::{McpViewInput, mcp_server_views};
use fl_skills::{MAX_SKILL_RESOURCES, list_skill_resources_for, read_skill_resource};
use serde_json::{Value, json};

use crate::extensions::session_servers;
use crate::runtime::ExtensionRuntime;

const LOG_LINES: usize = 100;

impl ExtensionRuntime {
    /// Servers, logs, catalogs, open questions and sign-ins.
    pub fn status(&self) -> Result<Value> {
        let app = self.app()?;
        let config = self.config();
        let mcp = self.live();
        let modules = self.modules();
        let servers = mcp_server_views(McpViewInput {
            servers: &session_servers(&config),
            runtime: mcp.as_ref(),
            modules: &modules,
            rules: &config.permissions.rules,
            free: &|tool| app.runs_unasked(tool),
            authorization: &|id| self.authorization(id).map(|client| client.sign_in()),
        });
        let catalogs: Vec<Value> = mcp
            .iter()
            .flat_map(|mcp| mcp.catalogs())
            .map(|c| json!({ "server": c.server, "resources": c.resources, "prompts": c.prompts }))
            .collect();
        let authorizations: Vec<_> = self
            .authorization_clients()
            .iter()
            .filter_map(|client| client.status())
            .collect();
        Ok(json!({
            "servers": servers,
            "logs": mcp.map(|mcp| mcp.logs(LOG_LINES)).unwrap_or_default(),
            "catalogs": catalogs,
            "elicitation": self.elicitation().pending(),
            "authorizations": authorizations,
        }))
    }

    /// Reads a resource for a message to the model.
    pub async fn resource(&self, server: &str, uri: &str) -> Result<Value> {
        let mcp = self
            .live()
            .ok_or_else(|| Error::invalid("Trust this project folder first."))?;
        Ok(serde_json::to_value(
            mcp.attach_resource(server, uri).await?,
        )?)
    }

    /// Fills a prompt for a message to the model.
    pub async fn prompt(&self, server: &str, name: &str, arguments: JsonObject) -> Result<Value> {
        let mcp = self
            .live()
            .ok_or_else(|| Error::invalid("Trust this project folder first."))?;
        Ok(serde_json::to_value(
            mcp.invoke_prompt(server, name, arguments).await?,
        )?)
    }

    pub async fn skill_resource(&self, name: &str, path: &str) -> Result<Value> {
        let discovery = self.app()?.extensions().skills;
        let skill = discovery.skills.iter().find(|skill| skill.name == name);
        let skill = skill.ok_or_else(|| Error::invalid("Skill not found."))?;
        let found = read_skill_resource(skill, path).await?;
        Ok(
            json!({ "name": found.name, "path": found.path, "text": found.text, "truncated": found.truncated }),
        )
    }

    /// The skills with the files they bring.
    pub fn skills(&self) -> Result<Value> {
        let discovery = self.app()?.extensions().skills;
        let skills = discovery.skills.iter().map(|skill| {
            let mut value = serde_json::to_value(skill)?;
            value["resources"] = json!(list_skill_resources_for(skill, MAX_SKILL_RESOURCES));
            Ok(value)
        });
        Ok(Value::Array(skills.collect::<Result<_>>()?))
    }
}
