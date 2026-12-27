//! Search services made for models.

use fl_base::Result;
use fl_proto::web_search::{WebSearchDepth as Depth, WebSearchTopic};
use serde_json::{Value, json};

use super::{Link, answer, excerpt, filled, fresh, hits, listed, plain, put, since, text};
use crate::search::http::{Call, with_query};
use crate::search::provider::{Output, Request};

fn bearer(key: &str) -> String {
    format!("Bearer {key}")
}

/// The strings of a list joined by dots.
fn joined(value: &Value) -> String {
    let items = value.as_array().map(Vec::as_slice).unwrap_or_default();
    let texts = items
        .iter()
        .filter_map(Value::as_str)
        .filter(|item| !item.trim().is_empty());
    texts.collect::<Vec<_>>().join(" ... ")
}

fn first_text(value: &Value) -> String {
    let items = value.as_array().map(Vec::as_slice).unwrap_or_default();
    items
        .iter()
        .filter_map(|item| item.as_str().or_else(|| item["text"].as_str()))
        .map(str::trim)
        .find(|item| !item.is_empty())
        .unwrap_or_default()
        .to_owned()
}

pub(super) async fn tavily(link: &Link<'_>, request: &Request) -> Result<Output> {
    let key = link.provider.require_key()?;
    let depth = match request.depth {
        Depth::Deep => "advanced",
        Depth::Fast => "fast",
        Depth::Balanced => "basic",
    };
    let mut body = json!({
        "query": request.query,
        "max_results": request.max_results,
        "search_depth": depth,
        "topic": request.topic.map_or(WebSearchTopic::General.as_str(), |topic| topic.as_str()),
        "include_answer": request.include_answer,
        "include_raw_content": request.include_content,
    });
    put(
        &mut body,
        "time_range",
        fresh(request.freshness, ["day", "week", "month", "year"]),
    );
    put(&mut body, "include_domains", filled(&request.allowed));
    put(&mut body, "exclude_domains", filled(&request.blocked));
    let call = Call::post(format!("{}/search", link.provider.base_url()), body)
        .header("authorization", bearer(&key));
    let data = link.json(call, Some(&key)).await?;
    let results = hits(
        listed(&data, &["/results"], None)?,
        &["url"],
        &["title"],
        |item| {
            if request.include_content {
                excerpt(item, &["raw_content", "content"])
            } else {
                text(item, &["content"])
            }
        },
    );
    Ok(Output {
        results,
        answer: answer(&data, "answer"),
    })
}

pub(super) async fn exa(link: &Link<'_>, request: &Request) -> Result<Output> {
    let key = link.provider.require_key()?;
    let kind = link.provider.entry.mode.clone().unwrap_or_else(|| {
        match request.depth {
            Depth::Deep => "deep",
            Depth::Fast => "fast",
            Depth::Balanced => "auto",
        }
        .into()
    });
    let mut body =
        json!({ "query": request.query, "numResults": request.max_results, "type": kind });
    put(
        &mut body,
        "category",
        request
            .category
            .clone()
            .filter(|category| !category.is_empty()),
    );
    put(&mut body, "includeDomains", filled(&request.allowed));
    put(&mut body, "excludeDomains", filled(&request.blocked));
    put(&mut body, "startPublishedDate", since(request.freshness));
    body["contents"] = if request.include_content {
        json!({ "text": true, "highlights": true })
    } else {
        json!({ "highlights": true })
    };
    let call = Call::post(format!("{}/search", link.provider.base_url()), body)
        .header("x-api-key", key.clone());
    let data = link.json(call, Some(&key)).await?;
    let list = listed(&data, &["/results"], None)?;
    let results = hits(list, &["url"], &["title"], |item| {
        let summary = text(item, &["summary", "text"]);
        if summary.is_empty() {
            joined(&item["highlights"])
        } else {
            summary
        }
    });
    Ok(results.into())
}

pub(super) async fn perplexity(link: &Link<'_>, request: &Request) -> Result<Output> {
    let key = link.provider.require_key()?;
    let domains: Vec<String> = request
        .allowed
        .iter()
        .take(10)
        .cloned()
        .chain(
            request
                .blocked
                .iter()
                .take(10)
                .map(|domain| format!("-{domain}")),
        )
        .collect();
    let recency = fresh(request.freshness, ["day", "week", "month", "year"]);
    let entry = &link.provider.entry;
    let sonar = entry.mode.as_deref() == Some("sonar");
    let mut body = if sonar {
        let model = entry
            .model
            .as_deref()
            .map(str::trim)
            .filter(|model| !model.is_empty());
        json!({
            "model": model.unwrap_or("sonar"),
            "messages": [{ "role": "user", "content": request.query }],
        })
    } else {
        let mut body = json!({ "query": request.query, "max_results": request.max_results });
        put(
            &mut body,
            "country",
            request.region.as_ref().map(|region| region.to_uppercase()),
        );
        body
    };
    put(&mut body, "search_domain_filter", filled(&domains));
    put(&mut body, "search_recency_filter", recency);
    let path = if sonar { "chat/completions" } else { "search" };
    let call = Call::post(format!("{}/{path}", link.provider.base_url()), body)
        .header("authorization", bearer(&key));
    let data = link.json(call, Some(&key)).await?;
    if !sonar {
        let list = listed(&data, &["/results"], None)?;
        return Ok(plain(list, &["snippet"]).into());
    }
    listed(&data, &["/choices"], None)?;
    let mut results = plain(&data["search_results"], &["snippet"]);
    if results.is_empty() {
        let citations = data["citations"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        let cited: Vec<Value> = citations.iter().map(|url| json!({ "url": url })).collect();
        results = plain(&Value::from(cited), &[]);
    }
    Ok(Output {
        results,
        answer: answer(&data["choices"][0]["message"], "content"),
    })
}

pub(super) async fn linkup(link: &Link<'_>, request: &Request) -> Result<Output> {
    let key = link.provider.require_key()?;
    let output = match link.provider.entry.mode.as_deref() {
        Some("searchResults") => "searchResults",
        _ => "sourcedAnswer",
    };
    let mut body = json!({
        "q": request.query,
        "depth": if request.depth == Depth::Deep { "deep" } else { "standard" },
        "outputType": output,
        "includeImages": false,
    });
    put(&mut body, "fromDate", since(request.freshness));
    put(&mut body, "includeDomains", filled(&request.allowed));
    put(&mut body, "excludeDomains", filled(&request.blocked));
    let call = Call::post(format!("{}/v1/search", link.provider.base_url()), body)
        .header("authorization", bearer(&key));
    let data = link.json(call, Some(&key)).await?;
    let list = listed(&data, &["/results", "/sources"], Some("/answer"))?;
    let results = hits(list, &["url"], &["name", "title"], |item| {
        text(item, &["content", "snippet"])
    });
    Ok(Output {
        results,
        answer: answer(&data, "answer"),
    })
}

pub(super) async fn parallel(link: &Link<'_>, request: &Request) -> Result<Output> {
    let key = link.provider.require_key()?;
    let agentic =
        link.provider.entry.mode.as_deref() == Some("agentic") || request.depth == Depth::Deep;
    let mut body = json!({
        "objective": request.query,
        "search_queries": [request.query],
        "max_results": request.max_results,
        "mode": if agentic { "agentic" } else { "one-shot" },
        "excerpts": { "max_chars_per_result": if request.include_content { 4000 } else { 1200 } },
    });
    let mut policy = json!({});
    put(&mut policy, "include_domains", filled(&request.allowed));
    put(&mut policy, "exclude_domains", filled(&request.blocked));
    put(&mut policy, "after_date", since(request.freshness));
    if policy.as_object().is_some_and(|policy| !policy.is_empty()) {
        body["source_policy"] = policy;
    }
    let call = Call::post(format!("{}/v1beta/search", link.provider.base_url()), body)
        .header("x-api-key", key.clone())
        .header("parallel-beta", "search-extract-2025-10-10".into());
    let data = link.json(call, Some(&key)).await?;
    let list = listed(&data, &["/results"], None)?;
    let results = hits(list, &["url"], &["title"], |item| {
        let excerpt = first_text(&item["excerpts"]);
        if excerpt.is_empty() {
            text(item, &["snippet", "content"])
        } else {
            excerpt
        }
    });
    Ok(results.into())
}

pub(super) async fn you(link: &Link<'_>, request: &Request) -> Result<Output> {
    let key = link.provider.require_key()?;
    let mut pairs = vec![
        ("query", request.query.clone()),
        ("count", request.max_results.to_string()),
        ("safesearch", request.safe_search.as_str().into()),
    ];
    let age = fresh(request.freshness, ["day", "week", "month", "year"]);
    pairs.extend(age.map(|age| ("freshness", age.into())));
    pairs.extend(
        request
            .region
            .as_ref()
            .map(|region| ("country", region.to_uppercase())),
    );
    pairs.extend(
        request
            .language
            .clone()
            .map(|language| ("language", language)),
    );
    let url = with_query(&format!("{}/v1/search", link.provider.base_url()), &pairs)?;
    let data = link
        .json(Call::get(url).header("x-api-key", key.clone()), Some(&key))
        .await?;
    let list = listed(&data, &["/results/web", "/hits"], Some("/results"))?;
    let results = hits(list, &["url"], &["title"], |item| {
        let snippets = joined(&item["snippets"]);
        if snippets.is_empty() {
            text(item, &["description", "snippet"])
        } else {
            snippets
        }
    });
    Ok(results.into())
}

pub(super) async fn firecrawl(link: &Link<'_>, request: &Request) -> Result<Output> {
    let key = link.provider.require_key()?;
    let mut body = json!({ "query": request.query, "limit": request.max_results });
    put(&mut body, "lang", request.language.clone());
    put(
        &mut body,
        "country",
        request.region.as_ref().map(|region| region.to_lowercase()),
    );
    put(
        &mut body,
        "tbs",
        fresh(request.freshness, ["qdr:d", "qdr:w", "qdr:m", "qdr:y"]),
    );
    if request.include_content {
        body["scrapeOptions"] = json!({ "formats": ["markdown"] });
    }
    let call = Call::post(format!("{}/v1/search", link.provider.base_url()), body)
        .header("authorization", bearer(&key));
    let data = link.json(call, Some(&key)).await?;
    let keys: &[&str] = if request.include_content {
        &["markdown", "description"]
    } else {
        &["description", "markdown"]
    };
    let list = listed(&data, &["/data"], None)?;
    Ok(hits(list, &["url"], &["title"], |item| excerpt(item, keys)).into())
}

pub(super) async fn jina(link: &Link<'_>, request: &Request) -> Result<Output> {
    let key = link.provider.key();
    let body = json!({ "q": request.query, "num": request.max_results });
    let respond = if request.include_content {
        "markdown"
    } else {
        "no-content"
    };
    let mut call = Call::post(link.provider.base_url(), body)
        .header("accept", "application/json".into())
        .header("x-respond-with", respond.into());
    if let Some(key) = &key {
        call = call.header("authorization", bearer(key));
    }
    let data = link.json(call, key.as_deref()).await?;
    let keys: &[&str] = if request.include_content {
        &["content", "description"]
    } else {
        &["description", "content"]
    };
    let list = listed(&data, &["/data"], None)?;
    Ok(hits(list, &["url"], &["title"], |item| excerpt(item, keys)).into())
}

pub(super) async fn kagi(link: &Link<'_>, request: &Request) -> Result<Output> {
    let key = link.provider.require_key()?;
    let base = link.provider.base_url();
    let auth = format!("Bot {key}");
    if link.provider.entry.mode.as_deref() == Some("fastgpt") {
        let body = json!({ "query": request.query, "web_search": true });
        let call = Call::post(format!("{base}/api/v0/fastgpt"), body).header("authorization", auth);
        let data = link.json(call, Some(&key)).await?;
        let found = listed(&data, &["/data/references"], Some("/data/output"))?;
        let data = &data["data"];
        let results = plain(found, &["snippet"]);
        return Ok(Output {
            results,
            answer: answer(data, "output"),
        });
    }
    let pairs = [
        ("q", request.query.clone()),
        ("limit", request.max_results.to_string()),
    ];
    let url = with_query(&format!("{base}/api/v0/search"), &pairs)?;
    let data = link
        .json(Call::get(url).header("authorization", auth), Some(&key))
        .await?;
    // Type 0 is a search result; the others are related searches.
    let items = listed(&data, &["/data"], None)?
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let organic: Vec<Value> = items
        .iter()
        .filter(|item| item.get("t").is_none_or(|kind| kind.as_f64() == Some(0.0)))
        .cloned()
        .collect();
    Ok(plain(&Value::from(organic), &["snippet"]).into())
}

pub(super) async fn valyu(link: &Link<'_>, request: &Request) -> Result<Output> {
    let key = link.provider.require_key()?;
    let mode = link.provider.entry.mode.as_deref();
    let kind = mode
        .filter(|mode| matches!(*mode, "web" | "proprietary"))
        .unwrap_or("all");
    let mut body = json!({
        "query": request.query,
        "search_type": kind,
        "max_num_results": request.max_results,
    });
    put(&mut body, "included_sources", filled(&request.allowed));
    put(&mut body, "excluded_sources", filled(&request.blocked));
    put(&mut body, "start_date", since(request.freshness));
    let call = Call::post(format!("{}/v1/search", link.provider.base_url()), body)
        .header("x-api-key", key.clone());
    let data = link.json(call, Some(&key)).await?;
    let list = listed(&data, &["/results"], None)?;
    Ok(plain(list, &["content"]).into())
}
