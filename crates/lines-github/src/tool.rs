//! The `github` tool of a line.

use std::sync::Arc;
use std::time::Duration;

use fl_base::{BoxFuture, Error, Result, codes, schema};
use fl_events::ToolResult;
use fl_events::tool::{Provenance, UntrustedSource};
use fl_lines::{Line, require_fields};
use fl_ports::{Tool, ToolContext, ToolSpec};
use serde_json::Value;

use crate::args::{Args, Operation, need};
use crate::hub::Hub;
use crate::lock;
use crate::permissions::explain;

pub(crate) struct GitHubTool {
    hub: Arc<Hub>,
    line_id: String,
    read_only: bool,
    spec: ToolSpec,
}

impl GitHubTool {
    pub fn new(hub: Arc<Hub>, line_id: String, read_only: bool) -> Self {
        let text = match read_only {
            true => schema!("tools/github.lines-scout.json"),
            false => schema!("tools/github.lines.json"),
        };
        // The file is embedded and covered by a test.
        let spec = ToolSpec::parse(&text)
            .unwrap_or_else(|_| ToolSpec::new("github", "", Default::default()));
        Self {
            hub,
            line_id,
            read_only,
            spec,
        }
    }
}

impl Tool for GitHubTool {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    fn timeout(&self, _: &Value, _: &ToolContext) -> Option<Duration> {
        Some(Duration::from_secs(300))
    }

    fn provenance(&self, _: &Value) -> Option<Provenance> {
        Some(Provenance {
            source: UntrustedSource::Web,
            reference: Some("GitHub".to_owned()),
        })
    }

    fn execute(&self, raw: Value, ctx: ToolContext) -> BoxFuture<'static, Result<ToolResult>> {
        let (hub, line_id, read_only) = (self.hub.clone(), self.line_id.clone(), self.read_only);
        Box::pin(async move {
            let args: Args = fl_base::json::read(raw.clone())?;
            let repo = args.repo.clone().unwrap_or_default();
            let line = hub.home()?.find(&line_id)?;
            let turn = Turn {
                hub: &hub,
                line: &line,
                ctx: &ctx,
            };
            match turn.run(&args, &raw, read_only).await {
                Ok(output) => Ok(ToolResult::ok(output)),
                Err(error) => {
                    let mut error = explain(&hub, &repo, error);
                    // The codes of the client are for the poll. The result of a call carries none.
                    error.code = codes::INTERNAL;
                    Err(error)
                }
            }
        })
    }
}

pub(crate) struct Turn<'a> {
    pub hub: &'a Arc<Hub>,
    pub line: &'a Arc<Line>,
    pub ctx: &'a ToolContext,
}

impl Turn<'_> {
    pub(crate) fn background(&self) -> Option<bool> {
        lock(&self.line.book)
            .current()
            .map(|entry| entry.background)
    }

    /// The turn started in Flecten, or traces back to the person's own GitHub account, label or
    /// setting.
    pub(crate) fn personal(&self, repo: &str, number: Option<i64>, labels: bool) -> bool {
        if self.background() == Some(false) {
            return true;
        }
        self.hub.origin_of(self.line).is_some_and(|origin| {
            origin.repo == repo
                && (origin.person || (labels && origin.triage && number == Some(origin.number)))
        })
    }

    pub(crate) fn may_answer(&self, repo: &str, number: Option<i64>) -> Result<()> {
        let allowed = self.hub.origin_of(self.line).is_some_and(|origin| {
            origin.repo == repo && number.is_none_or(|n| n == origin.number) && origin.reply
        });
        match self.background() == Some(false) || allowed {
            true => Ok(()),
            false => Err(Error::invalid("Ask the person first.")),
        }
    }

    /// Alerts name open holes. A turn that may post on GitHub without asking, and that the person
    /// did not start, never sees them.
    pub(crate) fn guard_alerts(&self) -> Result<()> {
        let open = self
            .hub
            .origin_of(self.line)
            .is_some_and(|origin| origin.reply && !origin.person);
        match self.background() != Some(false) && open {
            true => Err(Error::invalid(
                "Security alerts are not read in a turn someone else started. Ask the person.",
            )),
            false => Ok(()),
        }
    }

    pub(crate) async fn own(&self, repo: Option<&str>) -> Result<String> {
        let repo = need(repo, "repo")?;
        self.hub.owned_repo(self.line, repo).await?;
        Ok(repo.to_owned())
    }

    pub(crate) fn require(&self, a: &Args, raw: &Value) -> Result<()> {
        use Operation::{Check, Labels, OpenPr, Push};
        let op = a.operation;
        let mut fields: Vec<&[&str]> = Vec::new();
        if !matches!(op, Push | OpenPr) {
            fields.push(&["repo"]);
        }
        match op {
            Labels if a.labels.is_some() => fields.push(&["number"]),
            _ => fields.extend(op.needs()),
        }
        if op == Check && a.status.as_deref() == Some("completed") {
            fields.push(&["conclusion"]);
        }
        // A prepared merge knows its branch.
        let sandbox = a.sandbox_id.as_deref().unwrap_or_default();
        if op == Push && !self.hub.app.store.data().merges.contains_key(sandbox) {
            fields.push(&["branch"]);
        }
        let given = |name: &str| {
            raw.get(name)
                .is_some_and(|value| !value.is_null() && value != "")
        };
        let name = raw["operation"].as_str().unwrap_or_default();
        require_fields(name, &given, &fields)
    }

    pub(crate) async fn report(&self, repo: &str, a: &Args) -> Result<String> {
        let reference = a.reference.as_deref().filter(|r| !r.is_empty());
        match a.operation {
            Operation::Pulls => self.hub.open_pulls(repo, a.author.as_deref()).await,
            Operation::Workflow => self.hub.workflow(repo, reference, a.run).await,
            Operation::Alerts => {
                self.guard_alerts()?;
                self.hub.alerts(repo, a.kind).await
            }
            Operation::Release => self.hub.release(repo).await,
            Operation::Rules => self.hub.rules(repo, reference).await,
            Operation::Labels => self.hub.label_list(repo).await,
            Operation::Files => {
                let path = a.path.as_deref().unwrap_or_default();
                self.hub.files(repo, path, reference).await
            }
            _ => self.hub.read(repo, a, self.ctx.owner_session()).await,
        }
    }
}
