//! The JavaScript helper that runs what stays JavaScript: scripts of the agent, modules and the
//! pages of the agent browser.

mod peer;
mod process;

pub use peer::{Answer, Peer, Request, Service, number, value_of};
pub use process::HelperProcess;

use std::path::{Path, PathBuf};

use crate::{Error, Result, codes, env, paths};

/// A program with its arguments, ready to start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JsCommand {
    pub program: PathBuf,
    pub args: Vec<String>,
}

/// Runs the script `path` with the helper functions of the product.
pub fn script_command(path: &Path) -> Result<JsCommand> {
    command("--script-host", path)
}

/// What a shell starts to run a script; the path of the script comes after it.
pub fn script_host() -> Result<JsCommand> {
    let mut command = helper()?;
    command.args.push("--script-host".into());
    Ok(command)
}

/// Serves the module whose entry file is `path`.
pub fn module_host_command(path: &Path) -> Result<JsCommand> {
    command("--module-host", path)
}

/// Runs the platform services of a module, which arrive over its pipes; see `docs/RUST-JS-HOST.md`.
pub fn platform_host_command() -> Result<JsCommand> {
    let mut command = helper()?;
    command.args.push("--platform-host".into());
    Ok(command)
}

/// The browsers of the chats, which arrive over its pipes; see `docs/RUST-JS-HOST.md`.
pub fn browser_host_command() -> Result<JsCommand> {
    let mut command = helper()?;
    command.args.push("--browser-host".into());
    Ok(command)
}

/// Speech recognition: the engine folder and, optionally, a model and a language come after it.
pub fn voice_host_command() -> Result<JsCommand> {
    let mut command = helper()?;
    command.args.push("--voice-host".into());
    Ok(command)
}

fn command(mode: &str, path: &Path) -> Result<JsCommand> {
    let mut command = helper()?;
    command.args.extend([
        mode.to_owned(),
        paths::resolve(path).to_string_lossy().into_owned(),
    ]);
    Ok(command)
}

/// `FLECTEN_JS`, else `flecten-js` beside this program, else the source checkout run by Bun.
fn helper() -> Result<JsCommand> {
    if let Some(program) = env::text("FLECTEN_JS") {
        return Ok(JsCommand {
            program: PathBuf::from(program),
            args: Vec::new(),
        });
    }
    let exe = std::env::current_exe().ok();
    let name = format!("flecten-js{}", std::env::consts::EXE_SUFFIX);
    if let Some(program) = exe
        .as_ref()
        .map(|exe| exe.with_file_name(name))
        .filter(|p| p.is_file())
    {
        return Ok(JsCommand {
            program,
            args: Vec::new(),
        });
    }
    let main = exe
        .iter()
        .flat_map(|exe| exe.ancestors())
        .map(|folder| folder.join("js/main.ts"))
        .find(|main| main.is_file())
        .ok_or_else(missing)?;
    let program = env::which("bun").ok_or_else(missing)?;
    Ok(JsCommand {
        program,
        args: vec!["run".into(), main.to_string_lossy().into_owned()],
    })
}

fn missing() -> Error {
    Error::new(
        codes::NOT_FOUND,
        "flecten-js is missing next to the Flecten core; reinstall Flecten, or set FLECTEN_JS to its path",
    )
}
