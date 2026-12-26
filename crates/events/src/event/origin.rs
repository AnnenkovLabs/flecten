//! What a chat of Lines adds to the events of an ordinary one.

use fl_proto::str_enum;
use fl_proto_services::lines::LinesMessageOrigin;
use serde::{Deserialize, Serialize};

str_enum!(
    /// Marks a run that a line started for a task of its own.
    StartedByLine { Lines = "lines" }
);

/// Where the message of a run came from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum MessageOrigin {
    /// The run is a task of a line.
    Line(StartedByLine),
    /// The person wrote to a line.
    Person(LinesMessageOrigin),
}
