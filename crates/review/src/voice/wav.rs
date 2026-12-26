//! Spoken answers reach the window as mono PCM16 WAV.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use fl_base::{Error, Result};
use serde::Serialize;

/// Base64 must fit in the 4 MiB envelope between the window and the core.
pub(super) const MAX_WAV_BYTES: usize = 3 * 1024 * 1024 - 1024;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Speech {
    pub audio: String,
    pub sample_rate: u32,
}

fn u16_at(bytes: &[u8], at: usize) -> u16 {
    bytes
        .get(at..at + 2)
        .map_or(0, |b| u16::from_le_bytes([b[0], b[1]]))
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    bytes
        .get(at..at + 4)
        .map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

pub(super) fn speech_wav(wav: &[u8]) -> Result<Speech> {
    if wav.len() > MAX_WAV_BYTES {
        return Err(Error::invalid(
            "Synthesized speech exceeds the audio size limit.",
        ));
    }
    if wav.get(0..4) != Some(b"RIFF") || wav.get(8..12) != Some(b"WAVE") {
        return Err(Error::invalid("Speech synthesis did not return WAV audio."));
    }
    let (mut channels, mut rate, mut samples) = (0usize, 0u32, &wav[..0]);
    let mut at = 12;
    while at + 8 <= wav.len() {
        let size = u32_at(wav, at + 4) as usize;
        let start = at + 8;
        let Some(body) = wav.get(start..start.saturating_add(size)) else {
            break;
        };
        match wav.get(at..at + 4) {
            Some(b"fmt ") if size >= 16 && u16_at(body, 0) == 1 && u16_at(body, 14) == 16 => {
                channels = u16_at(body, 2).into();
                rate = u32_at(body, 4);
            }
            Some(b"data") => samples = body,
            _ => {}
        }
        at = start + size + size % 2;
    }
    if channels == 0
        || rate == 0
        || samples.is_empty()
        || !samples.len().is_multiple_of(channels * 2)
    {
        return Err(Error::invalid(
            "Speech synthesis did not return PCM16 WAV audio.",
        ));
    }
    let speech = |bytes: &[u8]| Speech {
        audio: STANDARD.encode(bytes),
        sample_rate: rate,
    };
    if channels == 1 {
        return Ok(speech(wav));
    }
    let size = (samples.len() / channels) as u32;
    let mut mono = Vec::with_capacity(44 + size as usize);
    mono.extend_from_slice(&wav[..12]);
    mono[4..8].copy_from_slice(&(36 + size).to_le_bytes());
    mono.extend_from_slice(b"fmt ");
    mono.extend_from_slice(&16u32.to_le_bytes());
    mono.extend_from_slice(&1u16.to_le_bytes());
    mono.extend_from_slice(&1u16.to_le_bytes());
    mono.extend_from_slice(&rate.to_le_bytes());
    mono.extend_from_slice(&rate.wrapping_mul(2).to_le_bytes());
    mono.extend_from_slice(&2u16.to_le_bytes());
    mono.extend_from_slice(&16u16.to_le_bytes());
    mono.extend_from_slice(b"data");
    mono.extend_from_slice(&size.to_le_bytes());
    for frame in samples.chunks_exact(channels * 2) {
        let sum: i32 = frame
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| i32::from(i16::from_le_bytes(*b)))
            .sum();
        // Halves round towards positive infinity.
        let mean = (f64::from(sum) / channels as f64 + 0.5).floor() as i16;
        mono.extend_from_slice(&mean.to_le_bytes());
    }
    Ok(speech(&mono))
}
