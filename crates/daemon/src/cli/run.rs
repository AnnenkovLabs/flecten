//! One run of an agent in a folder, printed as the flags ask.

use std::sync::{Arc, Mutex, PoisonError};

use fl_app::{AppOptions, AppService};
use fl_base::{Error, Result, hash, time};
use fl_events::command::RunCommand;
use fl_events::{Command, RoutedCommand, RunResult};
use fl_ports::{CommandReply, StampedEvent};
use fl_proto::model_choice::ModelChoice;
use fl_store::project_lock::{LOCK_WAIT, lock_project};

use super::args::{Format, Mode, Options};
use super::atif::{Collected, Trajectory, trajectory};
use super::{acp, out};

const PLAN: &str = "Design a complete implementation plan before making any edits. Do not modify \
files or run mutating commands in this pass.\n\n";

/// The sidecar of `cwd` on the same standard streams.
pub(super) fn rpc(options: &Options) -> Result<u8> {
    let program = fl_daemon_core::runtime_command()?.remove(0);
    let mut command = std::process::Command::new(program);
    command
        .current_dir(&options.cwd)
        .env("FLECTEN_CWD", &options.cwd);
    if let Some(state) = &options.state_dir {
        command.env("FLECTEN_STATE_DIR", state);
    }
    let status = command.status()?;
    let code = status.code().and_then(|code| u8::try_from(code).ok());
    Ok(code.unwrap_or(1))
}

pub(super) async fn run(options: &Options) -> Result<u8> {
    // Held until the service is gone.
    let _lock = lock_project(&options.cwd, LOCK_WAIT).await?;
    let app = AppService::open(AppOptions::new(options.cwd.clone())).await?;
    let outcome = match options.mode {
        Mode::Acp => acp::bridge(&app, &options.cwd).await.map(|()| 0),
        _ => prompt(&app, options).await,
    };
    app.dispose().await?;
    outcome
}

async fn prompt(app: &Arc<AppService>, options: &Options) -> Result<u8> {
    let text = options.prompt.clone().unwrap_or_default();
    let text = match options.plan {
        true => format!("{PLAN}{text}"),
        false => text,
    };
    let session = options
        .session_id
        .clone()
        .unwrap_or_else(|| format!("s_{}", hash::uuid()));
    let info = app.info(Some(&session))?;
    let provider = options.provider.clone().unwrap_or(info.provider.clone());
    let model = options.model.clone().unwrap_or(info.model.clone());
    if provider != info.provider || model != info.model {
        let choice = ModelChoice {
            provider: provider.clone(),
            model: model.clone(),
            reasoning: None,
            variant: None,
        };
        app.set_model(choice, Some(session.clone())).await?;
    }

    let collected: Arc<Mutex<Vec<Collected>>> = Arc::default();
    let streamed = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let subscription = {
        let (collected, streamed) = (Arc::clone(&collected), Arc::clone(&streamed));
        let (session, format) = (session.clone(), options.output_format);
        app.sessions()
            .subscribe_stamped(Arc::new(move |event: &StampedEvent| {
                let id = &event.event.session_id;
                if !id.is_empty() && *id != session {
                    return;
                }
                let Ok(event) = serde_json::to_value(event) else {
                    return;
                };
                match format {
                    Format::Atif => collected
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .push(Collected {
                            event,
                            ts: time::now_iso(),
                        }),
                    Format::StreamJson => out(&format!("{}\n", fl_base::json::stringify(&event))),
                    Format::Text if event["type"] == "message.delta" => {
                        streamed.store(true, std::sync::atomic::Ordering::SeqCst);
                        out(event["text"].as_str().unwrap_or_default());
                    }
                    _ => {}
                }
            }))
    };
    let command = Command::Run(Box::new(RunCommand {
        prompt: text.clone(),
        reasoning: options.reasoning,
        difficulty: options.difficulty,
        session_id: Some(session.clone()),
        ..RunCommand::default()
    }));
    let reply = app
        .sessions()
        .send(RoutedCommand {
            session_id: Some(session.clone()),
            command,
        })
        .await;
    drop(subscription);
    let CommandReply::Run(result) = reply? else {
        return Err(Error::internal("the run gave no result"));
    };
    let result: RunResult = *result;
    let raw = serde_json::to_value(&result)?;
    match options.output_format {
        Format::Atif => {
            let events = collected.lock().unwrap_or_else(PoisonError::into_inner);
            let atif = trajectory(Trajectory {
                session_id: &session,
                provider: &provider,
                model: &model,
                prompt: &text,
                events: &events,
                result: &raw,
            });
            out(&format!("{}\n", fl_base::json::stringify_pretty(&atif)));
        }
        Format::Json => out(&format!("{}\n", fl_base::json::stringify_pretty(&raw))),
        Format::Text => {
            let summary = raw["summary"].as_str().unwrap_or_default();
            if !streamed.load(std::sync::atomic::Ordering::SeqCst) {
                out(summary);
            }
            out("\n");
        }
        Format::StreamJson => {}
    }
    let done = matches!(raw["stopReason"].as_str(), Some("done" | "end"));
    Ok(u8::from(!done))
}
