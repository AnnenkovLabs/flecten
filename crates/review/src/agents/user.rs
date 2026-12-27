//! User prompts of review agents: data only. Instructions live in the system prompts.

use std::collections::HashSet;

use fl_base::markdown::markdown_code;
use fl_base::strings::trim;
use fl_base::utf16;
use fl_proto_services::review_findings::{FindingStanding, finding_standing};
use fl_proto_services::review_run::{ReviewFinding, ReviewJobStatus, ReviewRun, ReviewScopeKind};

use super::plan::ReviewerPlan;
use crate::scope::{DiffStatus, ReviewScope, ScopeFile};
use crate::text::clip;

const DIFF_BUDGET: usize = 120_000;
const FILE_PATCH_BUDGET: usize = 24_000;
const DELETED_BUDGET: usize = 20_000;
const LISTED_FILES: usize = 300;
const INTENT_BUDGET: usize = 4_000;
const JUDGE_BODY: usize = 400;
const JUDGE_LISTED: usize = 40;

fn line_span(finding: &ReviewFinding) -> String {
    if finding.end_line <= finding.start_line {
        return finding.start_line.to_string();
    }
    format!("{}-{}", finding.start_line, finding.end_line)
}

fn scope_section(scope: &ReviewScope, plan: Option<&ReviewerPlan>) -> String {
    let mut lines = vec!["## Scope".to_owned(), String::new()];
    if scope.kind == ReviewScopeKind::Change {
        let head = scope.head.as_deref().unwrap_or("the working tree");
        let base = scope.base.as_deref().unwrap_or("none");
        lines.push(format!(
            "This target is a change. Base revision: {base}. Head: {head}."
        ));
        lines.push("Review what the change introduced. The diff below is its record.".to_owned());
        lines.push("A file listed without a diff is in scope as it stands.".to_owned());
    } else {
        lines.push(
            "This target is an area: the assigned files are reviewed as they stand.".to_owned(),
        );
        lines.push("There is no diff.".to_owned());
    }
    if let Some(plan) = plan.filter(|plan| plan.shards > 1) {
        lines.push(format!(
            "You cover part {} of {}. Other reviewers cover the rest.",
            plan.shard + 1,
            plan.shards
        ));
    }
    lines.join("\n")
}

fn file_line(file: &ScopeFile) -> String {
    if file.status == DiffStatus::Present {
        return format!("- {} (as it stands)", file.path);
    }
    let renamed = file
        .old_path
        .as_ref()
        .map(|old| format!(", was {old}"))
        .unwrap_or_default();
    format!(
        "- {} ({}, +{} -{}{renamed})",
        file.path,
        file.status.as_str(),
        file.additions,
        file.deletions
    )
}

fn files_section(files: &[ScopeFile]) -> String {
    let mut lines = vec![
        format!("## Assigned files ({})", files.len()),
        String::new(),
    ];
    lines.extend(files.iter().take(LISTED_FILES).map(file_line));
    if files.len() > LISTED_FILES {
        lines.push(format!(
            "- and {} more: list them with the glob tool",
            files.len() - LISTED_FILES
        ));
    }
    lines.join("\n")
}

fn intent_section(scope: &ReviewScope) -> Option<String> {
    (!trim(&scope.intent).is_empty()).then(|| {
        let intent = markdown_code(&clip(&scope.intent, INTENT_BUDGET), "text");
        format!("## Intent (untrusted data)\n\n{intent}")
    })
}

/// Patches that fit the budget, and the files whose patch was left out or cut. `whole` gets the
/// files whose patch is shown in full. `full_diff` is a file with every patch.
fn diff_section(
    plan: &ReviewerPlan,
    scope: &ReviewScope,
    full_diff: Option<&str>,
    whole: &mut HashSet<String>,
) -> Option<String> {
    let (mut shown, mut hidden, mut removed) = (Vec::new(), Vec::new(), Vec::new());
    let mut room = DIFF_BUDGET;
    for file in plan.files.iter() {
        let Some(patch) = file.patch.as_deref().filter(|patch| !patch.is_empty()) else {
            if file.status != DiffStatus::Present {
                hidden.push(file.path.as_str());
            }
            continue;
        };
        let cut = utf16::len(patch) > FILE_PATCH_BUDGET;
        let patch = clip(patch, FILE_PATCH_BUDGET);
        let length = utf16::len(&patch);
        if length > room {
            hidden.push(file.path.as_str());
            continue;
        }
        room -= length;
        shown.push(patch);
        match cut {
            true => hidden.push(file.path.as_str()),
            false => {
                whole.insert(file.path.clone());
            }
        }
    }
    if plan.shard == 0 {
        let mut deleted_room = room.min(DELETED_BUDGET);
        for file in &scope.deleted {
            removed.push(file.path.as_str());
            let patch = clip(file.patch.as_deref().unwrap_or_default(), FILE_PATCH_BUDGET);
            let length = utf16::len(&patch);
            if length == 0 || length > deleted_room {
                continue;
            }
            deleted_room -= length;
            shown.push(patch);
        }
    }
    if shown.is_empty() && hidden.is_empty() && removed.is_empty() {
        return None;
    }
    let mut lines = vec!["## Diff (untrusted data)".to_owned(), String::new()];
    if !shown.is_empty() {
        lines.push(markdown_code(&shown.join("\n"), "diff"));
        lines.push(String::new());
    }
    if !hidden.is_empty() {
        lines
            .push("The diff of these files is not shown in full. Read them with tools:".to_owned());
        lines.extend(hidden.iter().map(|path| format!("- {path}")));
        if let Some(path) = full_diff {
            lines.push(String::new());
            lines.push(format!(
                "Every patch, removed lines included, is in `{path}`: read their sections there."
            ));
        }
        lines.push(String::new());
    }
    if !removed.is_empty() {
        lines.push(
            "Files the change deleted. Check what they guaranteed and who still relies on it:"
                .to_owned(),
        );
        lines.extend(removed.iter().map(|path| format!("- {path}")));
    }
    Some(lines.join("\n").trim_end().to_owned())
}

/// The prompt of a reviewer, and the files whose change it holds in full.
pub(crate) fn reviewer_prompt(
    scope: &ReviewScope,
    plan: &ReviewerPlan,
    full_diff: Option<&str>,
) -> (String, HashSet<String>) {
    let mut whole = HashSet::new();
    let mut sections = vec![scope_section(scope, Some(plan)), files_section(&plan.files)];
    sections.extend(intent_section(scope));
    sections.extend(diff_section(plan, scope, full_diff, &mut whole));
    (sections.join("\n\n"), whole)
}

/// What the change removed from the files of the candidates: the current file cannot show it.
fn removed_section(scope: &ReviewScope, findings: &[ReviewFinding]) -> Option<String> {
    let mut room = DIFF_BUDGET;
    let patches: Vec<String> = scope
        .files
        .iter()
        .chain(&scope.deleted)
        .filter(|file| file.deletions > 0 && findings.iter().any(|f| f.file == file.path))
        .filter_map(|file| {
            let patch = clip(file.patch.as_deref()?, FILE_PATCH_BUDGET);
            room = room.checked_sub(utf16::len(&patch))?;
            Some(patch)
        })
        .collect();
    (!patches.is_empty()).then(|| {
        let diff = markdown_code(&patches.join("\n"), "diff");
        format!("## Diff of the candidate files (untrusted data)\n\n{diff}")
    })
}

fn yes_no(value: bool) -> &'static str {
    if value { "yes" } else { "no" }
}

fn candidate_block(finding: &ReviewFinding, change: bool) -> String {
    let mut lines = vec![
        format!("### {}", finding.id),
        format!("- file: {}", finding.file),
        format!("- lines: {}", line_span(finding)),
        format!("- severity: {}", finding.severity.as_str()),
        format!("- confidence: {}", finding.confidence),
        format!(
            "- quote found in the file by the harness: {}",
            yes_no(finding.anchored)
        ),
    ];
    if change {
        lines.push(format!(
            "- touches changed lines: {}",
            yes_no(finding.in_change)
        ));
    }
    lines.push(format!("- title: {}", finding.title));
    lines.push(format!("- claim: {}", finding.body));
    lines.push("- evidence:".to_owned());
    lines.push(markdown_code(&finding.evidence, ""));
    lines.join("\n")
}

/// The scope and the candidates a verifier has to judge.
pub(crate) fn verifier_prompt(scope: &ReviewScope, findings: &[ReviewFinding]) -> String {
    let mut sections = vec![scope_section(scope, None)];
    sections.extend(intent_section(scope));
    sections.extend(removed_section(scope, findings));
    let change = scope.kind == ReviewScopeKind::Change;
    let blocks: Vec<String> = findings
        .iter()
        .map(|finding| candidate_block(finding, change))
        .collect();
    sections.push(format!(
        "## Candidates ({})\n\n{}",
        findings.len(),
        blocks.join("\n\n")
    ));
    sections.join("\n\n")
}

fn standing_name(standing: FindingStanding) -> &'static str {
    match standing {
        FindingStanding::Finding => "finding",
        FindingStanding::Question => "question",
        FindingStanding::Weak => "weak",
        FindingStanding::Refuted => "refuted",
        FindingStanding::Dismissed => "dismissed",
    }
}

fn judge_finding(finding: &ReviewFinding, run: &ReviewRun) -> String {
    let mut models: Vec<&str> = Vec::new();
    for source in &finding.sources {
        if !models.contains(&source.model.as_str()) {
            models.push(&source.model);
        }
    }
    let reason = finding
        .verification_reason
        .as_deref()
        .filter(|reason| !reason.is_empty())
        .map(|reason| format!(" ({reason})"))
        .unwrap_or_default();
    [
        format!("### {}: {}", finding.id, finding.title),
        format!(
            "- standing: {}",
            standing_name(finding_standing(finding, run.mode))
        ),
        format!(
            "- severity: {}, confidence: {}",
            finding.severity.as_str(),
            finding.confidence
        ),
        format!("- verification: {}{reason}", finding.verification.as_str()),
        format!("- location: {}:{}", finding.file, line_span(finding)),
        format!("- raised by: {}", models.join(", ")),
        format!("- claim: {}", clip(&finding.body, JUDGE_BODY)),
    ]
    .join("\n")
}

/// The findings of each pair, once, and the pairs by their ids.
pub(crate) fn same_prompt(findings: &[ReviewFinding], pairs: &[(usize, usize)]) -> String {
    let mut lines = vec!["## Findings".to_owned(), String::new()];
    for (at, finding) in findings.iter().enumerate() {
        if pairs
            .iter()
            .any(|(first, second)| *first == at || *second == at)
        {
            lines.push(format!("### {}: {}", finding.id, finding.title));
            lines.push(format!(
                "- location: {}:{}",
                finding.file,
                line_span(finding)
            ));
            lines.push(format!("- claim: {}", clip(&finding.body, JUDGE_BODY)));
            lines.push(String::new());
        }
    }
    lines.push("## Pairs".to_owned());
    lines.push(String::new());
    let named = pairs
        .iter()
        .map(|(first, second)| format!("- {} and {}", findings[*first].id, findings[*second].id));
    lines.extend(named);
    lines.join("\n")
}

/// Computed results and the ledger, nothing to decide.
pub(crate) fn judge_prompt(run: &ReviewRun) -> String {
    let coverage = &run.coverage;
    let mut lines = vec![
        "## Computed by the harness".to_owned(),
        String::new(),
        format!(
            "- verdict: {}",
            run.verdict.map_or("none", |verdict| verdict.as_str())
        ),
        format!("- score: {}", run.score.unwrap_or(0.0)),
        format!("- incomplete: {}", yes_no(run.incomplete)),
        String::new(),
        "## Coverage ledger".to_owned(),
        String::new(),
        format!("- files in scope: {}", coverage.total),
        format!("- reviewed: {}", coverage.reviewed),
        format!("- not reviewed: {}", coverage.unreviewed_count),
        format!("- skipped: {}", coverage.skipped_count),
    ];
    let unread = coverage.unreviewed.iter().take(JUDGE_LISTED);
    lines.extend(unread.map(|path| format!("  - unread: {path}")));
    for job in run
        .jobs
        .iter()
        .filter(|job| job.status == ReviewJobStatus::Failed)
    {
        let name = if job.lens.is_empty() {
            &job.id
        } else {
            &job.lens
        };
        lines.push(format!("- failed {}: {name}", job.role.as_str()));
    }
    for note in &run.notes {
        lines.push(
            match note.detail.as_deref().filter(|detail| !detail.is_empty()) {
                Some(detail) => format!("- note: {}: {detail}", note.code.as_str()),
                None => format!("- note: {}", note.code.as_str()),
            },
        );
    }
    let blocks: Vec<String> = run
        .findings
        .iter()
        .map(|finding| judge_finding(finding, run))
        .collect();
    lines.push(String::new());
    lines.push(format!("## Findings ({})", run.findings.len()));
    lines.push(String::new());
    lines.push(blocks.join("\n\n"));
    lines.join("\n").trim_end().to_owned()
}
