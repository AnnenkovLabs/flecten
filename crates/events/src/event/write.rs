use serde::{Serialize, Serializer};

use super::kind::BodyDef;
use super::{Event, EventKind};

struct Body<'a>(&'a EventKind);

impl Serialize for Body<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        BodyDef::serialize(self.0, serializer)
    }
}

/// Flattening on the way out copies nothing.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Line<'a> {
    r#type: &'a str,
    #[serde(skip_serializing_if = "str::is_empty")]
    session_id: &'a str,
    #[serde(flatten)]
    body: Body<'a>,
}

impl Serialize for Event {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        if let EventKind::Unknown(object) = &self.kind {
            return object.serialize(serializer);
        }
        Line {
            r#type: self.name(),
            session_id: &self.session_id,
            body: Body(&self.kind),
        }
        .serialize(serializer)
    }
}
