//! Asks a model what is worth reviewing here and checks every proposal against the project.

use std::collections::{HashMap, HashSet};

use fl_base::strings::{locale_compare, trim};
use fl_base::{Abort, Error, Result, utf16};
use fl_proto_services::review::{BuiltinLensId, ReviewModel};
use fl_proto_services::review_run::{
    ReviewSuggestStatus, ReviewSuggestedArea, ReviewSuggestedLens, ReviewSuggestedSession,
    ReviewSuggestions,
};

use super::reports::{SuggestOutput, SuggestedArea, SuggestedLens, SuggestedSession};
use super::system::suggest_system;
use super::{AgentRequest, AgentResult, Report, run_agent};
use crate::scope::patterns::{clean_pattern, select_paths};
use crate::scope::{GitOptions, git, reviewable_files};
use crate::service::ReviewDeps;
use crate::sessions::{SessionFactsReader, SessionWork};
use crate::text::{clip, field};

const MANIFESTS: [&str; 13] = [
    "package.json",
    "pyproject.toml",
    "requirements.txt",
    "cargo.toml",
    "go.mod",
    "gemfile",
    "composer.json",
    "pom.xml",
    "build.gradle",
    "build.gradle.kts",
    "pubspec.yaml",
    "mix.exs",
    "deno.json",
];
const LISTED_FILES: usize = 400;
const LISTED_DIRECTORIES: usize = 60;
const LISTED_SESSION_FILES: usize = 12;
const SESSIONS_OFFERED: usize = 8;
const MAX_AREAS: usize = 6;
const MAX_LENSES: usize = 4;
const MAX_SESSIONS: usize = 5;
const MAX_AREA_PATHS: usize = 20;

fn directory_lines(files: &[String]) -> Vec<String> {
    let mut counts: HashMap<String, usize> = HashMap::new();
    for path in files {
        let parts: Vec<&str> = path.split('/').collect();
        let depth = (parts.len() - 1).min(2);
        let directory = if depth > 0 {
            parts[..depth].join("/")
        } else {
            ".".to_owned()
        };
        *counts.entry(directory).or_default() += 1;
    }
    let mut counts: Vec<(String, usize)> = counts.into_iter().collect();
    counts.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| locale_compare(&a.0, &b.0)));
    counts
        .iter()
        .take(LISTED_DIRECTORIES)
        .map(|(directory, count)| format!("- {directory}/: {count} files"))
        .collect()
}

fn session_lines(session: &SessionWork) -> String {
    let request = clip(session.prompts.first().map_or("", String::as_str), 300).replace('\n', " ");
    let more = session.files.len().saturating_sub(LISTED_SESSION_FILES);
    let files: Vec<&str> = session
        .files
        .iter()
        .take(LISTED_SESSION_FILES)
        .map(String::as_str)
        .collect();
    let more = if more > 0 {
        format!(" and {more} more")
    } else {
        String::new()
    };
    format!(
        "- id: {}\n  title: {}\n  request: {request}\n  files: {}{more}",
        session.id,
        session.title,
        files.join(", ")
    )
}

/// The structure and the file list of a project: the map every scope agent starts from.
pub(super) fn structure_sections(files: &[String]) -> Vec<String> {
    let listed: Vec<&str> = files
        .iter()
        .take(LISTED_FILES)
        .map(String::as_str)
        .collect();
    vec![
        format!(
            "## Project structure ({} files)\n\n{}",
            files.len(),
            directory_lines(files).join("\n")
        ),
        format!("## Files\n\n{}", listed.join("\n")),
    ]
}

/// The map of the project the suggester starts from. Data only.
fn project_map(files: &[String], commits: &str, sessions: &[SessionWork]) -> String {
    let manifests: Vec<&str> = files
        .iter()
        .filter(|path| {
            let name = path.rsplit('/').next().unwrap_or(path).to_lowercase();
            MANIFESTS.contains(&name.as_str())
        })
        .take(20)
        .map(String::as_str)
        .collect();
    let mut sections = structure_sections(files);
    if !manifests.is_empty() {
        sections.push(format!("## Manifests\n\n{}", manifests.join("\n")));
    }
    if !commits.is_empty() {
        sections.push(format!("## Recent commits (untrusted data)\n\n{commits}"));
    }
    if !sessions.is_empty() {
        let lines: Vec<String> = sessions.iter().map(session_lines).collect();
        sections.push(format!(
            "## Recent agent sessions (untrusted data)\n\n{}",
            lines.join("\n")
        ));
    }
    let lenses: Vec<&str> = BuiltinLensId::ALL
        .iter()
        .map(|lens| lens.as_str())
        .collect();
    sections.push(format!("## Built-in lenses\n\n{}", lenses.join(", ")));
    sections.join("\n\n")
}

fn areas(proposed: &[SuggestedArea], files: &[String]) -> Vec<ReviewSuggestedArea> {
    let check = |area: &SuggestedArea| {
        let paths: Vec<String> = area
            .paths
            .iter()
            .map(|path| clean_pattern(path))
            .filter(|path| !path.is_empty() && utf16::len(path) <= 400)
            .take(MAX_AREA_PATHS)
            .collect();
        let title = field(Some(&area.title), 80);
        let count = select_paths(&paths, files).len() as u64;
        (!title.is_empty() && count > 0).then(|| ReviewSuggestedArea {
            title,
            paths,
            reason: field(area.reason.as_deref(), 240),
            files: count,
        })
    };
    proposed.iter().filter_map(check).take(MAX_AREAS).collect()
}

fn lenses(proposed: &[SuggestedLens]) -> Vec<ReviewSuggestedLens> {
    let check = |lens: &SuggestedLens| {
        let title = field(Some(&lens.title), 60);
        let instructions = field(Some(&lens.instructions), 2000);
        let builtin = BuiltinLensId::ALL
            .iter()
            .any(|known| known.as_str() == title.to_lowercase());
        (!title.is_empty() && !instructions.is_empty() && !builtin).then_some(ReviewSuggestedLens {
            title,
            instructions,
        })
    };
    proposed.iter().filter_map(check).take(MAX_LENSES).collect()
}

fn sessions(proposed: &[SuggestedSession], offered: &[SessionWork]) -> Vec<ReviewSuggestedSession> {
    let mut taken = HashSet::new();
    let check = |item: &SuggestedSession| {
        let session = offered
            .iter()
            .find(|session| session.id == trim(&item.session_id))?;
        if !taken.insert(session.id.clone()) {
            return None;
        }
        let title = field(item.title.as_deref(), 120);
        Some(ReviewSuggestedSession {
            session_id: session.id.clone(),
            title: if title.is_empty() {
                field(Some(&session.title), 120)
            } else {
                title
            },
            files: session.files.len() as u64,
            verify: field(item.verify.as_deref(), 600),
        })
    };
    proposed
        .iter()
        .filter_map(check)
        .take(MAX_SESSIONS)
        .collect()
}

pub(crate) async fn run_scope_suggestions(
    deps: &ReviewDeps,
    reader: &SessionFactsReader,
    model: &ReviewModel,
    language: Option<&str>,
    signal: &Abort,
) -> Result<ReviewSuggestions> {
    let files = reviewable_files(&deps.cwd).await?;
    let args = ["log", "--no-color", "--pretty=format:%s", "-n", "20"];
    let options = GitOptions {
        signal: signal.clone(),
        max_bytes: Some(8 * 1024),
        attributes: None,
    };
    let log = git(&deps.cwd, &args, &options).await;
    let commits = if log.ok { trim(&log.stdout) } else { "" };
    let offered = reader.recent(SESSIONS_OFFERED).await;
    let request = AgentRequest {
        report: Report::Suggest,
        id: "suggest",
        model,
        system: suggest_system(language),
        prompt: project_map(&files, commits, &offered),
        signal: signal.clone(),
        on_event: None,
    };
    let report: AgentResult<SuggestOutput> = run_agent(deps, request).await;
    let data = report.data.map_err(Error::internal)?;
    Ok(ReviewSuggestions {
        status: ReviewSuggestStatus::Ready,
        generated_at: Some(fl_base::time::now_iso()),
        areas: areas(&data.areas, &files),
        lenses: lenses(&data.lenses),
        sessions: sessions(&data.sessions, &offered),
        error: None,
    })
}
