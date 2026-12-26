//! JSON as the rest of the product reads and writes it.

use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

use crate::Result;

mod model;
mod number;
mod read;
mod reader;
mod repair;
mod schema;
mod shared;
mod stringify;

pub use model::{parse_model_json, parse_tool_args, unwrap_tool_object};
pub use number::{js_f64, js_f64_opt, js_number, to_fixed};
pub use read::{
    Issue, from_slice, from_str, from_value, join, read, read_at, read_seed, whole_numbers,
};
pub use repair::replace_lone_surrogates;
pub use schema::{flatten_root_object, json_pointer};
pub use shared::SharedObject;
pub use stringify::{quote, stringify, stringify_pretty};

pub type JsonObject = Map<String, Value>;

/// Parses JSON of any origin. JavaScript can write half of a surrogate pair as an escape; it
/// becomes U+FFFD here instead of making the whole text unreadable.
pub fn parse(text: &str) -> Result<Value> {
    serde_json::from_str(text).or_else(|error| match replace_lone_surrogates(text) {
        Some(repaired) => Ok(serde_json::from_str(&repaired)?),
        None => Err(error.into()),
    })
}

/// `parse` into a type.
pub fn parse_as<T: DeserializeOwned>(text: &str) -> Result<T> {
    Ok(from_value(parse(text)?)?)
}
