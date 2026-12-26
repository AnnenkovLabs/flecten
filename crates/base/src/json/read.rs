//! A JSON value of untrusted origin as a type.

use std::fmt;

use serde::de::{DeserializeOwned, DeserializeSeed};
use serde_json::Value;

use super::reader::{Reader, Refusal};
use crate::Error;

/// The largest whole number that a float holds exactly, with all smaller ones.
const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;

/// Why a value was rejected. `path` is dotted ("models.1.id"), empty for the whole value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Issue {
    pub path: String,
    pub message: String,
}

impl Issue {
    /// An issue at `key` below `path`.
    pub fn at(path: &str, key: &str, message: impl Into<String>) -> Issue {
        Issue {
            path: join(path, key),
            message: message.into(),
        }
    }
}

impl fmt::Display for Issue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.path.is_empty() {
            f.write_str(&self.message)
        } else {
            write!(f, "{}: {}", self.path, self.message)
        }
    }
}

impl std::error::Error for Issue {}

impl From<Issue> for Error {
    fn from(issue: Issue) -> Self {
        Self::invalid(issue.to_string())
    }
}

/// Appends a segment to an issue path.
pub fn join(path: &str, key: &str) -> String {
    match (path.is_empty(), key.is_empty()) {
        (_, true) => path.to_owned(),
        (true, false) => key.to_owned(),
        (false, false) => format!("{path}.{key}"),
    }
}

/// Reads a value into a type. A refusal says where in the value the fault is.
pub fn read<T: DeserializeOwned>(value: Value) -> Result<T, Issue> {
    read_at("", value)
}

/// `read` for the value that a larger one holds at `path`.
pub fn read_at<T: DeserializeOwned>(path: &str, mut value: Value) -> Result<T, Issue> {
    whole_numbers(&mut value);
    T::deserialize(Reader(value)).map_err(|refusal| issue(path, refusal))
}

/// `read` with a seed, and with numbers as they are.
pub fn read_seed<S: DeserializeSeed<'static>>(seed: S, value: Value) -> Result<S::Value, Issue> {
    seed.deserialize(Reader(value))
        .map_err(|refusal| issue("", refusal))
}

/// `serde_json::from_value`, which adds the code of the type to the program once more.
pub fn from_value<T: DeserializeOwned>(value: Value) -> serde_json::Result<T> {
    T::deserialize(Reader(value)).map_err(|refusal| refusal.into_parts().1)
}

/// `serde_json::from_str` for a type of many fields. A direct read is faster, but adds the code of
/// the type to the program once more.
pub fn from_str<T: DeserializeOwned>(text: &str) -> serde_json::Result<T> {
    from_value(serde_json::from_str(text)?)
}

/// `from_str` for bytes.
pub fn from_slice<T: DeserializeOwned>(bytes: &[u8]) -> serde_json::Result<T> {
    from_value(serde_json::from_slice(bytes)?)
}

fn issue(path: &str, refusal: Refusal) -> Issue {
    let (steps, error) = refusal.into_parts();
    Issue {
        path: steps
            .iter()
            .fold(path.to_owned(), |path, step| join(&path, step)),
        message: error.to_string(),
    }
}

/// Writes `3.0` as `3`. JSON of other programs has both for a whole number, and a type takes one.
pub fn whole_numbers(value: &mut Value) {
    match value {
        Value::Number(number) if number.is_f64() => {
            let whole = number
                .as_f64()
                .filter(|value| value.fract() == 0.0 && value.abs() <= MAX_SAFE_INTEGER);
            if let Some(whole) = whole {
                *value = (whole as i64).into();
            }
        }
        Value::Array(items) => items.iter_mut().for_each(whole_numbers),
        Value::Object(fields) => fields.values_mut().for_each(whole_numbers),
        _ => {}
    }
}
