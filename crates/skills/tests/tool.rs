use std::sync::Arc;

use fl_base::testing::temp_dir;
use fl_events::event::{EventKind, NoticeApplied};
use fl_events::{Event, ToolCall, ToolResult};
use fl_ports::Tool;
use fl_ports::testing::tool_context;
use fl_skills::{
    SkillActivations, create_skill_tool, delivered_activation, delivery_reference, load_skill,
    replay_skill_activations, skill_tool_policy,
};
use serde_json::{Value, json};

use crate::{project_skills, write_skill};

async fn run(tool: &Arc<dyn Tool>, cwd: &std::path::Path, args: Value) -> ToolResult {
    let args = tool.refine(args).expect("arguments");
    tool.execute(args, tool_context(cwd)).await.expect("result")
}

#[tokio::test]
async fn activates_once_limits_tools_and_releases() {
    let cwd = temp_dir();
    write_skill(&cwd, "reader", "allowed-tools: read\n", "Read only.");
    let skills = project_skills(&cwd).await;
    let activations = SkillActivations::default();
    let tool = create_skill_tool(skills.clone(), activations.clone(), None).expect("tool");
    let policy = skill_tool_policy(activations.clone(), None);
    let context = tool_context(&cwd);

    // A skill the harness delivered sets no limit until the model asks for it.
    let loaded = load_skill(&skills[0]).await.expect("load");
    let reference = delivery_reference(&loaded);
    activations.activate("test", delivered_activation(&reference, true));
    assert_eq!(policy("bash", &context), None);

    let first = run(&tool, &cwd, json!({ "name": "reader" })).await;
    assert!(first.output.contains("## Instructions\n\nRead only."));
    let refused = policy("bash", &context).expect("limit");
    assert!(refused.contains("does not allow tool \"bash\""));
    assert_eq!(policy("skill", &context), None);
    let again = run(&tool, &cwd, json!({ "name": "reader" })).await;
    assert!(again.output.contains("already active"));

    let released = run(&tool, &cwd, json!({ "action": "deactivate" })).await;
    assert!(
        released
            .output
            .starts_with("Deactivated all active skills: reader.")
    );
    assert_eq!(policy("bash", &context), None);

    assert!(
        tool.refine(json!({ "need": "x", "name": "reader" }))
            .is_err()
    );
    assert!(tool.refine(json!({})).is_err());

    let finished = |result: ToolResult| {
        let call = ToolCall {
            id: "1".into(),
            name: "skill".into(),
            args: json!({}),
            extra_content: None,
        };
        let result = Box::new(result);
        Event::new("test", EventKind::ToolFinished { call, result })
    };
    let replayed = SkillActivations::default();
    replay_skill_activations("test", &[finished(first.clone())], &replayed);
    assert_eq!(replayed.names("test"), ["reader"]);
    replay_skill_activations("test", &[finished(released)], &replayed);
    assert!(replayed.names("test").is_empty());

    let notice = NoticeApplied {
        skill_references: Some(vec![reference]),
        ..NoticeApplied::default()
    };
    let notice = Event::new("test", EventKind::NoticeApplied(Box::new(notice)));
    replay_skill_activations("test", &[notice], &replayed);
    let entry = replayed.get("test", "reader").expect("entry");
    assert!(entry.delivered && entry.data.allowed_tools.is_empty());
}

#[tokio::test]
async fn refuses_untrusted_skills() {
    let cwd = temp_dir();
    write_skill(&cwd, "reader", "", "Body");
    let mut skills = project_skills(&cwd).await.to_vec();
    skills[0].trust = fl_skills::SkillTrust::Untrusted;
    let tool = create_skill_tool(Arc::new(skills), SkillActivations::default(), None);
    let result = run(&tool.expect("tool"), &cwd, json!({ "name": "reader" })).await;
    assert!(!result.ok);
    assert_eq!(result.data, Some(json!({ "kind": "permission" })));
}
