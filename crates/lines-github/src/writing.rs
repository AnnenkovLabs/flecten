//! What every change on GitHub shares.

use fl_base::{Error, Result};
use fl_events::approval::{PermissionAction, PermissionRisk};
use fl_lines::{Operation, ask_person};
use fl_ports::ToolContext;
use serde_json::Value;

use crate::http::Call;
use crate::hub::Hub;
use crate::permissions::explain;
use crate::schemas::Pull;

/// Asks the person before a change.
pub(crate) async fn ask(ctx: &ToolContext, what: &str, target: String) -> Result<()> {
    let operation = Operation {
        tool: "github",
        action: PermissionAction::Network,
        target,
        risks: vec![PermissionRisk {
            id: format!("github-{what}"),
            label: format!("GitHub: {what}"),
            detail: "This changes GitHub.".to_owned(),
        }],
    };
    ask_person(ctx.clone(), operation).await
}

pub(crate) struct Writing<'a> {
    pub hub: &'a Hub,
    pub repo: &'a str,
    pub ctx: &'a ToolContext,
    /// Whether the turn traces back to the person on `repo`, so routine work needs no card.
    pub personal: &'a (dyn Fn(Option<i64>) -> bool + Send + Sync),
}

impl Writing<'_> {
    pub async fn ask(&self, what: &str, target: String) -> Result<()> {
        ask(self.ctx, what, target).await
    }

    /// Asks unless the turn is the person's own.
    pub async fn unless(&self, what: &str, target: String, number: Option<i64>) -> Result<()> {
        match (self.personal)(number) {
            true => Ok(()),
            false => self.ask(what, target).await,
        }
    }

    /// Sends one change and leaves the answer unread: some endpoints answer with nothing.
    pub async fn send(&self, method: &str, path: &str, body: Option<Value>) -> Result<()> {
        let path = format!("/repos/{}{path}", self.repo);
        let call = Call {
            body,
            signal: Some(&self.ctx.signal),
            ..Call::default()
        };
        match self.hub.request(method, self.repo, &path, call).await {
            Ok(_) => Ok(()),
            Err(error) => Err(explain(self.hub, self.repo, error)),
        }
    }

    pub async fn pull(&self, number: i64) -> Result<Pull> {
        let path = format!("/repos/{}/pulls/{number}", self.repo);
        let pull = self.hub.get::<Pull>(self.repo, &path).await?;
        pull.ok_or_else(|| Error::invalid(format!("There is no pull request #{number}.")))
    }
}
