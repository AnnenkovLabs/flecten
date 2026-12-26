//! What speech recognition needs from the providers and from the process layer.

use fl_base::{Abort, BoxFuture, Result};

/// A recording sent as the `file` part of a form.
#[derive(Debug, Clone)]
pub struct SpeechFile {
    pub name: String,
    pub mime: String,
    pub bytes: Vec<u8>,
}

/// A multipart POST to a provider: proxy, a 60 s limit and no redirects apply.
#[derive(Debug, Clone)]
pub struct SpeechRequest {
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub proxy: Option<String>,
    /// Text parts that follow the file.
    pub fields: Vec<(&'static str, String)>,
    pub file: SpeechFile,
}

/// A JSON POST that answers with audio: proxy, a 60 s limit and no redirects apply.
#[derive(Debug, Clone)]
pub struct SpeechSynthesis {
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub proxy: Option<String>,
    pub body: String,
}

pub trait SpeechBackend: Send + Sync {
    /// The key of a configured provider; `None` when it needs none.
    fn api_key(&self, provider_id: &str) -> Result<Option<String>>;

    /// The body of a successful response; any other status is an error.
    fn post<'a>(
        &'a self,
        request: SpeechRequest,
        abort: &'a Abort,
    ) -> BoxFuture<'a, Result<String>>;

    /// The body of a successful response, refused once it exceeds `limit` bytes.
    fn synthesize<'a>(
        &'a self,
        request: SpeechSynthesis,
        limit: usize,
        abort: &'a Abort,
    ) -> BoxFuture<'a, Result<Vec<u8>>>;

    /// The dictation endpoint of the signed-in ChatGPT account: status and body.
    fn chatgpt<'a>(
        &'a self,
        file: SpeechFile,
        abort: &'a Abort,
    ) -> BoxFuture<'a, Result<(u16, String)>>;

    /// Kills a process with everything it started.
    fn kill_tree(&self, pid: u32);
}
