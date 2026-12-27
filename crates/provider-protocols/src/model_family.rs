//! Version numbers read from model ids, for models whose settings do not state the behavior.

use fl_base::strings::trim;

const ANTHROPIC_FAMILIES: [&str; 5] = ["opus", "sonnet", "haiku", "fable", "mythos"];

/// A longer number in an id is a date.
const MAX_PART: u64 = 99;

/// A version in a model id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ModelVersion {
    pub major: u64,
    /// Absent when the id has no minor part. A snapshot date can stand in its place.
    pub minor: Option<u64>,
}

impl ModelVersion {
    /// Whether this is `major.minor` or later. A snapshot date is not a minor version.
    pub(crate) fn at_least(self, major: u64, minor: u64) -> bool {
        let actual = self.minor.filter(|minor| *minor <= MAX_PART).unwrap_or(0);
        (self.major, actual) >= (major, minor)
    }
}

/// The digits that `text` starts with, as a number, and what follows them.
pub(crate) fn leading_number(text: &str) -> Option<(u64, &str)> {
    let end = text
        .bytes()
        .position(|byte| !byte.is_ascii_digit())
        .unwrap_or(text.len());
    let (digits, rest) = text.split_at(end);
    (end > 0).then(|| (digits.parse().unwrap_or(u64::MAX), rest))
}

/// Where each `needle` starts in `text`, also inside another one, and what follows it.
pub(crate) fn after_each<'a>(
    text: &'a str,
    needle: &'a str,
) -> impl Iterator<Item = (usize, &'a str)> {
    text.char_indices()
        .filter_map(move |(at, _)| Some((at, text[at..].strip_prefix(needle)?)))
}

/// `family-N`, `family-N-M` or `family-N.M`, like `sonnet-4-5` or `opus-4.7`. A snapshot date
/// there, as in `claude-3-5-sonnet-20241022`, is not a version.
fn after_family(id: &str, family: &str) -> Option<(usize, ModelVersion)> {
    after_each(id, &format!("{family}-")).find_map(|(at, rest)| {
        let (major, rest) = leading_number(rest).filter(|(major, _)| *major <= MAX_PART)?;
        let minor = rest
            .strip_prefix(['-', '.'])
            .and_then(leading_number)
            .map(|(minor, _)| minor);
        Some((at, ModelVersion { major, minor }))
    })
}

/// The leftmost `family-N[-M]` in the id, with the family it names.
pub(crate) fn claude_family(model_id: &str) -> Option<(&'static str, ModelVersion)> {
    let id = model_id.to_lowercase();
    ANTHROPIC_FAMILIES
        .iter()
        .filter_map(|family| after_family(&id, family).map(|(at, version)| (at, *family, version)))
        .min_by_key(|(at, ..)| *at)
        .map(|(_, family, version)| (family, version))
}

/// `claude-N[-M]-family`, the older order, like `claude-3-5-sonnet-20241022`.
pub(crate) fn version_first(model_id: &str) -> Option<ModelVersion> {
    let id = model_id.to_lowercase();
    let is_family = |text: &str| {
        ANTHROPIC_FAMILIES
            .iter()
            .any(|family| text.starts_with(family))
    };
    after_each(&id, "claude-").find_map(|(_, rest)| {
        let (major, rest) = leading_number(rest)?;
        let is_dash = rest.starts_with('-');
        let rest = rest.strip_prefix(['-', '.'])?;
        if let Some((minor, tail)) = leading_number(rest)
            && tail.strip_prefix('-').is_some_and(is_family)
        {
            let minor = Some(minor);
            return Some(ModelVersion { major, minor });
        }
        (is_dash && is_family(rest)).then_some(ModelVersion { major, minor: None })
    })
}

/// The version of a Claude model, whichever way its id is written.
pub(crate) fn claude_version(model_id: &str) -> Option<ModelVersion> {
    claude_family(model_id)
        .map(|(_, version)| version)
        .or_else(|| version_first(model_id))
}

fn leaf(model_id: &str) -> String {
    let id = trim(model_id).to_lowercase();
    id.rsplit('/').next().map(str::to_owned).unwrap_or(id)
}

/// N of an OpenAI `gpt-N...` id.
pub(crate) fn gpt_major(model_id: &str) -> Option<u64> {
    let leaf = leaf(model_id);
    leading_number(leaf.strip_prefix("gpt-")?).map(|(major, _)| major)
}

/// N of a Google `gemini-N...` id.
pub(crate) fn gemini_major(model_id: &str) -> Option<u64> {
    let leaf = leaf(model_id);
    leading_number(leaf.strip_prefix("gemini-")?).map(|(major, _)| major)
}

/// OpenAI reasoning families take `max_completion_tokens`: gpt-5 and later, o1 to o9.
pub(crate) fn uses_completion_tokens(model_id: &str) -> bool {
    let leaf = leaf(model_id);
    let leaf = trim(&leaf);
    let is_o = |rest: &str| rest.starts_with(|digit| ('1'..='9').contains(&digit));
    ["gpt-5", "gpt-6", "gpt-7"]
        .iter()
        .any(|prefix| leaf.starts_with(prefix))
        || leaf.strip_prefix('o').is_some_and(is_o)
}
