//! A plan from its first section to the answer of the person.

use std::path::Path;
use std::sync::{Arc, Mutex};

use fl_base::{Abort, BoxFuture, Result};
use fl_events::ToolResult;
use fl_ports::QuestionGate;
use fl_proto::plan::PlanDocument;
use fl_proto::question::{PendingQuestion, QuestionPrompt, QuestionResolution};
use serde_json::{Value, json};

use crate::harness::Harness;

const PLAN: &str = "## Context\n\nAdd a file.\n\n## Steps\n\n1. Write a.txt.\n2. Write b.txt.";

/// Answers the reviews of a plan one after the other.
struct Desk {
    answers: Mutex<Vec<Value>>,
    shown: Mutex<Vec<PlanDocument>>,
}

impl QuestionGate for Desk {
    fn ask(
        &self,
        prompt: QuestionPrompt,
        _: Abort,
    ) -> BoxFuture<'static, Result<QuestionResolution>> {
        let document = prompt.questions[0].plan.clone().expect("a plan");
        self.shown.lock().unwrap().push(document);
        let mut answer = self.answers.lock().unwrap().remove(0);
        answer["id"] = prompt.id.into();
        Box::pin(async move { Ok(serde_json::from_value(answer)?) })
    }
    fn ask_background(&self, _: QuestionPrompt) -> Option<PendingQuestion> {
        None
    }
}

struct Planner {
    harness: Harness,
    desk: Arc<Desk>,
}

impl Planner {
    fn new(answers: Vec<Value>) -> Self {
        let desk = Desk {
            answers: Mutex::new(answers),
            shown: Mutex::default(),
        };
        Self {
            harness: Harness::new(|_, _| json!({})),
            desk: Arc::new(desk),
        }
    }

    async fn call(&self, name: &str, args: Value) -> ToolResult {
        let mut context = self.harness.context("s_1");
        context.questions = Some(self.desk.clone());
        self.harness
            .run_in(context, name, args)
            .await
            .0
            .expect("a result")
    }

    async fn write(&self) {
        let args = json!({ "title": "Add a file", "text": PLAN });
        assert!(self.call("plan_write", args).await.ok);
    }

    fn file(&self, path: &str) -> String {
        let path = Path::new(&*self.harness.folder).join(path);
        std::fs::read_to_string(path).expect("a plan")
    }
}

fn reviewed(value: &str, plan: Value) -> Value {
    json!({ "status": "answered", "answers": [{ "id": "plan", "values": [value], "plan": plan }] })
}

#[tokio::test]
async fn nothing_is_submitted_before_a_plan_is_written_and_sections_build_the_file() {
    let planner = Planner::new(Vec::new());
    let early = planner.call("plan_submit", json!({})).await;
    assert!(
        early
            .error
            .is_some_and(|error| error.contains("There is no plan yet"))
    );
    assert!(planner.desk.shown.lock().unwrap().is_empty());
    planner.write().await;
    let section = json!({ "section": "Steps", "text": "1. Write c.txt." });
    assert!(planner.call("plan_write", section).await.ok);
    let saved = "# Add a file\n\n## Context\n\nAdd a file.\n\n## Steps\n\n1. Write c.txt.\n";
    assert_eq!(planner.file(".flecten/plans/s_1.md"), saved);
}

#[tokio::test]
async fn comments_reach_the_agent_and_the_edit_of_the_person_is_what_is_approved() {
    let edited =
        "## Context\n\nAdd a file.\n\n## Steps\n\n1. Write a.txt only.\n2. Edited by hand.";
    let planner = Planner::new(vec![
        reviewed(
            "Change the plan",
            json!({ "note": "Keep it small.", "comments": [
                { "quote": "Write b.txt.", "section": "Steps", "comment": "Not needed." },
            ] }),
        ),
        reviewed("Start work", json!({ "start": "here", "text": edited })),
    ]);
    planner.write().await;
    let changes = planner.call("plan_submit", json!({})).await;
    for heard in [
        "Section \"Steps\"",
        "> Write b.txt.",
        "Not needed.",
        "Keep it small.",
    ] {
        assert!(changes.output.contains(heard), "{}", changes.output);
    }
    assert_eq!(changes.data.expect("data")["status"], "changes");
    let section = json!({ "section": "Steps", "text": "1. Write a.txt only." });
    planner.call("plan_write", section).await;
    let approved = planner.call("plan_submit", json!({})).await;
    {
        let shown = planner.desk.shown.lock().unwrap();
        assert_eq!((shown[0].text.as_str(), &shown[0].changed), (PLAN, &None));
        // The last lines differ from the version that was commented on.
        assert!(
            shown[1]
                .changed
                .as_ref()
                .is_some_and(|lines| !lines.is_empty())
        );
    }
    assert!(
        approved.output.contains("+2. Edited by hand."),
        "{}",
        approved.output
    );
    let data = approved.data.expect("data");
    assert_eq!(data["status"], "approved");
    let path = data["path"].as_str().expect("a file");
    assert!(planner.file(path).contains("2. Edited by hand."));
    let modes = planner.harness.sent("plan.set");
    let last = modes.last().expect("a mode");
    assert_eq!(
        (&last["active"], &last["approved"]),
        (&json!(false), &json!(path))
    );
    assert_eq!(modes[0]["active"], true);
}

#[tokio::test]
async fn how_the_work_starts_decides_what_happens_to_the_chat() {
    for (answer, status, compacted) in [
        // The plain answer of a question approves too.
        (
            json!({ "status": "answered", "answers": [{ "id": "plan", "values": ["Start work"] }] }),
            "approved",
            0,
        ),
        (
            reviewed("Start work", json!({ "start": "clean" })),
            "approved",
            1,
        ),
        (
            reviewed(
                "Start work",
                json!({ "start": "chat", "chatId": "s_other" }),
            ),
            "moved",
            0,
        ),
    ] {
        let planner = Planner::new(vec![answer]);
        planner.write().await;
        let data = planner
            .call("plan_submit", json!({}))
            .await
            .data
            .expect("data");
        assert_eq!(data["status"], status);
        assert_eq!(
            planner.harness.sent("context.compact").len(),
            compacted,
            "{data}"
        );
        let modes = planner.harness.sent("plan.set");
        let last = modes.last().expect("a mode");
        assert_eq!(last["active"], false);
        assert_eq!(last.contains_key("approved"), status == "approved");
        assert_eq!(data["chatId"] == "s_other", status == "moved");
    }
}
