//! The kinds of subagents every workspace has.

use std::borrow::Cow;

use fl_base::{prompt, schema};
use fl_events::approval::{PermissionAction, PermissionPolicy, PermissionRule};
use fl_events::subagent::{SubagentBudget, SubagentSpec};

use PermissionAction::{Network, Read, Shell, Write};
use PermissionPolicy::{Allow, Deny};

/// Reads sites without the person's saved logins.
const READING_BROWSER: [&str; 8] = [
    "browser_open",
    "browser_go",
    "browser_look",
    "browser_read",
    "browser_act",
    "browser_tabs",
    "browser_shot",
    "browser_close",
];

/// The kinds with the tools that are there: a runtime without a browser has none of its tools.
pub(crate) fn builtin_specs_for(known: Option<&[String]>) -> Vec<SubagentSpec> {
    let mut specs = builtin_subagent_specs();
    let is_browser = |name: &str| READING_BROWSER.contains(&name);
    let missing = known.is_some_and(|known| {
        let has = |name: &&str| known.iter().any(|known| known == name);
        !READING_BROWSER.iter().all(has)
    });
    if missing {
        for spec in &mut specs {
            spec.allowed_tools.retain(|name| !is_browser(name));
        }
    }
    specs
}

/// `explore`, `implement` and `review`.
pub fn builtin_subagent_specs() -> Vec<SubagentSpec> {
    let mut explore = spec(
        "explore",
        "Explore",
        "Read-only investigation of questions, sources and existing work, including code.",
        prompt!("subagents/explore.md", trim),
        &[
            &["read", "media_read", "grep", "glob", "lsp", "web_fetch"][..],
            &READING_BROWSER,
        ]
        .concat(),
        &[
            (Read, Allow),
            (Network, Allow),
            (Write, Deny),
            (Shell, Deny),
        ],
        schema!("model/subagent-result.explore.json"),
    );
    explore.permissions[1].note = Some("web_fetch and the browser only".to_owned());
    let implement = spec(
        "implement",
        "Implement",
        "Executes research, writing, analysis, artifact or coding tasks and verifies the outcome.",
        prompt!("subagents/implement.md", trim),
        &[
            "read",
            "media_read",
            "grep",
            "glob",
            "lsp",
            "write",
            "edit",
            "apply_patch",
            "bash",
            "terminal",
            "jobs",
            "todo",
        ],
        &[
            (Read, Allow),
            (Write, Allow),
            (Shell, Allow),
            (Network, Deny),
        ],
        schema!("model/subagent-result.implement.json"),
    );
    let review = spec(
        "review",
        "Review",
        "Read-only review of a result, artifact or change against its requirements and evidence.",
        prompt!("subagents/review.md", trim),
        &["read", "media_read", "grep", "glob", "lsp"],
        &[(Read, Allow), (Shell, Deny), (Write, Deny)],
        schema!("model/subagent-result.review.json"),
    );
    vec![explore, implement, review]
}

/// A kind of the harness itself, without limits and on the model of its parent.
pub(crate) fn spec(
    id: &str,
    name: &str,
    description: &str,
    system_prompt: Cow<'_, str>,
    tools: &[&str],
    permissions: &[(PermissionAction, PermissionPolicy)],
    result_schema: Cow<'_, str>,
) -> SubagentSpec {
    SubagentSpec {
        id: id.to_owned(),
        name: name.to_owned(),
        description: description.to_owned(),
        system_prompt: system_prompt.into_owned(),
        allowed_tools: tools.iter().map(|tool| (*tool).to_owned()).collect(),
        provider: None,
        model: None,
        permissions: permissions
            .iter()
            .map(|(action, policy)| PermissionRule::new(*action, *policy))
            .collect(),
        budget: SubagentBudget::default(),
        result_schema: fl_base::json::from_str(&result_schema).expect("a schema of the repository"),
        ignores_unknown_fields: false,
        isolated: false,
        source: None,
        source_path: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explore_reads_with_the_browser_only_where_there_is_one() {
        let explore = |known: Option<&[String]>| builtin_specs_for(known).remove(0).allowed_tools;
        let all = explore(None);
        assert!(all.ends_with(&READING_BROWSER.map(str::to_owned)));
        assert_eq!(explore(Some(&all)), all);
        let without = explore(Some(&all[..all.len() - 1]));
        assert_eq!(without, all[..all.len() - READING_BROWSER.len()]);
    }
}
