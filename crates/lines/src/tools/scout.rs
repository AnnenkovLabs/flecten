//! `notes` and `report`, which only a background run has.

use std::sync::Arc;

use fl_base::{Result, schema};
use fl_ports::{Tool, ToolSpec};
use serde::Deserialize;

use super::{arguments, line_tool, text};
use crate::needs::need;
use crate::notes::Notes;

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Operation {
    List,
    Read,
    Checkpoint,
}

#[derive(Deserialize)]
struct NotesArgs {
    operation: Operation,
    path: Option<String>,
    text: Option<String>,
}

#[derive(Deserialize)]
struct ReportArgs {
    text: String,
}

pub(super) fn tools(notes: Arc<Notes>) -> Result<[Arc<dyn Tool>; 2]> {
    let own = notes.clone();
    let notebook = line_tool(
        ToolSpec::parse(&schema!("tools/notes.lines-scout.json"))?,
        Arc::new(move |args, context| {
            let notes = own.clone();
            Box::pin(async move {
                let args: NotesArgs = arguments(args)?;
                Ok(text(match args.operation {
                    Operation::List => notes.list().await?.join("\n"),
                    Operation::Read => notes.read(&need("read", "path", args.path)?).await?,
                    Operation::Checkpoint => {
                        let words = need("checkpoint", "text", args.text)?;
                        notes.checkpoint(words, &context.signal).await?
                    }
                }))
            })
        }),
    );
    let report = line_tool(
        ToolSpec::parse(&schema!("tools/report.lines-scout.json"))?,
        Arc::new(move |args, _| {
            let notes = notes.clone();
            Box::pin(async move {
                let args: ReportArgs = arguments(args)?;
                notes.report(args.text)?;
                Ok(text("Reported.".to_owned()))
            })
        }),
    );
    Ok([notebook, report])
}
