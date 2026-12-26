//! A call to a service, kept as data so a rate limit can send it again.

use bytes::Bytes;
use fl_base::{Result, json};
use indexmap::IndexMap;
use reqwest::header::{CONTENT_TYPE, HeaderMap, HeaderName, HeaderValue};
use reqwest::{Client, Method, RequestBuilder, multipart};
use serde_json::Value;

use crate::error::invalid;
use crate::types::ImageInput;

/// One part of a multipart form.
#[derive(Clone)]
pub(crate) enum Part {
    Text(String, String),
    File(String, ImageInput),
}

impl Part {
    pub(crate) fn text(name: &str, value: impl Into<String>) -> Self {
        Self::Text(name.to_owned(), value.into())
    }

    pub(crate) fn file(name: &str, image: &ImageInput) -> Self {
        Self::File(name.to_owned(), image.clone())
    }

    /// A field of free JSON: text as it is, anything else as JSON.
    pub(crate) fn value(name: &str, value: &Value) -> Self {
        match value {
            Value::String(text) => Self::text(name, text.clone()),
            other => Self::text(name, json::stringify(other)),
        }
    }

    pub(crate) fn name(&self) -> &str {
        match self {
            Self::Text(name, _) | Self::File(name, _) => name,
        }
    }
}

#[derive(Clone)]
enum Body {
    Empty,
    Bytes(Bytes),
    Form(Vec<Part>),
}

#[derive(Clone)]
pub(crate) struct Call {
    method: Method,
    pub(crate) url: String,
    pub(crate) headers: HeaderMap,
    body: Body,
}

impl Call {
    pub(crate) fn get(url: impl Into<String>, headers: HeaderMap) -> Self {
        Self {
            method: Method::GET,
            url: url.into(),
            headers,
            body: Body::Empty,
        }
    }

    pub(crate) fn post(url: impl Into<String>, headers: HeaderMap) -> Self {
        Self {
            method: Method::POST,
            ..Self::get(url, headers)
        }
    }

    pub(crate) fn method(mut self, method: Method) -> Self {
        self.method = method;
        self
    }

    /// A POST with a JSON body; a `content-type` among the headers wins.
    pub(crate) fn json(url: impl Into<String>, mut headers: HeaderMap, body: &Value) -> Self {
        headers
            .entry(CONTENT_TYPE)
            .or_insert(HeaderValue::from_static("application/json"));
        Self {
            body: Body::Bytes(json::stringify(body).into()),
            ..Self::post(url, headers)
        }
    }

    pub(crate) fn form(url: impl Into<String>, headers: HeaderMap, parts: Vec<Part>) -> Self {
        Self {
            body: Body::Form(parts),
            ..Self::post(url, headers)
        }
    }

    pub(crate) fn on(&self, client: &Client) -> Result<RequestBuilder> {
        let request = client
            .request(self.method.clone(), &self.url)
            .headers(self.headers.clone());
        Ok(match &self.body {
            Body::Empty => request,
            Body::Bytes(bytes) => request.body(bytes.clone()),
            Body::Form(parts) => request.multipart(form(parts)?),
        })
    }
}

fn form(parts: &[Part]) -> Result<multipart::Form> {
    let mut form = multipart::Form::new();
    for part in parts {
        form = match part {
            Part::Text(name, value) => form.text(name.clone(), value.clone()),
            Part::File(name, image) => {
                let length = image.bytes.len() as u64;
                let file = multipart::Part::stream_with_length(image.bytes.clone(), length)
                    .file_name(image.name.clone())
                    .mime_str(&image.media_type)
                    .map_err(|_| invalid(format!("invalid media type {}", image.media_type)))?;
                form.part(name.clone(), file)
            }
        };
    }
    Ok(form)
}

/// The headers of a call: those of the adapter, then the person's, which replace them.
pub(crate) fn headers(
    own: &[(&str, &str)],
    person: &IndexMap<String, String>,
) -> Result<HeaderMap> {
    let mut map = HeaderMap::new();
    let person = person
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()));
    for (name, value) in own.iter().copied().chain(person) {
        let header = HeaderName::from_bytes(name.as_bytes())
            .map_err(|_| invalid(format!("invalid header name \"{name}\"")))?;
        let value = HeaderValue::from_str(value)
            .map_err(|_| invalid(format!("invalid value of header \"{name}\"")))?;
        map.insert(header, value);
    }
    Ok(map)
}

/// Percent encoding of one path segment or query value.
pub(crate) fn encode_component(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' => char::from(byte).to_string(),
            b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')' => {
                char::from(byte).to_string()
            }
            _ => format!("%{byte:02X}"),
        })
        .collect()
}
