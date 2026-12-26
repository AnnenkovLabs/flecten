use std::fs;
use std::sync::Arc;

use fl_base::testing::temp_dir;
use fl_config::SkillSourceId;
use fl_ports::Tool;
use fl_ports::testing::tool_context;
use fl_skills::{
    DiscoverOptions, SkillActivations, SkillTrust, create_skill_tool, discover_skills,
    fit_skill_catalog, list_skill_commands, list_skill_resources_for, read_skill_resource,
    render_skill_catalog, skill_scopes, skill_tool_policy,
};
use serde_json::{Value, json};

use crate::{project_skills, write_skill};

async fn run(tool: &Arc<dyn Tool>, cwd: &std::path::Path, args: Value) -> (String, Value) {
    let args = tool.refine(args).expect("arguments");
    let result = tool.execute(args, tool_context(cwd)).await.expect("result");
    (result.output, result.data.unwrap_or_default())
}

#[tokio::test]
async fn limits_of_active_skills_add_up_and_narrow_again() {
    let cwd = temp_dir();
    write_skill(&cwd, "reader", "allowed-tools: read grep\n", "Read.");
    write_skill(&cwd, "runner", "allowed-tools: bash\n", "Run.");
    write_skill(&cwd, "guide", "", "Guide.");
    let skills = project_skills(&cwd).await;
    let activations = SkillActivations::default();
    let tool = create_skill_tool(skills, activations.clone(), None).expect("tool");
    let policy = skill_tool_policy(activations, None);
    let context = tool_context(&cwd);
    for name in ["reader", "guide"] {
        run(&tool, &cwd, json!({ "name": name })).await;
    }
    assert!(
        policy("bash", &context)
            .expect("limit")
            .contains("action: \"deactivate\"")
    );
    run(&tool, &cwd, json!({ "name": "runner" })).await;
    assert_eq!(
        (policy("read", &context), policy("bash", &context)),
        (None, None)
    );
    let refused = policy("write", &context).expect("limit");
    assert!(
        refused.contains("Active skills (reader, runner)"),
        "{refused}"
    );
    let (_, data) = run(
        &tool,
        &cwd,
        json!({ "name": "runner", "action": "deactivate" }),
    )
    .await;
    assert_eq!(
        data,
        json!({ "kind": "skill-deactivate", "names": ["runner"], "all": false })
    );
    assert!(policy("bash", &context).is_some());
    let (_, data) = run(&tool, &cwd, json!({ "action": "deactivate" })).await;
    let all = json!({ "kind": "skill-deactivate", "names": ["reader", "guide"], "all": true });
    assert_eq!(data, all);
    assert_eq!(policy("write", &context), None);

    // Edited instructions and new files are loaded again.
    let (_, first) = run(&tool, &cwd, json!({ "name": "reader" })).await;
    write_skill(&cwd, "reader", "", "Changed body.");
    fs::write(cwd.join(".flecten/skills/reader/new.md"), "new").expect("write");
    let (output, second) = run(&tool, &cwd, json!({ "name": "reader" })).await;
    assert_eq!(
        (&first["reused"], &second["reused"]),
        (&json!(false), &json!(false))
    );
    assert!(output.contains("Changed body."));
    assert_eq!(second["resources"], json!(["new.md"]));
    assert!(create_skill_tool(Arc::default(), SkillActivations::default(), None).is_none());
}

#[tokio::test]
async fn every_source_is_read_alone_and_links_are_no_resources() {
    let cwd = temp_dir();
    let home = temp_dir();
    let scopes = skill_scopes(&cwd, &home);
    for scope in &scopes {
        let folder = scope.directory.join("review");
        fs::create_dir_all(folder.join("references/deep")).expect("folder");
        let id = serde_json::to_value(scope.id).expect("id");
        let id = id.as_str().expect("text");
        let text = format!(
            "---\nname: review\ndescription: {id}\nargument-hint: \"[target]\"\nmetadata:\n  version: \"3.0.0\"\n---\nBody"
        );
        fs::write(folder.join("SKILL.md"), text).expect("skill");
        fs::write(folder.join("references/deep/a.md"), "a").expect("resource");
    }
    let only = |sources: Vec<SkillSourceId>| DiscoverOptions {
        home: Some(home.to_path_buf()),
        sources: Some(sources),
        trust: Some(
            [("review".to_owned(), SkillTrust::Untrusted)]
                .into_iter()
                .collect(),
        ),
        ..DiscoverOptions::default()
    };
    for scope in &scopes {
        let found = discover_skills(&cwd, only(vec![scope.id])).await;
        assert_eq!(found.skills.len(), 1);
        assert_eq!(
            serde_json::to_value(scope.id).expect("id"),
            found.skills[0].description
        );
        assert!(found.diagnostics.is_empty());
    }
    let all = scopes.iter().rev().map(|scope| scope.id).collect();
    let found = discover_skills(&cwd, only(all)).await;
    assert_eq!(found.skills[0].description, "project-flecten");
    assert!(
        discover_skills(&cwd, only(Vec::new()))
            .await
            .skills
            .is_empty()
    );

    let commands = serde_json::to_value(list_skill_commands(&found.skills)).expect("commands");
    let command = json!([{ "name": "review", "description": "project-flecten", "source": "project",
        "trust": "untrusted", "allowedTools": [], "argumentHint": "[target]", "version": "3.0.0" }]);
    assert_eq!(commands, command);
    assert!(render_skill_catalog(&found.skills, None).is_none());

    let skill = &found.skills[0];
    #[cfg(unix)]
    {
        fs::write(cwd.join("outside"), "secret").expect("write");
        let link = std::path::Path::new(&skill.directory).join("references/linked");
        std::os::unix::fs::symlink(cwd.join("outside"), link).expect("link");
        assert!(
            read_skill_resource(skill, "references/linked")
                .await
                .is_err()
        );
    }
    assert_eq!(
        list_skill_resources_for(skill, 200),
        ["references/deep/a.md"]
    );
}

#[tokio::test]
async fn a_long_catalog_stays_within_its_space() {
    let cwd = temp_dir();
    write_skill(&cwd, "seed", "", "Body");
    let seed = project_skills(&cwd).await[0].clone();
    let skills: Vec<_> = (0..300)
        .map(|index| {
            let mut skill = seed.clone();
            skill.name = format!("s{index}");
            skill.description = "x".repeat(900);
            skill
        })
        .collect();
    let moments = [("s7".to_owned(), "Use when releasing.".to_owned())].into();
    let one = render_skill_catalog(&skills[7..8], Some(&moments)).expect("catalog");
    assert!(one.contains("- `s7`: Use when releasing.") && !one.contains("xxx"));
    assert!(
        render_skill_catalog(&skills[..60], None)
            .expect("catalog")
            .len()
            < 28_000
    );
    for chars in [0, 12_000, 20_000] {
        let catalog = fit_skill_catalog(&skills, Some(&moments), chars);
        assert!(
            skills
                .iter()
                .all(|s| catalog.contains(&format!("- `{}`", s.name)))
        );
        assert!(
            chars == 0 || catalog.len() <= chars,
            "{} > {chars}",
            catalog.len()
        );
    }
}

#[tokio::test]
async fn a_skill_that_lost_trust_blocks_until_it_is_deactivated() {
    let cwd = temp_dir();
    write_skill(&cwd, "reader", "allowed-tools: read\n", "Read.");
    let mut skills = project_skills(&cwd).await.to_vec();
    let activations = SkillActivations::default();
    let tool = create_skill_tool(Arc::new(skills.clone()), activations.clone(), None);
    run(&tool.expect("tool"), &cwd, json!({ "name": "reader" })).await;

    skills[0].trust = SkillTrust::Untrusted;
    let skills = Arc::new(skills);
    let current = skills.clone();
    let policy = skill_tool_policy(activations.clone(), Some(Arc::new(move || current.clone())));
    let context = tool_context(&cwd);
    assert!(
        policy("read", &context)
            .expect("limit")
            .contains("no longer trusted")
    );
    let tool = create_skill_tool(skills, activations, None).expect("tool");
    run(
        &tool,
        &cwd,
        json!({ "name": "reader", "action": "deactivate" }),
    )
    .await;
    assert_eq!(policy("bash", &context), None);
}
