//! JPEG in parallel bands. Every band is a picture of its own, so threads can encode them at the same time; the joint picture
//! has a restart marker between the bands, where the encoder state starts again from zero anyway.

use jpeg_encoder::{ColorType, Encoder, SamplingFactor};

/// One MCU is 16 by 16 pixels with this sampling, so bands start at a multiple of this.
pub const MCU: u32 = 16;

/// A band of `width` pixels, RGBA.
pub fn encode(rgba: &[u8], width: u32, height: u32) -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = Encoder::new(&mut out, 75);
    encoder.set_sampling_factor(SamplingFactor::F_2_2);
    encoder.encode(rgba, width as u16, height as u16, ColorType::Rgba).expect("writing to memory");
    out
}

/// Joins the JPEGs of bands that follow each other. All have `rows` rows (a multiple of `MCU`) except the last, `width` is the same.
pub fn join(bands: Vec<Vec<u8>>, width: u32, rows: u32, height: u32) -> Vec<u8> {
    if bands.len() == 1 {
        return bands.into_iter().next().expect("one band");
    }
    let (sof, sos, scan) = markers(&bands[0]);
    let first = &bands[0];
    let interval = (width.div_ceil(MCU) * (rows / MCU)) as u16;
    let mut out = Vec::with_capacity(bands.iter().map(Vec::len).sum());
    out.extend_from_slice(&first[..sos]);
    out.extend_from_slice(&[0xFF, 0xDD, 0, 4]);
    out.extend_from_slice(&interval.to_be_bytes());
    out.extend_from_slice(&first[sos..scan]);
    // The frame header says how tall the whole picture is: marker, length, precision, then the height.
    out[sof + 5..sof + 7].copy_from_slice(&(height as u16).to_be_bytes());
    for (i, band) in bands.iter().enumerate() {
        let (.., scan) = markers(band);
        out.extend_from_slice(&band[scan..band.len() - 2]);
        if i + 1 < bands.len() {
            out.extend_from_slice(&[0xFF, 0xD0 + (i % 8) as u8]);
        }
    }
    out.extend_from_slice(&[0xFF, 0xD9]);
    out
}

/// Positions of the frame header, the scan header and the first byte of the scan data.
fn markers(jpeg: &[u8]) -> (usize, usize, usize) {
    let (mut at, mut sof) = (2, 0);
    loop {
        let (marker, len) = (jpeg[at + 1], u16::from_be_bytes([jpeg[at + 2], jpeg[at + 3]]) as usize);
        match marker {
            0xC0 => sof = at,
            0xDA => return (sof, at, at + 2 + len),
            _ => {}
        }
        at += 2 + len;
    }
}
