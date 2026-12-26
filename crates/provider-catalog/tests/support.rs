use std::path::Path;
use std::sync::Arc;

use fl_provider_catalog::cache_path;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::{Mutex, MutexGuard};

/// The catalog memory is process wide, so tests that load take turns.
pub async fn catalog_lock() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::const_new(());
    let guard = LOCK.lock().await;
    fl_provider_catalog::reset_catalog_cache();
    guard
}

pub fn write_cache(cwd: &Path, name: &str, text: &str) {
    let path = cache_path(cwd, name);
    std::fs::create_dir_all(path.parent().expect("parent")).expect("cache dir");
    std::fs::write(path, text).expect("cache file");
}

/// Answers with the status, headers and body the handler gives for "METHOD /path".
pub type Handler = Arc<dyn Fn(&str, &str) -> (u16, String, String) + Send + Sync>;

pub async fn serve(handler: Handler) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let address = listener.local_addr().expect("address");
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let handler = Arc::clone(&handler);
            tokio::spawn(async move {
                let mut request = Vec::new();
                let mut buffer = [0; 4096];
                while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                    let Ok(read @ 1..) = stream.read(&mut buffer).await else {
                        return;
                    };
                    request.extend_from_slice(&buffer[..read]);
                }
                let text = String::from_utf8_lossy(&request).into_owned();
                let mut words = text.split_whitespace();
                let line = format!(
                    "{} {}",
                    words.next().unwrap_or_default(),
                    words.next().unwrap_or_default()
                );
                let (status, headers, body) = handler(&line, &text);
                let answer = format!(
                    "HTTP/1.1 {status} X\r\n{headers}content-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(answer.as_bytes()).await;
                let _ = stream.shutdown().await;
            });
        }
    });
    format!("http://{address}")
}

pub fn ok(body: &str) -> (u16, String, String) {
    (200, String::new(), body.to_owned())
}

pub fn status(code: u16) -> (u16, String, String) {
    (code, String::new(), String::new())
}
