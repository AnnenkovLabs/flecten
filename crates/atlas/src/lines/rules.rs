//! What a GitHub line has beyond the others.

use fl_base::prompt;
use fl_proto_services::lines::{LinesLine, LinesTemplate};

use crate::frontmatter::split_page;

/// A line with GitHub connected, or made from the GitHub template.
pub fn is_github_line(line: &LinesLine) -> bool {
    line.github || line.template == Some(LinesTemplate::Github)
}

/// Constant text, so the prompt cache holds.
pub fn github_standards() -> String {
    prompt!("lines/github-standards.md").trim().to_owned()
}

/// The rules of code that a GitHub line works by.
pub fn code_rules() -> String {
    let heading = prompt!("lines/github/code-rules.md");
    let engineering = prompt!("lines/github/dopamine-engineering.md");
    let body = split_page(&engineering)
        .map_or(&*engineering, |page| page.body)
        .trim();
    heading.trim().replacen("{{rules}}", body, 1)
}

/// What a GitHub line has after its system prompt.
pub fn line_prompt(line: &LinesLine) -> Vec<String> {
    match is_github_line(line) {
        true => vec![github_standards(), code_rules()],
        false => Vec::new(),
    }
}

/// Every coding task a GitHub line delegates carries the same rules in its brief.
pub fn with_code_rules(line: &LinesLine, brief: &str) -> String {
    match is_github_line(line) {
        true => format!("{brief}\n\n{}", code_rules()),
        false => brief.to_owned(),
    }
}
