//! Requests of the voice input: to a provider, or to the dictation of a signed-in account.

use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt;

use fl_base::hash::uuid;
use fl_base::{Abort, BoxFuture, Error, Result};
use fl_config::HarnessConfig;
use fl_exec::kill_process_tree;
use fl_ports::{KillSignal, SpeechBackend, SpeechFile, SpeechRequest, SpeechSynthesis};
use fl_provider_runtime::{ChatGptCall, chatgpt_pool, resolve_api_key};
use fl_provider_wire::{
    Bytes, HeaderMap, HeaderName, HeaderValue, HttpRequest, Method, ProviderFetchOptions, Redirect,
    create_provider_fetch,
};

use crate::live::Live;

/// Longest a recording may take to be understood.
const TIMEOUT: Duration = Duration::from_secs(60);

pub(crate) struct Speech(pub Live<Arc<HarnessConfig>>);

/// A form with the file first, and the value of its `Content-Type`.
fn form(file: SpeechFile, fields: &[(&'static str, String)]) -> (Bytes, String) {
    let edge = format!("----flecten{}", uuid());
    let mut body = format!(
        "--{edge}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{}\"\r\n\
         Content-Type: {}\r\n\r\n",
        file.name, file.mime
    )
    .into_bytes();
    body.extend(file.bytes);
    for (name, value) in fields {
        let part = format!(
            "\r\n--{edge}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}"
        );
        body.extend(part.into_bytes());
    }
    body.extend(format!("\r\n--{edge}--\r\n").into_bytes());
    (body.into(), format!("multipart/form-data; boundary={edge}"))
}

fn header(value: &str) -> Result<HeaderValue> {
    HeaderValue::from_str(value).map_err(|_| Error::invalid("A header has characters it may not."))
}

fn header_map(pairs: &[(String, String)], content_type: &str) -> Result<HeaderMap> {
    let mut headers = HeaderMap::new();
    for (name, value) in pairs {
        let name = HeaderName::from_bytes(name.as_bytes())
            .map_err(|_| Error::invalid(format!("Invalid header name: {name}")))?;
        headers.insert(name, header(value)?);
    }
    headers.insert("content-type", header(content_type)?);
    Ok(headers)
}

impl SpeechBackend for Speech {
    fn api_key(&self, provider_id: &str) -> Result<Option<String>> {
        let config = self.0.get();
        let provider = config
            .providers
            .get(provider_id)
            .ok_or_else(|| Error::invalid(format!("Unknown provider: {provider_id}")))?;
        resolve_api_key(provider_id, provider)
    }

    fn post<'a>(
        &'a self,
        request: SpeechRequest,
        abort: &'a Abort,
    ) -> BoxFuture<'a, Result<String>> {
        Box::pin(async move {
            let (body, content_type) = form(request.file, &request.fields);
            let headers = header_map(&request.headers, &content_type)?;
            let fetch = create_provider_fetch(ProviderFetchOptions {
                proxy: request.proxy,
                timeout: Some(TIMEOUT),
                ..ProviderFetchOptions::default()
            })?;
            let call = HttpRequest {
                headers,
                redirect: Redirect::Refuse,
                ..HttpRequest::post(&request.url, body)
            };
            let limit = abort.with_timeout(TIMEOUT);
            fetch.send(call, &limit).await?.text().await
        })
    }

    fn synthesize<'a>(
        &'a self,
        request: SpeechSynthesis,
        limit: usize,
        abort: &'a Abort,
    ) -> BoxFuture<'a, Result<Vec<u8>>> {
        Box::pin(async move {
            let fetch = create_provider_fetch(ProviderFetchOptions {
                proxy: request.proxy,
                timeout: Some(TIMEOUT),
                ..ProviderFetchOptions::default()
            })?;
            let call = HttpRequest {
                headers: header_map(&request.headers, "application/json")?,
                redirect: Redirect::Refuse,
                ..HttpRequest::post(&request.url, request.body.into())
            };
            let mut body = fetch.send(call, &abort.with_timeout(TIMEOUT)).await?.body;
            let mut audio = Vec::new();
            while let Some(piece) = body.next().await {
                audio.extend_from_slice(&piece?);
                if audio.len() > limit {
                    return Err(Error::invalid(
                        "Synthesized speech exceeds the audio size limit.",
                    ));
                }
            }
            Ok(audio)
        })
    }

    fn chatgpt<'a>(
        &'a self,
        file: SpeechFile,
        abort: &'a Abort,
    ) -> BoxFuture<'a, Result<(u16, String)>> {
        Box::pin(async move {
            let (body, content_type) = form(file, &[]);
            let mut headers = HeaderMap::new();
            headers.insert("content-type", header(&content_type)?);
            let call = ChatGptCall {
                method: Method::POST,
                headers,
                body: Some(body),
            };
            let limit = abort.with_timeout(TIMEOUT);
            let answer = chatgpt_pool()
                .request("transcribe", call, &limit, None)
                .await?;
            let status = answer.status;
            Ok((status, answer.text().await?))
        })
    }

    fn kill_tree(&self, pid: u32) {
        kill_process_tree(pid, KillSignal::Kill, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The dictation of an account refuses a form with anything beside the recording.
    #[test]
    fn a_recording_goes_alone_and_with_its_own_kind() {
        let file = SpeechFile {
            name: "audio.webm".into(),
            mime: "audio/webm".into(),
            bytes: b"speech".to_vec(),
        };
        let (body, content_type) = form(file, &[]);
        let body = String::from_utf8(body.to_vec()).expect("text");
        assert_eq!(body.matches("Content-Disposition:").count(), 1);
        let head = "name=\"file\"; filename=\"audio.webm\"\r\nContent-Type: audio/webm\r\n\r\nspeech\r\n--";
        assert!(body.contains(head), "{body}");
        let edge = content_type
            .strip_prefix("multipart/form-data; boundary=")
            .expect("an edge");
        assert!(
            body.starts_with(&format!("--{edge}\r\n"))
                && body.ends_with(&format!("--{edge}--\r\n"))
        );
    }
}
