use serde_json::json;

use crate::common::{Bench, bench, element, until};

const PAGE: &str = r##"<title>Keys</title><button id="make">Make</button><button id="use">Use</button>
<p id="out">Nothing</p><script>
const out = (text) => { document.querySelector("#out").textContent = text; };
const refused = (error) => out("Refused " + error.name);
make.onclick = () => navigator.credentials.create({ publicKey: {
  rp: { name: "Test" }, challenge: new Uint8Array(32),
  user: { id: new Uint8Array([1]), name: "pat", displayName: "Pat" },
  pubKeyCredParams: [{ type: "public-key", alg: -7 }],
} }).then((made) => out("Made " + made.type), refused);
use.onclick = () => navigator.credentials.get({ publicKey: { challenge: new Uint8Array(32) } })
  .then((key) => out("Signed " + key.type), refused);
</script>"##;

async fn click(bench: &Bench, name: &str) -> String {
    let looked = bench.look("a").await;
    let step = json!({ "do": "click", "ref": element(&looked, &format!("button \"{name}\"")) });
    let reply = bench
        .call("a", "act", json!({ "steps": [step] }))
        .await
        .unwrap();
    reply.notes.join(" ")
}

#[tokio::test(flavor = "multi_thread")]
async fn makes_a_passkey_in_the_vault_and_signs_with_it() {
    let Some(bench) = bench(&[("/", PAGE)]).await else {
        return;
    };
    bench.open("a", bench.at("localhost", "/")).await;
    let asked = click(&bench, "Make").await;
    assert!(asked.contains("Use browser_login with passkey."), "{asked}");
    let made = bench
        .call("a", "login", json!({ "passkey": true }))
        .await
        .unwrap();
    assert!(made.ok, "{made:?}");
    assert!(bench.look("a").await.contains("Made public-key"));
    let saved = bench.service.vault.logins(String::new()).await.unwrap();
    assert_eq!((saved[0].username.as_str(), saved[0].passkeys), ("pat", 1));

    // Its use asks the person, as that of a password does.
    *bench.allowed.lock().unwrap() = false;
    click(&bench, "Use").await;
    let refused = bench.call("a", "login", json!({ "passkey": true })).await;
    assert_eq!(refused.unwrap_err().message, "The person said no.");
    *bench.allowed.lock().unwrap() = true;
    let signed = bench
        .call("a", "login", json!({ "passkey": true }))
        .await
        .unwrap();
    assert!(signed.ok, "{signed:?}");
    assert!(bench.look("a").await.contains("Signed public-key"));

    // The person answers in the pane; without a login the page is refused.
    bench
        .pane("a", json!({ "action": "control", "holder": "person" }))
        .await;
    let looks = "document.querySelector('#use').click()";
    bench.script("a", looks).await;
    until("the request", || !bench.state("a")["passkey"].is_null()).await;
    let request = bench.state("a")["passkey"].clone();
    assert_eq!(request["logins"][0]["username"], "pat");
    bench
        .pane("a", json!({ "action": "passkey", "id": request["id"] }))
        .await;
    let out = "document.querySelector('#out').textContent";
    assert_eq!(bench.script("a", out).await, "\"Refused NotAllowedError\"");
    bench.dispose().await;
}
