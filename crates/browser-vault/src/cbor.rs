//! The part of CBOR (RFC 8949) that WebAuthn needs: integers, bytes, text and maps.

pub(crate) enum Cbor {
    Number(i64),
    Text(&'static str),
    Bytes(Vec<u8>),
    Map(Vec<(Cbor, Cbor)>),
}

fn head(major: u8, value: u64, out: &mut Vec<u8>) {
    let kind = major << 5;
    match value {
        0..24 => out.push(kind | value as u8),
        24..0x100 => out.extend([kind | 24, value as u8]),
        0x100..0x1_0000 => {
            out.push(kind | 25);
            out.extend((value as u16).to_be_bytes());
        }
        _ => {
            out.push(kind | 27);
            out.extend(value.to_be_bytes());
        }
    }
}

impl Cbor {
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        self.write(&mut out);
        out
    }

    fn write(&self, out: &mut Vec<u8>) {
        match self {
            Self::Number(value) if *value < 0 => head(1, value.unsigned_abs() - 1, out),
            Self::Number(value) => head(0, value.unsigned_abs(), out),
            Self::Text(text) => {
                head(3, text.len() as u64, out);
                out.extend(text.as_bytes());
            }
            Self::Bytes(bytes) => {
                head(2, bytes.len() as u64, out);
                out.extend(bytes);
            }
            Self::Map(entries) => {
                head(5, entries.len() as u64, out);
                for (key, value) in entries {
                    key.write(out);
                    value.write(out);
                }
            }
        }
    }
}
