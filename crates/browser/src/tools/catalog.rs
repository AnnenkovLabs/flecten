//! What each browser tool is: its schema, its words, its time and the function that does it.

use std::sync::Arc;
use std::time::Duration;

use fl_base::{BoxFuture, Result};
use fl_events::ToolResult;
use fl_ports::{ArgumentIssue, ToolContext, ToolSpec};
use serde_json::Value;

use super::{Parts, common, devtools, extensions, history, open, refine};

pub(super) type Run = fn(Arc<Parts>, Value, ToolContext) -> BoxFuture<'static, Result<ToolResult>>;

pub(super) struct Definition {
    pub spec: ToolSpec,
    /// Time of the work itself.
    pub limit: Duration,
    /// Where the result comes from when the result itself does not say it.
    pub source: Option<&'static str>,
    pub refine: fn(&Value) -> Vec<ArgumentIssue>,
    pub run: Run,
}

const USUAL: Duration = Duration::from_secs(150);

macro_rules! tool {
    ($schema:literal, $text:literal, $run:expr) => {{
        let mut spec = ToolSpec::parse(&fl_base::schema!($schema))?;
        spec.description = fl_base::prompt!($text, trim).into_owned();
        Definition {
            spec,
            limit: USUAL,
            source: None,
            refine: |_| Vec::new(),
            run: $run,
        }
    }};
}

macro_rules! devtool {
    ($schema:literal, $text:literal, $run:expr) => {{
        let tool = tool!($schema, $text, $run);
        let limit = devtools::limit(&tool.spec.name) + Duration::from_secs(5);
        Definition {
            limit,
            source: Some("browser page"),
            ..tool
        }
    }};
}

/// The tools in the order the model gets them.
pub(super) fn definitions() -> Result<Vec<Definition>> {
    Ok(vec![
        Definition {
            limit: open::LIMIT,
            ..tool!(
                "tools/browser_open.json",
                "tool-description-browser-open.md",
                open::run
            )
        },
        Definition {
            refine: refine::go,
            ..tool!(
                "tools/browser_go.json",
                "tool-description-browser-go.md",
                common::go
            )
        },
        tool!(
            "tools/browser_look.json",
            "tool-description-browser-look.md",
            common::look
        ),
        tool!(
            "tools/browser_read.json",
            "tool-description-browser-read.md",
            common::read
        ),
        Definition {
            refine: refine::act,
            ..tool!(
                "tools/browser_act.json",
                "tool-description-browser-act.md",
                common::act
            )
        },
        Definition {
            refine: refine::tabs,
            ..tool!(
                "tools/browser_tabs.json",
                "tool-description-browser-tabs.md",
                common::tabs
            )
        },
        tool!(
            "tools/browser_shot.json",
            "tool-description-browser-shot.md",
            common::shot
        ),
        tool!(
            "tools/browser_login.json",
            "tool-description-browser-login.md",
            common::login
        ),
        tool!(
            "tools/browser_close.json",
            "tool-description-browser-close.md",
            common::close
        ),
        Definition {
            limit: Duration::from_secs(180),
            source: Some("browser extensions"),
            ..tool!(
                "tools/browser_extensions.json",
                "tool-description-browser-extensions.md",
                extensions::run
            )
        },
        Definition {
            source: Some("browser history"),
            ..tool!(
                "tools/browser_history.json",
                "tool-description-browser-history.md",
                history::run
            )
        },
        devtool!(
            "tools/browser_script.json",
            "tool-description-browser-script.md",
            |p, a, c| { devtools::run("script", p, a, c) }
        ),
        devtool!(
            "tools/browser_console.json",
            "tool-description-browser-console.md",
            |p, a, c| { devtools::run("console", p, a, c) }
        ),
        devtool!(
            "tools/browser_network.json",
            "tool-description-browser-network.md",
            devtools::network
        ),
        devtool!(
            "tools/browser_mock.json",
            "tool-description-browser-mock.md",
            |p, a, c| { devtools::run("mock", p, a, c) }
        ),
        devtool!(
            "tools/browser_emulate.json",
            "tool-description-browser-emulate.md",
            |p, a, c| { devtools::run("emulate", p, a, c) }
        ),
        devtool!(
            "tools/browser_styles.json",
            "tool-description-browser-styles.md",
            |p, a, c| { devtools::run("styles", p, a, c) }
        ),
        devtool!(
            "tools/browser_performance.json",
            "tool-description-browser-performance.md",
            |p, a, c| devtools::run("performance", p, a, c)
        ),
        devtool!(
            "tools/browser_memory.json",
            "tool-description-browser-memory.md",
            |p, a, c| { devtools::run("memory", p, a, c) }
        ),
        devtool!(
            "tools/browser_audit.json",
            "tool-description-browser-audit.md",
            |p, a, c| { devtools::run("audit", p, a, c) }
        ),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_schema_files_say_what_the_prompts_say() {
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../schemas/tools");
        for tool in definitions().unwrap() {
            let name = &tool.spec.name;
            let text = std::fs::read_to_string(format!("{folder}/{name}.json")).unwrap();
            let spec = ToolSpec::parse(&text).unwrap();
            assert_eq!(spec.description, tool.spec.description, "{name}");
            let opens = (name != "browser_open").then_some("browser_open");
            assert_eq!(tool.spec.opens_with.as_deref(), opens, "{name}");
        }
    }
}
