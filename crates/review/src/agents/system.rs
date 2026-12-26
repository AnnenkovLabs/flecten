//! System prompts of review agents and the prompt of the chat that fixes findings.

use fl_base::markdown::markdown_code;
use fl_base::prompt;
use fl_base::strings::trim;
use fl_proto_services::review::{BuiltinLensId, ReviewLens};
use fl_proto_services::review_run::ReviewFinding;

use super::plan::ReviewerPlan;

const KEEP_CODE: &str = "Keep code, paths and quotes as they are.";

/// What a reviewer is told besides its role, its mode and its lenses.
pub(crate) struct ReviewerBrief<'a> {
    pub rules: &'a str,
    /// Findings the user marked as intended earlier: `file: title`.
    pub decisions: &'a [String],
    pub note: Option<&'a str>,
    pub language: Option<&'a str>,
}

fn language_name(language: Option<&str>) -> Option<&str> {
    let code = trim(language?);
    Some(match code {
        "" => return None,
        "en" => "English",
        "ru" => "Russian",
        "uk" => "Ukrainian",
        "es" => "Spanish",
        "pt-BR" => "Brazilian Portuguese",
        "ja" => "Japanese",
        "zh-Hans" => "Simplified Chinese",
        other => other,
    })
}

fn rules_section(rules: &str) -> Option<String> {
    let text = trim(rules);
    (!text.is_empty()).then(|| {
        format!(
            "## Project review rules\n\n{}",
            markdown_code(text, "markdown")
        )
    })
}

fn lens_section(lens: &ReviewLens) -> String {
    let text = match lens {
        ReviewLens::Custom {
            title,
            instructions,
            ..
        } => {
            return format!("# Lens: {title}\n\n{}", trim(instructions));
        }
        ReviewLens::Builtin { id } => match id {
            BuiltinLensId::Correctness => prompt!("review/lenses/correctness.md"),
            BuiltinLensId::Security => prompt!("review/lenses/security.md"),
            BuiltinLensId::Performance => prompt!("review/lenses/performance.md"),
            BuiltinLensId::Maintainability => prompt!("review/lenses/maintainability.md"),
            BuiltinLensId::Tests => prompt!("review/lenses/tests.md"),
            BuiltinLensId::Intent => prompt!("review/lenses/intent.md"),
            BuiltinLensId::Adversarial => prompt!("review/lenses/adversarial.md"),
            BuiltinLensId::Accessibility => prompt!("review/lenses/accessibility.md"),
            BuiltinLensId::Seo => prompt!("review/lenses/seo.md"),
            BuiltinLensId::Contracts => prompt!("review/lenses/contracts.md"),
        },
    };
    trim(&text).to_owned()
}

pub(crate) fn reviewer_system(plan: &ReviewerPlan, brief: &ReviewerBrief<'_>) -> String {
    let mode = match plan.alone {
        true => prompt!("review/mode-single.md", trim),
        false => prompt!("review/mode-panel.md", trim),
    };
    let lenses: Vec<String> = plan.lenses.iter().map(lens_section).collect();
    let mut parts = vec![
        prompt!("review/reviewer.md", trim).into_owned(),
        mode.into_owned(),
        format!("## Lenses\n\n{}", lenses.join("\n\n")),
    ];
    parts.extend(rules_section(brief.rules));
    if !brief.decisions.is_empty() {
        let items: Vec<String> = brief
            .decisions
            .iter()
            .map(|item| format!("- {item}"))
            .collect();
        parts.push(format!(
            "## Known decisions\n\nThe user marked these as intended. Do not raise them again.\n\n{}",
            items.join("\n")
        ));
    }
    if let Some(note) = brief.note.map(trim).filter(|note| !note.is_empty()) {
        parts.push(format!("## User note\n\n{note}"));
    }
    parts.push(
        "## Budget\n\nOne turn may hold several tool calls: batch them.\nAlways end with the JSON result. A run that ends without it is lost."
            .to_owned(),
    );
    if let Some(language) = language_name(brief.language) {
        parts.push(format!(
            "Write titles, bodies, suggestions and notes in {language}. {KEEP_CODE}"
        ));
    }
    parts.join("\n\n")
}

pub(crate) fn verifier_system(rules: &str, language: Option<&str>) -> String {
    let mut parts = vec![prompt!("review/verifier.md", trim).into_owned()];
    parts.extend(rules_section(rules));
    if let Some(name) = language_name(language) {
        parts.push(format!("Write reasons in {name}. {KEEP_CODE}"));
    }
    parts.join("\n\n")
}

pub(crate) fn judge_system(language: Option<&str>) -> String {
    let judge = prompt!("review/judge.md", trim);
    match language_name(language) {
        Some(name) => format!("{judge}\n\nWrite the summary in {name}."),
        None => judge.into_owned(),
    }
}

pub(crate) fn suggest_system(language: Option<&str>) -> String {
    let suggest = prompt!("review/suggest.md", trim);
    match language_name(language) {
        Some(name) => format!("{suggest}\n\nInterface language: {name}."),
        None => suggest.into_owned(),
    }
}

/// The scope finder returns paths only, so it needs no interface language.
pub(crate) fn brief_system() -> String {
    prompt!("review/brief.md", trim).into_owned()
}

/// The first message of the chat that fixes findings.
pub(crate) fn fix_handoff(findings: &[&ReviewFinding]) -> String {
    let items: Vec<String> = findings
        .iter()
        .enumerate()
        .map(|(index, finding)| {
            let mut lines = vec![
                format!("## Finding {}: {}", index + 1, finding.title),
                String::new(),
                format!("- id: {}", finding.id),
                format!(
                    "- severity: {}, confidence: {}",
                    finding.severity.as_str(),
                    finding.confidence
                ),
                format!(
                    "- location: {}:{}-{}",
                    finding.file, finding.start_line, finding.end_line
                ),
                format!("- claim: {}", finding.body),
            ];
            if let Some(fix) = finding.suggestion.as_deref().filter(|fix| !fix.is_empty()) {
                lines.push(format!("- suggested fix: {fix}"));
            }
            if !finding.evidence.is_empty() {
                lines.push("- quoted code:".to_owned());
                lines.push(markdown_code(&finding.evidence, ""));
            }
            lines.join("\n")
        })
        .collect();
    format!(
        "{}\n\n{}",
        prompt!("review/fix-handoff.md", trim),
        items.join("\n\n")
    )
}
