//! A stop that arrives while the old files are being kept.

use std::sync::Arc;

use fl_base::testing::temp_dir;
use fl_base::{Abort, BoxFuture, Error, Result};
use fl_ports::{
    Checkpoint, CheckpointCapture, CheckpointDiff, CheckpointGap, CheckpointTarget, Checkpoints,
    FileImages, RestoreOptions, RestoreResult,
};
use fl_tools_edit::{apply_patch_tool, edit_tool};
use fl_tools_fs::write_tool;
use serde_json::json;
use tokio::sync::Notify;

use crate::support::{Quiet, context, seen, text};

/// Keeps nothing, and only after it was told to go on.
#[derive(Default)]
struct Slow {
    entered: Notify,
    go_on: Notify,
}

fn unused<T: 'static>() -> BoxFuture<'static, Result<T>> {
    Box::pin(async { Err(Error::invalid("not kept")) })
}

impl Checkpoints for Slow {
    fn capture(&self, _: CheckpointCapture, _: Abort) -> BoxFuture<'_, Result<Checkpoint>> {
        Box::pin(async {
            self.entered.notify_one();
            self.go_on.notified().await;
            unused().await
        })
    }
    fn record_after<'a>(
        &'a self,
        _: &'a str,
        _: Option<FileImages>,
        _: Option<CheckpointGap>,
        _: Abort,
    ) -> BoxFuture<'a, Result<Checkpoint>> {
        unused()
    }
    fn list(&self) -> BoxFuture<'_, Result<Vec<Checkpoint>>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn diff<'a>(&'a self, _: &'a str, _: Abort) -> BoxFuture<'a, Result<CheckpointDiff>> {
        unused()
    }
    fn restore<'a>(
        &'a self,
        _: &'a str,
        _: CheckpointTarget,
        _: RestoreOptions,
        _: Abort,
    ) -> BoxFuture<'a, Result<RestoreResult>> {
        unused()
    }
}

#[tokio::test]
async fn a_stopped_change_leaves_the_file_as_it_was() {
    let notes = Arc::new(Quiet);
    let update = "*** Begin Patch\n*** Update File: a.txt\n@@\n-before\n+after\n*** End Patch";
    for (tool, args) in [
        (
            write_tool(notes.clone()),
            json!({ "path": "a.txt", "content": "after\n" }),
        ),
        (
            edit_tool(notes.clone()),
            json!({ "path": "a.txt", "oldString": "before", "newString": "after" }),
        ),
        (apply_patch_tool(notes.clone()), json!({ "patch": update })),
    ] {
        let dir = temp_dir();
        let store = Arc::new(Slow::default());
        let mut context = context(&dir);
        context.checkpoints = Some(store.clone());
        seen(&context, "a.txt", "before\n");
        let running = tool.execute(args, context.clone());
        let stop = async {
            store.entered.notified().await;
            context.signal.cancel();
            store.go_on.notify_one();
        };
        let (result, ()) = tokio::join!(running, stop);
        assert!(
            !result.is_ok_and(|result| result.ok),
            "{}",
            tool.spec().name
        );
        assert_eq!(text(&context, "a.txt"), "before\n", "{}", tool.spec().name);
        assert_eq!(std::fs::read_dir(&*dir).expect("a folder").count(), 1);
    }
}
