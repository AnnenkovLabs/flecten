//! Events of an agent loop between the core and a module. They have no session there.

use fl_base::Result;
use fl_events::event::{Event, EventKind, LoopEvent};
use serde_json::Value;

/// Stands for the session, which an event cannot be without.
const SESSION: &str = "module";

pub(super) fn to_wire(kind: LoopEvent) -> Result<Value> {
    let mut event = serde_json::to_value(Event::new(SESSION, kind))?;
    if let Some(fields) = event.as_object_mut() {
        fields.shift_remove("sessionId");
    }
    Ok(event)
}

/// The event that a module sent; nothing for one of its own making, which nobody would read.
pub(super) fn from_wire(mut event: Value) -> Result<Option<LoopEvent>> {
    if let Some(fields) = event.as_object_mut() {
        fields.insert("sessionId".into(), SESSION.into());
    }
    let kind = Event::parse(event)?.kind;
    Ok(Some(kind).filter(|kind| !matches!(kind, EventKind::Unknown(_))))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn events_survive_the_way_to_a_module_and_back() {
        let text = json!({ "type": "message.delta", "text": "Hello" });
        let event = from_wire(text.clone()).unwrap().unwrap();
        assert_eq!(to_wire(event).unwrap(), text);
        assert_eq!(
            from_wire(json!({ "type": "my.event", "x": 1 })).unwrap(),
            None
        );
        assert!(from_wire(json!({ "type": "message.delta" })).is_err());
    }
}
