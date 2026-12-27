use std::fs;
use std::sync::Arc;

use fl_base::testing::temp_dir;
use fl_config::SkillSourceId;
use fl_ports::testing::tool_context;
use fl_skills::{
    DiscoverOptions, ProjectRoot, SkillActivations, SkillSource, SkillTrust, builtin_skills,
    create_skill_tool, discover_skills, fit_skill_catalog, list_skill_resources_for,
    parse_skill_file, read_skill_resource, render_skill_catalog,
};
use serde_json::json;

use crate::{project_skills, write_skill};

fn parse(text: &str) -> fl_skills::ParsedSkill {
    parse_skill_file(
        text,
        "/s/pdf/SKILL.md",
        "/s/pdf",
        SkillSource::User,
        SkillTrust::Trusted,
    )
}

#[test]
fn reads_frontmatter_strictly_and_leniently() {
    let parsed = parse(
        "\u{feff}---\r\nname: pdf\r\ndescription: Read PDF\r\nversion: 2\r\nallowed-tools: read, bash read\r\n---\r\n\r\nBody\r\n",
    );
    let skill = parsed.skill.expect("skill");
    assert_eq!(skill.version.as_deref(), Some("2"));
    assert_eq!(skill.allowed(), ["read", "bash"]);
    assert_eq!(parsed.body.as_deref(), Some("Body"));

    let lenient = parse("---\nname: pdf\ndescription: Use when: PDF files\n---\nBody");
    assert_eq!(
        lenient.skill.expect("skill").description,
        "Use when: PDF files"
    );
    assert!(
        lenient.diagnostics[0]
            .message
            .starts_with("YAML is invalid")
    );

    let none = parse("no frontmatter");
    assert_eq!(
        none.diagnostics[0].message,
        "SKILL.md needs YAML frontmatter between --- lines"
    );
    let empty = parse("---\nname: pdf\n---\n");
    assert!(empty.skill.is_none());
    assert!(
        empty.diagnostics[0]
            .message
            .starts_with("frontmatter description:")
    );
}

#[tokio::test]
async fn later_folders_win_and_a_chat_without_project_skips_them() {
    let cwd = temp_dir();
    let home = temp_dir();
    write_skill(&cwd, "shared", "", "project");
    write_skill(&home, "shared", "", "user");
    let options = |project_root| DiscoverOptions {
        home: Some(home.to_path_buf()),
        sources: Some(vec![
            SkillSourceId::ProjectFlecten,
            SkillSourceId::UserFlecten,
        ]),
        project_root,
        ..DiscoverOptions::default()
    };
    let found = discover_skills(&cwd, options(ProjectRoot::Cwd)).await;
    assert_eq!(found.skills[0].source, SkillSource::Project);
    assert!(found.diagnostics[0].message.contains("overrides"));
    let found = discover_skills(&cwd, options(ProjectRoot::None)).await;
    assert_eq!(found.skills[0].source, SkillSource::User);
}

#[tokio::test]
async fn resources_stay_inside_the_skill_and_cut_between_characters() {
    let cwd = temp_dir();
    write_skill(&cwd, "docs", "", "body");
    let directory = cwd.join(".flecten/skills/docs");
    let long = format!("a{}", "я".repeat(200_000));
    fs::write(directory.join("long.md"), long).expect("write");
    fs::write(directory.join("binary.bin"), [1, 0, 2]).expect("write");
    let skills = project_skills(&cwd).await;
    assert_eq!(
        list_skill_resources_for(&skills[0], 200),
        ["binary.bin", "long.md"]
    );
    let long = read_skill_resource(&skills[0], "long.md")
        .await
        .expect("read");
    assert!(long.truncated);
    assert_eq!(long.text.len(), 256 * 1024 - 1);
    let binary = read_skill_resource(&skills[0], "binary.bin").await;
    assert!(binary.expect_err("binary").message.contains("Binary"));
    let outside = read_skill_resource(&skills[0], "../docs/long.md").await;
    assert!(outside.expect_err("outside").message.contains("not listed"));
}

#[tokio::test]
async fn bundled_skills_load_with_their_resources() {
    let skills = builtin_skills(None);
    assert_eq!(skills.len(), 2);
    for skill in &skills {
        for path in list_skill_resources_for(skill, 200) {
            let resource = read_skill_resource(skill, &path).await.expect("resource");
            assert!(!resource.text.is_empty(), "{path}");
        }
    }
}

#[tokio::test]
async fn catalog_keeps_every_name_and_shortens_descriptions() {
    let cwd = temp_dir();
    write_skill(&cwd, "alpha", "allowed-tools: read\n", "body");
    write_skill(&cwd, "beta", "", "body");
    let skills = project_skills(&cwd).await;
    let full = render_skill_catalog(&skills, None).expect("catalog");
    assert!(full.contains("- `alpha`: Use alpha (limits tools to `read`)"));
    let bare = fit_skill_catalog(&skills, None, 0);
    assert!(bare.contains("- `beta`") && !bare.contains("Use beta"));
}

#[test]
fn a_wrong_field_names_the_type_it_got() {
    let parsed = parse("---\nname: pdf\nallowed-tools: 3\n---\n");
    let messages: Vec<_> = parsed.diagnostics.iter().map(|d| &d.message).collect();
    assert_eq!(
        messages,
        [
            "frontmatter description: Invalid input: expected string, received undefined",
            "frontmatter allowed-tools: Invalid input: expected string or list of strings, received number",
        ]
    );
}

#[tokio::test]
async fn a_bundled_skill_is_overridden_by_name_and_its_resources_keep_the_rules() {
    let cwd = temp_dir();
    write_skill(&cwd, "self-config", "", "Custom instructions.");
    write_skill(&cwd, "restricted", "allowed-tools: read\n", "Read only.");
    fs::write(
        cwd.join(".flecten/skills/restricted/info.md"),
        "Restricted guide.",
    )
    .expect("write");
    let trust = [("convert-plugin".to_owned(), SkillTrust::Untrusted)];
    let found = discover_skills(
        &cwd,
        DiscoverOptions {
            home: Some(temp_dir().to_path_buf()),
            sources: Some(vec![SkillSourceId::ProjectFlecten]),
            builtin: true,
            trust: Some(trust.into_iter().collect()),
            ..DiscoverOptions::default()
        },
    )
    .await;
    let names: Vec<&str> = found
        .skills
        .iter()
        .map(|skill| skill.name.as_str())
        .collect();
    assert_eq!(names, ["convert-plugin", "restricted", "self-config"]);
    assert_eq!(found.skills[2].source, SkillSource::Project);
    assert!(
        found
            .diagnostics
            .iter()
            .any(|entry| entry.message.contains("overrides"))
    );
    let catalog = render_skill_catalog(&builtin_skills(None), None).expect("catalog");
    assert!(
        catalog.len() < 2000 && !catalog.contains("AnnenkovLabs"),
        "{catalog}"
    );

    let tool = create_skill_tool(Arc::new(found.skills), SkillActivations::default(), None);
    let tool = tool.expect("tool");
    let call = async |args: serde_json::Value| {
        let args = tool.refine(args).expect("arguments");
        let result = tool
            .execute(args, tool_context(&cwd))
            .await
            .expect("result");
        (
            result.ok,
            format!("{}{}", result.output, result.error.unwrap_or_default()),
        )
    };
    let read = |name: &str, path: &str| json!({ "name": name, "resource": path });
    let (ok, text) = call(read("convert-plugin", "references/pi.md")).await;
    assert!(!ok && text.contains("not trusted"), "{text}");
    let (ok, text) = call(read("restricted", "info.md")).await;
    assert!(!ok && text.contains("Activate skill"), "{text}");
    assert!(call(json!({ "name": "restricted" })).await.0);
    let (ok, text) = call(read("restricted", "info.md")).await;
    assert!(
        ok && text.contains("- Path: `info.md`") && text.contains("Restricted guide."),
        "{text}"
    );
}

#[tokio::test]
async fn the_bundled_resources_are_the_known_ones() {
    let skills = builtin_skills(None);
    let listed: Vec<usize> = skills
        .iter()
        .map(|s| list_skill_resources_for(s, 200).len())
        .collect();
    assert_eq!(listed, [6, 8]);
}

#[test]
fn a_skill_written_for_claude_loads_with_our_tool_names() {
    let parsed = parse(
        "---\nname: pdf\ndescription: Read PDF\nargument-hint: [issue]\nmetadata:\n  version: 3\n  tags: [a]\nallowed-tools:\n  - Read\n  - Bash(git add:*)\n---\nBody",
    );
    let skill = parsed.skill.expect("skill");
    assert_eq!(skill.allowed(), ["read", "bash"]);
    assert_eq!(skill.argument_hint.as_deref(), Some("[issue]"));
    assert_eq!(skill.version.as_deref(), Some("3"));
    let line = parse(
        "---\nname: pdf\ndescription: Read PDF\nallowed-tools: Edit, Bash(git commit -m:*) mcp__x\n---\nBody",
    );
    let tools = ["edit", "apply_patch", "bash", "mcp__x"];
    assert_eq!(line.skill.expect("skill").allowed(), tools);
}

#[tokio::test]
async fn a_skill_only_the_user_starts_is_not_offered_to_the_model() {
    let cwd = temp_dir();
    write_skill(&cwd, "deploy", "disable-model-invocation: true\n", "Ship.");
    write_skill(&cwd, "review", "", "Review.");
    let catalog = render_skill_catalog(&project_skills(&cwd).await, None).expect("catalog");
    assert!(catalog.contains("- `review`") && !catalog.contains("deploy"));
}

#[tokio::test]
async fn section_folders_and_linked_skill_folders_are_read() {
    let (cwd, home) = (temp_dir(), temp_dir());
    write_skill(&home, "web/probe", "", "body");
    write_skill(&home, "review", "", "body");
    #[cfg(unix)]
    {
        fs::create_dir_all(home.join(".agents")).expect("folder");
        let (from, to) = (home.join(".flecten/skills"), home.join(".agents/skills"));
        std::os::unix::fs::symlink(from, to).expect("link");
    }
    let options = DiscoverOptions {
        home: Some(home.to_path_buf()),
        sources: Some(vec![SkillSourceId::UserAgents, SkillSourceId::UserFlecten]),
        ..DiscoverOptions::default()
    };
    let found = discover_skills(&cwd, options).await;
    let names: Vec<&str> = found.skills.iter().map(|skill| &*skill.name).collect();
    assert_eq!(names, ["review", "web/probe"]);
    let messages = found.diagnostics.iter().map(|entry| &entry.message);
    assert!(
        messages
            .clone()
            .all(|message| !message.contains("overrides"))
    );
}
