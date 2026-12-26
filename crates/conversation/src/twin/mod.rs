//! Twin in a chat: he learns from what the user does, and looks at the work in the user's place.

mod dispatch;
mod driver;
mod look;
mod recorder;

pub use driver::{ReviewOutcome, SendCommand, TwinDriver, TwinHost};
