//! Chats: one agent, or a Talker who speaks with the user and a Worker who does the work.
//!
//! A chat of two is two sessions behind one [`fl_ports::SessionHandle`]. Everything that changes
//! what they share runs as a step of one mailbox, in the order it came, and no step waits. Sessions,
//! Twin and the watch over the Worker call from their own tasks, so they only post steps.
//!
//! The assignment, with the phase the clients see:
//!
//! ```text
//!  user, Twin <--> Talker --worker(start)--> running <-- steer, resume, restart --+
//!                   ^  ^                     |  |                                 |
//!                   |  +- notices, questions +  +--> reviewing --> unconfirmed, stopped, error
//!                   |                                    |
//!                   +------------ result ------------ accepted
//! ```
//!
//! - One run of the Worker at a time; `start` answers at once. Directions for a busy Worker go into
//!   his run and open every criterion again. When the user only says to go on, unfinished work
//!   resumes without the Talker.
//! - A finished run is accepted when no criterion is open. Twin starts to look at it, but nobody
//!   waits for him: what he objects to comes to the Talker like a message of the user.
//! - The result goes to the Talker as a notice. An idle Talker is woken for it, a busy one takes it
//!   between two of his turns. Work that was cut off wakes nobody.
//! - `stop` ends the run, the look of Twin and both sessions, and mutes the Talker until the next
//!   message. A stop of the Worker alone leaves the Talker.
//! - A change of options makes the options of both halves again. Commands that depend on them wait;
//!   stops and answers of the user do not.

mod acceptance;
mod accounting;
mod child_agents;
mod conversation;
mod guard;
mod mailbox;
mod open;
mod options;
mod outlet;
mod parts;
mod question;
mod routing;
mod single;
mod task_progress;
mod twin;
mod worker;

pub use accounting::{account_twin_usage, conversation_budget};
pub use child_agents::{ChildAgents, Subagents};
pub use conversation::{ConfigureRoles, ConversationSetup, RoleOptions, create_conversation};
pub use guard::AssertStays;
pub use open::{ChatOpener, ChatOptions, MovedNotice};
pub use parts::{ChatParts, MarkDelegation};
pub use question::{AskModel, QuestionTurn};
pub use single::{BindOptions, SingleSetup, create_single};
pub use twin::{ReviewOutcome, SendCommand, TwinDriver, TwinHost};
pub use worker::tool::{ExecuteWorker, WorkerAttachment, WorkerRequest};
