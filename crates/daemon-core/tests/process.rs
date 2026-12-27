use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fl_base::testing::{TempDir, temp_dir};
use fl_daemon_core::{
    RuntimeHandlers, RuntimeProcess, RuntimeSpawnerOptions, create_runtime_spawner,
};

use crate::support::until;

#[derive(Default)]
struct Heard {
    lines: Mutex<Vec<String>>,
    errors: Mutex<Vec<String>>,
    lost: Mutex<u32>,
    exit: Mutex<Option<(Option<i32>, Option<String>)>>,
}

impl RuntimeHandlers for Heard {
    fn line(&self, line: &str) {
        self.lines.lock().unwrap().push(line.to_owned());
    }

    fn oversize(&self) {
        *self.lost.lock().unwrap() += 1;
    }

    fn stderr(&self, line: &str) {
        self.errors.lock().unwrap().push(line.to_owned());
    }

    fn exit(&self, code: Option<i32>, signal: Option<&str>) {
        *self.exit.lock().unwrap() = Some((code, signal.map(str::to_owned)));
    }
}

fn start(script: &str) -> (Arc<dyn RuntimeProcess>, Arc<Heard>, TempDir) {
    let folder = temp_dir();
    let cwd = folder.to_str().unwrap().to_owned();
    let spawner = create_runtime_spawner(RuntimeSpawnerOptions {
        command: ["sh", "-c", script].map(Into::into).to_vec(),
        home: Some(cwd.clone()),
        profile: PathBuf::from("/profile"),
        env: std::env::vars_os()
            .chain([("GIVEN".into(), "yes".into())])
            .collect(),
    });
    let heard = Arc::new(Heard::default());
    let process = spawner(&cwd, true, Arc::clone(&heard) as Arc<dyn RuntimeHandlers>).unwrap();
    (process, heard, folder)
}

#[tokio::test]
async fn a_runtime_knows_its_folder_answers_line_by_line_and_ends_with_its_input() {
    let script = r#"
        echo "$PWD $FLECTEN_CWD $FLECTEN_LINES $FLECTEN_PROFILE $FLECTEN_PROJECTLESS $GIVEN"
        echo "to the log" >&2
        while read -r line; do printf 'got %s\r\n\n' "$line"; done
        printf 'no end'
        exit 5
    "#;
    let (process, heard, folder) = start(script);
    process.send("один");
    process.send("two");
    process.stop().await;
    let cwd = folder.to_str().unwrap();
    assert_eq!(
        *heard.lines.lock().unwrap(),
        [
            &format!("{cwd} {cwd} 1 /profile 1 yes"),
            "got один",
            "got two",
            "no end"
        ]
    );
    assert_eq!(*heard.errors.lock().unwrap(), ["to the log"]);
    assert_eq!(*heard.exit.lock().unwrap(), Some((Some(5), None)));
    process.send("nobody is there");
}

#[tokio::test]
async fn a_line_that_never_ends_is_lost_alone() {
    let script = "head -c 9000000 /dev/zero | tr '\\0' x; echo; echo next";
    let (_process, heard, _folder) = start(script);
    until("the exit", || heard.exit.lock().unwrap().is_some()).await;
    assert_eq!(*heard.lines.lock().unwrap(), ["next"]);
    assert_eq!(*heard.lost.lock().unwrap(), 1);
}

#[tokio::test]
async fn a_runtime_that_does_not_leave_is_killed() {
    let (process, heard, _folder) = start("exec sleep 60");
    tokio::time::pause();
    process.stop().await;
    assert_eq!(
        *heard.exit.lock().unwrap(),
        Some((None, Some("SIGKILL".to_owned())))
    );
}

#[tokio::test]
async fn a_grandchild_that_keeps_the_pipes_does_not_hide_the_exit() {
    let (process, heard, _folder) = start("sleep 20 & echo $!; exit 3");
    let started = std::time::Instant::now();
    until("the exit", || heard.exit.lock().unwrap().is_some()).await;
    assert!(started.elapsed() < Duration::from_secs(4));
    assert_eq!(*heard.exit.lock().unwrap(), Some((Some(3), None)));
    let grandchild = heard.lines.lock().unwrap()[0].clone();
    std::process::Command::new("kill")
        .arg(grandchild)
        .status()
        .unwrap();
    process.stop().await;
}

#[test]
fn a_restart_finds_the_program_that_an_update_put_in_its_place() {
    // A copy could still be open for writing in a child that another test starts right now, and a
    // link has to stay on the same disk.
    let tests = std::env::current_exe().unwrap();
    let program = tests.with_extension("replaced");
    let _ = std::fs::remove_file(&program);
    std::fs::hard_link(&tests, &program).unwrap();
    let status = std::process::Command::new(&program)
        .args(["--exact", "process::inside_a_replaced_program", "--ignored"])
        .status()
        .unwrap();
    std::fs::remove_file(&program).unwrap();
    assert!(status.success());
}

#[test]
#[ignore = "runs in the process of the test above"]
fn inside_a_replaced_program() {
    assert!(fl_daemon_core::runtime_command().is_err());
    fl_daemon_core::set_runtime_program(std::env::current_exe().unwrap());
    let started = fl_daemon_core::runtime_command().unwrap();
    std::fs::remove_file(&started[0]).unwrap();
    std::fs::write(&started[0], "the update").unwrap();
    fl_daemon_core::set_runtime_program(std::env::current_exe().unwrap());
    assert_eq!(fl_daemon_core::runtime_command().unwrap(), started);
}
