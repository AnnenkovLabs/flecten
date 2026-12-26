//! App commands as the tools call them: JSON in, typed fields out.

use fl_base::json::JsonObject;
use fl_base::{Error, Result};
use fl_ports::CommandBus;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::host::AgentHost;

impl AgentHost {
    /// Runs a command with the fields of `args`, an object.
    pub(crate) async fn call(&self, name: &str, args: Value) -> Result<JsonObject> {
        let args = match args {
            Value::Object(fields) => fields,
            _ => JsonObject::new(),
        };
        Ok(self.command(name, args).await?.unwrap_or_default())
    }

    /// Runs a command and reads one field of its reply.
    pub(crate) async fn read<T: DeserializeOwned>(
        &self,
        name: &str,
        args: Value,
        field: &str,
    ) -> Result<T> {
        let mut reply = self.call(name, args).await?;
        let value = reply.remove(field).unwrap_or(Value::Null);
        fl_base::json::from_value(value)
            .map_err(|error| Error::internal(format!("{name} answered without {field}: {error}")))
    }
}
