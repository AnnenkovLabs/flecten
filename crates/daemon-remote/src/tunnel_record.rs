//! The tunnel process of this profile, on disk. Linux ends it with the daemon; macOS and Windows
//! do not, so the next daemon ends what a killed one left behind: it still publishes the port.

use std::fs;
use std::path::{Path, PathBuf};

use fl_base::process::start_time;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
struct Record {
    pid: u32,
    /// Tells the process from a later one with the same id.
    started: String,
}

fn file(profile: &Path) -> PathBuf {
    profile.join("remote").join("tunnel.json")
}

/// Notes the running tunnel. Without the note only the reaping after a crash is lost.
pub(crate) fn remember(profile: &Path, pid: u32) {
    let Some(started) = start_time(pid) else {
        return;
    };
    let record = Record { pid, started };
    if let Ok(json) = serde_json::to_vec(&record) {
        let _ = fs::write(file(profile), json);
    }
}

#[cfg(unix)]
fn kill(pid: u32) {
    if let Some(pid) = i32::try_from(pid)
        .ok()
        .and_then(rustix::process::Pid::from_raw)
    {
        let _ = rustix::process::kill_process(pid, rustix::process::Signal::KILL);
    }
}

#[cfg(windows)]
fn kill(pid: u32) {
    use std::os::windows::process::CommandExt;
    let mut command = std::process::Command::new("taskkill");
    command.args(["/PID", &pid.to_string(), "/F"]);
    let _ = command.creation_flags(0x0800_0000).status();
}

/// Ends the noted tunnel if it still runs. Only the daemon that holds the profile may ask.
pub(crate) fn reap(profile: &Path) {
    let Ok(bytes) = fs::read(file(profile)) else {
        return;
    };
    if let Ok(record) = serde_json::from_slice::<Record>(&bytes)
        && start_time(record.pid).as_ref() == Some(&record.started)
    {
        kill(record.pid);
    }
    let _ = fs::remove_file(file(profile));
}

#[cfg(all(test, unix))]
mod tests {
    use std::process::Command;

    use fl_base::testing::temp_dir;

    use super::{reap, remember};

    #[test]
    fn ends_the_tunnel_a_killed_daemon_left() {
        let profile = temp_dir();
        std::fs::create_dir_all(profile.join("remote")).unwrap();
        let mut tunnel = Command::new("sleep").arg("30").spawn().unwrap();
        remember(&profile, tunnel.id());
        reap(&profile);
        assert!(!tunnel.wait().unwrap().success());
        assert!(!profile.join("remote/tunnel.json").exists());
    }
}
