use crate::settings::data;
use sha2::{Digest, Sha256};
use std::{fs, io, path::Path, process::Command, thread, time::Duration};

const MODELS: [(&str, u64, &str, &str); 2] = [
    (
        "nemotron-unified-Q8_0.gguf", 740361088,
        "https://huggingface.co/handy-computer/nemotron-labs-unified-asr-0.6b-gguf/resolve/main/nemotron-labs-unified-asr-0.6b-Q8_0.gguf",
        "53af479a0b724cf53a4c60931bac1808f5cee6d3c0fe52bbd29a310ad8fd662c",
    ),
    (
        "silero-vad.gguf", 1241056,
        "https://huggingface.co/handy-computer/silero-vad-v6.2-gguf/resolve/main/silero-vad-v6.2-F32.gguf",
        "0d871a800c420fdd5d1b17a3aea4296d1c39608f0ff4a9295eb76457eb1c88e6",
    ),
];

fn size(path: &Path) -> u64 {
    fs::metadata(path).map_or(0, |m| m.len())
}

pub fn models_ready() -> bool {
    let dir = data().join("models");
    MODELS.iter().all(|(name, bytes, _, _)| size(&dir.join(name)) == *bytes)
}

/// Blocking. Call on the download thread.
pub fn fetch_models(progress: impl Fn(f32)) -> Result<(), String> {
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
                let mut curl = Command::new("curl").args(["-fL", "-C", "-", "-o"])
                    .arg(&part).arg(url).stdout(std::process::Stdio::null()).spawn().map_err(error)?;
                loop {
                    if let Some(status) = curl.try_wait().map_err(error)? {
                        if !status.success() {
                            return Err(format!("Could not download {name} ({status})."));
                        }
                        break;
                    }
                    progress((done + size(&part)) as f32 / total);
                    thread::sleep(Duration::from_millis(250));
                }
            }
            let mut hash = Sha256::new();
            io::copy(&mut fs::File::open(&part).map_err(error)?, &mut hash).map_err(error)?;
            if format!("{:x}", hash.finalize()) != expected {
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
