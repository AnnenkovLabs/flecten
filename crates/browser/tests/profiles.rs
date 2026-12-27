use fl_browser::{OpenRequest, library_command};
use fl_proto_services::browser::{ProfileDraft, VaultPassword};
use serde_json::json;

use crate::common::{Bench, bench, bench_with, password, request, until};

fn with(url: String, profile: &str) -> OpenRequest {
    OpenRequest {
        profile: Some(profile.into()),
        ..request(Some(url))
    }
}

async fn add_profile(bench: &Bench, name: &str) -> String {
    let draft: ProfileDraft = serde_json::from_value(json!({ "name": name })).unwrap();
    bench.service.vault.save_profile(draft).await.unwrap().id
}

/// The cookies that came with the last request to a path.
fn cookies(bench: &Bench, path: &str) -> String {
    let hits = bench.hits.lock().unwrap();
    let last = hits.iter().rev().find(|(hit, _)| hit == path);
    last.expect(path).1.clone()
}

#[tokio::test(flavor = "multi_thread")]
async fn profiles_stay_apart_and_keep_their_sign_ins() {
    let project = |options: &mut fl_browser::BrowserOptions| {
        options.project = Some("/project".into());
    };
    let Some(bench) = bench_with(&[], project).await else {
        return;
    };
    let work = add_profile(&bench, "Work").await;
    let opened = bench.open("a", bench.url("/in?cookie=who=home")).await;
    assert_eq!(opened.notes, ["Profile: main. Others: Work."]);
    let opened = bench
        .open_with("b", with(bench.url("/in?cookie=who=office"), " work "))
        .await;
    assert_eq!(opened.unwrap().notes, ["Profile: Work. Others: main."]);
    bench.go("a", bench.url("/a")).await;
    bench.go("b", bench.url("/b")).await;
    assert_eq!(
        (cookies(&bench, "/a"), cookies(&bench, "/b")),
        ("who=home".into(), "who=office".into())
    );
    assert_eq!(bench.service.using(&work), ["b"]);
    assert_eq!(bench.state("b")["profile"], "Work");
    bench.service.rename_profile(&work, "Office");
    until("the new name", || bench.state("b")["profile"] == "Office").await;

    let unknown = bench.open_with("b", with(bench.url("/"), "Nobody")).await;
    let text = "There is no profile Nobody. Profiles: main, Work.";
    assert_eq!(unknown.unwrap_err().message, text);

    // The sign-ins outlast their browser, and the project opens with its last profile.
    bench.service.close("a").await;
    bench.service.close("b").await;
    bench.open("c", bench.url("/c")).await;
    assert_eq!(cookies(&bench, "/c"), "who=office");
    let moved = bench
        .open_with("c", with(bench.url("/main"), "main"))
        .await
        .unwrap();
    let text = "The browser was opened again with the sign-ins of the profile main; the other pages were closed.";
    assert_eq!(moved.notes[0], text);
    assert_eq!(cookies(&bench, "/main"), "who=home");

    // Removed sites are forgotten by the open browser, and imported ones arrive in it.
    bench.service.forget(&["127.0.0.1".into()]).await.unwrap();
    bench.go("c", bench.url("/gone")).await;
    assert_eq!(cookies(&bench, "/gone"), "");
    let saved = bench
        .service
        .vault
        .storage_state(Some(work.clone()))
        .await
        .unwrap();
    bench.service.sign_in("main", saved.cookies).await.unwrap();
    bench.go("c", bench.url("/again")).await;
    assert_eq!(cookies(&bench, "/again"), "who=office");
    bench.dispose().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_one_time_code_of_another_profile_stays_there() {
    let form = r#"<title>Code</title><form onsubmit="return false">
        <label>Code <input name="code" autocomplete="one-time-code"></label></form>"#;
    let Some(bench) = bench(&[("/", form)]).await else {
        return;
    };
    let work = add_profile(&bench, "Work").await;
    let login = json!({ "password": "s3cret-word", "code": "JBSWY3DPEHPK3PXP", "profile": work });
    bench.save("127.0.0.1", "always", login).await;
    bench.open("a", bench.url("/")).await;
    let reply = bench.call("a", "login", json!({})).await.unwrap();
    assert!(
        !reply.ok && reply.notes.join(" ").contains("profile Work"),
        "{reply:?}"
    );
    let value = "document.querySelector('input').value";
    assert_eq!(bench.script("a", value).await, "\"\"");
    bench
        .open_with("a", with(bench.url("/"), "Work"))
        .await
        .unwrap();
    let reply = bench
        .call("a", "login", json!({ "submit": false }))
        .await
        .unwrap();
    assert!(
        reply.notes.join(" ").contains("Filled the one-time code"),
        "{reply:?}"
    );
    assert_eq!(bench.script("a", &format!("{value}.length")).await, "6");
    bench.dispose().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unlock_moves_the_unused_browser_and_leaves_the_used_one() {
    let Some(bench) = bench(&[]).await else {
        return;
    };
    let vault = bench.service.vault.clone();
    add_profile(&bench, "Work").await;
    let logins = vec![password("127.0.0.1", "ann", "s3cret-word")];
    vault.add(Vec::new(), logins, None).await.unwrap();
    let change: VaultPassword =
        serde_json::from_value(json!({ "next": "open sesame", "lockAfterMinutes": 0 })).unwrap();
    vault.change_password(change).await.unwrap();
    vault.lock();
    for chat in ["idle", "used"] {
        let opened = bench
            .open_with(chat, with(bench.url(&format!("/{chat}")), "Work"))
            .await;
        let notes = opened.unwrap().notes.join(" ");
        assert!(notes.contains("locked"), "{notes}");
        assert_eq!(bench.state(chat)["profile"], "");
    }
    bench.go("used", bench.url("/on")).await;
    vault.unlock("open sesame".into()).await.unwrap();
    bench.service.restore_logins().await.unwrap();
    assert_eq!(bench.state("idle")["profile"], "Work");
    assert_eq!(bench.view("idle").url, Some(bench.url("/idle")));
    let looked = bench.call("idle", "look", json!({})).await.unwrap();
    let text = "The saved logins were unlocked: this browser was opened again with the sign-ins of the profile Work.";
    assert_eq!(looked.notes, [text]);
    assert_eq!(bench.state("used")["profile"], "");
    let looked = bench.call("used", "look", json!({})).await.unwrap();
    let text = "The saved logins are unlocked, but this browser was used since it opened, so it stays on the main profile. browser_open with profile \"Work\" changes that.";
    assert_eq!(looked.notes, [text]);
    bench.dispose().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_sign_in_made_while_the_vault_is_locked_is_kept_after_the_unlock() {
    let Some(bench) = bench(&[]).await else {
        return;
    };
    let vault = bench.service.vault.clone();
    let change: VaultPassword =
        serde_json::from_value(json!({ "next": "open sesame", "lockAfterMinutes": 0 })).unwrap();
    vault.change_password(change).await.unwrap();
    bench.open("a", bench.url("/start")).await;
    vault.lock();
    bench.go("a", bench.url("/in?cookie=who=late")).await;
    bench.service.close("a").await;
    let unlock = json!({ "action": "vault.unlock", "password": "open sesame" });
    library_command(&bench.service, unlock).await.unwrap();
    let kept = vault.storage_state(None).await.unwrap();
    assert!(serde_json::to_string(&kept).unwrap().contains("late"));
    bench.dispose().await;
}
