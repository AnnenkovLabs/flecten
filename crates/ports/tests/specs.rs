use std::path::Path;
use std::sync::Arc;

use fl_events::event::RunRole;
use fl_ports::testing::FakeTool;
use fl_ports::{InputSchema, Tool, ToolLoading, ToolSource, ToolSpec, with_spec};

#[test]
fn reads_every_tool_schema() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../schemas/tools");
    let mut seen = 0;
    for entry in std::fs::read_dir(folder).expect("the folder of schemas") {
        let path = entry.expect("a file").path();
        if path.extension().is_none_or(|extension| extension != "json") {
            continue;
        }
        let text = std::fs::read_to_string(&path).expect("a schema");
        let spec =
            ToolSpec::parse(&text).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        assert!(
            !spec.name.is_empty() && !spec.roles.is_empty(),
            "{}",
            path.display()
        );
        seen += 1;
    }
    assert!(seen > 100);
    let read = ToolSpec::parse(&fl_base::schema!("tools/read.json")).expect("a schema");
    assert_eq!(
        (read.name.as_str(), read.mutating, read.source),
        ("read", false, ToolSource::Builtin)
    );
    assert_eq!(read.roles, [RunRole::Worker]);
}

#[test]
fn rarer_tools_wait_for_more_models() {
    assert!(ToolLoading::Rare < ToolLoading::Common && ToolLoading::Common < ToolLoading::Large);
}

#[test]
fn a_new_spec_keeps_the_tool() {
    let tool: Arc<dyn Tool> = Arc::new(FakeTool::new("read", "text"));
    let mut spec = tool.spec().clone();
    spec.description = "Other words.".into();
    let other = with_spec(tool.clone(), spec);
    assert_eq!(other.spec().schema().description, "Other words.");
    assert_eq!(other.input_schema(), InputSchema::Advertised);
}

#[test]
fn chats_share_the_arguments_of_a_tool_until_one_changes_them() {
    let text = fl_base::schema!("tools/read.json");
    let (first, mut second) = (
        ToolSpec::parse(&text).unwrap(),
        ToolSpec::parse(&text).unwrap(),
    );
    assert!(std::ptr::eq(&*first.parameters, &*second.parameters));
    second.parameters.insert("title".into(), "Changed".into());
    assert!(!first.parameters.contains_key("title"));
    assert_eq!(ToolSpec::parse(&text).unwrap(), first);
}
