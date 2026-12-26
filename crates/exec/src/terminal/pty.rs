//! A process on a pseudo terminal.

use std::io::{Read, Write};
use std::path::Path;
use std::sync::mpsc;

use fl_base::{Error, Result};
use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};

use super::TERMINAL_START_FAILED;
use super::host::Environment;
use crate::process::{CommandLine, ProcessExit};

/// The side of a pseudo terminal that the app holds.
pub(super) struct Pty {
    master: Box<dyn MasterPty + Send>,
    keys: mpsc::Sender<Vec<u8>>,
}

pub(super) struct PtyProcess {
    pub pty: Pty,
    pub output: Box<dyn Read + Send>,
    pub child: Box<dyn Child + Send + Sync>,
    pub root: u32,
}

/// Starts a process that leads its own session. `controls` makes the terminal the one of that
/// session; a launcher that opens another session inside must leave it free.
pub(super) fn open(
    line: &CommandLine,
    cwd: &Path,
    env: &Environment,
    (cols, rows): (u16, u16),
    controls: bool,
) -> Result<PtyProcess> {
    let pair = native_pty_system()
        .openpty(size(cols, rows))
        .map_err(failed)?;
    let output = pair.master.try_clone_reader().map_err(failed)?;
    let mut writer = pair.master.take_writer().map_err(failed)?;
    let (keys, typed) = mpsc::channel::<Vec<u8>>();
    // A program that does not read its input blocks the write, so only this thread waits for it.
    thread("terminal input", move || {
        for data in typed {
            if writer
                .write_all(&data)
                .and_then(|()| writer.flush())
                .is_err()
            {
                return;
            }
        }
    })?;
    let mut command = CommandBuilder::new(&line.program);
    command.args(&line.args);
    command.cwd(cwd);
    command.env_clear();
    for (name, value) in env {
        command.env(name, value);
    }
    command.set_controlling_tty(controls);
    let mut child = pair.slave.spawn_command(command).map_err(failed)?;
    let Some(root) = child.process_id() else {
        let _ = child.kill();
        return Err(failed("the terminal has no process id"));
    };
    Ok(PtyProcess {
        pty: Pty {
            master: pair.master,
            keys,
        },
        output,
        child,
        root,
    })
}

impl Pty {
    /// Types into the terminal without waiting for the program to read.
    pub fn write(&self, data: &str) {
        // After an error of the terminal nobody receives, and its process ends too.
        let _ = self.keys.send(data.as_bytes().to_vec());
    }

    pub fn resize(&self, cols: u16, rows: u16) -> Result<()> {
        self.master
            .resize(size(cols, rows))
            .map_err(|error| Error::internal(error.to_string()))
    }
}

/// Waits for the end of the process.
pub(super) fn wait(child: Box<dyn Child + Send + Sync>) -> ProcessExit {
    let child: Box<dyn Child> = child;
    match child.downcast::<std::process::Child>() {
        Ok(mut child) => std::process::Child::wait(&mut child)
            .map(ProcessExit::from)
            .unwrap_or_default(),
        Err(mut child) => ProcessExit {
            // Windows gives its codes without a sign.
            code: child.wait().ok().map(|status| status.exit_code() as i32),
            signal: None,
        },
    }
}

/// A thread for calls that block as long as the terminal lives.
pub(super) fn thread(name: &str, work: impl FnOnce() + Send + 'static) -> Result<()> {
    std::thread::Builder::new()
        .name(name.to_owned())
        .spawn(work)
        .map(|_| ())
        .map_err(failed)
}

fn size(cols: u16, rows: u16) -> PtySize {
    PtySize {
        rows,
        cols,
        pixel_width: 0,
        pixel_height: 0,
    }
}

fn failed(error: impl ToString) -> Error {
    Error::new(TERMINAL_START_FAILED, error.to_string())
}
