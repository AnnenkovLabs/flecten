//! Length of recordings, read from their containers.

const MPEG1: [u32; 15] = [
    0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320,
];
const MPEG2: [u32; 15] = [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160];

fn u32_be(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

fn u32_le(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

/// Seconds of a recording of this type, when its container tells.
pub(crate) fn duration(bytes: &[u8], media_type: &str) -> Option<f64> {
    match media_type {
        "audio/wav" => wav(bytes),
        "audio/mpeg" => mp3(bytes),
        "audio/flac" => flac(bytes),
        _ => None,
    }
}

/// Size of the ID3 tag in front of the first frame. `None` when the tag is damaged.
fn id3(bytes: &[u8]) -> Option<usize> {
    if bytes.len() < 10 || !bytes.starts_with(b"ID3") {
        return Some(0);
    }
    let size = &bytes[6..10];
    if size.iter().any(|byte| *byte >= 128) {
        return None;
    }
    let size = size
        .iter()
        .fold(0, |sum, byte| (sum << 7) | usize::from(*byte));
    let footer = if bytes[5] & 16 > 0 { 10 } else { 0 };
    Some(size + 10 + footer)
}

/// Adds up the real MPEG Layer III frames, so variable bit rates count right.
fn mp3(bytes: &[u8]) -> Option<f64> {
    let mut offset = id3(bytes)?;
    let mut duration = 0.0;
    while let Some(header) = u32_be(bytes, offset) {
        if bytes.len() - offset == 128 && bytes[offset..].starts_with(b"TAG") {
            break;
        }
        let version = (header >> 19) & 3;
        let layer = (header >> 17) & 3;
        if header >> 21 != 0x7ff || version == 1 || layer != 1 {
            return None;
        }
        let mpeg1 = version == 3;
        let rate = *[44_100, 48_000, 32_000].get((header >> 10) as usize & 3)?;
        let bitrate = *(if mpeg1 { MPEG1 } else { MPEG2 }).get((header >> 12) as usize & 15)?;
        if bitrate == 0 {
            return None;
        }
        let rate = rate
            / match version {
                3 => 1,
                2 => 2,
                _ => 4,
            };
        let padding = (header >> 9) & 1;
        offset += ((if mpeg1 { 144_000 } else { 72_000 }) * bitrate / rate + padding) as usize;
        if offset > bytes.len() {
            return None;
        }
        let samples = if mpeg1 { 1152.0 } else { 576.0 };
        duration += samples / f64::from(rate);
    }
    (duration > 0.0).then_some(duration)
}

fn flac(bytes: &[u8]) -> Option<f64> {
    let info = bytes.len() >= 42
        && bytes.starts_with(b"fLaC")
        && bytes[4] & 127 == 0
        && bytes[5..8] == [0, 0, 34];
    if !info {
        return None;
    }
    let packed = u64::from_be_bytes(bytes[18..26].try_into().ok()?);
    let (rate, samples) = (packed >> 44, packed & 0xf_ffff_ffff);
    (rate > 0 && samples > 0).then_some(samples as f64 / rate as f64)
}

fn wav(bytes: &[u8]) -> Option<f64> {
    if bytes.len() < 12 || !bytes.starts_with(b"RIFF") || &bytes[8..12] != b"WAVE" {
        return None;
    }
    let (mut byte_rate, mut data) = (0, 0);
    let mut offset = 12;
    while let Some(size) = u32_le(bytes, offset + 4) {
        let size = size as usize;
        if offset + 8 + size > bytes.len() {
            return None;
        }
        match &bytes[offset..offset + 4] {
            b"fmt " if size >= 16 => byte_rate = u32_le(bytes, offset + 16)?,
            b"data" => data += size,
            _ => {}
        }
        offset += 8 + size + size % 2;
    }
    (byte_rate > 0).then(|| data as f64 / f64::from(byte_rate))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mp3_frames_of_different_bit_rates_add_up() {
        let mut bytes = vec![0; 417 + 626];
        bytes[..4].copy_from_slice(&0xfffb_9000_u32.to_be_bytes());
        bytes[417..421].copy_from_slice(&0xfffb_b000_u32.to_be_bytes());
        let seconds = mp3(&bytes).unwrap();
        assert!((seconds - 2304.0 / 44_100.0).abs() < 1e-9);
        let mut tagged = b"ID3\x04\x00\x00\x00\x00\x00\x05-----".to_vec();
        tagged.extend(&bytes);
        assert_eq!(mp3(&tagged), Some(seconds));
        assert_eq!(mp3(b"invalid"), None);
        assert_eq!(mp3(&bytes[..500]), None);
    }

    #[test]
    fn flac_and_wav_headers_tell_the_length() {
        let mut bytes = vec![0; 42];
        bytes[..4].copy_from_slice(b"fLaC");
        bytes[7] = 34;
        bytes[18..26].copy_from_slice(&((16_000_u64 << 44) | 32_000).to_be_bytes());
        assert_eq!(flac(&bytes), Some(2.0));

        let mut bytes = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0".to_vec();
        bytes.extend(16_000_u32.to_le_bytes());
        bytes.extend(32_000_u32.to_le_bytes());
        bytes.extend(b"\x02\0\x10\0data");
        bytes.extend(16_000_u32.to_le_bytes());
        bytes.resize(bytes.len() + 16_000, 0);
        assert_eq!(wav(&bytes), Some(0.5));
        assert_eq!(wav(&bytes[..100]), None);
    }
}
