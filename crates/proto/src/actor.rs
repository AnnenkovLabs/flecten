//! Who wrote a message.

use crate::str_enum;

str_enum!(
    /// The person, their Twin, or the agent of another chat.
    Actor { User = "user", Twin = "twin", Agent = "agent" }
);

/// Only the person's own words carry their authority, memory and prompt history.
pub fn is_human(actor: Option<Actor>) -> bool {
    matches!(actor, None | Some(Actor::User))
}
