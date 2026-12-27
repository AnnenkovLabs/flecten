//! Recognition processes (`flecten-js --voice-host`): one per recording, loaded ahead of it and
//! kept while the user talks. A native crash or the graphics driver never reaches the core.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fl_base::{Abort, Error, Result, env, utf16};
use serde::Deserialize;
use tokio::io::BufReader;
use tokio::process::Command;

use super::host_process::{Host, stopped};
use super::install::{engine_dir, model_path};
use super::models::{Computer, Gpu, VoiceModel};
use crate::runner::lock;

/// A recording is at most 90 s; a preloaded model waits a little longer than that.
const PRELOAD: Duration = Duration::from_secs(100);
/// How long a graphics card may stay silent before the processor takes the recording: a hung
/// driver neither answers nor fails. A first run that compiles shaders fits.
// shortcut: a model that the processor itself needs longer for is started once more; tell it apart
// by the device in the host's answer if that shows up.
const GPU_ANSWER: Duration = Duration::from_secs(90);
/// Listing the devices opens the driver and nothing else.
const PROBE: Duration = Duration::from_secs(20);
/// ggml device types of the graphics cards.
const GPU: i64 = 1;
const INTEGRATED_GPU: i64 = 2;

struct Waiting {
    key: String,
    host: Host,
    number: u64,
}

#[derive(Default)]
struct Slot {
    waiting: Option<Waiting>,
    kept: u64,
}

#[derive(Deserialize)]
struct Device {
    name: String,
    kind: String,
    memory: f64,
    #[serde(rename = "type")]
    kind_code: i64,
}

#[derive(Deserialize)]
struct Devices {
    devices: Vec<Device>,
    memory: f64,
    cpu: String,
}

pub(super) struct LocalSpeech {
    /// The helper and its arguments; `None` finds `flecten-js` when it is first needed.
    command: Option<Vec<OsString>>,
    home: PathBuf,
    slot: Arc<Mutex<Slot>>,
}

fn key_of(model: &VoiceModel, language: &str) -> String {
    format!("{} {language}", model.id)
}

impl LocalSpeech {
    pub fn new(command: Option<Vec<OsString>>, home: PathBuf) -> Self {
        Self {
            command,
            home,
            slot: Arc::default(),
        }
    }

    fn start(&self, args: &[&OsStr], cpu_only: bool) -> Result<Host> {
        let found = match &self.command {
            Some(command) => command.clone(),
            None => {
                let helper = fl_base::js::voice_host_command()?;
                let mut command = vec![helper.program.into_os_string()];
                command.extend(helper.args.into_iter().map(OsString::from));
                command
            }
        };
        let (program, leading) = found.split_first().ok_or_else(stopped)?;
        let engine = engine_dir(&self.home);
        // Windows finds the ggml libraries through PATH, whose variable it may spell `Path`.
        let name = std::env::vars_os()
            .map(|(name, _)| name)
            .find(|name| name.eq_ignore_ascii_case("PATH"))
            .unwrap_or_else(|| "PATH".into());
        let mut path = engine.clone().into_os_string();
        path.push(if cfg!(windows) { ";" } else { ":" });
        path.push(env::text("PATH").unwrap_or_default());
        let mut command = Command::new(program);
        command
            .args(leading)
            .arg(&engine)
            .args(args)
            .env(name, path)
            // Compiled programs stay out of the cache that every game and window competes for.
            .env("__GL_SHADER_DISK_CACHE_PATH", &engine)
            .env("__GL_SHADER_DISK_CACHE_SKIP_CLEANUP", "1")
            .env("MESA_SHADER_CACHE_DIR", &engine)
            .current_dir(&engine)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        if cpu_only {
            // Never opens the GPU driver.
            command.env("TRANSCRIBE_BACKENDS", "cpu");
        }
        #[cfg(windows)]
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        let mut child = command
            .spawn()
            .map_err(|error| Error::invalid(format!("The speech engine did not start: {error}")))?;
        let stdin = child.stdin.take();
        let stdout = child.stdout.take().ok_or_else(stopped)?;
        Ok(Host {
            child,
            stdin,
            stdout: BufReader::new(stdout),
        })
    }

    fn start_model(&self, model: &VoiceModel, language: &str, cpu_only: bool) -> Result<Host> {
        let path = model_path(&self.home, model);
        self.start(&[path.as_os_str(), language.as_ref()], cpu_only)
    }

    fn take(&self) -> Option<Waiting> {
        lock(&self.slot).waiting.take()
    }

    fn keep(&self, key: String, host: Host) {
        let number = {
            let mut slot = lock(&self.slot);
            slot.kept += 1;
            let number = slot.kept;
            slot.waiting = Some(Waiting { key, host, number });
            number
        };
        let slot = Arc::clone(&self.slot);
        drop(tokio::spawn(async move {
            tokio::time::sleep(PRELOAD).await;
            let mut slot = lock(&slot);
            if slot.waiting.as_ref().is_some_and(|w| w.number == number) {
                slot.waiting = None;
            }
        }));
    }

    /// The waiting host when it fits, otherwise a new one.
    fn claim(&self, model: &VoiceModel, language: &str) -> Result<Host> {
        if let Some(mut previous) = self.take()
            && previous.key == key_of(model, language)
            && previous.host.running()
        {
            return Ok(previous.host);
        }
        self.start_model(model, language, false)
    }

    /// Best effort: a host that cannot start fails again in `transcribe`, which says why.
    pub fn preload(&self, model: &VoiceModel, language: &str) {
        if let Ok(host) = self.claim(model, language) {
            self.keep(key_of(model, language), host);
        }
    }

    /// With `live` the model stays loaded for the next part of the same recording.
    pub async fn transcribe(
        &self,
        model: &VoiceModel,
        language: &str,
        wav: &[u8],
        signal: &Abort,
        live: bool,
    ) -> Result<String> {
        signal.check()?;
        let mut host = self.claim(model, language)?;
        let card = signal.with_timeout(GPU_ANSWER);
        let answer = match host.ask(&card, Some(wav), live).await {
            Ok(answer) => answer,
            Err(error) => {
                signal.check()?;
                // A game may hold the whole card, or its driver may fail or hang: the processor works.
                host = self.start_model(model, language, true)?;
                match host.ask(signal, Some(wav), live).await {
                    Ok(answer) => answer,
                    Err(_) => return Err(error),
                }
            }
        };
        if live {
            self.keep(key_of(model, language), host);
        }
        match answer["text"].as_str() {
            Some(text) if utf16::len(text) <= super::MAX_TEXT => Ok(text.to_owned()),
            _ => Err(Error::invalid("The speech recognition reply has no text.")),
        }
    }

    /// Best effort: a card that fails here fails in `transcribe` too, which has the processor.
    pub async fn warm_up(&self, model: &VoiceModel, signal: &Abort) -> Result<()> {
        signal.check()?;
        if let Ok(mut host) = self.start_model(model, "warm-up", false) {
            let _ = host.ask(signal, None, false).await;
        }
        signal.check()
    }

    /// What `speed_on` needs to know about this computer, and the name to show for it.
    pub async fn devices(&self, signal: &Abort) -> Result<(String, Computer)> {
        signal.check()?;
        let list = async |cpu_only| -> Result<Devices> {
            let probe = signal.with_timeout(PROBE);
            let answer = self.start(&[], cpu_only)?.ask(&probe, None, false).await?;
            fl_base::json::from_value(answer).map_err(|_| stopped())
        };
        // A broken graphics driver can end the process or hang it; the processor still works then.
        let found = match list(false).await {
            Ok(found) => found,
            Err(_) => list(true).await?,
        };
        let gpu = found
            .devices
            .iter()
            .find(|d| matches!(d.kind_code, GPU | INTEGRATED_GPU));
        let device = gpu
            .or_else(|| found.devices.iter().find(|d| d.kind_code == 0))
            .map_or_else(|| found.cpu.clone(), |d| d.name.clone());
        let gpu = gpu.map(|gpu| {
            // Apple GPUs share the whole memory and are as fast as a discrete card.
            let metal = gpu.kind == "metal";
            Gpu {
                memory: if metal { found.memory } else { gpu.memory },
                integrated: !metal && gpu.kind_code == INTEGRATED_GPU,
            }
        });
        let computer = Computer {
            memory: found.memory,
            gpu,
        };
        Ok((device, computer))
    }

    pub fn dispose(&self) {
        drop(self.take());
    }

    pub fn home(&self) -> &Path {
        &self.home
    }
}
