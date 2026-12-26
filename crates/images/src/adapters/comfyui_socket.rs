//! The progress socket of ComfyUI. It is optional: without it the job still runs.

use std::time::Duration;

use futures_util::StreamExt;
use reqwest::Url;
use reqwest::header::HeaderMap;
use serde::Deserialize;
use tokio::sync::oneshot;
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

use crate::context::ImageContext;
use crate::types::{ImageService, ImageStep};

const OPEN_WAIT: Duration = Duration::from_millis(1_500);

#[derive(Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
enum Event {
    ExecutionStart(serde::de::IgnoredAny),
    Progress { value: f64, max: f64 },
}

fn step_of(message: Message, index: usize) -> Option<ImageStep> {
    match message {
        Message::Binary(data) => {
            // A preview frame: the event number 1, the image format, then the picture.
            (data.len() > 8 && data.starts_with(&1_u32.to_be_bytes())).then(|| ImageStep {
                preview: Some(data.slice(8..)),
                ..ImageStep::drawing(index)
            })
        }
        Message::Text(text) => match fl_base::json::from_str(&text).ok()? {
            Event::ExecutionStart(_) => Some(ImageStep::drawing(index)),
            Event::Progress { value, max } => (max > 0.0).then(|| ImageStep {
                progress: Some((value / max).clamp(0.0, 1.0)),
                ..ImageStep::drawing(index)
            }),
        },
        _ => None,
    }
}

/// The socket address for `client`, or nothing when the socket may not be used.
fn address(context: &ImageContext, service: &ImageService, client: &str) -> Option<Url> {
    // The socket cannot go through a proxy.
    if context.proxy.is_some() {
        return None;
    }
    let mut url = Url::parse(&service.base_url).ok()?.join("/ws").ok()?;
    if (context.network_problem)(url.as_str()).is_some() {
        return None;
    }
    let scheme = if url.scheme() == "https" { "wss" } else { "ws" };
    url.set_scheme(scheme).ok()?;
    url.query_pairs_mut().append_pair("clientId", client);
    Some(url)
}

/// Reports what the socket of `client` says until the future is dropped. `opened` fires once the
/// socket is open or will not be.
pub(super) async fn watch(
    context: &ImageContext,
    service: &ImageService,
    headers: &HeaderMap,
    client: &str,
    index: usize,
    opened: oneshot::Sender<()>,
) {
    let connect = async {
        let mut request = address(context, service, client)?
            .as_str()
            .into_client_request()
            .ok()?;
        request.headers_mut().extend(headers.clone());
        connect_async(request).await.ok()
    };
    let socket = connect.await;
    let _ = opened.send(());
    let Some((mut socket, _)) = socket else {
        return;
    };
    while let Some(Ok(message)) = socket.next().await {
        if let Some(step) = step_of(message, index) {
            context.report(step);
        }
    }
}

/// Waits for the socket, but not long.
pub(super) async fn wait(opened: oneshot::Receiver<()>) {
    let _ = tokio::time::timeout(OPEN_WAIT, opened).await;
}

#[cfg(test)]
mod tests {
    use super::*;
    use bytes::Bytes;

    #[test]
    fn frames_become_steps() {
        let mut frame = vec![0, 0, 0, 1, 0, 0, 0, 2];
        frame.extend_from_slice(b"picture");
        let step = step_of(Message::Binary(Bytes::from(frame)), 0).expect("a preview");
        assert_eq!(step.preview.as_deref(), Some(&b"picture"[..]));
        let text = r#"{"type":"progress","data":{"value":5,"max":20}}"#;
        let step = step_of(Message::text(text), 1).expect("progress");
        assert_eq!(step.progress, Some(0.25));
        let text = r#"{"type":"execution_start","data":{"prompt_id":"a"}}"#;
        assert!(step_of(Message::text(text), 0).is_some());
        assert!(step_of(Message::text(r#"{"type":"status","data":{}}"#), 0).is_none());
    }
}
