//! What a script says on its output: text for the reader, and messages between the lines.

use fl_base::json::parse;
use serde_json::Value;

use super::runner::RPC_PREFIX;

/// Everything a script told, apart from its calls.
#[derive(Default)]
pub(super) struct Told {
    pub lines: Vec<String>,
    /// The value it returned. The inner one is missing for a value that JSON has no form for.
    pub value: Option<Option<Value>>,
    pub error: Option<String>,
}

/// A request of the script that waits for an answer.
pub(super) struct Call {
    pub id: Value,
    pub method: String,
    pub params: Value,
}

impl Told {
    /// Takes a line of the output. A call in it is for the caller to answer.
    pub fn take(&mut self, line: &str) -> Option<Call> {
        let Some(at) = line.find(RPC_PREFIX) else {
            self.lines.push(line.to_owned());
            return None;
        };
        // The script may have written the start of the line without ending it.
        if at > 0 {
            self.lines.push(line[..at].to_owned());
        }
        let Ok(message) = parse(&line[at + RPC_PREFIX.len()..]) else {
            self.lines.push(line[at..].to_owned());
            return None;
        };
        let Value::Object(mut message) = message else {
            return None;
        };
        match message.get("type").and_then(Value::as_str) {
            Some("return") => self.value = Some(message.remove("value")),
            Some("error") => {
                let text = message.get("error").and_then(Value::as_str);
                let number = |key| {
                    message
                        .get(key)
                        .and_then(Value::as_u64)
                        .filter(|&at| at >= 1)
                };
                let text = text.unwrap_or("Script error");
                self.error = Some(match (number("line"), number("col")) {
                    (Some(line), Some(column)) => {
                        format!("Error at snippet line {line}:{column}: {text}")
                    }
                    (Some(line), None) => format!("Error at snippet line {line}: {text}"),
                    _ => text.to_owned(),
                });
            }
            _ => {
                let id = message.remove("id").filter(Value::is_number)?;
                let Some(Value::String(method)) = message.remove("method") else {
                    return None;
                };
                let params = message.remove("params").unwrap_or_default();
                return Some(Call { id, method, params });
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn messages_are_told_apart_from_output() {
        let mut told = Told::default();
        assert!(told.take("plain").is_none());
        let call = told.take(&format!(
            "no end{RPC_PREFIX}{{\"id\":3,\"method\":\"read\",\"params\":{{\"path\":\"a\"}}}}"
        ));
        let call = call.expect("a call");
        assert_eq!((call.id, call.method.as_str()), (json!(3), "read"));
        assert_eq!(call.params, json!({ "path": "a" }));
        assert!(told.take(&format!("{RPC_PREFIX}{{broken")).is_none());
        assert_eq!(
            told.lines,
            ["plain", "no end", &format!("{RPC_PREFIX}{{broken")]
        );
        told.take(&format!(
            "{RPC_PREFIX}{{\"type\":\"return\",\"value\":null}}"
        ));
        assert_eq!(told.value, Some(Some(Value::Null)));
        told.take(&format!(
            "{RPC_PREFIX}{{\"type\":\"error\",\"error\":\"bad\",\"line\":2}}"
        ));
        assert_eq!(told.error.as_deref(), Some("Error at snippet line 2: bad"));
    }
}
