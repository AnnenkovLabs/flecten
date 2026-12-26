//! Packages built in memory, and a store that answers from them.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use fl_base::{Abort, BoxFuture, Result, hash};
use fl_browser_extensions::{Chrome, Extensions, Fetch, Loadable, chrome_id};
use ring::rand::SystemRandom;
use ring::signature::{ECDSA_P256_SHA256_ASN1_SIGNING, EcdsaKeyPair, KeyPair};

pub struct Temp(pub PathBuf);

impl Temp {
    pub fn new() -> Self {
        let path = std::env::temp_dir().join(format!("fbx-{}", hash::uuid()));
        std::fs::create_dir_all(&path).unwrap();
        Self(fl_base::paths::real_path(path.as_ref()).unwrap())
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// An entry as written; `size` overrides what the directory claims.
#[derive(Default, Clone)]
pub struct Entry {
    pub name: String,
    pub data: Vec<u8>,
    pub mode: u32,
    pub size: Option<u32>,
    pub deflate: bool,
}

pub fn file(name: &str, data: &str) -> Entry {
    Entry {
        name: name.into(),
        data: data.into(),
        ..Entry::default()
    }
}

pub fn archive(entries: &[Entry]) -> Vec<u8> {
    let (mut locals, mut central) = (Vec::new(), Vec::new());
    for entry in entries {
        let mut crc = flate2::Crc::new();
        crc.update(&entry.data);
        let packed = if entry.deflate {
            let mut out = Vec::new();
            let level = flate2::Compression::default();
            std::io::Read::read_to_end(
                &mut flate2::read::DeflateEncoder::new(&entry.data[..], level),
                &mut out,
            )
            .unwrap();
            out
        } else {
            entry.data.clone()
        };
        let offset = locals.len() as u32;
        let size = entry.size.unwrap_or(entry.data.len() as u32);
        let name = entry.name.len() as u16;
        let mut local = [0u8; 30];
        local[..4].copy_from_slice(&0x0403_4b50u32.to_le_bytes());
        local[26..28].copy_from_slice(&name.to_le_bytes());
        locals.extend_from_slice(&local);
        locals.extend_from_slice(entry.name.as_bytes());
        locals.extend_from_slice(&packed);
        let mut record = [0u8; 46];
        record[..4].copy_from_slice(&0x0201_4b50u32.to_le_bytes());
        record[5] = 3;
        record[10..12].copy_from_slice(&(if entry.deflate { 8u16 } else { 0 }).to_le_bytes());
        record[16..20].copy_from_slice(&crc.sum().to_le_bytes());
        record[20..24].copy_from_slice(&(packed.len() as u32).to_le_bytes());
        record[24..28].copy_from_slice(&size.to_le_bytes());
        record[28..30].copy_from_slice(&name.to_le_bytes());
        record[38..42].copy_from_slice(&(entry.mode << 16).to_le_bytes());
        record[42..46].copy_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(&record);
        central.extend_from_slice(entry.name.as_bytes());
    }
    let mut end = [0u8; 22];
    end[..4].copy_from_slice(&0x0605_4b50u32.to_le_bytes());
    end[10..12].copy_from_slice(&(entries.len() as u16).to_le_bytes());
    end[12..16].copy_from_slice(&(central.len() as u32).to_le_bytes());
    end[16..20].copy_from_slice(&(locals.len() as u32).to_le_bytes());
    [locals, central, end.to_vec()].concat()
}

pub fn zip(files: &[(&str, &str)]) -> Vec<u8> {
    let entries: Vec<Entry> = files.iter().map(|(n, d)| file(n, d)).collect();
    archive(&entries)
}

fn field(number: u64, bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    for mut value in [number * 8 + 2, bytes.len() as u64] {
        while value >= 128 {
            out.push((value % 128) as u8 | 128);
            value /= 128;
        }
        out.push(value as u8);
    }
    out.extend_from_slice(bytes);
    out
}

/// A developer's key, and the CRX3 packages it signs.
pub struct Signer {
    pair: EcdsaKeyPair,
    pub key: Vec<u8>,
    pub id: String,
}

impl Signer {
    pub fn new() -> Self {
        let random = SystemRandom::new();
        let algorithm = &ECDSA_P256_SHA256_ASN1_SIGNING;
        let document = EcdsaKeyPair::generate_pkcs8(algorithm, &random).unwrap();
        let pair = EcdsaKeyPair::from_pkcs8(algorithm, document.as_ref(), &random).unwrap();
        // SubjectPublicKeyInfo of a P-256 point.
        let prefix = [
            0x30, 0x59, 0x30, 0x13, 0x06, 0x07, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01, 0x06,
            0x08, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07, 0x03, 0x42, 0x00,
        ];
        let key = [&prefix[..], pair.public_key().as_ref()].concat();
        let id = chrome_id(&hash::sha256(&key));
        Self { pair, key, id }
    }

    pub fn crx(&self, zip: &[u8]) -> Vec<u8> {
        let signed = field(1, &hash::sha256(&self.key)[..16]);
        let size = (signed.len() as u32).to_le_bytes();
        let message = [&b"CRX3 SignedData\0"[..], &size, &signed, zip].concat();
        let signature = self.pair.sign(&SystemRandom::new(), &message).unwrap();
        let proof = [field(1, &self.key), field(2, signature.as_ref())].concat();
        let header = [field(3, &proof), field(10_000, &signed)].concat();
        let length = (header.len() as u32).to_le_bytes();
        [&b"Cr24"[..], &3u32.to_le_bytes(), &length, &header, zip].concat()
    }
}

type Answer = Box<dyn Fn(&str) -> Vec<u8> + Send + Sync>;

pub struct Store(pub Answer);

impl Fetch for Store {
    fn get(&self, url: String, _: Abort) -> BoxFuture<'static, Result<Vec<u8>>> {
        let answer = (self.0)(&url);
        Box::pin(async move { Ok(answer) })
    }
}

/// A Chrome that loads everything and remembers what.
#[derive(Default)]
pub struct Loads(pub Mutex<Vec<(String, Option<Loadable>)>>);

impl Chrome for Loads {
    fn set(&self, id: String, load: Option<Loadable>) -> BoxFuture<'static, Result<()>> {
        self.0.lock().unwrap().push((id, load));
        Box::pin(async { Ok(()) })
    }

    fn runtime_id(&self, id: String) -> BoxFuture<'static, Option<String>> {
        Box::pin(async move { Some(format!("run-{id}")) })
    }
}

pub fn open(root: &Path, answer: impl Fn(&str) -> Vec<u8> + Send + Sync + 'static) -> Extensions {
    let store = Arc::new(Store(Box::new(answer)));
    Extensions::new(root, store, Arc::new(Loads::default()))
}

pub fn manifest(more: &str) -> String {
    let comma = if more.is_empty() { "" } else { "," };
    format!(r#"{{"manifest_version":3,"name":"__MSG_title__","version":"1.0"{comma}{more}}}"#)
}
