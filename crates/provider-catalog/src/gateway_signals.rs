//! What a single public answer says about the relay software behind it.

use fl_proto::provider_protection::{GatewayConfidence, GatewayEvidence, GatewayKind};
use fl_provider_wire::HeaderMap;
use html5ever::tendril::TendrilSink;
use html5ever::{ParseOpts, parse_document};
use indexmap::IndexSet;
use markup5ever_rcdom::{Handle, NodeData, RcDom};
use serde_json::Value;
use sha2::{Digest, Sha256};

const CACHE_VERSION: &str = "b688f2fb5be447c25e5aa3bd063087a83db32a288bf6a4f35f2d8db310e40b14";

const ASSETS: [(&str, &str, &str); 4] = [
    (
        "18f33dbe5729c74d8a7f2ee8a7a7cced77e76914e855ca4495d8b65c18eff905",
        "new-api",
        "favicon",
    ),
    (
        "5b20392caae1c558b6d04743f9c0a731237914433c216caf91fd44564a8f5f2b",
        "new-api",
        "logo",
    ),
    (
        "752c8f79e0e4c29601b162dc3e783198a764675ee2f3a7959213ebfe76791c90",
        "one-api",
        "favicon",
    ),
    (
        "c639eb5af36fb48aaa77615aa3824d533bd2d155772f324dcd4bab78b8ea2a24",
        "one-api",
        "logo",
    ),
];

pub(crate) fn evidence(id: &str, source: &str, detail: &str) -> GatewayEvidence {
    GatewayEvidence {
        id: id.to_owned(),
        source: source.to_owned(),
        detail: detail.to_owned(),
    }
}

pub(crate) fn gateway_headers(headers: &HeaderMap, source: &str) -> Vec<GatewayEvidence> {
    let text = |name: &str| headers.get(name).and_then(|value| value.to_str().ok());
    let present =
        |name: &str| text(name).is_some_and(|v| !v.trim().is_empty() && v.trim().len() <= 256);
    let mut found = Vec::new();
    if present("x-new-api-version") {
        found.push(evidence(
            "new-api.version-header",
            source,
            "X-New-Api-Version response header is present.",
        ));
    }
    if present("x-oneapi-request-id") {
        found.push(evidence(
            "family.request-id-header",
            source,
            "X-Oneapi-Request-Id response header is present in both projects and their forks.",
        ));
    }
    if text("cache-version") == Some(CACHE_VERSION) {
        found.push(evidence(
            "new-api.cache-version-header",
            source,
            "Cache-Version matches the pinned New API frontend middleware.",
        ));
    }
    found
}

type Check = fn(&Value) -> bool;

fn has(data: &Value, check: Check, keys: &[&str]) -> bool {
    keys.iter().all(|key| data.get(key).is_some_and(check))
}

/// The status contract both projects share.
fn public_status(data: &Value) -> bool {
    let texts = [
        "version",
        "github_client_id",
        "system_name",
        "logo",
        "footer_html",
        "wechat_qrcode",
        "server_address",
        "turnstile_site_key",
    ];
    let flags = [
        "email_verification",
        "github_oauth",
        "wechat_login",
        "turnstile_check",
        "display_in_currency",
    ];
    has(data, Value::is_string, &texts)
        && has(data, Value::is_boolean, &flags)
        && has(data, Value::is_number, &["start_time", "quota_per_unit"])
}

pub(crate) fn gateway_status(bytes: &[u8], source: &str) -> Vec<GatewayEvidence> {
    let text = String::from_utf8_lossy(bytes);
    let Ok(body) = fl_base::json::parse(text.trim_start_matches('\u{feff}')) else {
        return Vec::new();
    };
    let shared = body.get("success") == Some(&Value::Bool(true))
        && body.get("message").is_some_and(Value::is_string);
    let Some(data) = body
        .get("data")
        .filter(|data| shared && public_status(data))
    else {
        return Vec::new();
    };
    let mut found = Vec::new();
    let new_flags = [
        "enable_batch_update",
        "enable_drawing",
        "enable_task",
        "enable_data_export",
        "default_collapse_sidebar",
        "mj_notify_enabled",
    ];
    if has(data, Value::is_boolean, &new_flags)
        && has(data, Value::is_string, &["data_export_default_time"])
    {
        found.push(evidence(
            "new-api.status-schema",
            source,
            "Public status matches the shared relay schema and New API drawing, task and data export fields.",
        ));
    }
    let one_texts = [
        "lark_client_id",
        "top_up_link",
        "chat_link",
        "oidc_client_id",
        "oidc_well_known",
        "oidc_authorization_endpoint",
        "oidc_token_endpoint",
        "oidc_userinfo_endpoint",
    ];
    if has(data, Value::is_string, &one_texts) && has(data, Value::is_boolean, &["oidc"]) {
        found.push(evidence(
            "one-api.status-schema",
            source,
            "Public status matches the shared relay schema and One API Lark, top-up, chat and OIDC fields.",
        ));
    }
    if found.is_empty() {
        found.push(evidence(
            "family.status-schema",
            source,
            "Public status matches the common One API / New API status contract.",
        ));
    }
    found
}

pub(crate) fn gateway_asset(bytes: &[u8], source: &str) -> Vec<GatewayEvidence> {
    let digest: String = Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    ASSETS
        .iter()
        .filter(|(hash, ..)| *hash == digest)
        .map(|(_, gateway, name)| {
            evidence(
                &format!("{gateway}.{name}-asset"),
                source,
                &format!(
                    "Static {name} bytes match the pinned {gateway} repository. Assets can be copied or replaced."
                ),
            )
        })
        .collect()
}

/// Every node below `root` in document order. A stack, because a hostile page nests deeply.
fn descendants(root: &Handle) -> impl Iterator<Item = Handle> {
    let mut stack = vec![root.clone()];
    std::iter::from_fn(move || {
        let node = stack.pop()?;
        stack.extend(node.children.borrow().iter().rev().cloned());
        Some(node)
    })
}

pub(crate) fn gateway_branding(bytes: &[u8], source: &str) -> Vec<GatewayEvidence> {
    let dom = parse_document(RcDom::default(), ParseOpts::default())
        .one(String::from_utf8_lossy(bytes).as_ref());
    let mut found: IndexSet<&str> = IndexSet::new();
    for node in descendants(&dom.document) {
        let NodeData::Element { name, attrs, .. } = &node.data else {
            continue;
        };
        let attribute = |wanted: &str| {
            attrs
                .borrow()
                .iter()
                .find(|a| &*a.name.local == wanted)
                .map(|a| a.value.to_string())
        };
        let tag = &*name.local;
        let label = match tag {
            "title" => {
                let text: String = descendants(&node)
                    .filter_map(|child| match &child.data {
                        NodeData::Text { contents } => Some(contents.borrow().to_string()),
                        _ => None,
                    })
                    .collect();
                Some(text.trim().to_owned())
            }
            "meta" if attribute("name").as_deref() == Some("title") => attribute("content"),
            _ => None,
        };
        match label.as_deref() {
            Some("New API") => found.insert("new-api.title"),
            Some("One API") => found.insert("one-api.title"),
            _ => false,
        };
        if tag == "a" {
            match attribute("href").as_deref() {
                Some("https://github.com/QuantumNous/new-api") => {
                    found.insert("new-api.repository-link");
                }
                Some("https://github.com/songquanpeng/one-api") => {
                    found.insert("one-api.repository-link");
                }
                _ => {}
            }
        }
    }
    found
        .into_iter()
        .map(|id| {
            evidence(
                id,
                source,
                "Page branding matches the pinned project. Branding alone does not identify the API backend.",
            )
        })
        .collect()
}

pub(crate) fn classify_gateway(found: &[GatewayEvidence]) -> (GatewayKind, GatewayConfidence) {
    use GatewayConfidence::{Confirmed, Suspected};
    use GatewayKind::{NewApi, OneApi, Unknown};
    let has = |id: &str| found.iter().any(|entry| entry.id == id);
    let new_schema = has("new-api.status-schema");
    let one_schema = has("one-api.status-schema");
    let new_header = has("new-api.version-header");
    let shared = has("family.request-id-header");
    let by_shared = if shared { Confirmed } else { Suspected };
    if one_schema && (new_schema || new_header) {
        (Unknown, Suspected)
    } else if new_header {
        (NewApi, Confirmed)
    } else if new_schema {
        (NewApi, by_shared)
    } else if one_schema {
        (OneApi, by_shared)
    } else if has("new-api.cache-version-header") {
        (NewApi, Suspected)
    } else if shared || has("family.status-schema") {
        (Unknown, Suspected)
    } else {
        (Unknown, GatewayConfidence::Unknown)
    }
}
