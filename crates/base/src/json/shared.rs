//! A JSON object that many owners hold as one copy.

use std::ops::{Deref, DerefMut};
use std::sync::Arc;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::JsonObject;

/// Copies share the object until one of them changes it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SharedObject(Arc<JsonObject>);

impl From<JsonObject> for SharedObject {
    fn from(object: JsonObject) -> Self {
        Self(Arc::new(object))
    }
}

impl Deref for SharedObject {
    type Target = JsonObject;

    fn deref(&self) -> &JsonObject {
        &self.0
    }
}

impl DerefMut for SharedObject {
    fn deref_mut(&mut self) -> &mut JsonObject {
        Arc::make_mut(&mut self.0)
    }
}

impl Serialize for SharedObject {
    fn serialize<S: Serializer>(&self, output: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(output)
    }
}

impl<'de> Deserialize<'de> for SharedObject {
    fn deserialize<D: Deserializer<'de>>(input: D) -> Result<Self, D::Error> {
        JsonObject::deserialize(input).map(Self::from)
    }
}
