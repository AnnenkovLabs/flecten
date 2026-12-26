//! The runtime side of chats led across computers; the daemons carry these commands.

use std::time::Duration;

use fl_base::{Abort, BoxFuture, Error, Result};
use fl_exec::sandbox::SANDBOX_WAIT;
use fl_ports::{CommandInput, CommandTable, Reply, reply};
use fl_proto_services::Issue;
use fl_proto_services::chats::{Code, LedChatNews, LedCommand};
use fl_proto_services::led::makes_sandbox;
use fl_proto_services::moves::move_id;
use serde::Deserialize;
use serde_json::{Value, json};

use super::service::ChatService;

/// Shorter than every hop above it, so the runtime answers first.
const COMMAND: Duration = Duration::from_secs(10 * 60);

/// A session id or the id of news.
fn id(text: &str, key: &str) -> Result<(), Issue> {
    fl_proto::check::len(text, 1, 200, "", key)
}

fn signal(command: &Value) -> Abort {
    Abort::timeout(if makes_sandbox(command) {
        SANDBOX_WAIT
    } else {
        COMMAND
    })
}

async fn led(chats: ChatService, command: Value) -> Result<Reply> {
    let signal = signal(&command);
    let result = chats.led(LedCommand::parse(command)?, signal).await?;
    reply(json!({ "result": result }))
}

async fn news(chats: ChatService, command: Value) -> Result<Reply> {
    #[derive(Deserialize)]
    struct News {
        leader: String,
    }
    let News { leader } = fl_base::json::read(command)?;
    id(&leader, "leader")?;
    reply(json!({ "news": chats.news(&leader).await? }))
}

async fn heard(chats: ChatService, command: Value) -> Result<Reply> {
    #[derive(Deserialize)]
    struct Heard {
        leader: String,
        chats: Vec<LedChatNews>,
    }
    let Heard {
        leader,
        chats: heard,
    } = fl_base::json::read(command)?;
    id(&leader, "leader")?;
    heard.iter().try_for_each(|news| id(&news.chat, "chat"))?;
    chats.heard(&leader, heard).await?;
    reply(json!({}))
}

async fn wake(chats: ChatService, command: Value) -> Result<Reply> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Wake {
        session_id: String,
        prompt: String,
        id: String,
    }
    let wake: Wake = fl_base::json::read(command)?;
    id(&wake.session_id, "sessionId")?;
    fl_proto::check::len(&wake.prompt, 1, usize::MAX, "", "prompt")?;
    id(&wake.id, "id")?;
    let accepted = chats.wake(&wake.session_id, wake.prompt, wake.id).await?;
    reply(json!({ "accepted": accepted }))
}

async fn land(chats: ChatService, command: Value) -> Result<Reply> {
    #[derive(Deserialize)]
    struct Land {
        code: Value,
        chat: String,
        title: String,
    }
    let signal = signal(&command);
    let land: Land = fl_base::json::read(command)?;
    id(&land.chat, "chat")?;
    fl_proto::check::len(&land.title, 0, 200, "", "title")?;
    let landed = chats
        .land(Code::parse(land.code)?, &land.chat, land.title, signal)
        .await?;
    reply(json!({ "folder": landed.folder, "branch": landed.branch }))
}

async fn pack(chats: ChatService, command: Value) -> Result<Reply> {
    #[derive(Deserialize)]
    struct Pack {
        id: String,
        chat: String,
        leader: String,
    }
    let signal = signal(&command);
    let pack: Pack = fl_base::json::read(command)?;
    move_id(&pack.id, "", "id")?;
    id(&pack.chat, "chat")?;
    id(&pack.leader, "leader")?;
    let packed = chats
        .pack(&pack.leader, &pack.chat, pack.id, signal)
        .await?;
    reply(json!({ "packed": packed }))
}

/// Commands over the led chats of a runtime; without them every command says so.
pub fn chat_commands(chats: Option<ChatService>) -> CommandTable {
    type Answer = fn(ChatService, Value) -> BoxFuture<'static, Result<Reply>>;
    let answers: [(&'static str, Answer); 6] = [
        ("chats.led", |chats, command| Box::pin(led(chats, command))),
        ("chats.led.heard", |chats, command| {
            Box::pin(heard(chats, command))
        }),
        ("chats.led.news", |chats, command| {
            Box::pin(news(chats, command))
        }),
        ("chats.wake", |chats, command| {
            Box::pin(wake(chats, command))
        }),
        ("code.land", |chats, command| Box::pin(land(chats, command))),
        ("code.pack", |chats, command| Box::pin(pack(chats, command))),
    ];
    let mut table = CommandTable::new();
    for (name, answer) in answers {
        let chats = chats.clone();
        let handler = move |input: CommandInput| -> BoxFuture<'static, Result<Reply>> {
            match &chats {
                Some(chats) => answer(chats.clone(), input.into_value()),
                None => Box::pin(async {
                    Err(Error::internal("Chats are unavailable in this folder."))
                }),
            }
        };
        table.on(name, std::sync::Arc::new(handler));
    }
    table
}
