//! What a sprint leaves out.

use std::sync::{Arc, Mutex};

use fl_agent_context::PacedClock;
use fl_ports::{Pace, PaceMode};

use crate::support::{Chat, Model, agent_loop, lock};

/// The critic and the check beside the work, as the loop of a run at this pace got them.
async fn checks(pace: PaceMode) -> (bool, Option<String>) {
    let seen = Arc::new(Mutex::new(None));
    let model = Model::plain();
    let chat = Chat::with(&model, Vec::new(), |options, parts| {
        std::fs::write(
            options.cwd.join("package.json"),
            r#"{ "scripts": { "test": "bun test" } }"#,
        )
        .unwrap();
        options.preflight = true;
        options.shadow_verify = true;
        options.critic = true;
        let pace = Pace {
            mode: Some(pace),
            seconds: None,
        };
        let clock = Arc::new(PacedClock::new(pace, None));
        options.clock = Some(Arc::new(move || Some(clock.clone())));
        let seen = seen.clone();
        parts.run_agent = Arc::new(move |agent| {
            let options = &agent.options;
            *lock(&seen) = Some((options.critic, options.shadow_check_command.clone()));
            Box::pin(agent_loop(agent))
        });
    });
    chat.run("Fix it").await;
    let told = lock(&seen).take();
    told.expect("a run")
}

#[tokio::test]
async fn a_sprint_runs_neither_the_check_of_the_project_nor_the_critic() {
    let (critic, check) = checks(PaceMode::Standard).await;
    assert!(critic && check.is_some());
    assert_eq!(checks(PaceMode::Sprint).await, (false, None));
}
