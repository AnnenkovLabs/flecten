//! Runs the daemon as a service of this system, so it starts at login and outlives the app.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use fl_base::{Abort, BoxFuture, Error, Result, abortable, task};
use fl_daemon_core::runtime_command;
use tokio::process::Command;
use tokio::time::timeout;

const COMMAND: Duration = Duration::from_secs(15);
const COPY: Duration = Duration::from_secs(60);

/// Ends the service that runs this very process, so it waits for the answer to leave first.
pub(crate) type Bootout = Box<dyn FnOnce() -> BoxFuture<'static, ()> + Send>;

fn run(program: &str, args: &[&str], signal: &Abort) -> BoxFuture<'static, Result<()>> {
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(0x0800_0000);
    let line = format!("{program} {}", args.join(" "));
    let signal = signal.clone();
    let work = async move {
        let output = timeout(COMMAND, command.output())
            .await
            .map_err(|_| Error::internal(format!("Command timed out: {line}")))??;
        if output.status.success() {
            Ok(())
        } else {
            let stderr = String::from_utf8_lossy(&output.stderr);
            Err(Error::internal(format!("Command failed: {line}\n{stderr}")))
        }
    };
    abortable(Box::pin(work), &signal)
}

/// One argument of `ExecStart` of a systemd unit.
pub(crate) fn systemd_arg(arg: &str) -> String {
    fl_base::json::quote(&arg.replace('%', "%%").replace('$', "$$"))
}

pub(crate) fn unit_file(environment: &str, args: &[String]) -> String {
    let command: Vec<String> = args.iter().map(|arg| systemd_arg(arg)).collect();
    format!(
        "[Unit]\nDescription=Flecten\n[Service]\n{environment}ExecStart={}\nRestart=on-failure\n[Install]\nWantedBy=default.target\n",
        command.join(" ")
    )
}

fn home() -> PathBuf {
    fl_base::paths::home_dir()
}

async fn write(path: &Path, content: String, signal: &Abort) -> Result<()> {
    fl_base::fs::write_atomic(path, content.into_bytes(), Some(0o600), signal).await
}

pub(crate) fn is_app_image() -> bool {
    cfg!(target_os = "linux") && fl_base::env::text("APPIMAGE").is_some()
}

async fn windows(enabled: bool, args: &[String], signal: &Abort) -> Result<()> {
    let task = "Flecten\\flectend";
    if enabled {
        let command: Vec<String> = args.iter().map(|arg| format!("\"{arg}\"")).collect();
        let command = command.join(" ");
        let create = [
            "/Create", "/SC", "ONLOGON", "/TN", task, "/TR", &command, "/F",
        ];
        run("schtasks", &create, signal).await?;
        run("schtasks", &["/Run", "/TN", task], signal).await
    } else {
        run("schtasks", &["/Delete", "/TN", task, "/F"], signal).await
    }
}

#[cfg(unix)]
async fn mac(enabled: bool, args: &[String], signal: &Abort) -> Result<Option<Bootout>> {
    let domain = format!("gui/{}", rustix::process::getuid().as_raw());
    let label = "dev.flecten.flectend";
    let path = home()
        .join("Library/LaunchAgents")
        .join(format!("{label}.plist"));
    if enabled {
        let xml = |text: &str| {
            text.replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;")
        };
        let strings: String = args
            .iter()
            .map(|arg| format!("<string>{}</string>", xml(arg)))
            .collect();
        let plist = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\"><dict>\n<key>Label</key><string>{label}</string>\n<key>ProgramArguments</key><array>{strings}</array>\n<key>RunAtLoad</key><true/>\n<key>KeepAlive</key><true/>\n</dict></plist>\n"
        );
        write(&path, plist, signal).await?;
        let file = path.to_string_lossy().into_owned();
        run("launchctl", &["bootstrap", &domain, &file], signal).await?;
        return Ok(None);
    }
    remove_file(&path)?;
    let target = format!("{domain}/{label}");
    // Bootout terminates this process. Let the PATCH response leave first.
    Ok(Some(Box::new(move || {
        Box::pin(async move {
            let _ = run("launchctl", &["bootout", &target], &Abort::new()).await;
        })
    })))
}

fn remove_file(path: &Path) -> Result<()> {
    match std::fs::remove_file(path) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.into()),
        _ => Ok(()),
    }
}

const UNIT: &str = "flectend.service";

fn unit_path() -> PathBuf {
    home().join(".config/systemd/user").join(UNIT)
}

/// Takes the service out of the login, without stopping what runs now.
async fn remove_unit(signal: &Abort) -> Result<()> {
    run("systemctl", &["--user", "disable", UNIT], signal).await?;
    remove_file(&unit_path())?;
    run("systemctl", &["--user", "daemon-reload"], signal).await
}

/// Where the app writes the AppImage it runs from; an update may rename it.
fn app_image_record(profile: &Path) -> PathBuf {
    profile.join("runtime/appimage")
}

/// Whether `program` is the service of an AppImage that is gone.
fn app_image_gone(profile: &Path, program: &Path) -> bool {
    if program != profile.join("runtime/flecten-agent") {
        return false;
    }
    let Ok(recorded) = std::fs::read_to_string(app_image_record(profile)) else {
        return false;
    };
    let recorded = Path::new(recorded.trim());
    recorded.is_absolute() && matches!(recorded.try_exists(), Ok(false))
}

/// An AppImage is removed by deleting its file, so its service finds out here: it takes itself out
/// of the login and says so, and nothing of the person is touched. The next start of the app with
/// background work on installs it again.
pub fn retire_orphaned_service(profile: PathBuf) -> BoxFuture<'static, Result<bool>> {
    Box::pin(async move {
        let program = runtime_command()?.remove(0);
        if !cfg!(target_os = "linux") || !app_image_gone(&profile, Path::new(&program)) {
            return Ok(false);
        }
        remove_unit(&Abort::new()).await?;
        Ok(true)
    })
}

async fn linux(
    profile: &Path,
    enabled: bool,
    args: &[String],
    signal: &Abort,
    ui_dir: Option<PathBuf>,
) -> Result<()> {
    let path = unit_path();
    let runtime = profile.join("runtime");
    let exe = PathBuf::from(runtime_command()?.remove(0));
    if enabled {
        let mut environment = String::new();
        if is_app_image() {
            let (from, agent, limit) = (profile.to_owned(), exe, signal.with_timeout(COPY));
            task::blocking(
                "copy runtime",
                Box::new(move || {
                    let version = env!("CARGO_PKG_VERSION");
                    crate::appimage::copy_runtime(&from, &agent, ui_dir, version, &limit)
                }),
            )
            .await?;
            if let Some(image) = fl_base::env::text("APPIMAGE") {
                write(&app_image_record(profile), image, signal).await?;
            }
            let ui = runtime.join("ui").to_string_lossy().replace('%', "%%");
            let assignment = format!("FLECTEN_UI_DIR={ui}");
            environment = format!("Environment={}\n", fl_base::json::quote(&assignment));
        }
        write(&path, unit_file(&environment, args), signal).await?;
        run("systemctl", &["--user", "daemon-reload"], signal).await?;
        run("systemctl", &["--user", "enable", "--now", UNIT], signal).await
    } else {
        remove_unit(signal).await?;
        if is_app_image() || (cfg!(target_os = "linux") && exe == runtime.join("flecten-agent")) {
            match std::fs::remove_dir_all(&runtime) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                    return Err(error.into());
                }
                _ => {}
            }
        }
        Ok(())
    }
}

/// Installs or removes the service. On macOS the removal is finished by the returned call.
pub(crate) async fn background(
    profile: &Path,
    enabled: bool,
    signal: &Abort,
    ui_dir: Option<PathBuf>,
) -> Result<Option<Bootout>> {
    let mut args: Vec<String> = if is_app_image() {
        let binary = profile.join("runtime/flecten-agent");
        vec![binary.to_string_lossy().into_owned()]
    } else {
        runtime_command()?
            .into_iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect()
    };
    let profile_text = profile.to_string_lossy().into_owned();
    for arg in [
        "host",
        "start",
        "--profile",
        &profile_text,
        "--retain",
        "always",
        "--service",
    ] {
        args.push(arg.to_owned());
    }
    if cfg!(windows) {
        windows(enabled, &args, signal).await?;
        return Ok(None);
    }
    #[cfg(unix)]
    if cfg!(target_os = "macos") {
        return mac(enabled, &args, signal).await;
    }
    linux(profile, enabled, &args, signal, ui_dir).await?;
    Ok(None)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn only_the_service_of_a_removed_app_image_is_orphaned() {
        let profile = fl_base::testing::temp_dir();
        let service = profile.join("runtime/flecten-agent");
        std::fs::create_dir_all(profile.join("runtime")).unwrap();
        assert!(!app_image_gone(&profile, &service), "nothing was recorded");
        let image = profile.join("Flecten.AppImage");
        std::fs::write(app_image_record(&profile), image.to_str().unwrap()).unwrap();
        assert!(app_image_gone(&profile, &service));
        assert!(!app_image_gone(
            &profile,
            Path::new("/opt/flecten/flecten-agent")
        ));
        std::fs::write(&image, "").unwrap();
        assert!(!app_image_gone(&profile, &service));
    }
}
