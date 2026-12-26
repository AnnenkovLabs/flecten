use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant, SystemTime};

use fl_base::error::ProjectLocked;
use fl_base::fs::{FileLock, LockEndpoint, ProcessLock, read_process_lock};
use fl_base::testing::temp_dir;
use fl_base::{Abort, codes};
use serde_json::{Value, json};

/// A live process that is not this one, to stand for another core.
struct Other(Child);

impl Other {
    fn start() -> Self {
        Self(
            Command::new("sleep")
                .arg("30")
                .stdout(Stdio::null())
                .spawn()
                .unwrap(),
        )
    }

    fn end(&mut self) -> u32 {
        let _ = self.0.kill();
        let _ = self.0.wait();
        self.0.id()
    }
}

impl Drop for Other {
    fn drop(&mut self) {
        self.end();
    }
}

fn hold(path: &Path, pid: u32, token: &str) {
    let holder = json!({ "pid": pid, "token": token, "startedAt": "2026-01-01T00:00:00Z" });
    fs::write(path, holder.to_string()).unwrap();
}

fn holder(path: &Path) -> Value {
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

fn ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

fn only_lock(path: &Path) -> bool {
    fs::read_dir(path.parent().unwrap())
        .unwrap()
        .all(|entry| entry.unwrap().path() == path)
}

#[tokio::test]
async fn a_process_lock_is_private_and_removes_only_itself() {
    let dir = temp_dir();
    let path = dir.join("state/sidecar.lock");
    let lock = ProcessLock::acquire(&path, ms(0)).await.unwrap();
    assert_eq!(
        (lock.path(), holder(&path)["pid"].as_u64()),
        (Some(&*path), Some(std::process::id().into()))
    );
    let endpoint = |socket: &str| LockEndpoint {
        socket: socket.into(),
        secret: "abc".into(),
        protocol_version: 1,
    };
    lock.publish_endpoint(endpoint("/tmp/a.sock")).unwrap();
    assert_eq!(
        (&holder(&path)["socket"], &holder(&path)["protocolVersion"]),
        (&json!("/tmp/a.sock"), &json!(1))
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    assert!(only_lock(&path));
    lock.release();
    lock.publish_endpoint(endpoint("/tmp/b.sock")).unwrap();
    assert!(!path.exists());

    let lock = ProcessLock::acquire(&path, ms(0)).await.unwrap();
    let other = Other::start();
    hold(&path, other.0.id(), "other");
    drop(lock);
    assert!(path.exists());
}

#[tokio::test]
async fn a_live_holder_keeps_its_process_lock() {
    let dir = temp_dir();
    let path = dir.join("sidecar.lock");
    let mut other = Other::start();
    hold(&path, other.0.id(), "other");
    let started = Instant::now();
    let Err(error) = ProcessLock::acquire(&path, ms(250)).await else {
        panic!("the lock is held")
    };
    assert!(started.elapsed() >= ms(250));
    assert_eq!(error.code, codes::PROJECT_LOCKED);
    assert_eq!(
        error.detail::<ProjectLocked>().map(|held| held.pid),
        Some(other.0.id())
    );
    assert!(error.message.contains(path.to_str().unwrap()));
    assert_eq!(
        read_process_lock(&path).map(|holder| holder.pid),
        Some(other.0.id())
    );

    let waiting = tokio::spawn(ProcessLock::acquire(&path, ms(5000)));
    tokio::time::sleep(ms(150)).await;
    other.end();
    assert!(read_process_lock(&path).is_none());
    assert!(waiting.await.unwrap().is_ok());
}

#[tokio::test]
async fn a_dead_process_lock_is_taken_over_at_once() {
    let dir = temp_dir();
    let path = dir.join("sidecar.lock");
    let dead = Other::start().end();
    let reused = Other::start();
    let start_differs =
        json!({ "pid": reused.0.id(), "token": "x", "startedAt": "", "startTime": "1" });
    let mut left = vec![
        json!({ "pid": dead, "token": "x", "startedAt": "" }).to_string(),
        json!({ "pid": std::process::id(), "token": "x", "startedAt": "" }).to_string(),
        "not json".to_owned(),
    ];
    if cfg!(target_os = "linux") {
        left.push(start_differs.to_string());
    }
    for text in left {
        fs::write(&path, &text).unwrap();
        let lock = ProcessLock::acquire(&path, ms(0)).await.unwrap();
        assert_eq!(holder(&path)["pid"], std::process::id(), "{text}");
        assert!(only_lock(&path));
        drop(lock);
    }
}

#[tokio::test]
async fn many_starters_share_one_dead_lock_and_one_of_them_wins() {
    let dir = temp_dir();
    let path = dir.join("sidecar.lock");
    hold(&path, Other::start().end(), "dead");
    // A cleanup that never ended must not stop anybody for longer than it takes to call it dead.
    let guard = PathBuf::from(format!("{}.takeover", path.display()));
    fs::File::create(&guard)
        .unwrap()
        .set_modified(SystemTime::now() - ms(6000))
        .unwrap();
    let starters: Vec<_> = (0..8)
        .map(|_| tokio::spawn(ProcessLock::acquire(&path, ms(300))))
        .collect();
    let mut locks = Vec::new();
    for starter in starters {
        locks.extend(starter.await.unwrap().ok());
    }
    assert_eq!(locks.len(), 1);
}

#[cfg(unix)]
#[tokio::test]
async fn a_lock_that_cannot_be_read_is_nobody_s_to_take() {
    use std::os::unix::fs::PermissionsExt;
    let dir = temp_dir();
    let path = dir.join("sidecar.lock");
    fs::write(&path, "{}").unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).unwrap();
    // Root reads it anyway.
    if fs::read(&path).is_err() {
        let error = ProcessLock::acquire(&path, ms(50)).await.err().unwrap();
        assert_eq!(error.code, codes::PROJECT_LOCKED);
        assert!(path.exists());
    }
    fs::remove_file(&path).unwrap();
    std::os::unix::fs::symlink(dir.join("nowhere"), &path).unwrap();
    assert!(ProcessLock::acquire(&path, ms(50)).await.is_err());
}

#[cfg(unix)]
#[tokio::test]
async fn a_folder_that_takes_no_files_is_used_without_locks() {
    use std::os::unix::fs::PermissionsExt;
    let dir = temp_dir();
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o500)).unwrap();
    // Root writes into a read-only folder anyway.
    if fs::create_dir(dir.join("probe")).is_err() {
        assert!(
            ProcessLock::acquire(&dir.join("lock"), ms(0))
                .await
                .unwrap()
                .path()
                .is_none()
        );
        FileLock::acquire(&dir.join("deep/file.lock"), &Abort::new())
            .await
            .unwrap();
    }
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
}

#[tokio::test]
async fn a_file_lock_orders_everybody_in_the_process() {
    let dir = temp_dir();
    let path = dir.join("config.json.lock");
    let first = FileLock::acquire(&path, &Abort::new()).await.unwrap();
    assert!(holder(&path)["createdAt"].is_u64());
    let second = tokio::spawn(FileLock::acquire(&path, &Abort::new()));
    let stopped = FileLock::acquire(&path, &Abort::timeout(ms(20))).await;
    assert_eq!(stopped.err().map(|error| error.code), Some(codes::TIMEOUT));
    assert!(!second.is_finished());
    drop(first);
    drop(second.await.unwrap().unwrap());
    FileLock::settled(&path).await;
    assert!(!path.exists());
}

#[tokio::test]
async fn a_file_lock_waits_for_the_living_and_not_for_the_dead() {
    let dir = temp_dir();
    let path = dir.join("secrets.lock");
    let mut other = Other::start();
    hold(&path, other.0.id(), "other");
    let waiting = FileLock::acquire(&path, &Abort::timeout(ms(150))).await;
    assert!(waiting.is_err() && holder(&path)["token"] == "other");
    // An old lock is abandoned whoever has its pid now.
    fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(SystemTime::now() - ms(16_000))
        .unwrap();
    drop(
        FileLock::acquire(&path, &Abort::timeout(ms(2000)))
            .await
            .unwrap(),
    );
    hold(&path, other.end(), "other");
    drop(
        FileLock::acquire(&path, &Abort::timeout(ms(2000)))
            .await
            .unwrap(),
    );
    hold(&path, std::process::id(), "earlier process with this pid");
    drop(
        FileLock::acquire(&path, &Abort::timeout(ms(2000)))
            .await
            .unwrap(),
    );
}
