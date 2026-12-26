use fl_browser::AskedLogin;
use fl_proto_services::browser::LoginSecretKind;
use serde_json::json;

use crate::common::{Bench, bench, until};

const FORM: &str = r#"<title>Sign in</title><form>
<label>User <input name="user" autocomplete="username" autofocus></label>
<label>Password <input name="password" type="password"></label><button>Sign in</button></form>
<script>document.querySelector("form").onsubmit = (event) => {
  event.preventDefault();
  const form = new FormData(event.target);
  fetch("/sent?" + new URLSearchParams(form));
  document.title = "Hello " + form.get("user");
};</script>"#;

const VALUE: &str = "document.querySelector('[type=password]').value";

async fn login(bench: &Bench, args: serde_json::Value) -> String {
    let reply = bench.call("a", "login", args).await.unwrap();
    assert!(!format!("{reply:?}").contains("s3cret"));
    format!("{} {}", reply.notes.join(" "), reply.text)
}

#[tokio::test(flavor = "multi_thread")]
async fn asks_once_and_never_shows_the_password() {
    let Some(bench) = bench(&[("/", FORM)]).await else {
        return;
    };
    let secret = json!({ "password": "s3cret-word" });
    bench.save("one.localhost", "ask", secret.clone()).await;
    bench.save("kept.localhost", "never", secret).await;
    bench.open("a", bench.at("two.localhost", "/")).await;
    let none = login(&bench, json!({})).await;
    assert!(none.contains("No saved login for two.localhost"), "{none}");
    bench.go("a", bench.at("kept.localhost", "/")).await;
    let kept = login(&bench, json!({})).await;
    assert!(kept.contains("The person keeps the login for kept.localhost to themselves"));
    assert!(bench.asked.lock().unwrap().is_empty());

    bench.go("a", bench.at("one.localhost", "/")).await;
    *bench.allowed.lock().unwrap() = false;
    let refused = bench.call("a", "login", json!({})).await.unwrap_err();
    assert_eq!(refused.message, "The person said no.");
    assert_eq!(bench.script("a", VALUE).await, "\"\"");
    *bench.allowed.lock().unwrap() = true;
    let filled = login(&bench, json!({ "submit": false })).await;
    assert!(
        filled.contains("Filled the saved login for one.localhost as ann."),
        "{filled}"
    );
    assert_eq!(bench.script("a", VALUE).await, "\"s3cret-word\"");
    let sent = login(&bench, json!({})).await;
    assert!(sent.contains("and sent the form"), "{sent}");
    until("the sign-in", || {
        bench
            .hits
            .lock()
            .unwrap()
            .iter()
            .any(|(path, _)| path == "/sent")
    })
    .await;
    let asked = AskedLogin {
        site: "one.localhost".into(),
        username: "ann".into(),
    };
    // Refused, then allowed for the rest of the chat.
    assert_eq!(*bench.asked.lock().unwrap(), [asked.clone(), asked]);

    // A new account: the password is saved before the form is sent.
    bench.go("a", bench.at("new.localhost", "/")).await;
    let made = login(&bench, json!({ "create": true, "username": "kim" })).await;
    assert!(
        made.contains("Made a strong password for kim on new.localhost"),
        "{made}"
    );
    let saved = bench
        .service
        .vault
        .logins("new.localhost".into())
        .await
        .unwrap();
    assert_eq!((saved.len(), saved[0].username.as_str()), (1, "kim"));
    bench.dispose().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn offers_to_save_what_the_person_typed() {
    let Some(bench) = bench(&[("/", FORM)]).await else {
        return;
    };
    let offer = |bench: &Bench| bench.state("a")["offerSave"].clone();
    let type_in = async |bench: &Bench, word: &str| {
        for input in [
            json!({ "kind": "text", "text": "kim" }),
            json!({ "kind": "key", "key": "Tab" }),
            json!({ "kind": "text", "text": word }),
            json!({ "kind": "key", "key": "Enter" }),
        ] {
            bench
                .pane("a", json!({ "action": "input", "input": input }))
                .await;
        }
    };
    let reload = async |bench: &Bench| {
        let command = json!({ "action": "navigate", "to": "reload" });
        bench.pane("a", command).await;
    };
    let choose = async |bench: &Bench, choice: &str| {
        let id = offer(bench)["id"].clone();
        bench
            .pane(
                "a",
                json!({ "action": "saveLogin", "id": id, "choice": choice }),
            )
            .await;
        until("the end of the offer", || offer(bench).is_null()).await;
    };
    bench.open("a", bench.at("fresh.localhost", "/")).await;
    bench
        .pane("a", json!({ "action": "control", "holder": "person" }))
        .await;
    type_in(&bench, "typed-by-kim").await;
    until("the offer", || !offer(&bench).is_null()).await;
    assert_eq!(offer(&bench)["site"], "fresh.localhost");
    assert_eq!(offer(&bench)["update"], false);
    choose(&bench, "save").await;
    let vault = &bench.service.vault;
    let saved = vault.logins("fresh".into()).await.unwrap().remove(0);
    let password = vault
        .reveal(saved.id, LoginSecretKind::Password)
        .await
        .unwrap();
    assert_eq!(
        (saved.username.as_str(), password.value.as_str()),
        ("kim", "typed-by-kim")
    );

    // The same again is no news, another password is, and "never" lasts.
    reload(&bench).await;
    type_in(&bench, "typed-by-kim").await;
    reload(&bench).await;
    assert!(offer(&bench).is_null());
    type_in(&bench, "another-word").await;
    until("the offer", || !offer(&bench).is_null()).await;
    assert_eq!(offer(&bench)["update"], true);
    choose(&bench, "never").await;
    let never = std::fs::read_to_string(bench.dir.join("never-save")).unwrap();
    assert_eq!(never, "fresh.localhost\n");
    reload(&bench).await;
    type_in(&bench, "a-third-word").await;
    reload(&bench).await;
    assert!(offer(&bench).is_null());
    // What was typed stays out of the results of the agent.
    let hidden = bench.service.privacy.hide(json!("typed-by-kim"), None);
    assert_ne!(hidden.await.unwrap(), "typed-by-kim");
    bench.dispose().await;
}
