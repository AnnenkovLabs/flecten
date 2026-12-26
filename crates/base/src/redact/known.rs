use std::sync::Arc;

use super::mask::MASK;
use super::{Redactor, secrets};

/// Masks known secrets in text that arrives in pieces, before anything splits it into words: a
/// secret can contain spaces.
pub(super) struct KnownSecrets {
    known: Vec<String>,
    registered: Arc<[String]>,
    redactor: Redactor,
    /// Text that may be the beginning of a secret.
    pending: String,
}

impl KnownSecrets {
    pub fn new(known: &[String]) -> Self {
        Self {
            known: known.to_vec(),
            registered: secrets::registered(),
            redactor: Redactor::new(known),
            pending: String::new(),
        }
    }

    pub fn redactor(&self) -> &Redactor {
        &self.redactor
    }

    /// The bytes of the longest secret.
    pub fn longest(&self) -> usize {
        self.redactor.secrets.first().map_or(0, String::len)
    }

    /// Gives the text that cannot be the beginning of a secret any more. Secrets registered since
    /// the last piece count from here on.
    pub fn push(&mut self, text: &str) -> String {
        let registered = secrets::registered();
        if !Arc::ptr_eq(&registered, &self.registered) {
            self.registered = registered;
            self.redactor = Redactor::new(&self.known);
        }
        self.pending.push_str(text);
        self.mask(false)
    }

    pub fn finish(&mut self) -> String {
        self.mask(true)
    }

    fn mask(&mut self, is_complete: bool) -> String {
        let text = std::mem::take(&mut self.pending);
        let secrets = &self.redactor.secrets;
        if secrets.is_empty() {
            return text;
        }
        let mut output = String::with_capacity(text.len());
        let mut rest = text.as_str();
        while !rest.is_empty() {
            let is_start = |char: char| secrets.iter().any(|secret| secret.starts_with(char));
            let start = rest.find(is_start).unwrap_or(rest.len());
            output.push_str(&rest[..start]);
            rest = &rest[start..];
            let can_grow = |secret: &String| secret.len() > rest.len() && secret.starts_with(rest);
            if !is_complete && !rest.is_empty() && secrets.iter().any(can_grow) {
                rest.clone_into(&mut self.pending);
                break;
            }
            if let Some(secret) = secrets
                .iter()
                .find(|secret| rest.starts_with(secret.as_str()))
            {
                output.push_str(MASK);
                rest = &rest[secret.len()..];
            } else if let Some(char) = rest.chars().next() {
                output.push(char);
                rest = &rest[char.len_utf8()..];
            }
        }
        output
    }
}
