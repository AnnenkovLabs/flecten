//! Masks keys in events before anyone sees them and before they reach the disk.

use std::borrow::Cow;

use fl_base::json::{JsonObject, parse, parse_as};
use fl_base::redact::Redactor;
use fl_events::{Event, EventKind};
use serde_json::Value;

/// Masks every key in the texts of an event. An event without one stays as it is.
pub(crate) fn clean_event(event: Event, redactor: &Redactor) -> Event {
    let Ok(text) = serde_json::to_string(&event) else {
        return event;
    };
    let Cow::Owned(masked) = redactor.string(&text) else {
        return event;
    };
    if let Ok(clean) = parse_as::<Event>(&masked) {
        return clean;
    }
    // A mask took the place of an id or a name of a fixed form: the event is kept with the mask.
    let object = match parse(&masked) {
        Ok(Value::Object(object)) => object,
        _ => JsonObject::new(),
    };
    Event {
        session_id: event.session_id,
        kind: EventKind::Unknown(object),
    }
}
