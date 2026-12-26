//! Classic web search engines, a SearXNG instance and an endpoint of one's own.

use fl_proto::web_search::{HttpMethod, WebSearchSafeSearch as Safe};
use serde_json::{Value, json};

use super::{Link, fresh, hits, plain, put, text};
use crate::client::USER_AGENT;
use crate::results::parse_search_results;
use crate::search::http::{Call, with_query};
use crate::search::provider::{Output, Request};

const TBS: [&str; 4] = ["qdr:d", "qdr:w", "qdr:m", "qdr:y"];

fn answer_box(data: &Value) -> Option<String> {
    Some(text(data, &["answer", "snippet", "result", "definition"])).filter(|text| !text.is_empty())
}

fn linked(list: &Value) -> Vec<fl_proto::web_search::WebSearchHit> {
    hits(list, &["link"], &["title"], |item| text(item, &["snippet"]))
}

pub(super) async fn brave(link: &Link<'_>, request: &Request) -> Result<Output, String> {
    let key = link.provider.require_key()?;
    let mut pairs = vec![
        ("q", request.query.clone()),
        ("count", request.max_results.to_string()),
        ("safesearch", request.safe_search.as_str().into()),
    ];
    pairs.extend(
        request
            .include_content
            .then(|| ("extra_snippets", "true".into())),
    );
    let age = fresh(request.freshness, ["pd", "pw", "pm", "py"]);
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
            .map(|language| ("search_lang", language)),
    );
    let url = with_query(
        &format!("{}/res/v1/web/search", link.provider.base_url()),
        &pairs,
    )?;
    let call = Call::get(url).header("x-subscription-token", key.clone());
    let data = link.json(call, Some(&key)).await?;
    Ok(plain(&data["web"]["results"], &["description"]).into())
}

pub(super) async fn serper(link: &Link<'_>, request: &Request) -> Result<Output, String> {
    let key = link.provider.require_key()?;
    let mut body = json!({ "q": request.query, "num": request.max_results });
    put(
        &mut body,
        "gl",
        request.region.as_ref().map(|region| region.to_lowercase()),
    );
    put(&mut body, "hl", request.language.clone());
    put(&mut body, "tbs", fresh(request.freshness, TBS));
    let call = Call::post(format!("{}/search", link.provider.base_url()), body)
        .header("x-api-key", key.clone());
    let data = link.json(call, Some(&key)).await?;
    let answer = request
        .include_answer
        .then(|| answer_box(&data["answerBox"]))
        .flatten();
    Ok(Output {
        results: linked(&data["organic"]),
        answer,
    })
}

pub(super) async fn serpapi(link: &Link<'_>, request: &Request) -> Result<Output, String> {
    let key = link.provider.require_key()?;
    let engine = link.provider.entry.engine.as_deref().map(str::trim);
    let mut pairs = vec![
        (
            "engine",
            engine
                .filter(|engine| !engine.is_empty())
                .unwrap_or("google")
                .to_owned(),
        ),
        ("q", request.query.clone()),
        ("num", request.max_results.to_string()),
        ("api_key", key.clone()),
    ];
    pairs.extend(
        request
            .region
            .as_ref()
            .map(|region| ("gl", region.to_lowercase())),
    );
    pairs.extend(request.language.clone().map(|language| ("hl", language)));
    match request.safe_search {
        Safe::Strict => pairs.push(("safe", "active".into())),
        Safe::Off => pairs.push(("safe", "off".into())),
        Safe::Moderate => {}
    }
    pairs.extend(fresh(request.freshness, TBS).map(|tbs| ("tbs", tbs.into())));
    let url = with_query(&format!("{}/search.json", link.provider.base_url()), &pairs)?;
    let data = link.json(Call::get(url), Some(&key)).await?;
    let answer = request
        .include_answer
        .then(|| answer_box(&data["answer_box"]))
        .flatten();
    Ok(Output {
        results: linked(&data["organic_results"]),
        answer,
    })
}

pub(super) async fn google_cse(link: &Link<'_>, request: &Request) -> Result<Output, String> {
    let key = link.provider.require_key()?;
    let cx = link.provider.engine_id();
    let cx = cx.ok_or("Google Custom Search requires an Engine ID (cx)")?;
    let mut pairs = vec![
        ("key", key.clone()),
        ("cx", cx),
        ("q", request.query.clone()),
        ("num", request.max_results.clamp(1, 10).to_string()),
        (
            "safe",
            if request.safe_search == Safe::Off {
                "off"
            } else {
                "active"
            }
            .into(),
        ),
    ];
    let age = fresh(request.freshness, ["d1", "w1", "m1", "y1"]);
    pairs.extend(age.map(|age| ("dateRestrict", age.into())));
    let language = request.language.as_ref();
    pairs.extend(language.map(|language| ("lr", format!("lang_{}", language.to_lowercase()))));
    pairs.extend(
        request
            .region
            .as_ref()
            .map(|region| ("gl", region.to_lowercase())),
    );
    let url = with_query(
        &format!("{}/customsearch/v1", link.provider.base_url()),
        &pairs,
    )?;
    let data = link.json(Call::get(url), Some(&key)).await?;
    Ok(linked(&data["items"]).into())
}

pub(super) async fn bing(link: &Link<'_>, request: &Request) -> Result<Output, String> {
    let key = link.provider.require_key()?;
    let safe = match request.safe_search {
        Safe::Strict => "Strict",
        Safe::Off => "Off",
        Safe::Moderate => "Moderate",
    };
    let mut pairs = vec![
        ("q", request.query.clone()),
        ("count", request.max_results.to_string()),
        ("safeSearch", safe.into()),
    ];
    // Bing has no filter for a year.
    let age = fresh(
        request.freshness,
        [Some("Day"), Some("Week"), Some("Month"), None],
    );
    pairs.extend(age.flatten().map(|age| ("freshness", age.into())));
    if let (Some(language), Some(region)) = (&request.language, &request.region) {
        pairs.push((
            "mkt",
            format!("{}-{}", language.to_lowercase(), region.to_uppercase()),
        ));
    }
    let url = with_query(&format!("{}/v7.0/search", link.provider.base_url()), &pairs)?;
    let call = Call::get(url).header("ocp-apim-subscription-key", key.clone());
    let data = link.json(call, Some(&key)).await?;
    let results = hits(&data["webPages"]["value"], &["url"], &["name"], |item| {
        text(item, &["snippet"])
    });
    Ok(results.into())
}

pub(super) async fn mojeek(link: &Link<'_>, request: &Request) -> Result<Output, String> {
    let key = link.provider.require_key()?;
    let mut pairs = vec![
        ("fmt", "json".to_owned()),
        ("q", request.query.clone()),
        ("t", request.max_results.to_string()),
        (
            "safe",
            if request.safe_search == Safe::Off {
                "0"
            } else {
                "1"
            }
            .into(),
        ),
        ("api_key", key.clone()),
    ];
    pairs.extend(request.language.clone().map(|language| ("lb", language)));
    pairs.extend(
        request
            .region
            .as_ref()
            .map(|region| ("rb", region.to_uppercase())),
    );
    let url = with_query(&format!("{}/search", link.provider.base_url()), &pairs)?;
    let data = link.json(Call::get(url), Some(&key)).await?;
    Ok(plain(&data["response"]["results"], &["desc"]).into())
}

pub(super) async fn searxng(link: &Link<'_>, request: &Request) -> Result<Output, String> {
    let base = link.provider.base_url();
    if base.is_empty() {
        return Err("SearXNG requires a Base URL".into());
    }
    let key = link.provider.key();
    let safe = match request.safe_search {
        Safe::Strict => "2",
        Safe::Moderate => "1",
        Safe::Off => "0",
    };
    let mut pairs = vec![
        ("q", request.query.clone()),
        ("format", "json".into()),
        ("safesearch", safe.into()),
    ];
    let age = fresh(request.freshness, ["day", "week", "month", "year"]);
    pairs.extend(age.map(|age| ("time_range", age.into())));
    pairs.extend(
        request
            .language
            .clone()
            .map(|language| ("language", language)),
    );
    let filled = |value: Option<&String>| {
        value
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
    };
    pairs.extend(filled(request.category.as_ref()).map(|value| ("categories", value)));
    pairs.extend(filled(link.provider.entry.engine.as_ref()).map(|value| ("engines", value)));
    let mut call = Call::get(with_query(&format!("{base}/search"), &pairs)?);
    if let Some(key) = &key {
        call = call.header("authorization", format!("Bearer {key}"));
    }
    let data = link.json(call, key.as_deref()).await?;
    Ok(plain(&data["results"], &["content"]).into())
}

pub(super) async fn custom(link: &Link<'_>, request: &Request) -> Result<Output, String> {
    let base = link.provider.base_url();
    if base.is_empty() {
        return Err("Custom Endpoint requires a Base URL".into());
    }
    let key = link.provider.key();
    let entry = &link.provider.entry;
    let param = entry
        .query_param
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty());
    let param = param.unwrap_or("q");
    let mut call = if entry.method == Some(HttpMethod::Post) {
        let mut body = json!({});
        body[param] = json!(request.query);
        body["query"] = json!(request.query);
        body["maxResults"] = json!(request.max_results);
        let mut call = Call::post(base, body);
        call.headers.push(("accept", "application/json".into()));
        call
    } else {
        let pairs = [
            (param, request.query.clone()),
            ("limit", request.max_results.to_string()),
        ];
        Call::get(with_query(&base, &pairs)?)
    };
    if let Some(key) = &key {
        call = call.header("authorization", format!("Bearer {key}"));
    }
    let data = link.json(call, key.as_deref()).await?;
    let list = if data.is_array() {
        &data
    } else {
        ["results", "data", "items", "organic", "organic_results"]
            .iter()
            .find_map(|key| data.get(key).filter(|list| list.is_array()))
            .unwrap_or(&Value::Null)
    };
    let results = hits(
        list,
        &["url", "link", "href"],
        &["title", "name", "heading"],
        |item| {
            text(
                item,
                &["snippet", "description", "content", "summary", "text"],
            )
        },
    );
    Ok(results.into())
}

pub(super) async fn duckduckgo(link: &Link<'_>, request: &Request) -> Result<Output, String> {
    let mut pairs = vec![("q", request.query.clone())];
    let age = fresh(request.freshness, ["d", "w", "m", "y"]);
    pairs.extend(age.map(|age| ("df", age.into())));
    if let (Some(region), Some(language)) = (&request.region, &request.language) {
        pairs.push((
            "kl",
            format!("{}-{}", region.to_lowercase(), language.to_lowercase()),
        ));
    }
    let safe = match request.safe_search {
        Safe::Strict => "1",
        Safe::Off => "-2",
        Safe::Moderate => "-1",
    };
    pairs.push(("kp", safe.into()));
    let url = with_query(&link.provider.base_url(), &pairs)?;
    let mut call = Call::get(url);
    call.headers = vec![
        ("user-agent", USER_AGENT.into()),
        ("accept", "text/html,*/*;q=0.5".into()),
    ];
    let page = link.text(call, None).await?;
    Ok(parse_search_results(&page, request.max_results.max(16) as usize).into())
}
