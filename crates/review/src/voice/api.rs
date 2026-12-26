//! The provider that recognizes or speaks, with the headers of its requests.

use fl_base::{Error, Result};
use fl_config::{HarnessConfig, ProviderConfig};
use fl_ports::SpeechBackend;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Operation {
    Transcriptions,
    Speech,
}

pub(super) struct VoiceApi<'a> {
    pub id: String,
    provider: &'a ProviderConfig,
    operation: Operation,
}

fn endpoint(base: &str, operation: Operation) -> Result<String> {
    let bad = || Error::invalid("Use an HTTP or HTTPS URL without embedded credentials.");
    let mut url = url::Url::parse(base).map_err(|_| bad())?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err(bad());
    }
    let mut path = url.path().to_owned();
    if !path.ends_with('/') {
        path.push('/');
    }
    path.push_str(match operation {
        Operation::Transcriptions => "audio/transcriptions",
        Operation::Speech => "audio/speech",
    });
    url.set_path(&path);
    Ok(url.into())
}

impl<'a> VoiceApi<'a> {
    pub fn new(config: &'a HarnessConfig, id: &str, operation: Operation) -> Result<Self> {
        // A ChatGPT sign-in has dictation of its own and no speech synthesis.
        let provider = config.providers.get(id).filter(|provider| {
            matches!(
                provider.protocol.as_str(),
                "openai-chat" | "openai-responses"
            ) && !(provider.sign_in.is_some() && operation == Operation::Speech)
        });
        let Some(provider) = provider else {
            return Err(Error::invalid(match operation {
                Operation::Transcriptions => {
                    "Select a speech recognition provider in Settings -> General -> Voice input."
                }
                Operation::Speech => "Select an OpenAI-compatible speech synthesis provider.",
            }));
        };
        endpoint(&provider.base_url, operation)?;
        Ok(Self {
            id: id.to_owned(),
            provider,
            operation,
        })
    }

    pub fn label(&self) -> String {
        self.provider
            .name
            .clone()
            .unwrap_or_else(|| self.id.clone())
    }

    pub fn signed_in(&self) -> bool {
        self.provider.sign_in.is_some()
    }

    pub fn url(&self) -> Result<String> {
        endpoint(&self.provider.base_url, self.operation)
    }

    pub fn proxy(&self) -> Option<String> {
        self.provider.proxy.clone()
    }

    /// The configured headers and the key; the transport sets the content type.
    pub fn headers(&self, backend: &dyn SpeechBackend) -> Result<Vec<(String, String)>> {
        let key = backend.api_key(&self.id)?;
        let mut headers: Vec<(String, String)> = self
            .provider
            .headers
            .iter()
            .filter(|(name, _)| {
                !name.eq_ignore_ascii_case("content-type")
                    && (key.is_none() || !name.eq_ignore_ascii_case("authorization"))
            })
            .map(|(name, value)| (name.clone(), value.clone()))
            .collect();
        if let Some(key) = key {
            headers.push(("Authorization".to_owned(), format!("Bearer {key}")));
        }
        Ok(headers)
    }
}
