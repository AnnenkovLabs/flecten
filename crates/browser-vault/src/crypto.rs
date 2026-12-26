//! The old ciphers of other browsers, and random choices.

use cbc::Decryptor;
use cbc::cipher::block_padding::Pkcs7;
use cbc::cipher::{BlockModeDecrypt, KeyIvInit};
use fl_base::hash::random_bytes;

fn open<C: KeyIvInit + BlockModeDecrypt>(key: &[u8], iv: &[u8], data: &[u8]) -> Option<Vec<u8>> {
    C::new_from_slices(key, iv)
        .ok()?
        .decrypt_padded_vec::<Pkcs7>(data)
        .ok()
}

/// The plain bytes; nothing when the key does not fit.
pub(crate) fn aes128_cbc(key: &[u8], iv: &[u8], data: &[u8]) -> Option<Vec<u8>> {
    open::<Decryptor<aes::Aes128>>(key, iv, data)
}

pub(crate) fn aes256_cbc(key: &[u8], iv: &[u8], data: &[u8]) -> Option<Vec<u8>> {
    open::<Decryptor<aes::Aes256>>(key, iv, data)
}

pub(crate) fn triple_des_cbc(key: &[u8], iv: &[u8], data: &[u8]) -> Option<Vec<u8>> {
    open::<Decryptor<des::TdesEde3>>(key, iv, data)
}

/// A number below `limit`, each equally likely.
pub(crate) fn random_below(limit: usize) -> usize {
    let limit = limit as u64;
    // Numbers above the last full round would make the small ones more likely.
    let last = u64::MAX - u64::MAX % limit;
    loop {
        let number = u64::from_le_bytes(random_bytes());
        if number < last {
            return (number % limit) as usize;
        }
    }
}
