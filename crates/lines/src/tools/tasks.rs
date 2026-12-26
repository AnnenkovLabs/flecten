//! `tasks` and `delegate`.

use std::sync::Arc;
use std::time::Duration;

use fl_atlas::lines::Delegate;
use fl_base::{Result, schema};
use fl_events::ToolResult;
use fl_ports::{Tool, ToolSpec};

use super::{LineTool, arguments, text};
use crate::line::Line;

/// A sandbox may take half an hour to get ready.
const LIMIT: Duration = Duration::from_secs(36 * 60);

/// The `tasks` tool. A background run gets the reading half; its schema leaves out the rest.
pub(super) fn tasks(line: &Arc<Line>, reading: bool) -> Result<Arc<dyn Tool>> {
    let spec = match reading {
        true => ToolSpec::parse(&schema!("tools/tasks.lines-scout.json"))?,
        false => ToolSpec::parse(&schema!("tools/tasks.json"))?,
    };
    let line = line.clone();
    Ok(Arc::new(LineTool {
        timeout: Some(LIMIT),
        ..LineTool::new(
            spec,
            Arc::new(move |args, context| {
                let line = line.clone();
                Box::pin(async move {
                    let request = arguments(args)?;
                    let done = line.tasks.perform(request, &context.signal, false);
                    done.await.map(text)
                })
            }),
        )
    }))
}

/// The `delegate` tool.
pub(super) fn delegate(line: &Arc<Line>) -> Result<Arc<dyn Tool>> {
    let line = line.clone();
    Ok(Arc::new(LineTool {
        timeout: Some(LIMIT),
        ..LineTool::new(
            ToolSpec::parse(&schema!("tools/delegate.json"))?,
            Arc::new(move |args, context| {
                let line = line.clone();
                Box::pin(async move {
                    let args = Delegate::parse(args)?;
                    let task = line.tasks.delegate(args, &context.signal, None).await?;
                    if let Some(github) = line.home.github() {
                        let (project, session) = (&task.project, &task.session_id);
                        github.bind(&line.id, project, session).await?;
                    }
                    Ok(ToolResult {
                        data: Some(task.json()?),
                        ..text(task.text()?)
                    })
                })
            }),
        )
    }))
}
