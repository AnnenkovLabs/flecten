//! Authenticated requests and sockets to the computer.

use super::*;

/// An answer of the computer whose body is read within the same limit.
pub(crate) struct Reply {
    pub(crate) response: Response,
    pub(crate) signal: Abort,
}

impl Reply {
    pub(crate) fn status(&self) -> u16 {
        self.response.status().as_u16()
    }

    pub(crate) fn ok(&self) -> bool {
        self.response.status().is_success()
    }

    pub(crate) async fn json(self) -> Result<serde_json::Value> {
        http::json(self.response, &self.signal).await
    }
}

/// One request to the computer.
pub(crate) struct Call {
    pub(crate) method: reqwest::Method,
    pub(crate) path: String,
    pub(crate) headers: Vec<(&'static str, String)>,
    pub(crate) body: Option<reqwest::Body>,
    /// Without one the request has the usual time limit.
    pub(crate) signal: Option<Abort>,
}

impl Call {
    pub(crate) fn new(method: reqwest::Method, path: impl Into<String>) -> Self {
        Self {
            method,
            path: path.into(),
            headers: Vec::new(),
            body: None,
            signal: None,
        }
    }

    pub(crate) fn get(path: impl Into<String>) -> Self {
        Self::new(reqwest::Method::GET, path)
    }

    pub(crate) fn json(mut self, body: &serde_json::Value) -> Self {
        self.headers
            .push(("content-type", "application/json".to_owned()));
        self.body = Some(body.to_string().into());
        self
    }

    pub(crate) fn until(mut self, signal: Abort) -> Self {
        self.signal = Some(signal);
        self
    }
}

impl Connection {
    pub(crate) fn peer_origin(&self) -> Result<String> {
        let state = self.state();
        match &state.link {
            Some(link) if state.status == ComputerStatus::Online => Ok(link.origin.clone()),
            _ => Err(offline()),
        }
    }

    /// Authenticated request to the computer, refused at once while it is not online. Every failure
    /// of the way there reads as the computer being offline.
    pub(crate) fn call(&self, call: Call) -> BoxFuture<'static, Result<Reply>> {
        let origin = self.peer_origin();
        let secret = self.secret.clone();
        let stop = self.stop.clone();
        Box::pin(async move {
            let origin = origin?;
            let limit = call.signal.unwrap_or_else(|| Abort::timeout(PEER_TIMEOUT));
            let signal = Abort::any(&[stop, limit]);
            let mut request =
                http::client()?.request(call.method, format!("{origin}{}", call.path));
            for (name, value) in device_headers(&origin, &secret)
                .into_iter()
                .chain(call.headers)
            {
                request = request.header(name, value);
            }
            if let Some(body) = call.body {
                request = request.body(body);
            }
            let response = http::send(request, &signal).await.map_err(|_| offline())?;
            Ok(Reply { response, signal })
        })
    }

    pub(crate) fn socket(
        &self,
        path: &str,
    ) -> Result<(PeerSocket, tokio::sync::mpsc::UnboundedReceiver<Event>)> {
        Ok(peer_socket(&self.peer_origin()?, path, &self.secret))
    }

    /// Asks the computer to forget this one, while a route to it may still be open.
    pub(crate) async fn unpair(&self) {
        let (origin, device_id) = {
            let state = self.state();
            let linked = state.link.as_ref().map(|link| link.origin.clone());
            let typed = match &state.saved.route {
                SavedRoute::Link { url } => Some(url.clone()),
                SavedRoute::Ssh { .. } => None,
            };
            (linked.or(typed), state.saved.device_id.clone())
        };
        if let Some(origin) = origin {
            revoke_device(&origin, &device_id, &self.secret).await;
        }
    }
}
