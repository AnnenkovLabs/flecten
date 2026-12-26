//! A computer that adds other ones.

use std::sync::{Arc, Mutex};

use fl_base::json::JsonObject;
use fl_base::testing::{TempDir, temp_dir};
use fl_computers::{Computers, ComputersOptions, Network, SshEnv};
use fl_daemon_core::Workspace;
use fl_ports::CommandInput;
use serde_json::{Value, json};

use super::support::registry;

pub struct Hub {
    pub computers: Arc<Computers>,
    /// Statuses of the first added computer, one for every announcement.
    pub statuses: Arc<Mutex<Vec<String>>>,
    here: Arc<Workspace>,
    _dir: TempDir,
}

pub fn hub(network: Network, env: SshEnv) -> Hub {
    let dir = temp_dir();
    let statuses = Arc::<Mutex<Vec<String>>>::default();
    let seen = Arc::clone(&statuses);
    let folders = registry(&Arc::default());
    let here = folders.open(json!({ "cwd": *dir })).unwrap();
    let computers = Computers::new(ComputersOptions {
        profile: dir.to_path_buf(),
        version: "0.0.0".to_owned(),
        epoch: "here".to_owned(),
        env,
        registry: Arc::new(move || Ok(Arc::clone(&folders))),
        announce: Arc::new(move |message| {
            // The steps of adding a computer are announced as well, without a list.
            let status = message
                .get("computers")
                .and_then(|all| all[0]["status"].as_str());
            seen.lock().unwrap().extend(status.map(str::to_owned));
        }),
        observe: None,
        projects: Arc::new(|| Box::pin(async { Ok(Vec::new()) })),
        running: Arc::new(|| 0),
        refresh: Arc::new(|| {}),
        network,
        log: Arc::new(|_| {}),
    })
    .unwrap();
    Hub {
        computers,
        statuses,
        here,
        _dir: dir,
    }
}

impl Hub {
    pub async fn ask(&self, command: Value) -> JsonObject {
        let command = CommandInput::parse(command).unwrap();
        self.computers
            .command(&command, "r", &self.here)
            .unwrap()
            .await
    }

    /// The first added computer.
    pub async fn listed(&self) -> Value {
        let mut state = self.ask(json!({ "type": "computers.list" })).await;
        state["computers"][0].take()
    }
}
