//! Around every browser tool: one call at a time per chat, on hold while the person has control,
//! shown to the person as a step, and cleaned of passwords before the model reads it.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use fl_base::time::now_ms;
use fl_base::{Abort, BoxFuture, Error, Result, utf16};
use fl_browser_vault::{Written, host_of_url, mask_written, password_forms};
use fl_events::ToolResult;
use fl_ports::OnDrop;
use serde_json::{Value, json};

use crate::calls::Alive;
use crate::open::read;
use crate::reply::decode_base64;
use crate::report::{Drawn, Held, Report, lines, report, timed_out, with_drawing};
use crate::service::{BrowserService, CallOptions};

/// What a tool's deadline has to allow on top of its own work: the longest wait for the person.
pub const HOLD_ALLOWANCE: Duration = Duration::from_secs(30 * 60 + 60);

/// Adds a picture to a result, as the chat's model can take it.
pub type ShowPicture =
    Arc<dyn Fn(ToolResult, Vec<u8>) -> BoxFuture<'static, Result<ToolResult>> + Send + Sync>;
/// The tool itself. Its signal also stops when nobody waits for the call any more.
pub type Work = Box<dyn FnOnce(Abort) -> BoxFuture<'static, Result<ToolResult>> + Send>;

pub struct GuardedCall {
    pub session_id: String,
    pub tool: String,
    pub args: Value,
    pub signal: Abort,
    /// Shows that a call on hold is not stuck.
    pub alive: Alive,
    /// Where the call may write full values, and the file it was asked to write.
    pub folder: PathBuf,
    pub save_to: Option<PathBuf>,
    pub show: ShowPicture,
}

/// Tools that only look or end still run after a hold. Others are not run.
const LOOKS: [&str; 11] = [
    "browser_open",
    "browser_close",
    "browser_look",
    "browser_read",
    "browser_shot",
    "browser_console",
    "browser_network",
    "browser_styles",
    "browser_audit",
    "browser_memory",
    "browser_history",
];
/// These show the page themselves, so a hold before them needs no list of changes.
const SHOWS_PAGE: [&str; 3] = ["browser_open", "browser_look", "browser_read"];

impl GuardedCall {
    fn only_looks(&self) -> bool {
        let listed = self
            .args
            .get("operation")
            .is_some_and(|name| name == "list");
        LOOKS.contains(&self.tool.as_str()) || (self.tool == "browser_tabs" && listed)
    }
}

impl BrowserService {
    /// Runs a browser tool: in turn, on hold while the person has control, without passwords.
    pub fn guarded(
        self: &Arc<Self>,
        mut call: GuardedCall,
        work: Work,
    ) -> BoxFuture<'static, Result<ToolResult>> {
        let signal = call.signal.child();
        call.signal = signal.clone();
        let (this, session_id) = (Arc::clone(self), call.session_id.clone());
        let run = Box::pin(async move { this.run_guarded(&call, work).await });
        let run = self.tools.run(&session_id, "browser tool", run, &signal);
        let left = OnDrop::new(Box::new(move || signal.cancel()));
        Box::pin(async move {
            let result = run.await;
            drop(left);
            result
        })
    }

    async fn run_guarded(&self, call: &GuardedCall, work: Work) -> Result<ToolResult> {
        let before = self.hold(call).await?;
        if before.as_ref().is_some_and(|held| held.timed_out) {
            return Ok(timed_out());
        }
        let total = call.args.get("steps").and_then(Value::as_array);
        let total = total.map_or(0, Vec::len) as u64;
        if let Some(held) = before.as_ref().filter(|_| !call.only_looks()) {
            let report = self.report(call, held, true).await?;
            let lost = if total > 0 {
                format!(" None of your {total} steps ran.")
            } else {
                String::new()
            };
            let result = ToolResult {
                notice: Some(format!(
                    "{} Your call was not run.{lost} Go on from the page as it is now.",
                    report.note
                )),
                provenance: Some(report.provenance),
                ..ToolResult::ok(report.page)
            };
            return self.finish(call, result).await;
        }
        let mut result = self.work(call, work).await?;
        let data = result.data.as_ref();
        if let Some(taken) = data.and_then(|data| data.get("taken")?.as_u64()) {
            result = self.after_taken(call, result, taken, total).await?;
        } else if let Some(held) = &before {
            let changes = !SHOWS_PAGE.contains(&call.tool.as_str());
            let report = self.report(call, held, changes).await?;
            result.output = lines(&[&report.page, &result.output], "\n\n");
            let notice = result.notice.take().unwrap_or_default();
            result.notice = Some(lines(&[&report.note, &notice], "\n"));
            result.provenance = result.provenance.or(Some(report.provenance));
        }
        self.finish(call, result).await
    }

    /// Cleaned, then with the picture of the drawing that ended a hold.
    async fn finish(&self, call: &GuardedCall, result: ToolResult) -> Result<ToolResult> {
        let params = json!({ "sessionId": call.session_id });
        let drawn = self.guard_ask(call, "browser.drawing", params).await?;
        let Some(drawn) = read::<Option<Drawn>>(drawn)? else {
            return self.clean(call, result).await;
        };
        let shown = self.clean(call, with_drawing(result, &drawn)).await?;
        (call.show)(shown, decode_base64(&drawn.drawing.picture)?).await
    }

    async fn work(&self, call: &GuardedCall, work: Work) -> Result<ToolResult> {
        let since = now_ms();
        self.step(call, false);
        let result = work(call.signal.clone()).await;
        self.step(call, true);
        // Also when the call failed: whatever it wrote is cleaned.
        let forms = password_forms(&self.secrets_of(&call.session_id));
        let written = Written {
            file: call.save_to.clone(),
            folder: call.folder.clone(),
            since,
        };
        mask_written(forms, written).await?;
        result
    }

    /// `browser_act` stopped because the person took control: wait, then say what happened.
    async fn after_taken(
        &self,
        call: &GuardedCall,
        result: ToolResult,
        done: u64,
        total: u64,
    ) -> Result<ToolResult> {
        let held = self.hold(call).await?;
        if held.as_ref().is_some_and(|held| held.timed_out) {
            return Ok(ToolResult {
                notice: result.notice.filter(|notice| !notice.is_empty()),
                ..timed_out()
            });
        }
        // Control may be back already, before this looked.
        let held = held.unwrap_or_else(|| Held {
            since: now_ms(),
            from: String::new(),
            timed_out: false,
        });
        let report = self.report(call, &held, true).await?;
        let rest = if done + 1 == total {
            format!("step {total} was")
        } else {
            format!("steps {} to {total} were", done + 1)
        };
        let stopped = format!(
            "{} Your call stopped after step {done} of {total}; {rest} not done.",
            report.note
        );
        let notice = result.notice.unwrap_or_default();
        Ok(ToolResult {
            notice: Some(lines(&[&notice, &stopped], "\n")),
            provenance: Some(report.provenance),
            data: result.data,
            ..ToolResult::ok(report.page)
        })
    }

    /// Nothing when the chat has no browser.
    async fn guard_ask(&self, call: &GuardedCall, method: &str, params: Value) -> Result<Value> {
        let Some(chat) = self.chat(&call.session_id) else {
            return Ok(Value::Null);
        };
        // One whose helper is gone holds nobody, and the tool itself says that it stopped.
        if chat.peer.get().is_none_or(|peer| peer.ended.is_aborted()) {
            return Ok(Value::Null);
        }
        let options = CallOptions {
            alive: Some(Arc::clone(&call.alive)),
            ..CallOptions::default()
        };
        self.ask_with(&chat, method, params, &call.signal, options)
            .await
    }

    /// Waits while the person has control; says since when if it had to.
    async fn hold(&self, call: &GuardedCall) -> Result<Option<Held>> {
        let params = json!({ "sessionId": call.session_id });
        read(self.guard_ask(call, "browser.hold", params).await?)
    }

    async fn report(&self, call: &GuardedCall, held: &Held, changes: bool) -> Result<Report> {
        let params = json!({
            "sessionId": call.session_id, "from": held.from, "changes": changes,
        });
        let page = self.guard_ask(call, "browser.report", params).await?;
        Ok(report(held, read(page)?))
    }

    /// What the person sees the agent doing; `browser_act` then names each of its steps.
    fn step(&self, call: &GuardedCall, over: bool) {
        let step = (!over).then(|| {
            let name = call.tool.strip_prefix("browser_").unwrap_or(&call.tool);
            let mut step = json!({ "do": name });
            if let Some(url) = call.args.get("url").and_then(Value::as_str) {
                step["subject"] = json!(utf16::head(url, 200));
            }
            step
        });
        let params = json!({ "sessionId": call.session_id, "step": step });
        self.helper.notify("browser.step", params);
    }

    /// The person's values become placeholders before the model reads the page.
    async fn clean(&self, call: &GuardedCall, mut result: ToolResult) -> Result<ToolResult> {
        let url = self.view(&call.session_id).and_then(|view| view.url);
        let host = url.as_deref().and_then(host_of_url);
        let (mut data, attachments) = (result.data.take(), result.attachments.take());
        // Names of loaded tools stay as they are; only the page text in them is cleaned.
        if let Some(note) = data.as_mut().and_then(|data| data.get_mut("note"))
            && note.is_string()
        {
            *note = self.privacy.hide(note.take(), host.as_deref()).await?;
        }
        let said = serde_json::to_value(result);
        let said = said.map_err(|error| Error::internal(error.to_string()))?;
        let said = self.privacy.hide(said, host.as_deref()).await?;
        let mut result: ToolResult = read(said)?;
        (result.data, result.attachments) = (data, attachments);
        Ok(result)
    }
}
