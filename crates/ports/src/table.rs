//! Commands with the code that answers them. Each feature makes a table and the app merges them.

use std::collections::BTreeMap;
use std::sync::Arc;

use fl_base::json::JsonObject;
use fl_base::{BoxFuture, Error, Result};
use serde_json::Value;

use crate::CommandInput;

/// Fields of the response. `None` answers only a command that has a request id.
pub type Reply = Option<JsonObject>;

/// Answers one command.
pub trait Handler: Send + Sync {
    fn call(&self, input: CommandInput) -> BoxFuture<'static, Result<Reply>>;
}

impl<F> Handler for F
where
    F: Fn(CommandInput) -> BoxFuture<'static, Result<Reply>> + Send + Sync,
{
    fn call(&self, input: CommandInput) -> BoxFuture<'static, Result<Reply>> {
        self(input)
    }
}

/// A reply out of `json!({ ... })`.
pub fn reply(value: Value) -> Result<Reply> {
    match value {
        Value::Object(fields) => Ok(Some(fields)),
        _ => Err(Error::internal("A reply has to be an object.")),
    }
}

/// Handlers by the name of their command.
#[derive(Clone, Default)]
pub struct CommandTable {
    handlers: BTreeMap<&'static str, Arc<dyn Handler>>,
}

impl CommandTable {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a handler; it takes the place of an earlier one with the same name.
    pub fn on(&mut self, name: &'static str, handler: Arc<dyn Handler>) -> &mut Self {
        self.handlers.insert(name, handler);
        self
    }

    /// Adds another table. Two features with the same command are a defect.
    pub fn merge(&mut self, other: CommandTable) -> Result<()> {
        if let Some(name) = other
            .handlers
            .keys()
            .find(|name| self.handlers.contains_key(*name))
        {
            return Err(Error::internal(format!(
                "Two features answer the command \"{name}\"."
            )));
        }
        self.handlers.extend(other.handlers);
        Ok(())
    }

    pub fn contains(&self, name: &str) -> bool {
        self.handlers.contains_key(name)
    }

    /// All names in alphabetical order.
    pub fn names(&self) -> Vec<&'static str> {
        self.handlers.keys().copied().collect()
    }

    /// Answers a command; an unknown one is an error.
    pub fn call(&self, input: CommandInput) -> BoxFuture<'static, Result<Reply>> {
        match self.handlers.get(input.kind()) {
            Some(handler) => handler.call(input),
            None => {
                let error = Error::invalid(format!("unknown command: {}", input.kind()));
                Box::pin(async move { Err(error) })
            }
        }
    }
}
