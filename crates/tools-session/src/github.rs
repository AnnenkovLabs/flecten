//! `github`: the pull requests of the project.

use std::sync::Arc;
use std::time::Duration;

use fl_base::redact::redact;
use fl_base::{Abort, BoxFuture, Result};
use fl_events::ToolResult;
use fl_events::tool::{Provenance, UntrustedSource};
use fl_ports::{
    ArgumentIssue, PullCreate, PullLineComment, PullListOptions, PullListState, PullOpenState,
    PullReads, PullRequests, PullReview, PullUpdate, PullVerdict, Tool, ToolContext, ToolSource,
    ToolSpec, with_spec,
};
use fl_proto::Validate;
use fl_proto_services::git::{PullAct, PullDetail};
use serde_json::{Value, json};

use crate::github_text::{detail, summary};
use crate::input::{issue, strip_unknown};
use crate::util::{self, fail};

const DEADLINE: Duration = Duration::from_secs(120);
const DIFF_DEADLINE: Duration = Duration::from_secs(30);
const LOG_LINES: usize = 200;

pub fn github_tool(pulls: Arc<dyn PullRequests>, reads: Arc<dyn PullReads>) -> Arc<dyn Tool> {
    let spec = util::spec(&fl_base::schema!("tools/github.json"));
    Arc::new(GitHub { spec, pulls, reads })
}

/// The same tool without `watch`, or `None` for any other tool.
pub fn github_for_subagent(tool: &Arc<dyn Tool>) -> Option<Arc<dyn Tool>> {
    let spec = tool.spec();
    let full = util::spec(&fl_base::schema!("tools/github.json"));
    if spec.name != full.name
        || spec.source != ToolSource::Builtin
        || spec.parameters != full.parameters
    {
        return None;
    }
    let mut own = util::spec(&fl_base::schema!("tools/github.subagent.json"));
    own.mutating = spec.mutating;
    Some(with_spec(Arc::clone(tool), own))
}

struct GitHub {
    spec: ToolSpec,
    pulls: Arc<dyn PullRequests>,
    reads: Arc<dyn PullReads>,
}

fn answer(output: &str, url: &str) -> ToolResult {
    ToolResult {
        provenance: Some(Provenance {
            source: UntrustedSource::Web,
            reference: Some(redact(url).into_owned()),
        }),
        ..ToolResult::ok(redact(output).into_owned())
    }
}

fn missing(args: &Value, operation: &str) -> Vec<&'static str> {
    let required: &[&str] = match operation {
        "create" => &["title", "body"],
        "comment" => &["body"],
        "reply" => &["threadId", "body"],
        "review" => &["verdict"],
        "merge" => &["number", "method", "headSha"],
        _ => &[],
    };
    required
        .iter()
        .copied()
        .filter(|field| match args.get(*field) {
            None => true,
            Some(Value::String(text)) if *field == "body" => {
                operation != "create" && fl_base::strings::trim(text).is_empty()
            }
            Some(value) => value == "",
        })
        .collect()
}

fn text(args: &Value, key: &str) -> Option<String> {
    util::text(args, key).map(str::to_owned)
}

fn list_of(args: &Value, key: &str) -> Option<Vec<String>> {
    let items = args.get(key)?.as_array()?;
    Some(
        items
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect(),
    )
}

/// The operation of the pull request card that the arguments ask for.
fn act_of(args: &Value, operation: &str, number: u64, session: &str) -> Result<PullAct> {
    let mut input = args.clone();
    input["operation"] = operation.into();
    input["number"] = number.into();
    let mut act: PullAct = fl_base::json::read(input)?;
    act.session_id = Some(session.to_owned());
    act.validate("")?;
    Ok(act)
}

struct Call {
    args: Value,
    context: ToolContext,
    session: String,
    signal: Abort,
    pulls: Arc<dyn PullRequests>,
    reads: Arc<dyn PullReads>,
}

async fn run(call: Call) -> Result<ToolResult> {
    let Call {
        args,
        context,
        session,
        signal,
        pulls,
        reads,
    } = call;
    let operation = util::text(&args, "operation")
        .unwrap_or_default()
        .to_owned();
    let operation = operation.as_str();
    let cwd = Arc::clone(&context.cwd);
    let absent = missing(&args, operation);
    if !absent.is_empty() {
        return Ok(fail(format!("{operation} needs {}.", absent.join(", "))));
    }
    if operation == "create" {
        let late: Vec<&str> = ["labels", "reviewers"]
            .into_iter()
            .filter(|field| list_of(&args, field).is_some_and(|items| !items.is_empty()))
            .collect();
        if !late.is_empty() {
            return Ok(fail(format!(
                "create does not set {}. Create without them, then set them with update.",
                late.join(", ")
            )));
        }
    }
    if context.permission_actor.is_some() && matches!(operation, "watch" | "unwatch") {
        return Ok(fail(format!("{operation} is available in the chat.")));
    }
    if operation == "create" {
        let input = PullCreate {
            title: text(&args, "title").unwrap_or_default(),
            body: text(&args, "body").unwrap_or_default(),
            base: text(&args, "base"),
            draft: util::flag(&args, "draft") == Some(true),
        };
        let created = pulls.create(&cwd, &session, input, signal).await?;
        let output = format!("{}\n\nOpened: {}", summary(&created.pull), created.opened);
        return Ok(answer(&output, &created.pull.url));
    }
    if operation == "list" {
        let state = util::text(&args, "state")
            .and_then(|state| {
                PullListState::ALL
                    .iter()
                    .copied()
                    .find(|known| known.as_str() == state)
            })
            .unwrap_or(PullListState::Open);
        let options = PullListOptions {
            state,
            involvement: None,
            query: text(&args, "query"),
            limit: 30,
        };
        let (repo, found) = pulls.list(&cwd, options, signal).await?;
        let mut parts = vec![format!("# Pull requests ({})", found.len())];
        parts.extend(found.iter().map(summary));
        let url = format!("https://{}/{}/pulls", repo.host, repo.repo);
        return Ok(answer(&parts.join("\n\n"), &url));
    }
    let (repo, number) = pulls
        .target(&cwd, util::int(&args, "number"), signal.clone())
        .await?;
    let shown = |detail: &PullDetail| answer(&summary(&detail.pull), &detail.pull.url);
    Ok(match operation {
        "view" => {
            let value = reads.view(&repo, number, signal).await?;
            answer(&detail(&value), &value.pull.url)
        }
        "diff" => {
            let signal = signal.with_timeout(DIFF_DEADLINE);
            let diff = reads.diff(&repo, number, signal).await?;
            let cut = if diff.truncated {
                "\n\nDiff truncated."
            } else {
                ""
            };
            let url = format!("https://{}/{}/pull/{number}", repo.host, repo.repo);
            answer(&format!("# Pull request diff\n\n{}{cut}", diff.text), &url)
        }
        "logs" => {
            let check = util::text(&args, "check");
            let logs = reads
                .failed_logs(&repo, number, check, LOG_LINES, signal)
                .await?;
            answer(
                &format!("# Failed check logs\n\n{}", logs.output),
                &logs.url,
            )
        }
        "update" => {
            let state = match util::text(&args, "state") {
                Some("open") => Some(PullOpenState::Open),
                Some("closed") => Some(PullOpenState::Closed),
                Some(_) => return Ok(fail("update needs state open or closed.")),
                None => None,
            };
            let update = PullUpdate {
                title: text(&args, "title"),
                body: text(&args, "body"),
                base: text(&args, "base"),
                draft: util::flag(&args, "draft"),
                state,
                labels: list_of(&args, "labels"),
                reviewers: list_of(&args, "reviewers"),
            };
            shown(
                &pulls
                    .update(&repo, number, update, &session, signal)
                    .await?,
            )
        }
        "review" => {
            let verdict = match util::text(&args, "verdict") {
                Some("approve") => PullVerdict::Approve,
                Some("request_changes") => PullVerdict::RequestChanges,
                _ => PullVerdict::Comment,
            };
            let comments: Vec<PullLineComment> = match args.get("comments") {
                Some(comments) => fl_base::json::from_value(comments.clone())?,
                None => Vec::new(),
            };
            let review = PullReview {
                verdict,
                body: text(&args, "body"),
                comments,
            };
            shown(&pulls.review(&repo, number, review, signal).await?)
        }
        "watch" | "unwatch" => {
            let watching = operation == "watch";
            let links = pulls
                .set_watch(&session, &repo, number, watching, signal)
                .await?;
            let link = links.get(&session).into_iter().flatten().find(|entry| {
                entry.pull.number == number && entry.pull.repo.eq_ignore_ascii_case(&repo.repo)
            });
            match link {
                Some(link) => answer(
                    &format!("{}\n\nWatching: {}", summary(&link.pull), link.watching),
                    &link.pull.url,
                ),
                None => fail("The chat has no pull request link."),
            }
        }
        _ => {
            let act = act_of(&args, operation, number, &session)?;
            let mut value = pulls
                .act(&repo, act, Some(&session), signal.clone())
                .await?;
            if operation == "reply" && util::flag(&args, "resolved").is_some() {
                let act = act_of(&args, "resolve", number, &session)?;
                value = pulls.act(&repo, act, Some(&session), signal).await?;
            }
            shown(&value)
        }
    })
}

impl Tool for GitHub {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    /// A merge is named in full, so nobody is asked to confirm a merge of an unnamed one.
    fn refine(&self, mut args: Value) -> std::result::Result<Value, Vec<ArgumentIssue>> {
        strip_unknown(&Value::Object((*self.spec.parameters).clone()), &mut args);
        if util::text(&args, "operation") == Some("merge") {
            let absent: Vec<&str> = ["number", "method", "headSha"]
                .into_iter()
                .filter(|field| args.get(*field).is_none_or(|value| *value == json!("")))
                .collect();
            if !absent.is_empty() {
                let message = format!("merge needs {}.", absent.join(", "));
                return Err(vec![issue(Vec::new(), message)]);
            }
        }
        Ok(args)
    }

    fn timeout(&self, _args: &Value, _context: &ToolContext) -> Option<Duration> {
        Some(DEADLINE)
    }

    fn execute(&self, args: Value, context: ToolContext) -> BoxFuture<'static, Result<ToolResult>> {
        let call = Call {
            session: context.owner_session().to_owned(),
            signal: context.signal.with_timeout(DEADLINE),
            args,
            context,
            pulls: Arc::clone(&self.pulls),
            reads: Arc::clone(&self.reads),
        };
        Box::pin(run(call))
    }
}
