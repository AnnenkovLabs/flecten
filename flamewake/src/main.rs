mod action;
mod agent;
mod body;
mod ears;
mod eyes;
mod hands;
mod head;
mod pen;
mod room;
mod settings;
mod setup;
mod study;
mod tape;
mod words;

use agent::Event;
use compio::runtime::{Runtime, spawn};
use futures_channel::mpsc::{UnboundedSender, unbounded};
use futures_util::StreamExt;
use head::Head;
use pen::Status;
use room::{Ask, Room, Tell};
use serde_json::json;
use settings::Settings;
use std::rc::Rc;
use words::{Word, say};

fn main() {
    let settings = Settings::load();
    let _ = rustls_graviola::default_provider().install_default();
    room::run(settings.lang, move |room, mut asks| {
        Runtime::new().unwrap().block_on(async {
            let (tx, rx) = unbounded();
            let page = tx.clone();
            spawn(async move {
                while let Some(ask) = asks.next().await { let _ = page.unbounded_send(Event::Ask(ask)); }
            }).detach();
            let quit = tx.clone();
            spawn(async move {
                let _ = compio::signal::ctrl_c().await;
                let _ = quit.unbounded_send(Event::Ask(Ask::Quit));
            }).detach();
            #[cfg(unix)]
            {
                let quit = tx.clone();
                spawn(async move {
                    let _ = compio::signal::unix::signal(15).await;
                    let _ = quit.unbounded_send(Event::Ask(Ask::Quit));
                }).detach();
            }
            agent::run(settings, room, tx, rx).await;
        });
    })
}

fn hello(room: &Room, s: &Settings) {
    let settings = json!({"key":!s.key.is_empty(),"model":s.model,"lang":s.lang,"usd_per_hour":s.usd_per_hour,
        "private":s.private,"terms":s.terms,"talk_key":s.talk_key,"mic":s.mic,"calm":s.calm,
        "met":s.met});
    let needs = ["key", "ears"].into_iter().chain(body::needs().into_iter().map(|(id, _)| id)).collect();
    room.tell(Tell::Hello { system: std::env::consts::OS, version: env!("CARGO_PKG_VERSION"),
        settings, mics: body::Mic::list(), needs });
}

fn check(what: String, fix: bool, lang: pen::Lang, head: Option<Rc<Head>>, room: Room, tx: UnboundedSender<Event>) {
    let needs = body::needs();
    if what == "all" || what == "key" {
        let out = tx.clone();
        let asked = head.as_ref().map(|h| h.session().to_owned());
        spawn(async move {
            let result = match head {
                Some(h) => h.check().await.map_err(|e| if let Some(word) = e.refused {
                    say(lang, word).into()
                } else { format!("{} ({e})", say(lang, Word::Offline)) }),
                None => Err(say(lang, Word::NoKey).into()),
            };
            let _ = out.unbounded_send(Event::Checked("key".into(), result, fix, asked));
        }).detach();
    }
    for (id, ready) in needs.into_iter().chain([("ears", setup::models_ready())]) {
        if what != "all" && what != id { continue }
        if fix && !ready {
            // A second press while the models come changes nothing.
            let download = if id == "ears" { match setup::Download::claim() { Some(d) => Some(d), None => continue } } else { None };
            let (room, tx) = (room.clone(), tx.clone());
            std::thread::spawn(move || {
                let result = if let Some(download) = download {
                    download.run(|progress| room.tell(Tell::Check {
                        what: id.into(), ok: false, text: say(lang, Word::Downloading).into(), progress }))
                        .map_err(|e| e.unwrap_or_else(|| say(lang, Word::Stopped).into()))
                } else { body::fix(id) };
                let _ = tx.unbounded_send(Event::Checked(id.into(), result, true, None));
            });
        } else {
            let result = if ready { Ok(()) } else { Err(String::new()) };
            let _ = tx.unbounded_send(Event::Checked(id.into(), result, fix, None));
        }
    }
}

fn tell_state(room: &Room, status: &Status) {
    let state = match status {
        Status::Needs(_) => "needs", Status::Working => "working", Status::Thinking => "thinking",
        Status::Listening => "listening", Status::Waiting => "waiting", Status::Off => "off",
    };
    room.tell(Tell::State { state, text:if let Status::Needs(s) = status { s.clone() } else { String::new() } });
}
