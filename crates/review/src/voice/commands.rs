//! The `voice.*` commands.

use std::sync::Arc;

use fl_base::{BoxFuture, Error, Result};
use fl_ports::{CommandInput, CommandTable, Reply, reply};
use serde_json::{Value, json};

use super::VoiceService;

async fn answer(service: VoiceService, input: CommandInput) -> Result<Value> {
    Ok(match input.kind() {
        "voice.status" => {
            let (voice, speech) = tokio::join!(service.status(), service.speech_status());
            json!({ "voice": voice?, "speech": speech })
        }
        "voice.speak" => json!({ "speech": service.speak(input.to_value()).await? }),
        "voice.speech.prepare" => {
            json!({ "speechSetup": service.prepare_speech(input.to_value()).await? })
        }
        "voice.warm" => {
            service.warm();
            json!({})
        }
        "voice.check" => json!({ "voiceSetup": service.setup(input.to_value(), false).await? }),
        "voice.prepare" => json!({ "voiceSetup": service.setup(input.to_value(), true).await? }),
        "voice.transcribe" => json!({ "text": service.transcribe(input.to_value()).await? }),
        "voice.cancel" => {
            service.cancel(input.required("id")?);
            json!({})
        }
        other => return Err(Error::invalid(format!("unknown command: {other}"))),
    })
}

/// The handlers of every `voice.*` command.
pub fn commands(service: VoiceService) -> CommandTable {
    let mut table = CommandTable::new();
    let names = [
        "voice.status",
        "voice.check",
        "voice.prepare",
        "voice.transcribe",
        "voice.cancel",
        "voice.speak",
        "voice.speech.prepare",
        "voice.warm",
    ];
    for name in names {
        let service = service.clone();
        let handler = move |input: CommandInput| -> BoxFuture<'static, Result<Reply>> {
            let service = service.clone();
            Box::pin(async move { reply(answer(service, input).await?) })
        };
        table.on(name, Arc::new(handler));
    }
    table
}
