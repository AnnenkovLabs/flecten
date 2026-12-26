use std::sync::{Arc, Mutex};

use fl_agent_services::{ConfigSource, MakeProvider};
use fl_base::{BoxFuture, Result};
use fl_config::{HarnessConfig, parse_provider_config};
use fl_events::Event;
use fl_events::event::TitleSource;
use fl_events::storage::{EventEnvelope, ForkSessionOptions, SessionListOptions, SessionSummary};
use fl_ports::testing::ScriptedProvider;
use fl_ports::{DeletedSession, ModelProvider, SessionLogs, TimedEvent};
use serde_json::json;

pub fn config() -> HarnessConfig {
    let provider = parse_provider_config(json!({
        "protocol": "openai-chat",
        "baseUrl": "http://127.0.0.1:1/v1",
        "models": {
            "main": {"cost": {"input": 3, "output": 15}, "modalities": {"input": ["text", "image"]}},
            "cheap": {"cost": {"input": 1, "output": 2}, "modalities": {"input": ["text", "image"]}},
            "blind": {"cost": {"input": 0, "output": 0}, "modalities": {"input": ["text"]}},
        },
    }))
    .unwrap();
    let mut config = HarnessConfig {
        provider: "local".into(),
        model: "main".into(),
        ..HarnessConfig::default()
    };
    config.providers.clear();
    config.providers.insert("local".into(), provider);
    config
}

pub fn source(config: HarnessConfig) -> ConfigSource {
    let config = Arc::new(config);
    Arc::new(move || config.clone())
}

pub fn make(provider: &Arc<ScriptedProvider>) -> MakeProvider {
    let provider = provider.clone();
    Arc::new(move |_, _| Ok(provider.clone() as Arc<dyn ModelProvider>))
}

/// A journal in memory.
#[derive(Default)]
pub struct Logs(pub Mutex<Vec<Event>>);

impl Logs {
    pub fn summary(id: &str, title: &str, custom: bool) -> SessionSummary {
        serde_json::from_value(json!({
            "id": id, "title": title, "customTitle": custom, "project": "p",
            "createdAt": "", "updatedAt": "", "messageCount": 0, "lastPrompt": "",
        }))
        .unwrap()
    }
}

impl SessionLogs for Logs {
    fn persist(&self, event: Event) -> BoxFuture<'_, Result<()>> {
        self.0.lock().unwrap().push(event);
        Box::pin(async { Ok(()) })
    }

    fn envelopes<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<Vec<EventEnvelope>>> {
        let events = self.0.lock().unwrap();
        let found = events
            .iter()
            .filter(|event| event.session_id == id)
            .enumerate()
            .map(|(seq, event)| EventEnvelope {
                seq: seq as u64,
                ts: String::new(),
                schema_version: 1,
                session_id: id.to_owned(),
                event: event.clone(),
            })
            .collect();
        Box::pin(async move { Ok(found) })
    }

    fn read<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<Vec<TimedEvent>>> {
        let events = self.0.lock().unwrap();
        let found = events
            .iter()
            .filter(|event| event.session_id == id)
            .map(|event| TimedEvent {
                event: event.clone(),
                timestamp: None,
            })
            .collect();
        Box::pin(async move { Ok(found) })
    }

    fn list(&self, _: SessionListOptions) -> BoxFuture<'_, Result<Vec<SessionSummary>>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    fn rename<'a>(
        &'a self,
        id: &'a str,
        title: &'a str,
        source: TitleSource,
    ) -> BoxFuture<'a, Result<SessionSummary>> {
        let summary = Self::summary(id, title, source == TitleSource::User);
        Box::pin(async move { Ok(summary) })
    }

    fn delete<'a>(&'a self, _: &'a str) -> BoxFuture<'a, Result<DeletedSession>> {
        unreachable!("nothing here deletes")
    }

    fn fork<'a>(
        &'a self,
        _: &'a str,
        _: ForkSessionOptions,
    ) -> BoxFuture<'a, Result<SessionSummary>> {
        unreachable!("nothing here forks")
    }

    fn indexed(&self) -> BoxFuture<'_, Result<()>> {
        Box::pin(async { Ok(()) })
    }

    fn close<'a>(&'a self, _: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(async { Ok(()) })
    }
}
