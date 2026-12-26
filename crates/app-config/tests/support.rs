use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use fl_app_config::ChatGptSettings;
use fl_base::{BoxFuture, Result};
use fl_config::HarnessConfig;
use fl_ports::{ConfigChange, ConfigHost};
use serde_json::{Value, json};

pub struct Host {
    pub config: Mutex<Arc<HarnessConfig>>,
    pub commits: Mutex<u32>,
}

impl Host {
    pub fn new(config: HarnessConfig) -> Arc<Self> {
        Arc::new(Self {
            config: Mutex::new(Arc::new(config)),
            commits: Mutex::new(0),
        })
    }

    pub fn edit(&self, change: impl FnOnce(&mut HarnessConfig)) {
        let mut current = self.config.lock().unwrap_or_else(PoisonError::into_inner);
        change(Arc::make_mut(&mut current));
    }

    pub fn commits(&self) -> u32 {
        *self.commits.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl ConfigHost for Host {
    fn cwd(&self) -> PathBuf {
        PathBuf::from(".")
    }

    fn config(&self) -> Arc<HarnessConfig> {
        self.config
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn commit(&self, change: ConfigChange, _: Vec<String>) -> BoxFuture<'static, Result<()>> {
        let current = self.config();
        let saved = change(&current).map(|next| {
            if next != *current {
                *self.config.lock().unwrap_or_else(PoisonError::into_inner) = Arc::new(next);
                *self.commits.lock().unwrap_or_else(PoisonError::into_inner) += 1;
            }
        });
        Box::pin(std::future::ready(saved))
    }
}

impl ChatGptSettings for Host {
    fn broken(&self) -> Option<String> {
        None
    }
}

pub fn config(value: Value) -> HarnessConfig {
    serde_json::from_value(value).unwrap_or_else(|error| panic!("test config: {error}"))
}

pub fn secret_config() -> HarnessConfig {
    config(json!({
        "useDefaults": false,
        "provider": "test",
        "model": "test-1",
        "providers": { "test": {
            "protocol": "openai-chat",
            "baseUrl": "https://example.test/v1",
            "apiKey": "sk-test-secret-key",
            "headers": { "Authorization": "Bearer header-secret" },
            "auth": { "command": "/bin/echo", "args": ["--token=ghp_abcdefghijklmnopqrst"] },
            "models": { "test-1": {
                "name": "Test",
                "headers": { "X-Model-Key": "sk-model-secret" },
                "variants": { "high": { "headers": { "Authorization": "Bearer variant-secret" } } }
            } }
        } },
        "mcp": { "servers": {
            "docs": { "command": "bun", "enabled": false, "env": { "DOCS_TOKEN": "mcp-secret-value" } },
            "remote": { "url": "https://mcp.example.test/sse", "enabled": false,
                "headers": { "Authorization": "Bearer mcp-header-secret" } }
        } },
        "hooks": { "stop": [
            { "command": "first", "env": { "A": "hook-secret-a" } },
            { "command": "second", "env": { "B": "hook-secret-b" } }
        ] }
    }))
}
