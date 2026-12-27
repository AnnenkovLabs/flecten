//! The key of a provider: from the environment, a command or the settings.

use std::collections::HashMap;
use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use fl_base::error::codes;
use fl_base::time::now_ms;
use fl_base::{Abort, BoxFuture, Error, Result};
use fl_config::{ProviderAuth, ProviderConfig};
use fl_provider_wire::{HttpRequest, HttpResponse, ProviderFetch, clear_provider_rate_limits};

struct Token {
    value: String,
    expires_at: i64,
    signature: String,
}

static TOKENS: LazyLock<Mutex<HashMap<String, Token>>> = LazyLock::new(Mutex::default);

fn tokens() -> std::sync::MutexGuard<'static, HashMap<String, Token>> {
    TOKENS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Forgets the command token and the reported limits of a provider.
pub fn invalidate_provider_authorization(name: &str) {
    tokens().remove(name);
    clear_provider_rate_limits(name);
}

/// Drops the token of an auth command once the server refuses it, so the next request runs the
/// command again instead of waiting for the refresh interval.
pub(super) struct Reauthorize {
    pub base: Arc<dyn ProviderFetch>,
    pub name: String,
}

impl ProviderFetch for Reauthorize {
    fn send(
        &self,
        request: HttpRequest,
        signal: &Abort,
    ) -> BoxFuture<'static, Result<HttpResponse>> {
        let answer = self.base.send(request, signal);
        let name = self.name.clone();
        Box::pin(async move {
            let response = answer.await?;
            if response.status == 401 {
                tokens().remove(&name);
            }
            Ok(response)
        })
    }
}

/// Output of the command, waited for at most `limit`.
fn run(auth: &ProviderAuth) -> std::io::Result<(bool, String, String)> {
    #[cfg(windows)]
    let program = fl_base::env::which(&auth.command)
        .filter(|_| !auth.command.contains(['/', '\\']))
        .unwrap_or_else(|| (&auth.command).into());
    #[cfg(not(windows))]
    let program = &auth.command;
    let mut command = Command::new(program);
    command
        .args(&auth.args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000);
    let mut child = command.spawn()?;
    let drain = |pipe: Option<Box<dyn Read + Send>>| {
        let (send, receive) = mpsc::channel();
        thread::spawn(move || {
            let mut bytes = Vec::new();
            if let Some(mut pipe) = pipe {
                // What arrived before a failure is still worth showing.
                let _ = pipe.read_to_end(&mut bytes);
            }
            let _ = send.send(fl_base::strings::lossy(bytes));
        });
        receive
    };
    let stdout = drain(child.stdout.take().map(|p| Box::new(p) as _));
    let stderr = drain(child.stderr.take().map(|p| Box::new(p) as _));
    let deadline = Instant::now() + Duration::from_millis(auth.timeout_ms);
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break Some(status);
        }
        if Instant::now() >= deadline {
            child.kill()?;
            child.wait()?;
            break None;
        }
        thread::sleep(Duration::from_millis(5));
    };
    // A grandchild can keep a pipe open after the command ended.
    let text = |pipe: mpsc::Receiver<String>| {
        pipe.recv_timeout(Duration::from_secs(1))
            .unwrap_or_default()
    };
    let ok = status.is_some_and(|status| status.success());
    Ok((ok, text(stdout), text(stderr)))
}

fn command_key(name: &str, definition: &ProviderConfig) -> Result<Option<String>> {
    let Some(auth) = &definition.auth else {
        return Ok(None);
    };
    let signature = serde_json::to_string(&(name, auth))?;
    if let Some(cached) = tokens().get(name)
        && cached.signature == signature
        && cached.expires_at > now_ms()
    {
        return Ok(Some(cached.value.clone()));
    }
    let failed = |detail: String| {
        Error::new(
            codes::PROVIDER_FAILED,
            format!("provider \"{name}\" auth command {detail}"),
        )
    };
    let (ok, stdout, stderr) = run(auth).map_err(|error| failed(format!("failed: {error}")))?;
    if !ok {
        let error = fl_base::strings::trim(&stderr);
        return Err(failed(if error.is_empty() {
            "failed".to_owned()
        } else {
            format!("failed: {error}")
        }));
    }
    let value = fl_base::strings::trim(&stdout).to_owned();
    if value.is_empty() {
        return Err(failed("returned no token".to_owned()));
    }
    let lifetime = i64::try_from(auth.refresh_interval_ms).unwrap_or(i64::MAX);
    let token = Token {
        value: value.clone(),
        expires_at: now_ms().saturating_add(lifetime),
        signature,
    };
    tokens().insert(name.to_owned(), token);
    Ok(Some(value))
}

/// The key requests of this provider carry. Blocks while an auth command runs. A provider with a
/// sign-in has none: its token comes from the account pool, per request.
pub fn resolve_api_key(name: &str, definition: &ProviderConfig) -> Result<Option<String>> {
    if definition.sign_in.is_some() {
        return Ok(None);
    }
    let variable = definition.api_key_env.as_deref().filter(|v| !v.is_empty());
    if let Some(value) = variable.and_then(fl_base::env::text) {
        return Ok(Some(value));
    }
    if let Some(value) = command_key(name, definition)? {
        return Ok(Some(value));
    }
    if let Some(value) = definition.api_key.as_ref().filter(|k| !k.is_empty()) {
        return Ok(Some(value.clone()));
    }
    match variable {
        Some(variable) => Err(Error::missing_key(name, variable)),
        None => Ok(None),
    }
}
