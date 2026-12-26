use std::sync::Arc;

use fl_base::testing::temp_dir;
use fl_ports::ToolContext;
use fl_ports::testing::tool_context;
use fl_proto::web_search::{WEB_SEARCH_PROVIDERS, WebSearchConfig, WebSearchProviderId};
use fl_tools_web::{test_web_search_provider, web_search_tool};
use serde_json::{Value, json};

use crate::server::{Reply, serve};

/// A context whose settings are these and whose environment holds no key.
fn context(config: Value) -> (ToolContext, fl_base::testing::TempDir) {
    let dir = temp_dir();
    let mut context = tool_context(&dir);
    let names = WEB_SEARCH_PROVIDERS.iter().flat_map(|meta| {
        meta.default_api_key_env
            .into_iter()
            .chain(meta.extra_env_keys.iter().copied())
    });
    let extra = ["GOOGLE_SEARCH_CX", "FLECTEN_SEARXNG_URL", "SEARXNG_URL"];
    let blank = names
        .chain(extra)
        .map(|name| (name.to_owned(), String::new()));
    context.env = Arc::new(blank.collect());
    context.web_search = Some(Arc::new(WebSearchConfig::parse(config).expect("settings")));
    (context, dir)
}

/// One answer that every provider can read.
fn everything() -> Value {
    let hit = json!({ "title": "Hit", "name": "Hit", "url": "https://docs.example.com/a",
        "link": "https://docs.example.com/a", "snippet": "text" });
    json!({
        "answer": "the answer",
        "results": [hit],
        "organic": [hit], "organic_results": [hit], "items": [hit], "hits": [hit],
        "data": [hit],
        "web": { "results": [hit] }, "webPages": { "value": [hit] },
        "response": { "results": [hit] },
    })
}

#[tokio::test]
async fn every_provider_is_asked_and_read() {
    let (base, seen) = serve(|path| {
        if path.starts_with("/duckduckgo") {
            let page = "<a class=result__a href=https://docs.example.com/a>Hit</a>";
            return Reply::new("200 OK", "text/html", page);
        }
        let mut body = everything();
        if path.starts_with("/kagi") {
            body = json!({ "data": [{ "t": 0, "title": "Hit", "url": "https://docs.example.com/a" },
                { "t": 1, "url": "https://other.dev" }] });
        }
        if path.starts_with("/you") {
            body = json!({ "results": { "web": body["results"] } });
        }
        Reply::new("200 OK", "application/json", body.to_string())
    })
    .await;
    for meta in WEB_SEARCH_PROVIDERS {
        let id = meta.id.as_str();
        let mut entry = json!({ "baseUrl": format!("{base}/{id}"), "apiKey": "secret-key" });
        if meta.id == WebSearchProviderId::GoogleCse {
            entry["engineId"] = json!("cx");
        }
        let (context, _dir) =
            context(json!({ "provider": id, "fallback": "none", "providers": { id: entry } }));
        let tool = web_search_tool().expect("the tool");
        let result = tool
            .execute(json!({ "query": "a b" }), context)
            .await
            .expect("a result");
        assert!(result.ok, "{id}: {:?}", result.error);
        let data = result.data.expect("data");
        assert_eq!(data["provider"], id);
        assert_eq!(
            data["results"][0]["url"], "https://docs.example.com/a",
            "{id}"
        );
        assert!(
            result
                .output
                .contains("1. Hit\n   https://docs.example.com/a"),
            "{id}"
        );
    }
    let seen = seen.lock().expect("the log");
    assert_eq!(seen.len(), WEB_SEARCH_PROVIDERS.len());
    assert!(
        seen.iter()
            .any(|request| request.starts_with("GET /brave/res/v1/web/search?q=a+b&count=8"))
    );
    assert!(
        seen.iter()
            .any(|request| request.contains("parallel-beta: search-extract-2025-10-10"))
    );
}

#[tokio::test]
async fn falls_back_filters_domains_and_hides_keys() {
    let (base, _) = serve(|path| {
        if path.starts_with("/fail") {
            return Reply::new("502 Bad Gateway", "text/plain", "bad key tvly-secret-1234");
        }
        let body = json!({ "web": { "results": [
            { "title": "Kept", "url": "https://docs.python.org/3/" },
            { "title": "Out", "url": "https://spam.example.net/x" },
        ] } });
        Reply::new("200 OK", "application/json", body.to_string())
    })
    .await;
    let providers = json!({
        "tavily": { "baseUrl": format!("{base}/fail"), "apiKey": "tvly-secret-1234" },
        "brave": { "baseUrl": format!("{base}/brave"), "apiKey": "brave-ok" },
    });
    let tool = web_search_tool().expect("the tool");
    let (failing, _a) =
        context(json!({ "provider": "tavily", "fallback": "none", "providers": providers }));
    let failed = tool
        .execute(json!({ "query": "q" }), failing)
        .await
        .expect("a result");
    let error = failed.error.expect("an error");
    assert!(
        error.starts_with("HTTP 502 Bad Gateway: bad key "),
        "{error}"
    );
    assert!(!error.contains("tvly-secret-1234"), "{error}");

    let (auto, _b) =
        context(json!({ "provider": "tavily", "fallback": "auto", "providers": providers }));
    let args = json!({ "query": "q", "allowedDomains": ["*.python.org"] });
    let found = tool.execute(args, auto).await.expect("a result");
    assert_eq!(
        found.output,
        "[Provider: brave (fallback from tavily)]\n\n1. Kept\n   https://docs.python.org/3/"
    );

    let (settings, _c) = context(json!({ "providers": providers }));
    let config = settings.web_search.as_deref().cloned().expect("settings");
    let tested =
        test_web_search_provider(WebSearchProviderId::Brave, config, "q".into(), settings).await;
    assert_eq!(
        (tested.ok, tested.count, tested.message.as_str()),
        (true, 2, "Brave Search: 2 results")
    );
}

#[tokio::test]
async fn an_answer_of_the_provider_comes_with_its_sources() {
    let (base, seen) = serve(|path| {
        let source = json!({ "title": "Source", "url": "https://docs.example.com/a", "snippet": "text" });
        let body = match path {
            "/perplexity/chat/completions" => json!({
                "choices": [{ "message": { "content": "the answer" } }], "search_results": [source],
            }),
            path if path.ends_with("/fastgpt") => {
                json!({ "data": { "output": "the answer", "references": [source] } })
            }
            path if path.starts_with("/linkup") => json!({ "answer": "the answer",
                "results": [{ "name": "Source", "url": source["url"], "content": "text" }] }),
            _ => json!({ "items": [{ "title": "Source", "link": source["url"], "summary": "text" }] }),
        };
        Reply::new("200 OK", "application/json", body.to_string())
    })
    .await;
    let tool = web_search_tool().expect("the tool");
    for (id, extra, answer) in [
        (
            "perplexity",
            json!({ "mode": "sonar" }),
            json!("the answer"),
        ),
        ("kagi", json!({ "mode": "fastgpt" }), json!("the answer")),
        ("linkup", json!({}), json!("the answer")),
        (
            "custom",
            json!({ "method": "POST", "queryParam": "term" }),
            Value::Null,
        ),
    ] {
        let mut entry = extra;
        entry["baseUrl"] = format!("{base}/{id}").into();
        entry["apiKey"] = "secret-key".into();
        let (context, _dir) =
            context(json!({ "provider": id, "fallback": "none", "providers": { id: entry } }));
        let result = tool
            .execute(json!({ "query": "a b" }), context)
            .await
            .expect("a result");
        let data = result.data.expect(id);
        assert_eq!(data["answer"], answer, "{id}");
        assert_eq!(
            data["results"][0]["url"], "https://docs.example.com/a",
            "{id}"
        );
    }
    let seen = seen.lock().expect("the log");
    let custom = seen.last().expect("a request");
    assert!(
        custom.starts_with("POST ") && body(custom)["term"] == "a b",
        "{custom}"
    );
}

fn body(request: &str) -> Value {
    let (_, body) = request.split_once("\r\n\r\n").expect("a body");
    serde_json::from_str(body).unwrap_or_else(|error| panic!("{error}: {body}"))
}

#[tokio::test]
async fn options_of_a_provider_come_before_the_general_ones_and_those_of_the_call_reach_it() {
    let (base, seen) =
        serve(|_| Reply::new("200 OK", "application/json", everything().to_string())).await;
    let mut settings = json!({
        "maxResults": 8, "depth": "fast", "includeAnswer": false, "fallback": "none",
        "providers": {
            "tavily": { "baseUrl": format!("{base}/tavily"), "apiKey": "k", "maxResults": 4,
                "depth": "deep", "includeAnswer": true, "includeContent": true },
            "exa": { "baseUrl": format!("{base}/exa"), "apiKey": "k" },
            "searxng": { "baseUrl": format!("{base}/searxng") },
        },
    });
    let tool = web_search_tool().expect("the tool");
    let mut ask = async |id: &str, args: Value| {
        settings["provider"] = id.into();
        let (context, _dir) = context(settings.clone());
        assert!(
            tool.execute(args, context).await.expect("a result").ok,
            "{id}"
        );
        seen.lock().expect("the log").pop().expect("a request")
    };
    let tavily = body(&ask("tavily", json!({ "query": "earnings", "topic": "finance" })).await);
    for (field, value) in [
        ("max_results", json!(4)),
        ("search_depth", json!("advanced")),
        ("topic", json!("finance")),
        ("include_answer", json!(true)),
        ("include_raw_content", json!(true)),
    ] {
        assert_eq!(tavily[field], value, "{field}");
    }
    let exa = body(
        &ask(
            "exa",
            json!({ "query": "papers", "category": "research paper" }),
        )
        .await,
    );
    assert_eq!(
        (&exa["numResults"], &exa["category"]),
        (&json!(8), &json!("research paper"))
    );
    let args = json!({ "query": "typescript", "category": "it", "language": "en" });
    let searxng = ask("searxng", args).await;
    let line = searxng.lines().next().expect("a line");
    assert!(
        line.contains("categories=it") && line.contains("language=en"),
        "{line}"
    );
}
