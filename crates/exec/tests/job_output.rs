//! What the log of a job keeps and what it never shows.

use std::path::Path;
use std::sync::Arc;

use fl_base::testing::temp_dir;
use fl_ports::{JobOptions, OutputChannel, OutputGuard, Terminals};

use crate::jobs::at;
use crate::support::{manager, until};

#[tokio::test]
async fn a_log_keeps_its_end_without_control_sequences() {
    let dir = temp_dir();
    let manager = manager(|settings| {
        settings.ansi = false;
        settings.max_log_bytes = 256;
    });
    // The pause splits a control sequence between two reads.
    let command = "printf '%0600d\\nTAIL\\n\\033[3' 0; sleep 0.1; printf '1mRED\\033[0m\\n'";
    let done = manager
        .start_job(command, at(&dir), None)
        .wait(None)
        .await
        .job;
    assert_eq!(done.log, "TAIL\nRED\n");
    assert!(done.log_bytes <= 256 && done.dropped_bytes > 0 && done.truncated);
}

/// Replaces one secret, also when it came in two pieces.
struct Whole(String);

impl OutputGuard for Whole {
    fn push(&mut self, text: &str, _channel: OutputChannel) {
        self.0.push_str(text);
    }

    fn finish(&mut self) -> String {
        hide(&std::mem::take(&mut self.0))
    }
}

fn hide(text: &str) -> String {
    text.replace("npm_secret", "[[secret_1]]")
}

fn guarded(cwd: &Path) -> JobOptions {
    JobOptions {
        output_guard: Some(Box::new(Whole(String::new()))),
        protect: Some(Arc::new(hide)),
        ..at(cwd)
    }
}

#[tokio::test]
async fn protected_output_shows_only_when_it_is_whole() {
    let (dir, protected) = (temp_dir(), manager(|_| {}));
    let command = "printf npm_se; touch ready; while [ ! -e go ]; do sleep 0.01; done; echo cret # npm_secret";
    let job = protected.start_job(command, guarded(&dir), None);
    until("the first piece", || dir.join("ready").exists()).await;
    let running = job.snapshot();
    assert!(
        running.log.contains("available when the job finishes"),
        "{}",
        running.log
    );
    assert!(running.command.ends_with("# [[secret_1]]"));
    std::fs::write(dir.join("go"), "").unwrap();
    assert_eq!(job.wait(None).await.job.log, "[[secret_1]]\n");

    let short = manager(|settings| settings.max_log_bytes = 8);
    let job = short.start_job("printf npm_secret", guarded(&dir), None);
    let done = job.wait(None).await.job;
    assert!(done.dropped_bytes > 0);
    assert!(
        done.log.contains("withheld because the log was truncated"),
        "{}",
        done.log
    );

    protected.configure(manager(|settings| settings.shell = "npm_secret".to_owned()).settings());
    let job = protected.start_job("true", guarded(&dir), None);
    let error = job.wait(None).await.job.error.unwrap();
    assert!(
        error.contains("[[secret_1]]") && !error.contains("npm_secret"),
        "{error}"
    );
}
