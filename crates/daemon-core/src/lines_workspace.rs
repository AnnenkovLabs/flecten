use std::sync::Arc;

use fl_base::json::JsonObject;
use fl_base::{BoxFuture, time};
use fl_ports::Subscription;
use fl_proto_services::lines::{
    LinesPresence, LinesPresenceState, LinesRhythm, LinesRhythmDay, LinesSettings, LinesState,
};
use serde_json::{Value, json};

use crate::workspace::Workspace;

/// The home of Lines inside the daemon, for the sockets that pass Lines commands on to it.
pub trait LinesWorkspace: Send + Sync {
    /// The workspace of Lines while it is open.
    fn current(&self) -> Option<Arc<Workspace>>;
    /// Whether `wake` may open a home for a profile that has none yet.
    fn can_wake(&self) -> bool;
    /// Opens the home, or gives nothing when that is not possible.
    fn wake(&self) -> BoxFuture<'static, Option<Arc<Workspace>>>;
    /// Calls the listener with every new state of Lines.
    fn listen(&self, listener: Arc<dyn Fn(&JsonObject) + Send + Sync>) -> Subscription;
    /// The full templates of lines, as the runtime of Lines sends them.
    fn templates(&self) -> Vec<Value>;
}

/// What `lines.state` answers for a profile that has never used Lines, so asking creates no home and
/// starts no runtime. The first command that needs the home opens it.
pub fn empty_lines_state(templates: Vec<Value>) -> JsonObject {
    let days = (0..7).map(|day| LinesRhythmDay {
        day,
        active_days: 0,
        rest_from: None,
        rest_to: None,
        spread_minutes: 0,
    });
    let state = LinesState {
        settings: LinesSettings::default(),
        paused: false,
        lines: Vec::new(),
        rhythm: LinesRhythm {
            days: days.collect(),
            days_observed: 0,
            updated_at: Some(time::now_iso()),
            regular: true,
        },
        presence: LinesPresence {
            state: LinesPresenceState::Around,
            device: None,
            last_active_at: None,
            expected_back_at: None,
        },
        inbox: Vec::new(),
        templates: Vec::new(),
        plugins: Vec::new(),
    };
    let mut fields = match json!(state) {
        Value::Object(fields) => fields,
        _ => JsonObject::new(),
    };
    fields.insert("templates".into(), templates.into());
    fields.insert("snoozes".into(), json!([]));
    fields
}
