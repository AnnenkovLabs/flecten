//! One warm connection to the model: streaming, cancel, money.

use crate::action::{Parser, Part};
use bytes::{Buf, Bytes, buf::Chain};
use compio::time::timeout;
use http_body_util::{BodyExt, Full};
use hyper::{Request, StatusCode, body::Incoming, client::conn::http2};
use serde::Deserialize;
use serde_json::json;
use std::{
    cell::{Cell, RefCell},
    collections::{VecDeque, hash_map::RandomState},
    hash::BuildHasher,
    sync::Arc,
    time::{Duration, Instant},
};

const HOST: &str = "api.fireworks.ai";
const ROUTER: &str = "accounts/fireworks/routers/deepseek-v4p1-flash-1214-ultrafast";
const MODEL: &str = "accounts/fireworks/models/deepseek-v4p1-flash-1214";
const FIRST: Duration = Duration::from_secs(8);
const GAP: Duration = Duration::from_secs(20);
type Sender = http2::SendRequest<Full<Chain<Bytes, Bytes>>>;

/// A failed request. It reads as its text and knows whether the key was the reason.
#[derive(Debug)]
pub struct Error {
    pub refused_key: bool,
    text: String,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result { f.write_str(&self.text) }
}

impl From<String> for Error {
    fn from(text: String) -> Self { Self { refused_key: false, text } }
}

impl From<&str> for Error {
    fn from(text: &str) -> Self { String::from(text).into() }
}

pub enum Out {
    /// A piece of the visible answer text.
    Text(String),
    Part(Part),
}

pub struct Head {
    key: String,
    session: String,
    sender: RefCell<Option<Sender>>,
    costs: RefCell<VecDeque<(Instant, f64)>>,
    prompt: Cell<u32>,
}

#[derive(Deserialize)]
struct Event {
    #[serde(default)]
    choices: Vec<Choice>,
    usage: Option<Usage>,
    error: Option<ApiError>,
}

#[derive(Deserialize)]
struct ApiError {
    message: String,
}

#[derive(Deserialize)]
struct Choice {
    delta: Delta,
}

#[derive(Deserialize)]
struct Delta {
    content: Option<String>,
    tool_calls: Option<Vec<Tool>>,
}

#[derive(Deserialize)]
struct Tool {
    index: usize,
    function: Function,
}

#[derive(Deserialize)]
struct Function {
    name: Option<String>,
    arguments: Option<String>,
}

#[derive(Deserialize)]
struct Usage {
    prompt_tokens: u32,
    completion_tokens: u32,
    prompt_tokens_details: Option<Details>,
}

#[derive(Deserialize)]
struct Details {
    cached_tokens: u32,
}

struct Charge<'a> {
    head: &'a Head,
    estimate: usize,
}

impl Drop for Charge<'_> {
    fn drop(&mut self) {
        if self.estimate != 0 {
            self.head.costs.borrow_mut().push_back((Instant::now(), self.estimate as f64 * 0.375e-6));
        }
    }
}

impl Head {
    pub fn new(key: String) -> Self {
        let _ = rustls_graviola::default_provider().install_default();
        Self {
            key,
            session: format!("{:016x}", RandomState::new().hash_one(())),
            sender: RefCell::new(None),
            costs: RefCell::new(VecDeque::new()),
            prompt: Cell::new(0),
        }
    }

    /// Opens the connection ahead of time. Safe to call again.
    pub async fn warm(&self) {
        let _ = timeout(FIRST, self.connection()).await;
    }

    async fn connection(&self) -> Result<Sender, String> {
        if let Some(tx) = self.sender.borrow().as_ref() {
            return Ok(tx.clone())
        }
        let roots = rustls::RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() };
        let mut cfg = rustls::ClientConfig::builder_with_provider(rustls::crypto::CryptoProvider::get_default().unwrap().clone())
            .with_safe_default_protocol_versions().map_err(|e| e.to_string())?.with_root_certificates(roots).with_no_client_auth();
        cfg.alpn_protocols = vec![b"h2".to_vec()];
        let tcp = compio::net::TcpStream::connect((HOST, 443)).await.map_err(|e| e.to_string())?;
        tcp.set_nodelay(true).map_err(|e| e.to_string())?;
        let tls = compio::tls::TlsConnector::from(Arc::new(cfg))
            .connect(HOST, tcp).await.map_err(|e| e.to_string())?;
        let (tx, conn) = http2::handshake(cyper_core::CompioExecutor, cyper_core::HyperStream::new_tls(tls))
            .await.map_err(|e| e.to_string())?;
        compio::runtime::spawn(async move { let _ = conn.await; }).detach();
        *self.sender.borrow_mut() = Some(tx.clone());
        Ok(tx)
    }

    /// The smallest possible request: does the key work?
    pub async fn check(&self) -> Result<(), Error> {
        let body = Bytes::from_static(br#","max_tokens":1,"messages":[{"role":"user","content":"."}]}"#);
        let (status, _, _) = timeout(FIRST, self.start(ROUTER, &body)).await
            .map_err(|_| "The model did not respond within 8 seconds.")??;
        if status.is_success() { Ok(()) } else { Err(self.error(status, None)) }
    }

    /// `messages` is the inside of the JSON array, without brackets. Dropping the future cancels the request.
    pub async fn think(&self, messages: &str, out: &mut dyn FnMut(Out)) -> Result<(), Error> {
        self.request(messages, concat!(r#""reasoning_effort":"none","max_tokens":4000,"temperature":0,"tools":"#,
            include_str!("../prompts/tools.json")), out).await.map(|tokens| self.prompt.set(tokens))
    }

    /// Like `think`, with the tools for getting to know the user.
    pub async fn study(&self, messages: &str, out: &mut dyn FnMut(Out)) -> Result<(), Error> {
        self.request(messages, concat!(r#""reasoning_effort":"low","max_tokens":8000,"temperature":0,"tools":"#,
            include_str!("../prompts/study_tools.json")), out).await.map(drop)
    }

    /// The box of the thing called `what` in thousandths of a picture (a data URL), or nothing when it is not there.
    /// `near`: a cross stands on it or close to it.
    pub async fn find(&self, picture: &str, what: &str, near: bool) -> Result<Option<[i32; 4]>, Error> {
        let prompt = if near { include_str!("../prompts/aim.md") } else { include_str!("../prompts/find.md") };
        let messages = format!("{},{}", json!({"role":"system","content":prompt}),
            json!({"role":"user","content":[{"type":"image_url","image_url":{"url":picture}},{"type":"text","text":what}]}));
        let mut answer = String::new();
        self.request(&messages, r#""reasoning_effort":"none","max_tokens":40,"temperature":0"#, &mut |piece| {
            if let Out::Text(text) = piece { answer.push_str(&text) }
        }).await?;
        Ok(serde_json::from_str::<[i32; 4]>(answer.trim()).ok().map(|b| b.map(|v| v.clamp(0, 999))))
    }

    /// A slow thought: no tools, high reasoning. Returns the answer text.
    pub async fn ponder(&self, messages: &str) -> Result<String, Error> {
        let mut answer = String::new();
        self.request(messages, r#""reasoning_effort":"high","max_tokens":12000"#, &mut |piece| {
            if let Out::Text(text) = piece { answer.push_str(&text) }
        }).await?;
        Ok(answer)
    }

    /// US dollars spent in the last 60 minutes.
    pub fn spent(&self) -> f64 {
        let mut costs = self.costs.borrow_mut();
        while costs.front().is_some_and(|(at, _)| at.elapsed() > Duration::from_secs(3600)) {
            costs.pop_front();
        }
        costs.iter().map(|(_, usd)| usd).sum::<f64>() + 0.
    }

    /// Prompt tokens of the last finished `think`.
    pub fn prompt_tokens(&self) -> u32 {
        self.prompt.get()
    }

    async fn request(&self, messages: &str, params: &str, out: &mut dyn FnMut(Out)) -> Result<u32, Error> {
        let mut body = String::with_capacity(params.len() + messages.len() + 80);
        body.push_str(r#","stream":true,"stream_options":{"include_usage":true},"#);
        body.push_str(params);
        body.push_str(r#","messages":["#);
        body.push_str(messages);
        body.push_str("]}");
        let body = Bytes::from(body);
        let mut charge = Charge { head: self, estimate: messages.len() / 3 };
        let mut model = ROUTER;
        loop {
            let result = timeout(FIRST, async {
                match self.start(model, &body).await {
                    Ok(response) => Ok(response),
                    Err(_) => {
                        self.sender.take();
                        self.start(model, &body).await
                    }
                }
            }).await.map_err(|_| "The model did not respond within 8 seconds.")?;
            let (status, response, first) = result?;
            if status.is_success() {
                return self.stream(response, first, out, &mut charge).await
            }
            if model == ROUTER && (matches!(status.as_u16(), 404 | 429) || status.is_server_error()) {
                model = MODEL;
                continue
            }
            charge.estimate = 0;
            let error = match timeout(GAP, response.collect()).await {
                Ok(Ok(bytes)) => sonic_rs::from_slice::<Event>(&bytes.to_bytes()).ok().and_then(|e| e.error),
                _ => None,
            };
            return Err(self.error(status, error))
        }
    }

    async fn start(&self, model: &str, body: &Bytes) -> Result<(StatusCode, Incoming, Bytes), String> {
        let mut tx = self.connection().await?;
        let prefix = Bytes::from(format!(r#"{{"model":"{model}""#));
        let request = Request::post(format!("https://{HOST}/inference/v1/chat/completions"))
            .header("content-type", "application/json")
            .header("authorization", format!("Bearer {}", self.key))
            .header("x-session-affinity", &self.session)
            .body(Full::new(prefix.chain(body.clone())))
            .map_err(|_| "Cannot build the model request.")?;
        tx.ready().await.map_err(|e| e.to_string())?;
        let response = tx.send_request(request).await.map_err(|e| e.to_string())?;
        let status = response.status();
        let mut body = response.into_body();
        if !status.is_success() { return Ok((status, body, Bytes::new())) }
        while let Some(frame) = body.frame().await {
            if let Ok(data) = frame.map_err(|e| e.to_string())?.into_data() && !data.is_empty() {
                return Ok((status, body, data))
            }
        }
        Err("The model returned an empty response.".into())
    }

    fn error(&self, status: StatusCode, error: Option<ApiError>) -> Error {
        let message = match error {
            Some(error) => format!("HTTP {status} ({})", error.message),
            None => format!("HTTP {status}"),
        };
        Error { refused_key: matches!(status.as_u16(), 401 | 403), text: message.replace(&self.key, "[redacted]") }
    }

    async fn stream(&self, mut body: Incoming, mut data: Bytes, out: &mut dyn FnMut(Out),
                    charge: &mut Charge<'_>) -> Result<u32, Error> {
        let mut tokens = 0;
        let mut parser = Parser::new();
        let mut line = Vec::new();
        'stream: loop {
            for piece in data.split_inclusive(|&b| b == b'\n') {
                line.extend_from_slice(piece);
                if !piece.ends_with(b"\n") { continue }
                if let Some(json) = line.strip_prefix(b"data:") {
                    let json = json.trim_ascii();
                    if json == b"[DONE]" { break 'stream }
                    let event: Event = sonic_rs::from_slice(json).map_err(|_| "Invalid model response.")?;
                    if let Some(error) = event.error {
                        return Err(self.error(StatusCode::OK, Some(error)))
                    }
                    if let Some(choice) = event.choices.into_iter().next() {
                        if let Some(text) = choice.delta.content { out(Out::Text(text)) }
                        for tool in choice.delta.tool_calls.unwrap_or_default() {
                            let f = tool.function;
                            for part in parser.feed(tool.index, f.name.as_deref(), &f.arguments.unwrap_or_default()) {
                                out(Out::Part(part));
                            }
                        }
                    }
                    if let Some(usage) = event.usage {
                        charge.estimate = 0;
                        tokens = usage.prompt_tokens;
                        let cached = usage.prompt_tokens_details.map_or(0, |d| d.cached_tokens);
                        let cost = (usage.prompt_tokens - cached) as f64 * 0.375e-6
                            + cached as f64 * 0.0075e-6 + usage.completion_tokens as f64 * 1.50e-6;
                        self.costs.borrow_mut().push_back((Instant::now(), cost));
                    }
                }
                line.clear();
            }
            let frame = timeout(GAP, body.frame()).await.map_err(|_| "The model paused for 20 seconds.")?;
            let Some(frame) = frame else { break };
            data = frame.map_err(|e| e.to_string())?.into_data().unwrap_or_default();
        }
        for part in parser.finish() { out(Out::Part(part)) }
        Ok(tokens)
    }
}

#[test]
fn a_refused_key_is_known() {
    let head = Head::new("secret".into());
    for (status, refused) in [(401, true), (403, true), (429, false), (500, false)] {
        let e = head.error(StatusCode::from_u16(status).unwrap(), Some(ApiError { message: "secret".into() }));
        assert!(e.refused_key == refused && e.to_string().starts_with(&format!("HTTP {status}")) && e.to_string().ends_with("([redacted])"), "{e}");
    }
}
