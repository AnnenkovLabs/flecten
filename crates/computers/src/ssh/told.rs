//! What the script tells on its standard output.

use super::*;

pub(super) fn ready_line(text: &str) -> Option<SshReady> {
    let value: Value = serde_json::from_str(text).ok()?;
    let port = u16::try_from(value.get("port")?.as_u64()?)
        .ok()
        .filter(|port| *port > 0)?;
    let code = match value.get("code")? {
        Value::Null => None,
        Value::String(code) if fl_base::utf16::len(code) == 12 => Some(code.clone()),
        _ => return None,
    };
    Some(SshReady { port, code })
}

/// What the script told on its standard output.
#[derive(Default)]
pub(super) struct Told {
    pending: String,
    pub(super) began: bool,
    pub(super) ready: Option<SshReady>,
    pub(super) refused: Option<ComputerErrorCode>,
}

impl Told {
    pub(super) fn take(&mut self, text: &str, step: &(dyn Fn(ComputerStep) + Send + Sync)) {
        let all = std::mem::take(&mut self.pending) + text;
        let mut lines: Vec<&str> = all.split('\n').collect();
        self.pending = tail(lines.pop().unwrap_or_default(), 4096).to_owned();
        for line in lines {
            // Lines without the prefix are a login banner or the like.
            let Some(line) = line.strip_prefix("flecten ") else {
                continue;
            };
            let (kind, value) = line.split_once(' ').unwrap_or((line, ""));
            let value_json = || Value::String(value.to_owned());
            match kind {
                "ready" => self.ready = ready_line(value),
                "fail" => self.refused = fl_base::json::from_value(value_json()).ok(),
                "step" => {
                    if let Ok(next) = fl_base::json::from_value::<ComputerStep>(value_json()) {
                        self.began = true;
                        step(next);
                    }
                }
                _ => {}
            }
        }
    }
}
