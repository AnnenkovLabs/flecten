//! Reasoning that a server without a reasoning parser leaves at the start of the answer, between
//! `<think>` and `</think>`. A model says so with the `thinkTags` setting.

const OPEN: &str = "<think>";
const CLOSE: &str = "</think>";

#[derive(Default)]
pub(super) enum ThinkTags {
    /// The answer is passed on as it is.
    #[default]
    Off,
    /// Not yet known whether the answer opens a block; what came so far.
    Opening(String),
    /// In the block; the end of the last piece, which may be a part of the closing tag.
    Inside(String),
}

impl ThinkTags {
    pub fn new(is_on: bool) -> Self {
        if is_on {
            Self::Opening(String::new())
        } else {
            Self::Off
        }
    }

    /// The reasoning and the answer in one more piece of content.
    pub fn split(&mut self, piece: String) -> (String, String) {
        match std::mem::take(self) {
            Self::Off => (String::new(), piece),
            Self::Opening(mut seen) => {
                seen.push_str(&piece);
                let start = seen.trim_start();
                if let Some(rest) = start.strip_prefix(OPEN) {
                    let rest = rest.to_owned();
                    *self = Self::Inside(String::new());
                    self.split(rest)
                } else if OPEN.starts_with(start) {
                    *self = Self::Opening(seen);
                    (String::new(), String::new())
                } else {
                    (String::new(), seen)
                }
            }
            Self::Inside(mut held) => {
                held.push_str(&piece);
                if let Some(at) = held.find(CLOSE) {
                    let answer = held.split_off(at + CLOSE.len());
                    held.truncate(at);
                    return (held, answer);
                }
                // The tag is ASCII, so a suffix that starts it also starts at a char boundary.
                let kept = (1..CLOSE.len())
                    .rev()
                    .find(|&length| held.ends_with(&CLOSE[..length]))
                    .unwrap_or(0);
                *self = Self::Inside(held.split_off(held.len() - kept));
                (held, String::new())
            }
        }
    }

    /// What is still held when the answer ends.
    pub fn rest(&mut self) -> (String, String) {
        match std::mem::take(self) {
            Self::Off => (String::new(), String::new()),
            Self::Opening(seen) => (String::new(), seen),
            Self::Inside(held) => (held, String::new()),
        }
    }
}
