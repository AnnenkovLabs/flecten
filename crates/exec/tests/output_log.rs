use std::os::unix::fs::PermissionsExt;
use std::sync::{Arc, Mutex};

use fl_base::testing::temp_dir;
use fl_exec::ProcessOutputLog;
use fl_ports::{OutputChannel, OutputGuard};

#[tokio::test]
async fn a_secret_split_between_pieces_never_reaches_the_file() {
    let dir = temp_dir();
    let shown = Arc::new(Mutex::new(String::new()));
    let sink = shown.clone();
    let log = ProcessOutputLog::open(
        &dir.join("logs"),
        &["correct-horse-battery".to_owned()],
        Some(Arc::new(move |text| sink.lock().unwrap().push_str(text))),
        None,
    )
    .await
    .unwrap();
    for piece in ["one correct-hor", "se-battery two\n"] {
        log.write(piece, OutputChannel::Stdout).await.unwrap();
    }
    log.close().await.unwrap();
    let text = std::fs::read_to_string(log.path()).unwrap();
    assert!(
        text.starts_with("one ") && text.ends_with(" two\n"),
        "{text}"
    );
    assert!(!text.contains("horse") && !text.contains("battery"));
    assert_eq!(*shown.lock().unwrap(), text);
    let mode = std::fs::metadata(log.path()).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
}

#[tokio::test]
async fn the_name_of_a_secret_on_one_pipe_is_not_lost_by_text_on_the_other() {
    let dir = temp_dir();
    let log = ProcessOutputLog::open(&dir, &[], None, None).await.unwrap();
    for (text, channel) in [
        ("TOKEN=", OutputChannel::Stdout),
        ("innocent\n", OutputChannel::Stderr),
        ("private-fragment\n", OutputChannel::Stdout),
    ] {
        log.write(text, channel).await.unwrap();
    }
    log.close().await.unwrap();
    let text = std::fs::read_to_string(log.path()).unwrap();
    assert!(text.contains("innocent"), "{text}");
    assert!(!text.contains("private-fragment"), "{text}");
}

struct Held(String);

impl OutputGuard for Held {
    fn push(&mut self, text: &str, _channel: OutputChannel) {
        self.0.push_str(text);
    }

    fn finish(&mut self) -> String {
        self.0.replace("npm_secret", "[[secret_1]]")
    }
}

#[tokio::test]
async fn protected_text_reaches_nobody_before_the_end_and_plain_text_at_once() {
    let dir = temp_dir();
    let shown = Arc::new(Mutex::new(String::new()));
    let sink = || -> fl_ports::TextSink {
        let shown = shown.clone();
        Arc::new(move |text| shown.lock().unwrap().push_str(text))
    };
    let seen = |log: &ProcessOutputLog| {
        let file = std::fs::read_to_string(log.path()).unwrap();
        (file, shown.lock().unwrap().clone())
    };
    let guard = Box::new(Held(String::new()));
    let log = ProcessOutputLog::open(&dir, &[], Some(sink()), Some(guard));
    let log = log.await.unwrap();
    for piece in ["key: npm_se", "cret\n"] {
        log.write(piece, OutputChannel::Stdout).await.unwrap();
    }
    assert_eq!(seen(&log), Default::default());
    log.close().await.unwrap();
    let whole = "key: [[secret_1]]\n".to_owned();
    assert_eq!(seen(&log), (whole.clone(), whole));

    shown.lock().unwrap().clear();
    let log = ProcessOutputLog::open(&dir, &[], Some(sink()), None);
    let log = log.await.unwrap();
    let line = "ordinary output\n".to_owned();
    log.write(&line, OutputChannel::Stdout).await.unwrap();
    assert_eq!(seen(&log), (line.clone(), line));
}
