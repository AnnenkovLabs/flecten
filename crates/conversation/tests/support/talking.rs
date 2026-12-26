//! A Talker who does what the test says next.

use std::sync::{Arc, Mutex};

use fl_events::ToolResult;

use super::{Chat, Model, Turn, lock, text, until};

/// A Talker whose turns can be added while the chat goes on.
pub fn talking(turns: Vec<Turn>) -> (Arc<Model>, Arc<Mutex<Vec<Turn>>>) {
    let turns = Arc::new(Mutex::new(turns));
    let script = turns.clone();
    let model = Model::new(move |number, _, _| {
        let turn = lock(&script).get(number - 1).cloned();
        Box::pin(async move { Ok(turn.unwrap_or_else(|| text("I see."))) })
    });
    (model, turns)
}

/// Lets the Talker use his tool once and gives the result.
pub async fn command(
    chat: &Chat,
    talker: &Model,
    turns: &Mutex<Vec<Turn>>,
    turn: Turn,
) -> ToolResult {
    until("the Talker rests", || !chat.session.peek().running).await;
    let before = chat.results(chat.named("tool.finished"), "worker").len();
    let mut script = talker.requests().len();
    {
        let mut turns = lock(turns);
        while turns.len() < script {
            turns.push(text("I see."));
        }
        turns.truncate(script);
        turns.push(turn);
        script += 1;
    }
    chat.run("Look at the Worker.").await;
    assert!(talker.requests().len() > script);
    chat.results(chat.named("tool.finished"), "worker")
        .remove(before)
}
