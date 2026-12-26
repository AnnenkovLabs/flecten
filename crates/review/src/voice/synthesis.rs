//! Spoken answers on this computer: an own Python environment with Supertonic.

use std::path::{Path, PathBuf};

use fl_base::{Abort, Error, Result, env, utf16};
use fl_ports::SpeechBackend;
use serde::{Deserialize, Serialize};

use super::process::run;

const WORKER: &str = include_str!("speech-worker.py");
const PACKAGE: &str = "supertonic==1.3.1";
const NO_PYTHON: &str = "Spoken answers need Python 3.9 or newer. Install it and try again.";

#[derive(Debug, Serialize, Deserialize)]
pub(super) struct SpeechSetup {
    pub ready: bool,
    pub message: String,
}

fn runtime_dir(home: &Path) -> PathBuf {
    home.join("runtimes").join("supertonic")
}

fn runtime_python(home: &Path) -> PathBuf {
    runtime_dir(home).join(if cfg!(windows) {
        "Scripts/python.exe"
    } else {
        "bin/python"
    })
}

/// The arguments of the environment's Python that run one action of the worker.
pub(super) fn speech_command(home: &Path, action: &str, voice: &str) -> (PathBuf, Vec<String>) {
    let home_text = home.to_string_lossy();
    let args = [
        "-u", "-c", WORKER, action, "--home", &home_text, "--voice", voice,
    ];
    (runtime_python(home), args.map(str::to_owned).to_vec())
}

async fn invoke(
    home: &Path,
    action: &str,
    voice: &str,
    signal: &Abort,
    backend: &dyn SpeechBackend,
) -> Result<SpeechSetup> {
    let (python, args) = speech_command(home, action, voice);
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let output = run(python.as_os_str(), &args, NO_PYTHON, signal, backend).await?;
    let setup: SpeechSetup = fl_base::json::from_str(&output)
        .map_err(|_| Error::invalid("The speech engine sent an invalid reply."))?;
    if utf16::len(&setup.message) > 8192 {
        return Err(Error::invalid("The speech engine reply is too long."));
    }
    Ok(setup)
}

pub(super) async fn check(
    home: &Path,
    voice: &str,
    signal: &Abort,
    backend: &dyn SpeechBackend,
) -> Result<SpeechSetup> {
    if !runtime_python(home).exists() {
        return Ok(SpeechSetup {
            ready: false,
            message: "The speech engine is not installed.".to_owned(),
        });
    }
    invoke(home, "check", voice, signal, backend).await
}

/// The interpreter to build a runtime with: on Windows the default `python3` may be missing or a
/// Store stub.
pub fn resolve_python_command(
    configured: &str,
    windows: bool,
    which: &dyn Fn(&str) -> Option<String>,
) -> Vec<String> {
    if !windows || configured != "python3" {
        return vec![configured.to_owned()];
    }
    let candidates: [(&str, &[&str]); 3] = [("python3", &[]), ("python", &[]), ("py", &["-3"])];
    for (name, args) in candidates {
        let stub = |path: &str| {
            path.replace('\\', "/")
                .to_lowercase()
                .contains("/microsoft/windowsapps/")
        };
        if let Some(found) = which(name).filter(|path| !stub(path)) {
            let mut command = vec![found];
            command.extend(args.iter().map(|arg| (*arg).to_owned()));
            return command;
        }
    }
    vec![configured.to_owned()]
}

/// Installs the engine into its own Python environment and downloads the model once.
pub(super) async fn prepare(
    home: &Path,
    python: &str,
    voice: &str,
    signal: &Abort,
    backend: &dyn SpeechBackend,
) -> Result<SpeechSetup> {
    tokio::fs::create_dir_all(home.join("runtimes"))
        .await
        .map_err(|error| Error::file("create", home, error))?;
    let own = runtime_python(home);
    if !own.exists() {
        let which = |name: &str| env::which(name).map(|path| path.to_string_lossy().into_owned());
        let command = resolve_python_command(python, cfg!(windows), &which);
        let runtime = runtime_dir(home);
        let runtime_text = runtime.to_string_lossy();
        let mut args: Vec<&str> = command.iter().skip(1).map(String::as_str).collect();
        args.extend(["-m", "venv", &runtime_text]);
        let program = command.first().map_or(python, String::as_str);
        if let Err(error) = run(program.as_ref(), &args, NO_PYTHON, signal, backend).await {
            let _ = tokio::fs::remove_dir_all(&runtime).await;
            return Err(error);
        }
    }
    let args = [
        "-m",
        "pip",
        "install",
        "--disable-pip-version-check",
        "--prefer-binary",
        PACKAGE,
    ];
    run(own.as_os_str(), &args, NO_PYTHON, signal, backend).await?;
    invoke(home, "prepare", voice, signal, backend).await
}
