//! Windows: a launch plan arrives on stdin only.

use fl_base::Result;
use serde_json::Value;

pub(super) struct Channel;

impl Channel {
    pub fn inherited() -> Result<Option<Self>> {
        Ok(None)
    }

    pub fn offer(_command: &mut tokio::process::Command) -> Result<Option<(Self, ())>> {
        Ok(None)
    }

    pub async fn receive(&mut self) -> Option<Value> {
        None
    }

    pub async fn send(&mut self, _value: &Value) -> Result<()> {
        Ok(())
    }
}
