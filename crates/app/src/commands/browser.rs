//! The agent browser as the person uses it: the pane, and its section of the settings.

use fl_browser::{browser_command, library_command};
use serde_json::{Value, json};

use super::Commands;

pub(super) fn add(commands: &mut Commands) {
    commands.on("browser", |rt, input| async move {
        // Pointer moves and frames come many times a second, so nobody waits for their answer.
        let quiet = input.get("noReply").is_some_and(|value| *value == true);
        let reply = browser_command(&rt.app.browser, input.into_value()).await?;
        Ok(if quiet {
            Value::Null
        } else {
            json!({ "browser": reply })
        })
    });
    commands.on("browser.library", |rt, input| async move {
        let reply = library_command(&rt.app.browser, input.into_value()).await?;
        Ok(json!({ "library": reply }))
    });
}
