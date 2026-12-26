use std::path::Path;
use std::sync::Arc;

use fl_base::paths::{daemon_record_path, read_daemon_record};
use fl_base::testing::temp_dir;
use fl_daemon::{DaemonOptions, start_daemon};
use fl_daemon_core::locate_daemon;

#[tokio::test(flavor = "multi_thread")]
async fn one_daemon_serves_a_profile_until_it_stops() {
    let profile = temp_dir();
    let profile: &Path = profile.as_ref();
    // A runtime that ends at once: the tests need none.
    fl_daemon::set_runtime_program("false".into());
    let first = start_daemon(DaemonOptions::new(profile.to_owned()))
        .await
        .expect("starts");
    let found = locate_daemon(profile)
        .await
        .expect("answers")
        .expect("is there");
    assert_eq!(found.record.token, first.record.token);
    assert_eq!(found.record.token.len(), 64);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(daemon_record_path(profile)).unwrap();
        assert_eq!(mode.permissions().mode() & 0o777, 0o600);
    }
    assert_eq!(found.hello.pid, std::process::id());
    assert!(found.hello.capabilities.restart.is_none());

    let second = start_daemon(DaemonOptions::new(profile.to_owned())).await;
    let message = second.err().expect("refused").message;
    assert!(
        message.starts_with("flectend already serves this profile (pid "),
        "{message}"
    );

    first.stop().await;
    first.stop().await;
    assert!(!daemon_record_path(profile).exists());
    let again = start_daemon(DaemonOptions::new(profile.to_owned()))
        .await
        .expect("starts again");
    assert_ne!(again.record.epoch, first.record.epoch);
    assert_ne!(again.record.token, first.record.token);
    found_nothing_after(profile, Arc::clone(&again)).await;
}

async fn found_nothing_after(profile: &Path, daemon: Arc<fl_daemon::Daemon>) {
    let client = locate_daemon(profile)
        .await
        .expect("answers")
        .expect("is there")
        .client;
    client.shutdown().await.expect("agrees");
    daemon.stopped().await;
    assert!(read_daemon_record(profile).is_none());
}
