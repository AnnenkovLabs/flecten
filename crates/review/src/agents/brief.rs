//! Asks an agent which paths hold the scope the user described in words.

use fl_base::strings::trim;
use fl_base::{Abort, Error, Result, utf16};

use super::reports::BriefOutput;
use super::suggest::structure_sections;
use super::system::brief_system;
use super::{AgentRequest, AgentResult, Report, run_agent};
use crate::runner::{SharedRun, add_usage, lock};
use crate::scope::patterns::clean_pattern;
use crate::scope::reviewable_files;
use crate::service::ReviewDeps;

const MAX_PATTERNS: usize = 40;
const MAX_PATTERN_LENGTH: usize = 400;

/// The run pays for the agent; the caller matches the patterns against real files.
pub(crate) async fn find_brief_paths(
    deps: &ReviewDeps,
    run: &SharedRun,
    text: &str,
    signal: &Abort,
) -> Result<Vec<String>> {
    let files = reviewable_files(&deps.cwd).await?;
    let model = lock(run)
        .models
        .first()
        .cloned()
        .unwrap_or_else(|| deps.default_model());
    let mut sections = vec![format!("## Description from the user\n\n{}", trim(text))];
    sections.extend(structure_sections(&files));
    let request = AgentRequest {
        report: Report::Brief,
        id: "brief",
        model: &model,
        system: brief_system(),
        prompt: sections.join("\n\n"),
        signal: signal.clone(),
        on_event: None,
    };
    let report: AgentResult<BriefOutput> = run_agent(deps, request).await;
    add_usage(&mut lock(run), &report.usage);
    let data = report.data.map_err(Error::internal)?;
    Ok(data
        .paths
        .iter()
        .map(|path| clean_pattern(path))
        .filter(|path| !path.is_empty() && utf16::len(path) <= MAX_PATTERN_LENGTH)
        .take(MAX_PATTERNS)
        .collect())
}
