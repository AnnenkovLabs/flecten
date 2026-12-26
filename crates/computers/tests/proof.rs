use fl_computers::{ProofDevice, ProofRequest, Prover};
use serde_json::json;

#[test]
fn a_stranger_gets_a_random_proof_and_askers_are_limited() {
    let request = ProofRequest::parse(json!({
        "deviceId": "dev", "nonce": "0123456789abcdef"
    }))
    .unwrap();
    assert!(ProofRequest::parse(json!({ "deviceId": "dev", "nonce": "short" })).is_err());
    let prover = Prover::default();
    let known = [ProofDevice {
        id: "dev",
        secret_hash: "00112233",
    }];
    let first = prover.answer(&known, "a", &request).unwrap();
    assert_eq!(first, prover.answer(&known, "a", &request).unwrap());
    let stranger = prover.answer(&[], "b", &request).unwrap();
    assert_ne!(stranger, prover.answer(&[], "b", &request).unwrap());
    for _ in 2..60 {
        prover.answer(&known, "a", &request).unwrap();
    }
    let error = prover.answer(&known, "a", &request).unwrap_err();
    assert_eq!(error.message, "too many requests");
}
