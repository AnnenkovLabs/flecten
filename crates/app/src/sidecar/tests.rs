use fl_base::testing::temp_dir;
use fl_ports::CommandServer as _;
use serde_json::json;

use super::output::testing::Written;
use super::running::AgentCommands;
use super::storage_gate::STORAGE_COMMANDS;
use super::*;

const INSIDE: &str = "FL_APP_OWN_HOME";

#[test]
fn the_window_and_the_agent_use_the_same_commands() {
    let home = temp_dir();
    let config = home.join("config.json");
    // A model that is fully described is not looked up on the network.
    let model = json!({ "context": 9000, "output": 900, "reasoning": false });
    let provider = json!({
        "name": "Test", "protocol": "openai-chat", "baseUrl": "http://127.0.0.1:9/v1",
        "models": { "m": model }
    });
    let settings = json!({
        "useDefaults": false, "provider": "test", "model": "m",
        "providers": { "test": provider }, "catalog": { "autoRefresh": false }
    });
    std::fs::write(&config, settings.to_string()).unwrap();
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "sidecar::tests::inside_own_home", "--ignored"])
        .env_clear()
        .envs(fl_base::testing::windows_variables())
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("HOME", &*home)
        .env("USERPROFILE", &*home)
        .env("DO_NOT_TRACK", "1")
        .env("FLECTEN_CONFIG", &config)
        .env("FLECTEN_SECRET_BACKEND", "file")
        .env(INSIDE, &*home)
        .status();
    assert!(status.unwrap().success());
}

#[tokio::test]
#[ignore = "started by the test above with a home of its own"]
async fn inside_own_home() {
    let Some(home) = std::env::var_os(INSIDE).map(PathBuf::from) else {
        return;
    };
    let cwd = home.join("project");
    std::fs::create_dir(&cwd).unwrap();
    let written = Written::default();
    let output = Output::new(Box::new(written.clone()));
    let args = SidecarArgs {
        cwd: cwd.clone(),
        projectless: false,
    };
    let gate = StorageGate::new(&cwd, output.clone());
    let boot = Boot {
        started: Instant::now(),
        migration_ms: None,
    };
    let sidecar = Sidecar::open(&args, &output, gate, boot).await.unwrap();

    let allowed = include_str!("../../../../shell/agent-commands.json");
    let allowed: Vec<String> = serde_json::from_str(allowed).unwrap();
    let mut known = sidecar.table.names();
    known.extend(STORAGE_COMMANDS);
    for name in &known {
        assert!(
            allowed.iter().any(|allowed| allowed == name),
            "{name} is not allowed"
        );
    }
    for name in &allowed {
        // The daemon answers for the computer itself.
        let is_daemon = name.starts_with("computers.") || name.starts_with("flamewake.");
        assert_ne!(is_daemon, known.contains(&name.as_str()), "{name}");
    }

    // The window learns about a change that an agent made.
    written.messages();
    let commands = AgentCommands(Arc::downgrade(&sidecar));
    let fields = json!({ "mode": "full" }).as_object().unwrap().clone();
    commands.command("access.set", fields).await.unwrap();
    let shown = written.messages();
    let status = shown
        .iter()
        .find(|message| message["type"] == "status")
        .unwrap();
    assert_eq!(status["accessMode"], "full");

    // The window reads the path of a copied chat, and finds no result where there is none.
    let session = cwd.join(".flecten/sessions/s_copied");
    std::fs::create_dir_all(&session).unwrap();
    std::fs::write(session.join("events.jsonl"), "").unwrap();
    let ask = async |name: &str, fields: serde_json::Value| {
        let fields = fields.as_object().unwrap().clone();
        commands.command(name, fields).await.unwrap().unwrap()
    };
    let reply = ask("sessions.export", json!({ "id": "s_copied" })).await;
    let path = reply["exported"]["path"].as_str().unwrap();
    assert!(path.ends_with("events.jsonl"), "{path}");
    let gone = json!({ "id": "gone", "decision": "deny" });
    let reply = ask("approval.respond", gone).await;
    assert_eq!(reply.keys().collect::<Vec<_>>(), ["state"]);
    sidecar.runtime.app.dispose().await.unwrap();
}
