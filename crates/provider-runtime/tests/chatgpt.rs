use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use fl_base::Abort;
use fl_base::error::LimitKind;
use fl_base::testing::{TempDir, temp_dir};
use fl_base::time::now_ms;
use fl_config::{HarnessConfig, SecretBackend, set_secret_backend};
use fl_proto::chatgpt::{ChatGptAccountState, ChatGptLogin, ChatGptPriority};
use fl_provider_runtime::{
    ChatGptEndpoints, ChatGptPool, StoredAccount, fetch_chatgpt_models, read_accounts,
    read_usage_limit,
};
use fl_provider_wire::ProviderError;
use serde_json::{Value, json};

use crate::registry::registry;
use crate::support::{Log, Seen, collect, config, events, request, serve, text};

pub fn answer() -> Response {
    events(&[
        json!({"type": "response.output_text.delta", "delta": "done"}),
        json!({"type": "response.output_item.done", "item": {"type": "message", "id": "msg_1",
            "role": "assistant", "content": [{"type": "output_text", "text": "done"}]}}),
        json!({"type": "response.completed", "response": {"status": "completed"}}),
    ])
}

pub fn usage_limit(resets_at: i64) -> Response {
    let body = json!({"error": {"type": "usage_limit_reached", "message": "limit reached",
        "resets_at": resets_at}});
    reply(StatusCode::TOO_MANY_REQUESTS, &body)
}

pub fn reply(status: StatusCode, body: &Value) -> Response {
    let json = [(header::CONTENT_TYPE, "application/json")];
    (status, json, body.to_string()).into_response()
}

fn jwt(payload: &Value) -> String {
    use base64::Engine;
    let engine = base64::engine::general_purpose::URL_SAFE_NO_PAD;
    format!("h.{}.s", engine.encode(payload.to_string()))
}

/// Names are unique per test: reported limits are shared by the whole process.
pub fn account(name: &str) -> StoredAccount {
    StoredAccount {
        id: format!("acct-{name}:user-{name}"),
        account_id: format!("acct-{name}"),
        email: format!("{name}@example.test"),
        plan: "plus".to_owned(),
        access_token: format!("access-{name}"),
        refresh_token: format!("refresh-{name}"),
        expires_at: (now_ms() + 3_600_000) as f64,
        signed_out: None,
        priority: None,
    }
}

pub struct Fake {
    pub pool: ChatGptPool,
    pub folder: TempDir,
    pub log: Log,
    pub config: HarnessConfig,
}

impl Fake {
    pub async fn start(respond: fn(&Seen) -> Response) -> Self {
        set_secret_backend(Some(SecretBackend::File));
        let (url, log) = serve(Arc::new(move |seen: &Seen| match seen.path.as_str() {
            "/oauth/token" if seen.header("content-type").contains("json") => {
                if seen.json()["refresh_token"] == "refresh-broken" {
                    return reply(StatusCode::BAD_GATEWAY, &json!({}));
                }
                let renewed = jwt(&json!({"exp": now_ms() / 1000 + 3600}));
                reply(
                    StatusCode::OK,
                    &json!({"access_token": renewed, "refresh_token": "rotated"}),
                )
            }
            "/oauth/token" => {
                let auth = json!({"chatgpt_account_id": "acct-l", "chatgpt_user_id": "user-l"});
                let id =
                    jwt(&json!({"email": "l@example.test", "https://api.openai.com/auth": auth}));
                reply(
                    StatusCode::OK,
                    &json!({"id_token": id, "access_token": "a", "refresh_token": "r"}),
                )
            }
            "/api/wham/usage" => reply(StatusCode::OK, &json!({"rate_limit": null})),
            "/api/codex/models" => reply(
                StatusCode::OK,
                &json!({"models": [{"slug": "gpt-test", "visibility": "list", "priority": 1,
                    "supported_reasoning_levels": [{"effort": "low"}, {"effort": "odd"}]},
                    {"slug": 1}]}),
            ),
            _ => respond(seen),
        }))
        .await;
        let pool = ChatGptPool::new();
        let folder = temp_dir();
        let endpoints = ChatGptEndpoints {
            auth: url.clone(),
            api: format!("{url}/api"),
        };
        pool.open(&folder, endpoints).await;
        let config = config(
            "chatgpt",
            "gpt-test",
            json!({"chatgpt": {"protocol": "openai-responses", "baseUrl": "https://unused.test",
                "signIn": "chatgpt", "transport": {"retries": 0},
                "models": {"gpt-test": {"reasoning": true}}}}),
        );
        Self {
            pool,
            folder,
            log,
            config,
        }
    }

    pub async fn run(&self) -> fl_base::Result<String> {
        let registry = registry().with_pool(self.pool.clone());
        let active = registry.create_provider(&self.config, None)?;
        let events = collect(&active.provider, request("gpt-test")).await?;
        Ok(text(&events))
    }

    pub fn accounts_asked(&self) -> Vec<String> {
        let log = self.log.lock().unwrap();
        let calls = log
            .iter()
            .filter(|seen| seen.path == "/api/codex/responses");
        calls
            .map(|seen| seen.header("chatgpt-account-id").to_owned())
            .collect()
    }
}

#[tokio::test]
async fn a_usage_limit_moves_the_request_to_the_next_account_which_stays() {
    let fake = Fake::start(|seen| {
        if seen.header("chatgpt-account-id") == "acct-a1" {
            usage_limit(now_ms() / 1000 + 600)
        } else {
            answer()
        }
    })
    .await;
    fake.pool.add(account("a1")).await.unwrap();
    fake.pool.add(account("b1")).await.unwrap();
    assert_eq!(fake.run().await.unwrap(), "done");
    assert_eq!(fake.run().await.unwrap(), "done");
    assert_eq!(fake.accounts_asked(), ["acct-a1", "acct-b1", "acct-b1"]);
    let state = fake.pool.state();
    assert_eq!(state.active_id.as_deref(), Some("acct-b1:user-b1"));
    assert_eq!(state.accounts[0].state, ChatGptAccountState::Limited);
}

#[tokio::test]
async fn with_every_account_limited_the_error_has_the_earliest_reset() {
    let fake = Fake::start(|seen| {
        let later = if seen.header("chatgpt-account-id") == "acct-a2" {
            7_200
        } else {
            3_600
        };
        usage_limit(now_ms() / 1000 + later)
    })
    .await;
    fake.pool.add(account("a2")).await.unwrap();
    fake.pool.add(account("b2")).await.unwrap();
    let error = fake.run().await.unwrap_err();
    let detail = ProviderError::of(&error).unwrap();
    assert_eq!(
        (detail.status, detail.limit_kind),
        (Some(429), Some(LimitKind::FiveHour))
    );
    assert!(detail.reset_at.unwrap() < now_ms() + 3_700_000);
    let again = fake.run().await.unwrap_err();
    assert!(!ProviderError::of(&again).unwrap().requested);
    assert_eq!(fake.accounts_asked().len(), 2);
}

#[tokio::test]
async fn a_401_renews_the_token_once_and_stores_the_rotated_one() {
    let fake = Fake::start(|seen| {
        if seen.header("authorization") == "Bearer access-a3" {
            reply(StatusCode::UNAUTHORIZED, &json!({}))
        } else {
            answer()
        }
    })
    .await;
    fake.pool.add(account("a3")).await.unwrap();
    assert_eq!(fake.run().await.unwrap(), "done");
    assert_eq!(fake.accounts_asked(), ["acct-a3", "acct-a3"]);
    let stored = read_accounts(&fake.folder).await;
    assert_eq!(stored.accounts[0].refresh_token, "rotated");
}

#[tokio::test]
async fn an_account_whose_renewal_fails_does_not_block_the_others() {
    let fake = Fake::start(|_| answer()).await;
    let mut broken = account("a4");
    broken.refresh_token = "refresh-broken".to_owned();
    broken.expires_at = now_ms() as f64;
    fake.pool.add(broken).await.unwrap();
    fake.pool.add(account("b4")).await.unwrap();
    assert_eq!(fake.run().await.unwrap(), "done");
    assert_eq!(fake.accounts_asked(), ["acct-b4"]);
    let skip = HashSet::from(["acct-b4:user-b4".to_owned()]);
    let error = fake.pool.lease(skip).await.err().unwrap();
    assert_eq!(error.message, "ChatGPT could not renew the sign-in (502).");
}

#[tokio::test]
async fn a_token_that_still_works_serves_when_its_early_renewal_fails() {
    let fake = Fake::start(|_| answer()).await;
    let mut soon = account("a5");
    soon.refresh_token = "refresh-broken".to_owned();
    soon.expires_at = (now_ms() + 120_000) as f64;
    fake.pool.add(soon).await.unwrap();
    assert_eq!(fake.run().await.unwrap(), "done");
    assert_eq!(fake.accounts_asked(), ["acct-a5"]);
}

#[tokio::test]
async fn priority_decides_who_serves() {
    let fake = Fake::start(|_| answer()).await;
    fake.pool.add(account("a5")).await.unwrap();
    fake.pool.add(account("b5")).await.unwrap();
    let b = "acct-b5:user-b5";
    fake.pool
        .prioritize(b, ChatGptPriority::BurnFirst)
        .await
        .unwrap();
    fake.run().await.unwrap();
    fake.pool
        .limit(b, Some(now_ms() + 100), LimitKind::FiveHour);
    fake.run().await.unwrap();
    tokio::time::sleep(Duration::from_millis(120)).await;
    fake.run().await.unwrap();
    fake.pool
        .prioritize(b, ChatGptPriority::Preserve)
        .await
        .unwrap();
    fake.run().await.unwrap();
    assert_eq!(
        fake.accounts_asked(),
        ["acct-b5", "acct-a5", "acct-b5", "acct-a5"]
    );
    fake.pool.remove(b).await.unwrap();
    fake.pool.clear().await.unwrap();
    assert!(!fake.pool.signed_in());
    assert_eq!(
        fake.run().await.unwrap_err().message,
        "Sign in to ChatGPT in Settings."
    );
}

#[tokio::test]
async fn the_model_list_and_the_usage_answer_are_read() {
    let fake = Fake::start(|_| answer()).await;
    fake.pool.add(account("a6")).await.unwrap();
    let models = fetch_chatgpt_models(&fake.pool, &Abort::new(), None)
        .await
        .unwrap();
    let model = &models["gpt-test"];
    assert_eq!(model.reasoning_levels.as_ref().unwrap().len(), 1);
    assert_eq!(model.vision, Some(false));

    let payload = json!({"rate_limit": {"limit_reached": true,
        "primary_window": {"used_percent": 130.0, "limit_window_seconds": 18000, "reset_at": 2000},
        "secondary_window": {"used_percent": 5.0, "limit_window_seconds": 604800,
            "reset_after_seconds": 10}}});
    let limit = read_usage_limit(&payload, 1_000).unwrap().unwrap();
    assert_eq!(limit.limited, Some((2_000_000.0, LimitKind::FiveHour)));
    assert_eq!(limit.windows[0].used_percent, 100.0);
    assert_eq!(limit.windows[1].reset_at, Some(11_000.0));
}

#[tokio::test]
async fn the_browser_sign_in_stores_the_account() {
    let fake = Fake::start(|_| answer()).await;
    let pool = fake.pool.clone();
    let store = pool.clone();
    let started = pool.login(Box::new(move |account, _| store.add(account)));
    // Both registered ports can be taken by another program of this computer.
    if started.is_err() {
        return;
    }
    let ChatGptLogin::Pending { url } = pool.state().login else {
        panic!("no sign-in is waiting");
    };
    let url = url::Url::parse(&url).unwrap();
    let query = |name: &str| {
        let found = url.query_pairs().find(|(key, _)| key == name);
        found.unwrap().1.into_owned()
    };
    let callback = |state: String| {
        let address = format!("{}?code=c&state={state}", query("redirect_uri"));
        async move {
            let settings = fl_provider_wire::ClientSettings::default();
            let client = fl_provider_wire::http_client(&settings).unwrap();
            client.get(address).send().await.unwrap().status().as_u16()
        }
    };
    assert_eq!(callback("wrong".to_owned()).await, 400);
    assert_eq!(callback(query("state")).await, 200);
    for _ in 0..200 {
        if pool.state().login == ChatGptLogin::Idle {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(pool.state().accounts[0].email, "l@example.test");
}
