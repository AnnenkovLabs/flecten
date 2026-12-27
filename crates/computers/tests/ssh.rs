use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;
use std::sync::{Arc, Mutex};

use fl_base::Abort;
use fl_base::testing::temp_dir;
use fl_computers::{SshReady, SshRequest, prepare_ssh};
use fl_daemon_core::refused;
use fl_proto_services::computers::{ComputerErrorCode as Code, ComputerStep};

fn program(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, format!("#!/bin/sh\n{text}\n")).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// Prepares a host with the programs of `dir` in front of those of the system.
async fn prepare_in(dir: &Path, install: bool) -> (fl_base::Result<SshReady>, Vec<ComputerStep>) {
    let path = format!("{}:/usr/bin:/bin", dir.display());
    let steps = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&steps);
    let ready = prepare_ssh(SshRequest {
        host: "studio.invalid".to_owned(),
        install,
        pair: true,
        step: Box::new(move |step| seen.lock().unwrap().push(step)),
        signal: Abort::new(),
        env: Arc::new([("PATH".into(), path.into())].into()),
    })
    .await;
    let steps = steps.lock().unwrap().clone();
    (ready, steps)
}

/// An `ssh` that reads the script and then says what the test wrote.
async fn prepare(said: &str) -> (fl_base::Result<SshReady>, Vec<ComputerStep>) {
    let dir = temp_dir();
    program(&dir.join("ssh"), &format!("cat >/dev/null\n{said}"));
    prepare_in(&dir, false).await
}

fn code(result: &fl_base::Result<SshReady>) -> Option<Code> {
    refused(result.as_ref().err()?)?.reason
}

#[tokio::test]
async fn the_port_and_code_are_read_past_a_banner() {
    let said = r#"echo welcome; echo 'flecten step starting'
echo 'flecten ready {"port":4318,"code":"ABCDEFGHJKLM","version":"x"}'"#;
    let (ready, steps) = prepare(said).await;
    let ready = ready.unwrap();
    assert_eq!(
        (ready.port, ready.code.as_deref()),
        (4318, Some("ABCDEFGHJKLM"))
    );
    assert_eq!(steps.first(), Some(&ComputerStep::Connecting));
}

#[tokio::test]
async fn a_failed_login_is_told_from_a_refusal_of_the_script() {
    for (said, expected) in [
        ("Permission denied (publickey).", Code::SshLogin),
        ("Host key verification failed.", Code::SshHostKey),
        (
            "ssh: Could not resolve hostname studio",
            Code::SshUnreachable,
        ),
    ] {
        let (ready, _) = prepare(&format!("echo '{said}' >&2; exit 255")).await;
        assert_eq!(code(&ready), Some(expected), "{said}");
        assert_eq!(ready.unwrap_err().message, said);
    }
    let (ready, _) = prepare("echo 'flecten fail ssh_missing'; exit 1").await;
    assert_eq!(code(&ready), Some(Code::SshMissing));
    let (ready, _) =
        prepare("echo 'flecten step checking'; echo 'flecten fail version'; exit 1").await;
    assert_eq!(code(&ready), Some(Code::Version));
}

#[tokio::test]
async fn a_computer_without_ssh_says_so() {
    let env = Arc::new([("PATH".into(), temp_dir().to_path_buf().into())].into());
    let ready = prepare_ssh(SshRequest {
        host: "studio.invalid".to_owned(),
        install: false,
        pair: true,
        step: Box::new(|_| {}),
        signal: Abort::new(),
        env,
    });
    assert_eq!(code(&ready.await), Some(Code::SshClient));
}

/// Writes down what it was asked and answers as Flecten does.
const AGENT: &str = r#"echo "$*" >>"$HOME/agent.log"
case "$2" in
  status) [ -f "$HOME/running" ] ;;
  start) : >"$HOME/running" ;;
  remote) echo '{"port":4318,"code":"ABCDEFGHJKLM","version":"x"}' ;;
esac"#;

/// The script itself runs here, in a home of its own and with a download made of local files.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn an_own_copy_is_installed_and_updated_only_with_a_matching_checksum() {
    if ["/opt/Flecten", "/opt/flecten"]
        .iter()
        .any(|path| Path::new(path).exists())
    {
        eprintln!("skipped: the script would run the Flecten of this system");
        return;
    }
    let dir = temp_dir();
    let (home, release) = (dir.join("home"), dir.join("release"));
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&release).unwrap();
    let run = format!(
        "while [ \"$1\" != -- ]; do shift; done; shift 2\nHOME={} exec \"$@\"",
        home.display()
    );
    program(&dir.join("ssh"), &run);
    let copy = format!(
        "while [ \"$1\" != -o ]; do shift; done\ncp {}/\"${{3##*/}}\" \"$2\"",
        release.display()
    );
    program(&dir.join("curl"), &copy);
    program(&dir.join("pack/flecten-agent"), AGENT);
    let version = env!("CARGO_PKG_VERSION");
    let arch = if cfg!(target_arch = "x86_64") {
        "x64"
    } else {
        "arm64"
    };
    let name = format!("flecten-server-{version}-linux-{arch}.tar.gz");
    let mut tar = Command::new("tar");
    tar.arg("-czf")
        .arg(release.join(&name))
        .arg("-C")
        .arg(dir.join("pack"))
        .arg(".");
    assert!(tar.status().unwrap().success());
    let sums = |hash: &str| {
        std::fs::write(release.join("SHA256SUMS.txt"), format!("{hash}  {name}\n")).unwrap();
    };
    let hash = fl_base::hash::sha256(&std::fs::read(release.join(&name)).unwrap());
    sums(&fl_base::hash::hex(&hash));

    let share = home.join(".local/share/flecten");
    let installed = share.join("agent/version");
    let read = |path: &Path| std::fs::read_to_string(path).unwrap();
    let asked = || read(&home.join("agent.log"));
    let (ready, steps) = prepare_in(&dir, true).await;
    assert_eq!(ready.unwrap().port, 4318);
    assert!(steps.contains(&ComputerStep::Installing));
    assert_eq!(read(&installed), format!("{version}\n"));
    assert!(asked().contains("host start --profile") && !asked().contains("host restart"));

    std::fs::write(&installed, "0.0.1\n").unwrap();
    prepare_in(&dir, true).await.0.unwrap();
    assert!(asked().contains("host restart"), "{}", asked());

    std::fs::write(&installed, "0.0.1\n").unwrap();
    sums(&"0".repeat(64));
    let (ready, _) = prepare_in(&dir, true).await;
    assert_eq!(code(&ready), Some(Code::SshInstall));
    assert_eq!(read(&installed), "0.0.1\n");
    let left: Vec<_> = std::fs::read_dir(&share)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(left, ["agent"]);
}

#[tokio::test]
async fn the_search_path_is_found_under_the_name_that_windows_gives_it() {
    let dir = temp_dir();
    program(&dir.join("ssh"), "cat >/dev/null\nexit 255");
    let ready = prepare_ssh(SshRequest {
        host: "studio.invalid".to_owned(),
        install: false,
        pair: false,
        step: Box::new(|_| {}),
        signal: Abort::new(),
        env: Arc::new([("Path".into(), dir.as_os_str().to_owned())].into()),
    })
    .await;
    let message = ready.unwrap_err().message;
    assert!(!message.contains("not installed"), "{message}");
}
