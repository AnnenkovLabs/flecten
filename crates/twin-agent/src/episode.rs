//! One finished stretch of work as something to learn from.

use fl_base::hash::sha256_hex;
use fl_base::strings::trim;
use fl_base::{time, utf16};
use fl_proto_services::twin::{TwinEpisode, TwinSourceId};
use fl_twin_data::{SourceMessage, clip_words};

use crate::answer::cleaned;

/// Units of the work around the words.
const CONTEXT: usize = 4000;

/// The words of the user, without credentials, with the work around them. Nothing when they teach
/// nothing: known ones, and short words without any work before them. After work, even "no"
/// means something.
pub(crate) fn episode_message(
    episode: &TwinEpisode,
    secrets: &[String],
    processed: &[String],
) -> Option<SourceMessage> {
    let said = clip_words(&cleaned(&episode.text, secrets));
    let text = trim(&said);
    let around = |value: &Option<String>| {
        let value = value.as_deref().filter(|value| !trim(value).is_empty())?;
        Some(cleaned(utf16::tail(value, CONTEXT), secrets))
    };
    let before = around(&episode.before);
    let preceding_assistant = around(&episode.preceding_assistant);
    let has_work = before.is_some() || preceding_assistant.is_some();
    if text.is_empty() || !has_work && utf16::len(text) < 12 {
        return None;
    }
    let digest = match &before {
        Some(before) => sha256_hex(format!("{text}\n{before}").as_bytes()),
        None => sha256_hex(text.as_bytes()),
    };
    if processed.contains(&digest) {
        return None;
    }
    let session = &episode.session_id;
    let reference = episode.reference.clone();
    Some(SourceMessage {
        id: format!("source-flecten-{}", &digest[..24]),
        source_id: TwinSourceId::Flecten,
        session_id: sha256_hex(session.as_bytes())[..32].to_owned(),
        reference: reference.unwrap_or_else(|| format!("session:{session}")),
        text: text.to_owned(),
        digest,
        preceding_assistant,
        before,
        after: around(&episode.after),
        said_at: Some(time::now_ms()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_short_word_means_something_only_after_work() {
        let mut said = TwinEpisode {
            session_id: "s".to_owned(),
            text: "ужас".to_owned(),
            before: None,
            after: None,
            preceding_assistant: None,
            reference: None,
        };
        assert!(episode_message(&said, &[], &[]).is_none());
        said.before = Some("edit: path=a.css".to_owned());
        assert_eq!(episode_message(&said, &[], &[]).unwrap().text, "ужас");
        said.text = "color token: всегда accent".to_owned();
        let kept = episode_message(&said, &[], &[]).unwrap().text;
        assert!(kept.starts_with("color token: ") && !kept.contains("accent"));
    }
}
