//! What saving the settings changes, and work without a project.

use std::path::Path;

use fl_base::testing::temp_dir;
use serde_json::{Value, json};

use crate::provider::{Turn, serve};
use crate::support::{CHAT, Home, Sidecar};

async fn config(sidecar: &mut Sidecar) -> Value {
    sidecar.get(json!({ "type": "settings.get" })).await["settings"]["config"].clone()
}

/// The skills that the status shows and those that are offered as commands.
async fn skills(sidecar: &mut Sidecar, sources: Value) -> (Value, Vec<Value>) {
    let mut draft = config(sidecar).await;
    draft["skills"] =
        json!({ "sources": sources, "builtin": false, "scout": { "enabled": false } });
    let saved = sidecar
        .get(json!({ "type": "settings.save", "config": draft }))
        .await;
    let listed = sidecar.get(json!({ "type": "commands.list" })).await;
    let listed = listed["commands"].as_array().expect("commands").iter();
    let offered = listed.filter(|command| command["source"] == "skill");
    (
        saved["info"]["skills"]["names"].clone(),
        offered.map(|command| command["name"].clone()).collect(),
    )
}

#[tokio::test]
async fn a_late_save_changes_only_what_was_edited() {
    let home = Home::new(&serve(Vec::new()).await);
    let mut sidecar = home.start();
    let baseline = config(&mut sidecar).await;
    // Meanwhile somebody chooses another access mode.
    sidecar
        .get(json!({ "type": "access.set", "mode": "confirm" }))
        .await;
    let mut draft = baseline.clone();
    draft["loop"]["maxTurns"] = 77.into();
    let save = json!({ "type": "settings.save", "config": draft, "baseline": baseline });
    let saved = sidecar.get(save).await;
    assert_eq!(saved["info"]["accessMode"], "confirm");
    let now = config(&mut sidecar).await;
    assert_eq!(
        (&now["loop"]["maxTurns"], &now["permissions"]["shell"]),
        (&json!(77), &json!("ask"))
    );
    sidecar.end().await;
}

#[tokio::test]
async fn chosen_skill_folders_count_at_once_and_after_a_restart() {
    let home = Home::new(&serve(Vec::new()).await);
    for (folder, name) in [(".claude", "claude-only"), (".agents", "agents-only")] {
        let skill = home.project.join(folder).join("skills").join(name);
        std::fs::create_dir_all(&skill).unwrap();
        let text = format!("---\nname: {name}\ndescription: {name} helper\n---\nHelp.\n");
        std::fs::write(skill.join("SKILL.md"), text).unwrap();
    }
    let mut sidecar = home.start();
    sidecar.get(json!({ "type": "trust.accept" })).await;
    for (sources, names) in [
        (
            json!(["project-claude", "project-agents"]),
            vec!["agents-only", "claude-only"],
        ),
        (json!([]), vec![]),
        (json!(["project-claude"]), vec!["claude-only"]),
        (json!(["project-agents"]), vec!["agents-only"]),
    ] {
        let (shown, mut offered) = skills(&mut sidecar, sources).await;
        offered.sort_by_key(Value::to_string);
        assert_eq!((&shown, json!(offered)), (&json!(names), json!(names)));
    }
    sidecar.end().await;
    let mut sidecar = home.start();
    assert_eq!(
        sidecar.of("status").await["skills"]["names"],
        json!(["agents-only"])
    );
    sidecar.end().await;
}

#[tokio::test]
async fn bundled_skills_work_before_the_folder_is_trusted_and_can_be_turned_off() {
    let home = Home::new(&serve(Vec::new()).await);
    let mut sidecar = home.start();
    let bundled = json!(["convert-plugin", "self-config"]);
    for (builtin, names) in [(true, bundled), (false, json!([]))] {
        let mut draft = config(&mut sidecar).await;
        draft["skills"] =
            json!({ "sources": [], "builtin": builtin, "scout": { "enabled": false } });
        let saved = sidecar
            .get(json!({ "type": "settings.save", "config": draft }))
            .await;
        assert_eq!(saved["info"]["skills"]["names"], names);
    }
    sidecar.end().await;
}

#[tokio::test]
async fn a_skill_written_while_running_is_a_command_at_once() {
    let home = Home::new(&serve(Vec::new()).await);
    let mut sidecar = home.start();
    sidecar.get(json!({ "type": "trust.accept" })).await;
    let skill = home.project.join(".flecten/skills/live");
    std::fs::create_dir_all(&skill).unwrap();
    let text = "---\nname: live\ndescription: Live helper\nversion: 2\n---\nFollow.";
    std::fs::write(skill.join("SKILL.md"), text).unwrap();

    let listed = sidecar.get(json!({ "type": "commands.list" })).await;
    let command = json!({ "name": "live", "description": "Live helper", "source": "skill" });
    let commands = listed["commands"].as_array().unwrap();
    assert!(commands.contains(&command), "{listed}");
    let reloaded = sidecar.get(json!({ "type": "skills.reload" })).await;
    let live = reloaded["skills"]
        .as_array()
        .unwrap()
        .iter()
        .find(|it| it["name"] == "live");
    assert_eq!(
        live.map(|it| (&it["version"], &it["resources"])),
        Some((&json!("2"), &json!([])))
    );
    sidecar.end().await;
}

/// The folder of a file is no project, and neither is the folder the chat is kept in.
#[tokio::test]
async fn a_chat_without_a_project_reads_a_file_and_takes_no_folder_for_a_project() {
    let outside = temp_dir();
    let note = outside.join("note.txt");
    std::fs::write(&note, "TASK_FILE_CONTENT").unwrap();
    std::fs::write(outside.join("AGENTS.md"), "OUTSIDE_INSTRUCTION").unwrap();
    let turns = vec![
        Turn::Tool("read", json!({ "path": note })),
        Turn::Text("Read."),
    ];
    let provider = serve(turns).await;
    let home = Home::with(&provider, |config| {
        config["permissions"]["externalPath"] = "allow".into();
        config["checkpoints"] = json!({ "shell": true });
    });
    std::fs::write(home.project.join("AGENTS.md"), "UNSELECTED_INSTRUCTION").unwrap();
    let mut sidecar = home.start_with(&[("FLECTEN_PROJECTLESS", Path::new("1"))]);
    let status = sidecar.of("status").await;
    assert_eq!(
        (
            &status["projectRoot"],
            &status["project"],
            &status["trustRequired"]
        ),
        (&Value::Null, &json!(""), &json!(false))
    );
    assert_eq!(status["shellCheckpoints"]["state"], "off");
    sidecar.run(CHAT, "Read the note").await;
    let last = provider.last().to_string();
    assert!(last.contains("TASK_FILE_CONTENT") && last.contains("No project folder is selected"));
    assert!(!last.contains("OUTSIDE_INSTRUCTION") && !last.contains("UNSELECTED_INSTRUCTION"));
    sidecar.end().await;
    assert!(!outside.join(".flecten").exists());
    assert!(!home.project.join(".flecten/shadow/HEAD").exists());
}

/// The model gets a tag instead of the key; without the protection it gets the text as written.
#[tokio::test]
async fn a_protected_provider_never_sees_a_known_key() {
    const KEY: &str = "fixture-private-value-with-no-vendor-prefix";
    for enabled in [true, false] {
        let provider = serve(Vec::new()).await;
        let home = Home::with(&provider, |config| {
            config["providers"]["test"]["apiKey"] = KEY.into();
            config["providers"]["test"]["protection"] = json!({ "enabled": enabled });
            config["providers"]["test"]["extraBody"] =
                json!({ "note": format!("TOKEN={KEY}-more") });
        });
        let mut sidecar = home.start();
        sidecar.run(CHAT, &format!("PASSWORD={KEY}")).await;
        let asked = provider.last().to_string();
        assert_eq!(
            (asked.contains(KEY), asked.contains("[[secret_")),
            (!enabled, enabled),
            "{asked}"
        );
        sidecar.end().await;
    }
}

#[tokio::test]
async fn twin_learns_with_the_model_chosen_for_him() {
    let home = Home::with(&serve(Vec::new()).await, |config| {
        config["providers"]["test"]["models"]["twin-fast"] = json!({ "tools": true });
        config["twin"] = json!({ "model": { "provider": "test", "model": "twin-fast" } });
    });
    let mut sidecar = home.start();
    let training = sidecar.get(json!({ "type": "twin.get" })).await["twin"]["training"].clone();
    assert_eq!(
        (&training["provider"], &training["model"]),
        (&json!("test"), &json!("twin-fast"))
    );
    sidecar.end().await;
}
