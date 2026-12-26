//! `plan_submit`: the written plan goes to the user, and their review comes back.

use std::sync::Arc;
use std::time::Duration;

use fl_base::strings::trim;
use fl_base::{Error, Result};
use fl_events::ToolResult;
use fl_ports::{Tool, ToolContext};
use fl_proto::plan::{
    PLAN_CHANGE, PLAN_START, PlanComment, PlanData, PlanDataKind, PlanDocument, PlanStart,
    PlanStatus,
};
use fl_proto::question::{
    QuestionItem, QuestionKind, QuestionOption, QuestionPrompt, QuestionStatus,
};
use serde::Deserialize;
use serde_json::json;

use super::changes::{changed_lines, plan_diff};
use super::document::{join_title, split_title};
use super::{files, planning};
use crate::app_tool::{fail, shown, tool as app_tool};
use crate::host::AgentHost;

/// The user may read the plan tomorrow.
const WAIT: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Deserialize)]
struct Submit {}

fn listed(comments: &[PlanComment]) -> String {
    let one = |comment: &PlanComment| {
        let section = if comment.section.is_empty() {
            "(start)"
        } else {
            &comment.section
        };
        let quote = if comment.quote.is_empty() {
            String::new()
        } else {
            format!(":\n  > {}", comment.quote.replace('\n', "\n  > "))
        };
        format!(
            "- Section \"{section}\"{quote}\n  {}",
            comment.comment.replace('\n', "\n  ")
        )
    };
    comments.iter().map(one).collect::<Vec<_>>().join("\n")
}

fn result(output: String, data: PlanData) -> Result<ToolResult> {
    let data = serde_json::to_value(data).map_err(|error| Error::internal(error.to_string()))?;
    shown(output, data)
}

fn after(notes: &str) -> String {
    if notes.is_empty() {
        String::new()
    } else {
        format!("\n\n{notes}")
    }
}

async fn submit(host: Arc<AgentHost>, _: Submit, context: ToolContext) -> Result<ToolResult> {
    let Some(questions) = context.questions.clone() else {
        return fail("Nobody can be asked from here. Put the plan in your reply instead.");
    };
    let chat = context.owner_session().to_owned();
    let path = files::draft_path(&chat);
    // Behind the writes of the same reply.
    let saved = {
        let _turn = tokio::select! {
            reason = context.signal.cancelled() => return Err(reason),
            turn = host.plan_writes.lock() => turn,
        };
        files::read(&context.cwd, &path).await?
    };
    let split = split_title(saved.as_deref().unwrap_or_default());
    let title = split.title.unwrap_or_else(|| "Plan".to_owned());
    let body = split.body;
    if body.is_empty() {
        return fail("There is no plan yet. Write it with plan_write, then submit it.");
    }
    planning(&host, &context, true, None).await?;
    let reviewed_path = files::reviewed_path(&chat);
    let reviewed = files::read(&context.cwd, &reviewed_path).await?;
    let changed = reviewed
        .filter(|text| !text.is_empty())
        .map(|text| changed_lines(&split_title(&text).body, &body));
    let option = |label: &str| QuestionOption {
        label: label.to_owned(),
        description: None,
    };
    let prompt = QuestionPrompt {
        id: format!("q_{}", fl_base::hash::uuid()),
        call_id: context.call_id.as_deref().map(str::to_owned),
        actor: context.permission_actor.as_deref().map(str::to_owned),
        background: None,
        questions: vec![QuestionItem {
            id: "plan".to_owned(),
            header: "Plan".to_owned(),
            question: title.clone(),
            options: vec![option(PLAN_START), option(PLAN_CHANGE)],
            multiple: None,
            allow_custom: None,
            kind: Some(QuestionKind::Plan),
            plan: Some(PlanDocument {
                title: title.clone(),
                text: body.clone(),
                path: path.clone(),
                changed: changed.clone(),
            }),
        }],
    };
    let answer = questions.ask(prompt, context.signal.clone()).await?;
    if answer.status == QuestionStatus::Aborted {
        return fail("The run stopped before the user decided. Plan mode is still on.");
    }

    let given = answer.answers.into_iter().next();
    let chose_start = given
        .as_ref()
        .is_some_and(|given| given.values.iter().any(|value| value == PLAN_START));
    let (custom, review) = given.map_or((None, None), |given| (given.custom_text, given.plan));
    let review = review.unwrap_or_default();
    let note = review
        .note
        .or(custom)
        .or(answer.note)
        .map(|note| trim(&note).to_owned())
        .filter(|note| !note.is_empty());
    let comments = review.comments.unwrap_or_default();
    let edited = review.text.map(|text| trim(&text).to_owned());
    let text = edited
        .filter(|text| !text.is_empty())
        .unwrap_or_else(|| body.clone());
    let user_edit = (text != body).then(|| plan_diff(&body, &text));
    if user_edit.is_some() {
        let markdown = join_title(Some(&title), &text);
        files::write(&context.cwd, &path, &markdown, &fl_base::Abort::new()).await?;
    }
    let mut notes = Vec::new();
    if let Some(edit) = &user_edit {
        notes.push(format!(
            "The user edited the plan. The file now holds their version; what they changed:\n\n{edit}"
        ));
    }
    if !comments.is_empty() {
        notes.push(format!("Their comments:\n\n{}", listed(&comments)));
    }
    if let Some(note) = &note {
        notes.push(format!("Their message:\n\n{note}"));
    }
    let notes = notes.join("\n\n");
    let data = PlanData {
        kind: PlanDataKind::Plan,
        status: PlanStatus::Dismissed,
        title: Some(title.clone()),
        text: Some(text.clone()),
        path: Some(path.clone()),
        // The marks count lines of the submitted text, so an edit drops them.
        changed: changed.filter(|_| user_edit.is_none()),
        feedback: note.clone(),
        comments: Some(comments.clone()).filter(|comments| !comments.is_empty()),
        chat_id: None,
    };

    if answer.status == QuestionStatus::Dismissed {
        return result(
            format!(
                "The user closed the plan without approving it. Plan mode is still on; wait for their direction.{}",
                after(&notes)
            ),
            data,
        );
    }

    let start = review.start.or_else(|| {
        (note.is_none() && comments.is_empty() && chose_start).then_some(PlanStart::Here)
    });
    let markdown = join_title(Some(&title), &text);
    let Some(start) = start else {
        files::write(&context.cwd, &reviewed_path, &markdown, &context.signal).await?;
        let asked = if notes.is_empty() {
            "They did not say what to change: ask them."
        } else {
            &notes
        };
        return result(
            format!(
                "The user wants the plan changed. Plan mode is still on: revise the sections this touches with plan_write, then call plan_submit.\n\n{asked}"
            ),
            PlanData {
                status: PlanStatus::Changes,
                ..data
            },
        );
    };

    let reviewed_file = context.cwd.join(&reviewed_path);
    if let Err(error) = tokio::fs::remove_file(&reviewed_file).await
        && error.kind() != std::io::ErrorKind::NotFound
    {
        return Err(Error::file("remove", &reviewed_file, error));
    }
    if start == PlanStart::Chat {
        planning(&host, &context, false, None).await?;
        return result(
            "The user started this work in a new chat, which has the full plan. Plan mode is over and the work is not yours to carry out here: say where it went in one line.".to_owned(),
            PlanData {
                status: PlanStatus::Moved,
                chat_id: review.chat_id.filter(|id| !id.is_empty()),
                ..data
            },
        );
    }
    let file = files::approved_path(&chat);
    files::write(&context.cwd, &file, &markdown, &context.signal).await?;
    planning(&host, &context, false, Some(&file)).await?;
    // Scheduled for the next model step, after this result is in the history.
    let mut uncompacted = String::new();
    if start == PlanStart::Clean {
        let focus = fl_base::prompt!("plan-compact-focus.md", trim);
        let args = json!({"sessionId": chat, "focus": focus});
        if let Err(error) = host.call("context.compact", args).await {
            uncompacted = format!(
                "\n\nThe discussion could not be compacted: {}",
                error.message
            );
        }
    }
    let approved = fl_base::prompt!("plan-approved.md", trim).replacen("{{path}}", &file, 1);
    result(
        format!("{approved}{}{uncompacted}\n\n{markdown}", after(&notes)),
        PlanData {
            status: PlanStatus::Approved,
            path: Some(file),
            ..data
        },
    )
}

pub(super) fn tool(host: &Arc<AgentHost>) -> Result<Arc<dyn Tool>> {
    Ok(
        app_tool(host, fl_base::schema!("tools/plan_submit.json"), submit)?
            .limit(WAIT)
            .shared(),
    )
}
