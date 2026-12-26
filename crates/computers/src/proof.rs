//! Before a secret goes to an address another computer told, that address shows that it knows the
//! hash of the secret.
//! ponytail: a relay on the same plain http network can forward the question to the real computer;
//! only https ways are safe against that, which TLS already covers.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use fl_base::hash::{hex, random_bytes, sha256};
use fl_base::{Abort, BoxFuture, Result};
use fl_daemon_core::{ProblemCode, refuse};
use fl_proto::check::len;
use fl_proto::{Issue, Validate, parsed};
use ring::hmac;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::http;
use crate::util::lock;

const LABEL: &str = "flecten-computer-proof-1";
const PROOF_TIMEOUT: Duration = Duration::from_secs(5);
const PER_MINUTE: u32 = 60;

/// Body of `POST /api/proof`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProofRequest {
    pub device_id: String,
    pub nonce: String,
}

impl Validate for ProofRequest {
    fn validate(&mut self, path: &str) -> std::result::Result<(), Issue> {
        len(&self.device_id, 1, 64, path, "deviceId")?;
        len(&self.nonce, 16, 128, path, "nonce")
    }
}

parsed!(ProofRequest);

/// A paired device as the proof needs it.
pub struct ProofDevice<'a> {
    pub id: &'a str,
    /// SHA-256 of the key of the device, in hex.
    pub secret_hash: &'a str,
}

fn message(nonce: &str) -> String {
    format!("{LABEL}\n{nonce}")
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&text[at..at + 2], 16).ok())
        .collect()
}

struct Window {
    count: u32,
    until: Instant,
}

/// The answering side, with a limit for each peer address.
#[derive(Default)]
pub struct Prover(Mutex<HashMap<String, Window>>);

impl Prover {
    /// The `proof` in hex, keyed with the stored hash of the device, random for a stranger.
    pub fn answer(
        &self,
        devices: &[ProofDevice<'_>],
        peer: &str,
        request: &ProofRequest,
    ) -> Result<String> {
        let now = Instant::now();
        {
            let mut asked = lock(&self.0);
            asked.retain(|_, window| window.until > now);
            let window = asked.entry(peer.to_owned()).or_insert(Window {
                count: 0,
                until: now + Duration::from_secs(60),
            });
            window.count += 1;
            if window.count > PER_MINUTE {
                return Err(refuse(
                    429,
                    ProblemCode::PairRateLimited,
                    "too many requests",
                ));
            }
        }
        let known = devices.iter().find(|device| device.id == request.device_id);
        let key = known
            .and_then(|device| unhex(device.secret_hash))
            .unwrap_or_else(|| random_bytes::<32>().to_vec());
        let key = hmac::Key::new(hmac::HMAC_SHA256, &key);
        Ok(hex(
            hmac::sign(&key, message(&request.nonce).as_bytes()).as_ref()
        ))
    }
}

/// The asking side. `secret` is `<deviceId>.<key>` and never leaves this computer here.
pub fn proves(origin: &str, secret: &str, signal: &Abort) -> BoxFuture<'static, Result<bool>> {
    let origin = origin.to_owned();
    let secret = secret.to_owned();
    let signal = signal.with_timeout(PROOF_TIMEOUT);
    Box::pin(async move {
        let (device_id, key) = secret.split_once('.').unwrap_or_default();
        let nonce = URL_SAFE_NO_PAD.encode(random_bytes::<32>());
        let request = http::client()?
            .post(format!("{origin}/api/proof"))
            .header("content-type", "application/json")
            .header("origin", &origin)
            .body(json!({ "deviceId": device_id, "nonce": nonce }).to_string());
        let response = http::send(request, &signal).await.map_err(|failed| {
            crate::pairing::unreachable(&failed, "The computer cannot be reached.")
        })?;
        if !response.status().is_success() {
            return Ok(false);
        }
        let answer = http::json(response, &signal).await?;
        let proof = answer["proof"].as_str().filter(|text| text.len() == 64);
        let Some(proof) = proof.and_then(unhex) else {
            return Ok(false);
        };
        let key = hmac::Key::new(hmac::HMAC_SHA256, &sha256(key.as_bytes()));
        Ok(hmac::verify(&key, message(&nonce).as_bytes(), &proof).is_ok())
    })
}
