//! Fits the parts of a system prompt into a token cap.

use std::sync::Arc;

use fl_base::utf16;
use fl_ports::PromptTextPart;

use crate::tokenizer::estimate_tokens;
use crate::types::{PROFILE_4, TokenProfile};

/// The cap when the settings name none.
pub const DEFAULT_PROMPT_BUDGET_TOKENS: u64 = 32_000;
const MIN_TRIMMED_PART_CHARS: usize = 160;
const TRIMMED_MARKER_RESERVE: usize = 96;

/// The cache-stable start of a system prompt and its changing end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemParts {
    pub static_text: String,
    pub dynamic_text: String,
}

/// Splits assembled prompt blocks; without both kinds the whole `system` is static.
pub fn split_system_parts(system: &str, parts: &[PromptTextPart]) -> SystemParts {
    let join = |dynamic: bool| {
        parts
            .iter()
            .filter(|part| part.dynamic == dynamic)
            .map(|part| fl_base::strings::trim(&part.text))
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n")
    };
    let (static_text, dynamic_text) = (join(false), join(true));
    if static_text.is_empty() || dynamic_text.is_empty() {
        return SystemParts {
            static_text: system.to_owned(),
            dynamic_text: String::new(),
        };
    }
    SystemParts {
        static_text,
        dynamic_text,
    }
}

/// Shrinks a text to the given characters, never below what must stay visible.
pub type FitText = Arc<dyn Fn(usize) -> String + Send + Sync>;

/// A part of a system prompt with its place in the budget.
#[derive(Clone, Default)]
pub struct PromptBudgetPart {
    pub id: String,
    pub part: PromptTextPart,
    pub required: bool,
    /// Counted against the cap but sent outside the prompt, as tool schemas are.
    pub external: bool,
    pub fit: Option<FitText>,
}

/// What became of one part.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PromptBudgetSectionResult {
    pub id: String,
    pub tokens: u64,
    pub chars: usize,
    pub required: bool,
    pub external: bool,
    pub trimmed: bool,
    pub omitted: bool,
}

/// The fitted prompt.
#[derive(Debug, Clone, Default)]
pub struct PromptBudgetResult {
    pub text: String,
    pub blocks: Vec<PromptTextPart>,
    pub parts: Vec<PromptBudgetSectionResult>,
    pub tokens: u64,
    pub visible_tokens: u64,
    pub external_tokens: u64,
    pub trimmed: Vec<String>,
    pub omitted: Vec<String>,
    pub over_budget: bool,
}

/// Fits the parts into the cap (`None` or zero is the default): required parts stay whole, optional
/// ones are trimmed or omitted in order. Room is shared in characters and then measured in tokens;
/// when the text is denser than the profile, the optional room shrinks and is filled again.
pub fn prompt_budget(
    parts: &[PromptBudgetPart],
    max_tokens: Option<u64>,
    profile: Option<TokenProfile>,
) -> PromptBudgetResult {
    let profile = profile.unwrap_or(PROFILE_4);
    let cap = max_tokens
        .filter(|cap| *cap > 0)
        .unwrap_or(DEFAULT_PROMPT_BUDGET_TOKENS);
    let mut scale = 1.0;
    let mut result = fit(parts, cap, scale, profile);
    let fixed: u64 = result
        .parts
        .iter()
        .filter(|part| part.required)
        .map(|part| part.tokens)
        .sum();
    for _ in 0..4 {
        let cuttable = result
            .parts
            .iter()
            .any(|part| !part.required && !part.omitted && part.chars > 0);
        if result.tokens <= cap || !cuttable {
            break;
        }
        let flexible = result.tokens as f64 - fixed as f64;
        let room = cap as f64 - fixed as f64;
        scale *= if room > 0.0 && flexible > 0.0 {
            room / flexible * 0.98
        } else {
            0.0
        };
        result = fit(parts, cap, scale, profile);
    }
    result
}

#[derive(Default)]
struct Visible {
    fixed: Vec<PromptTextPart>,
    dynamic: Vec<PromptTextPart>,
    chars: usize,
}

impl Visible {
    fn separator(&self) -> usize {
        if self.fixed.is_empty() && self.dynamic.is_empty() {
            0
        } else {
            2
        }
    }

    fn push(&mut self, text: String, like: &PromptTextPart) {
        self.chars += utf16::len(&text) + self.separator();
        let part = PromptTextPart {
            text,
            ..like.clone()
        };
        if part.dynamic {
            self.dynamic.push(part);
        } else {
            self.fixed.push(part);
        }
    }

    fn note(&mut self, text: String) {
        let like = PromptTextPart {
            english: true,
            ..PromptTextPart::default()
        };
        self.push(text, &like);
    }
}

/// One pass: `scale` shrinks the character room of the optional parts.
fn fit(
    parts: &[PromptBudgetPart],
    cap: u64,
    scale: f64,
    profile: TokenProfile,
) -> PromptBudgetResult {
    let cap_chars = (cap as f64 * profile.chars_per_token) as usize;
    let mut visible = Visible::default();
    let mut result = PromptBudgetResult::default();
    let mut external_chars = 0;
    let section = |part: &PromptBudgetPart, text: &str| PromptBudgetSectionResult {
        id: part.id.clone(),
        tokens: estimate_tokens(text, profile).tokens,
        chars: utf16::len(text),
        required: part.required,
        external: part.required && part.external,
        ..PromptBudgetSectionResult::default()
    };

    for part in parts.iter().filter(|part| part.required) {
        let text = fl_base::strings::trim(&part.part.text);
        let entry = section(part, text);
        if part.external {
            external_chars += entry.chars;
            result.external_tokens += entry.tokens;
        } else if !text.is_empty() {
            visible.push(text.to_owned(), &part.part);
        }
        result.parts.push(entry);
    }

    let required_chars = visible.chars + external_chars;
    let required_tokens: u64 = result.parts.iter().map(|part| part.tokens).sum();
    result.over_budget = required_chars > cap_chars || required_tokens > cap;
    let mut remaining = (cap_chars.saturating_sub(required_chars) as f64 * scale).floor() as usize;

    // Installed skills and servers stay visible, so room for their shortest form is kept aside.
    let shortest = |part: &PromptBudgetPart| part.fit.as_ref().map_or(0, |fit| utf16::len(&fit(0)));
    let optional = || parts.iter().filter(|part| !part.required);
    let mut reserved: usize = optional().map(shortest).sum();

    for part in optional() {
        let text = fl_base::strings::trim(&part.part.text);
        if text.is_empty() {
            result.parts.push(section(part, text));
            continue;
        }
        let separator = visible.separator();
        reserved -= shortest(part);
        let free = remaining.saturating_sub(reserved);
        let length = utf16::len(text);
        let (kept, taken, trimmed) = if length + separator <= free {
            (text.to_owned(), length, false)
        } else if let Some(fit) = &part.fit {
            let shrunk = fit(free.saturating_sub(separator));
            let shrunk = fl_base::strings::trim(&shrunk).to_owned();
            let taken = utf16::len(&shrunk);
            (shrunk, taken, true)
        } else if free >= separator + TRIMMED_MARKER_RESERVE + MIN_TRIMMED_PART_CHARS {
            let head = utf16::head(text, free - separator - TRIMMED_MARKER_RESERVE);
            let removed = length - utf16::len(head);
            let kept =
                format!("{head}\n\n[... {removed} chars omitted to fit the prompt budget ...]");
            let taken = utf16::len(&kept);
            (kept, taken, true)
        } else {
            result.omitted.push(part.id.clone());
            result.parts.push(PromptBudgetSectionResult {
                id: part.id.clone(),
                omitted: true,
                ..PromptBudgetSectionResult::default()
            });
            continue;
        };
        remaining = remaining.saturating_sub(taken + separator);
        if trimmed {
            result.trimmed.push(part.id.clone());
        }
        let mut entry = section(part, &kept);
        entry.external = false;
        entry.trimmed = trimmed;
        result.parts.push(entry);
        visible.push(kept, &part.part);
    }

    if !result.omitted.is_empty() {
        let omitted = result.omitted.join(", ");
        visible.note(format!("<!-- prompt budget omitted: {omitted} -->"));
    }
    if result.over_budget {
        visible.note(
            "<!-- prompt budget exceeded: required rules and tool schemas were kept whole -->"
                .to_owned(),
        );
    }

    result.blocks = visible.fixed;
    result.blocks.append(&mut visible.dynamic);
    result.text = result
        .blocks
        .iter()
        .map(|part| part.text.as_str())
        .collect::<Vec<_>>()
        .join("\n\n");
    result.visible_tokens = estimate_tokens(&result.text, profile).tokens;
    result.tokens = result.visible_tokens + result.external_tokens;
    result
}
