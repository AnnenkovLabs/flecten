use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

/// What the model does with one request.
pub enum Turn {
    Text(&'static str),
    /// Text with the tokens that the service billed, in and out.
    Billed(&'static str, u64, u64),
    Tool(&'static str, Value),
    /// Several calls in one answer.
    Calls(Vec<(&'static str, Value)>),
    /// Never answers.
    Silence,
}

/// A model service on this computer.
pub struct Provider {
    pub url: String,
    pub requests: Arc<Mutex<Vec<Value>>>,
    /// The address of each request.
    pub paths: Arc<Mutex<Vec<String>>>,
}

impl Provider {
    pub fn last(&self) -> Value {
        self.requests.lock().unwrap().last().cloned().unwrap()
    }

    /// The requests for one model with the addresses they went to.
    pub fn of(&self, model: &str) -> Vec<(String, Value)> {
        let paths = self.paths.lock().unwrap().clone();
        let requests = self.requests.lock().unwrap().clone();
        let both = paths.into_iter().zip(requests);
        both.filter(|(_, request)| request["model"] == model)
            .collect()
    }
}

fn event(delta: &Value, finish: Option<&str>) -> String {
    let chunk = json!({
        "id": "c", "object": "chat.completion.chunk", "created": 1, "model": "m",
        "choices": [{ "index": 0, "delta": delta, "finish_reason": finish }]
    });
    format!("data: {chunk}\n\n")
}

fn calls(list: &[(&str, Value)]) -> (Value, &'static str) {
    let calls: Vec<Value> = list
        .iter()
        .enumerate()
        .map(|(index, (name, args))| {
            let function = json!({ "name": name, "arguments": args.to_string() });
            json!({ "index": index, "id": format!("call_{}", index + 1), "type": "function", "function": function })
        })
        .collect();
    (json!({ "tool_calls": calls }), "tool_calls")
}

async fn body(stream: &mut BufReader<TcpStream>) -> Option<(String, Value)> {
    let mut length = 0;
    let mut first = String::new();
    stream.read_line(&mut first).await.ok()?;
    let path = first.split(' ').nth(1)?.to_owned();
    loop {
        let mut line = String::new();
        stream.read_line(&mut line).await.ok()?;
        let line = line.trim().to_ascii_lowercase();
        if line.is_empty() {
            break;
        }
        if let Some(value) = line.strip_prefix("content-length:") {
            length = value.trim().parse().ok()?;
        }
    }
    let mut body = vec![0; length];
    stream.read_exact(&mut body).await.ok()?;
    Some((path, serde_json::from_slice(&body).ok()?))
}

/// A model that plays its turns in order and then only says "Done.".
pub async fn serve(turns: Vec<Turn>) -> Provider {
    let turns = Mutex::new(VecDeque::from(turns));
    answer(move |_| {
        turns
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or(Turn::Text("Done."))
    })
    .await
}

/// A model service that decides about each request on its own.
pub async fn answer(turn: impl Fn(&Value) -> Turn + Send + Sync + 'static) -> Provider {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    let requests = Arc::new(Mutex::new(Vec::new()));
    let paths = Arc::new(Mutex::new(Vec::new()));
    let turn = Arc::new(turn);
    let (seen, asked) = (requests.clone(), paths.clone());
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let (seen, asked, turn) = (seen.clone(), asked.clone(), turn.clone());
            tokio::spawn(async move {
                let mut stream = BufReader::new(stream);
                let Some((path, request)) = body(&mut stream).await else {
                    return;
                };
                let turn = turn(&request);
                {
                    let mut seen = seen.lock().unwrap();
                    asked.lock().unwrap().push(path);
                    seen.push(request);
                }
                let mut usage = String::new();
                let (delta, finish) = match turn {
                    Turn::Text(text) => (json!({ "content": text }), "stop"),
                    Turn::Billed(text, input, output) => {
                        let spent = json!({ "prompt_tokens": input, "completion_tokens": output });
                        let chunk = json!({ "id": "c", "choices": [], "usage": spent });
                        usage = format!("data: {chunk}\n\n");
                        (json!({ "content": text }), "stop")
                    }
                    Turn::Silence => std::future::pending().await,
                    Turn::Tool(name, args) => calls(&[(name, args)]),
                    Turn::Calls(list) => calls(&list),
                };
                let answer = format!(
                    "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\n\
                     {}{}{usage}data: [DONE]\n\n",
                    event(&delta, None),
                    event(&json!({}), Some(finish)),
                );
                let _ = stream.write_all(answer.as_bytes()).await;
                let _ = stream.shutdown().await;
            });
        }
    });
    Provider {
        url,
        requests,
        paths,
    }
}
