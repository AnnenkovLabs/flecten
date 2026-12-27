use crate::settings::data;
use sha2::{Digest, Sha256};
use std::{fs, io::{self, Read}, path::Path, process::{Child, Command}, thread, time::Duration,
    sync::{Mutex, atomic::{AtomicBool, Ordering::SeqCst}}};

const MODELS: [(&str, u64, &str, &str); 3] = [
    (
        "nemotron-unified-Q8_0.gguf", 740361088,
        "https://huggingface.co/handy-computer/nemotron-labs-unified-asr-0.6b-gguf/resolve/b4e9896606dea32ab54d35ad8751e54864fb1af2/nemotron-labs-unified-asr-0.6b-Q8_0.gguf",
        "53af479a0b724cf53a4c60931bac1808f5cee6d3c0fe52bbd29a310ad8fd662c",
    ),
    (
        "silero-vad.gguf", 1241056,
        "https://huggingface.co/handy-computer/silero-vad-v6.2-gguf/resolve/a9b2d61c20ae4ddf3644edb34969e8185a485448/silero-vad-v6.2-F32.gguf",
        "0d871a800c420fdd5d1b17a3aea4296d1c39608f0ff4a9295eb76457eb1c88e6",
    ),
    (
        "smart-turn-v3.2-Q8_0.gguf", 10658336,
        "https://huggingface.co/handy-computer/smart-turn-v3.2-gguf/resolve/c298dfe77553dc2f15a2b2ffee6d256abf96e82a/smart-turn-v3.2-Q8_0.gguf",
        "23ff4cde7f41b2466cfe39ef273ef67d84c00fe203a732b808eafceecdb25982",
    ),
];

fn size(path: &Path) -> u64 {
    fs::metadata(path).map_or(0, |m| m.len())
}

fn there(models: &[(&str, u64, &str, &str)]) -> bool {
    let dir = data().join("models");
    models.iter().all(|(name, bytes, _, _)| size(&dir.join(name)) == *bytes)
}

pub fn models_ready() -> bool { there(&MODELS) }

/// The last model only makes listening better.
pub fn can_listen() -> bool { there(&MODELS[..2]) }

static BUSY: AtomicBool = AtomicBool::new(false);
static STOPPED: AtomicBool = AtomicBool::new(false);
/// The curl that runs, so that a cancel reaches it even as the program ends.
static CURL: Mutex<Option<Child>> = Mutex::new(None);

/// The one download that may run: two would write into the same part file.
pub struct Download(());

impl Download {
    pub fn claim() -> Option<Self> {
        if BUSY.swap(true, SeqCst) { return None }
        STOPPED.store(false, SeqCst);
        Some(Self(()))
    }

    /// Blocking. Call on the download thread. `Err(None)` after a cancel; the next run goes on from where this one stopped.
    pub fn run(self, progress: impl Fn(f32)) -> Result<(), Option<String>> {
        fetch_models(progress).map_err(|e| (!STOPPED.load(SeqCst)).then_some(e))
    }
}

impl Drop for Download {
    fn drop(&mut self) { BUSY.store(false, SeqCst) }
}

pub fn cancel_download() {
    STOPPED.store(true, SeqCst);
    if let Some(curl) = CURL.lock().unwrap().as_mut() { let _ = curl.kill(); }
}

fn fetch_models(progress: impl Fn(f32)) -> Result<(), String> {
    let dir = data().join("models");
    let error = |e: io::Error| e.to_string();
    fs::create_dir_all(&dir).map_err(error)?;
    let total = MODELS.iter().map(|m| m.1).sum::<u64>() as f32;
    let mut done = 0;
    for (name, bytes, url, expected) in MODELS {
        let path = dir.join(name);
        if size(&path) != bytes {
            let part = dir.join(format!("{name}.part"));
            if size(&part) != bytes {
                // A line that says nothing for a minute is given up.
                let curl = Command::new("curl")
                    .args(["-fL", "--connect-timeout", "30", "--speed-limit", "1024", "--speed-time", "60", "-C", "-", "-o"])
                    .arg(&part).arg(url).stdout(std::process::Stdio::null()).spawn().map_err(error)?;
                *CURL.lock().unwrap() = Some(curl);
                loop {
                    if STOPPED.load(SeqCst) { cancel_download() }
                    let status = CURL.lock().unwrap().as_mut().unwrap().try_wait().map_err(error)?;
                    if let Some(status) = status {
                        if !status.success() {
                            return Err(format!("Could not download {name} ({status})."));
                        }
                        break;
                    }
                    progress((done + size(&part)) as f32 / total);
                    thread::sleep(Duration::from_millis(250));
                }
            }
            if sha256(&part).map_err(error)? != expected {
                fs::remove_file(part).map_err(error)?;
                return Err(format!("SHA-256 mismatch for {name}."));
            }
            fs::rename(part, path).map_err(error)?;
        }
        done += bytes;
        progress(done as f32 / total);
    }
    Ok(())
}

fn sha256(path: &Path) -> io::Result<String> {
    let mut file = fs::File::open(path)?;
    let mut hash = Sha256::new();
    let mut chunk = vec![0; 1 << 20];
    loop {
        match file.read(&mut chunk)? {
            0 => return Ok(hash.finalize().iter().map(|byte| format!("{byte:02x}")).collect()),
            read => hash.update(&chunk[..read]),
        }
    }
}
