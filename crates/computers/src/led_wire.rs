//! What a runtime asks its daemon to lead chats on other computers: `POST /v1/computers/led`.

pub(crate) use fl_proto_services::led::{Direction, Ending, LedEntry, LedRequest, makes_sandbox};
