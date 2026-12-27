//! The loop: when to think, what the model sees, versions, watchers.

use crate::{action::{Part, ShowKind, Wait, WaitFor}, body::{self, Body, BodyEvent, Look, Rect, Refused, Window},
    ears::{Ears, Heard}, eyes::{Novelty, Pic}, hands::{Done, Hands}, head::{self, Head, Out}, pen::{Pen, Status},
    room::{Ask, Room, Tell}, settings::{Settings, data}, setup, study::{self, News}, tape::{Call, Tape}, words::{Word, say}};
use base64::prelude::*;
use compio::{runtime::{spawn, JoinHandle}, time::sleep};
use futures_channel::mpsc::{unbounded, UnboundedSender, UnboundedReceiver};
use futures_util::{StreamExt, future::{select, Either}};
use serde_json::json;
use std::{cell::OnceCell, collections::{HashMap, VecDeque}, rc::Rc, time::{Duration, Instant}};
use time::OffsetDateTime;

type Tx = UnboundedSender<Event>;
type Task = JoinHandle<()>;
type Watch = (Wait, Instant, Task);
type View = (Look, Option<[i32; 4]>);

pub enum Event {
    Line(String, String, String), Erase(String, Instant), Ask(Ask), Body(BodyEvent), Heard(Heard), Done(Done),
    Picture(u64, Option<(Pic, Vec<Window>, View)>), Ahead(Pic), Piece(u64, Out), End(u64, Result<(), head::Error>),
    Watched(Instant, Result<String, head::Error>),
    /// What was checked, the result, whether it was a fix, and for the key the session of the head that was asked.
    Checked(String, Result<(), String>, bool, Option<String>),
    Next(u64), Home(u64),
    Blind, Study(News), Studied(Result<(), Result<Word, String>>),
}

struct Desk { body: Rc<Body>, pen: Pen, hands: Hands, shortcuts: String }
struct Agent {
    room: Room, tx: Tx, settings: Settings, tape: Tape, done: UnboundedSender<Done>,
    projects: Vec<String>, lines: Vec<String>, home: bool,
    /// Notes, projects and lines as the running task first saw them: a change there makes the whole past be read again uncached.
    about: OnceCell<String>,
    desk: Option<Desk>, ears: Option<Ears>, head: Option<Rc<Head>>, needs: String,
    /// The key before the one that is being checked.
    old_key: Option<String>,
}

impl Agent {
    fn say(&self, word: Word) -> String { say(self.settings.lang, word).into() }

    async fn complete(&mut self) {
        let s = &self.settings;
        if self.head.is_none() && (s.model.is_some() || !s.key.is_empty()) {
            let head = Rc::new(Head::new(s.key.clone(), s.model.clone(), self.room.clone()));
            self.head = Some(head.clone());
            spawn(async move { head.warm().await }).detach();
        }
        // Without a model there is nothing to do on the desktop, and only the page can ask for one.
        // A settings file that cannot be read may name programs to hide: no pictures until it can.
        if self.desk.is_none() && self.head.is_some() && s.unread.is_none() && body::needs().iter().all(|(_, ok)| *ok) {
            let (send, mut recv) = unbounded();
            match Body::start(send).await.and_then(|b| b.glass().map(|g| (Rc::new(b), g))) {
                Ok((body, glass)) => {
                    let tx = self.tx.clone();
                    spawn(async move { while let Some(b) = recv.next().await { let _ = tx.unbounded_send(Event::Body(b)); } }).detach();
                    let tx = self.tx.clone();
                    let pen = Pen::new(glass, s.lang, s.calm, move || { let _ = tx.unbounded_send(Event::Blind); });
                    let hands = Hands::start(body.clone(), pen.clone(), self.room.clone(), self.done.clone());
                    hands.home(self.home);
                    self.desk = Some(Desk { shortcuts: body.shortcuts().await, body, pen, hands });
                }
                Err(e) => self.needs = e,
            }
        }
        if let Some(d) = &self.desk { d.hands.sees(self.head.clone(), s.private.clone(), s.lang) }
        if self.desk.is_none() && self.head.is_some() && self.needs.is_empty() { self.needs = self.say(Word::NoHands) }
        if let Some(d) = &self.desk { d.body.talk_key(&s.talk_key); d.pen.calm(s.calm); d.pen.lang(s.lang) }
        let lang = json!(s.lang);
        if self.ears.is_none() && setup::can_listen() {
            let (send, mut recv) = unbounded();
            match Ears::start(&data().join("models"), lang.as_str().unwrap(), send) {
                Ok(ears) => {
                    let tx = self.tx.clone();
                    spawn(async move { while let Some(h) = recv.next().await { let _ = tx.unbounded_send(Event::Heard(h)); } }).detach();
                    self.ears = Some(ears);
                }
                Err(e) => self.needs = e,
            }
        }
        if let Some(e) = &self.ears { e.set_mic(s.mic.clone()); e.set_lang(lang.as_str().unwrap()) }
        self.expect();
    }

    /// The recognizer knows the user's terms and how their projects and lines are called.
    fn expect(&self) {
        if let Some(e) = &self.ears { e.set_terms([&self.settings.terms[..], &self.projects, &self.lines].concat()) }
    }

    /// In the order of time, the newest last: what happened, the screen, the words just said at this screen (`heard`).
    /// Without new words the screen is the newest. `picture` is a data URL.
    fn messages(&self, picture: Option<&str>, now: &str, heard: bool) -> String {
        let names = |list: &[String]| if list.is_empty() { "none".into() } else { list.join(", ") };
        let about = self.about.get_or_init(|| format!("## Your notes\n{}\n## Flecten now\nProjects: {}.\nLines: {}.",
            self.tape.memory(), names(&self.projects), names(&self.lines)));
        let prompt = format!("{}\n{about}\n## Desktop shortcuts\n{}\n## Words the user often says\n{}",
            include_str!("../prompts/head.md"), self.desk.as_ref().unwrap().shortcuts, self.settings.terms.join(", "));
        let (past, words) = (self.tape.so_far(), |t: String| json!({"type":"text","text":t}));
        let content = match picture.map(|url| json!({"type":"image_url","image_url":{"url":url}})) {
            None => vec![words(format!("{past}{now}"))],
            Some(p) if heard => vec![words(format!("{past}The screen right now, after everything above:")), p, words(now.into())],
            Some(p) => vec![words(format!("{past}{now}\nThe screen right now, after everything above. Do the next step of the task:")), p],
        };
        format!("{},{}", json!({"role":"system","content":prompt}), json!({"role":"user","content":content}))
    }
}

struct Turn {
    version: u64, said: u64, words: Option<(&'static str, String, u64)>, pic: Option<Rc<Pic>>, focus: Option<Rect>,
    text: String, calls: Vec<Call>, task: Option<Task>, again: bool, hand: bool,
    from: Option<String>,
}

/// The line that sorts the user's words (aside, dictation, task, answer, done, or nothing) and what follows it.
pub fn sorted(text: &str) -> (&str, &str) {
    let edge = |c: char| matches!(c, '`' | '*' | ':') || c.is_whitespace();
    let text = text.trim_start_matches(edge).trim_end();
    for sort in ["aside", "dictation", "task", "answer", "done"] {
        if text.get(..sort.len()).is_some_and(|word| word.eq_ignore_ascii_case(sort)) {
            let rest = &text[sort.len()..];
            // `done` says that there is nothing to say: with words after it, it is a reply to the user.
            let silent = sort != "done" || rest.trim_matches(|c| c == '.' || edge(c)).is_empty();
            if silent && (rest.is_empty() || rest.starts_with([':', '`', '*', '.'])) {
                return (sort, rest.trim_start_matches(edge))
            }
        }
    }
    ("", text)
}

impl Turn {
    fn words(&mut self, a: &mut Agent) {
        if let Some((mut kind, text, at)) = self.words.take() {
            if kind == "task" && sorted(&self.text).0 == "dictation" { kind = "dictation" }
            a.tape.words(self.said, at, kind, &text, self.from.as_deref(), &a.room);
        }
    }
    fn done(&mut self, d: Done) {
        if let Some(c) = self.calls.iter_mut().find(|c| c.call == d.call) {
            c.args = d.args;
            if c.result.is_empty() { (c.result, c.state) = (d.result, d.state) }
        }
    }
    fn save(mut self, a: &mut Agent) {
        self.calls.retain(|c| !c.args.is_empty());
        self.words(a);
        if !self.text.is_empty() || !self.calls.is_empty() {
            a.tape.turn(self.version, self.said, &self.text, &self.calls);
        }
    }
    fn describe(&self, pic: &Pic, windows: &[Window], view: View, d: &Desk, watchers: &[Watch], a: &Agent) -> String {
        let mut text = String::new();
        if let Some((kind, words, _)) = &self.words {
            text.push_str(&crate::tape::said_line(kind, words, self.from.as_deref()));
            text.push('\n');
        }
        let known = a.tape.recall(self.words.as_ref().map_or("", |w| &w.1));
        if !known.is_empty() { text.push_str(&format!("Your notes about this:\n{}\n", known.join("\n"))) }
        let mut target = pic.window.map_or("the whole screen".into(), |id| format!("window {id}"));
        if let Some(area) = view.1 { target = format!("area {area:?} of {target}") }
        if windows.iter().any(|w| pic.window == Some(w.id) && !w.visible) { target.push_str(", which the user does not see") }
        let mut user = "no window".to_string();
        let mut agent = user.clone();
        let list = windows.iter().map(|w| {
            if w.user { user = format!("window {}", w.id) }
            if w.agent { agent = format!("window {}", w.id) }
            let flags = match (w.mine, w.visible) { (true,true) => " (yours)", (false,true) => "",
                (true,false) => " (yours, not on the screen, the user does not see it)", _ => " (not on the screen, the user does not see it)" };
            format!("{} {} {}{flags}", w.id, w.app, json!(w.title))
        }).collect::<Vec<_>>().join(", ");
        let (x,y) = d.hands.pointer();
        let (x,y) = pic.to_picture(x,y);
        if a.home { user = "the Flamewake page in Flecten, where they talk to you".into() }
        text.push_str(&format!("The picture shows {target}.\nWindows: {list}.\nThe keyboard of the user is in {user}.\nYour keyboard is in {agent}. Your pointer is at [{x}, {y}].\n"));
        for (w, start, _) in watchers {
            let target = w.window.map_or("screen".into(), |id| format!("window {id}"));
            let what = match w.what { WaitFor::Still => format!("{target} to be still"), WaitFor::Change => format!("{target} to change"),
                WaitFor::Thought => w.question.clone(), _ => format!("{} s", w.seconds.unwrap_or(600)) };
            text.push_str(&format!("Waiting for: {what} ({} s so far).\n", start.elapsed().as_secs()));
        }
        let now = OffsetDateTime::now_local().unwrap_or_else(|_| OffsetDateTime::now_utc());
        format!("{text}Time: {:02}:{:02}.", now.hour(), now.minute())
    }
}

/// Windows lists nameless windows only so that they can be hidden.
pub fn listed(w: &Window) -> bool { !cfg!(windows) || !w.title.is_empty() }

pub async fn picture(body: Rc<Body>, mut view: View, private: Vec<String>, cross: Option<(f64, f64)>) -> Option<(Pic, Vec<Window>, View)> {
    let mut frame = body.look(view.0).await;
    if matches!(frame, Err(Refused::Gone)) && view.0 != Look::Screen {
        view = (Look::Screen, None);
        frame = body.look(view.0).await;
    }
    let frame = frame.ok()?;
    // Without the list nothing could be hidden: then there is no picture at all.
    let mut windows = body.windows().await.ok()?;
    let seen: Vec<_> = windows.iter().filter(|w| listed(w)).cloned().collect();
    let private: Vec<_> = private.iter().map(|p| p.trim().to_lowercase()).filter(|p| !p.is_empty()).collect();
    // A window whose program is not known may be a hidden one.
    let hidden = |w: &Window| private.contains(&w.app.to_lowercase()) || w.app.is_empty() && !w.title.is_empty() && !private.is_empty();
    let masks: Vec<_> = windows.iter_mut().filter(|w| hidden(w))
        .map(|w| { w.title = "private".into(); if view.0 == Look::Window(w.id) { frame.area } else { w.rect } }).collect();
    windows.retain(listed);
    let mut pic = Pic::new(&frame, view.1, &masks, cross);
    pic.windows = seen;
    Some((pic, windows, view))
}

async fn watch(w: &Wait, start: Instant, body: Rc<Body>) -> String {
    let limit = Duration::from_secs(w.seconds.unwrap_or(600) as u64);
    if w.what == WaitFor::Time {
        sleep(limit).await;
        return format!("{} s have passed.", start.elapsed().as_secs())
    }
    let target = w.window.map_or("Screen".into(), |id| format!("Window {id}"));
    let (mut seen, mut changed) = (Novelty::new(), None);
    let reason = loop {
        if start.elapsed() >= limit { break if w.what == WaitFor::Still { "still timed out" } else { "change timed out" } }
        let before = Instant::now();
        let Ok(frame) = body.look(w.window.map_or(Look::Screen, Look::Window)).await else { break "is gone" };
        if seen.feed(&frame, w.area) {
            if w.what == WaitFor::Change && changed.is_some() { break "changed" }
            changed = Some(Instant::now());
        } else if w.what == WaitFor::Still && changed.unwrap().elapsed().as_secs() >= 3 { break "has been still for 3 s" }
        sleep(Duration::from_millis(500).saturating_sub(before.elapsed()).min(limit.saturating_sub(start.elapsed()))).await;
    };
    format!("{target} {reason}, after {} s.", start.elapsed().as_secs())
}

fn next_line(queue: &mut VecDeque<(String, String, String)>, running: bool, speaking: bool, waiting: bool) -> Option<Event> {
    if running || speaking || waiting { return None }
    queue.pop_front().map(|(id, from, text)| Event::Line(id, from, text))
}

pub async fn run(settings: Settings, room: Room, tx: Tx, mut rx: UnboundedReceiver<Event>) {
    let (done, mut results) = unbounded();
    let mut a = Agent { room: room.clone(), tx: tx.clone(), settings, done, tape: Tape::open(true),
        projects: vec![], lines: vec![], home: false, about: OnceCell::new(), desk: None, ears: None, head: None, needs: String::new(), old_key: None };
    let mut tasks = VecDeque::new();
    let mut active = None::<(String, String)>;
    let mut passed = HashMap::<String, String>::new();
    let mut news = false;
    a.complete().await;
    let (mut version, mut said) = (0u64, 0u64);
    let mut turn: Option<Turn> = None;
    let mut watchers: Vec<Watch> = vec![];
    let mut timers: HashMap<String, (Instant, Task)> = HashMap::new();
    let mut view = (Look::Screen, None); let (mut previous, mut same, mut failures) = (None, 0, 0);
    let (mut listening, mut locked) = (false, false);
    let (mut status, mut spent, mut awake) = (None, -1., false);
    let mut cooldown = Instant::now();
    // When the phrase that is being heard began. Only the overlay and the lines care: the work never waits for the user to finish.
    let mut phrase = None::<u64>;
    let mut studying = None::<Task>;
    // A task that was interrupted by something that is not one.
    let mut unfinished = false;
    // The next turn of the same task starts in a moment.
    let mut going = false;
    loop {
        let event = if let Ok(event) = rx.try_recv() { event }
            else if let Some(line) = next_line(&mut tasks,
                turn.is_some() || going || studying.is_some() || active.is_some() || a.desk.is_none() || a.head.is_none(),
                listening || phrase.is_some(), !watchers.is_empty()) { line }
            else { receive(&mut rx, &mut results).await };
        let mut line_from = None;
        let user_stop = matches!(event, Event::Ask(Ask::Stop | Ask::Clear) | Event::Body(BodyEvent::Stop | BodyEvent::Locked(true)));
        let (mut start, mut words, mut stop, mut failure) = (false, None, None, None);
        let ready = matches!(event, Event::Ask(Ask::Ready));
        let quit = matches!(event, Event::Ask(Ask::Quit) | Event::Body(BodyEvent::Lost));
        let clear = matches!(event, Event::Ask(Ask::Clear));
        let next = matches!(event, Event::Next(_));
        let desk = a.desk.as_ref();
        let h = a.head.clone();
        let now = OffsetDateTime::now_utc().unix_timestamp_nanos() as u64 / 1_000_000;
        match event {
            Event::Line(id, from, text) => {
                active = Some((id, "Done.".into()));
                line_from = Some(from);
                words = Some(("line", text, now));
                if locked { stop = Some("The screen is locked.") }
            }
            Event::Ask(Ask::Task { id, from, text }) => tasks.push_back((id, from, text)),
            Event::Ask(Ask::Drop { id }) => {
                if active.as_ref().is_some_and(|(task, _)| *task == id) { stop = Some("Taken back.") }
                else if let Some(i) = tasks.iter().position(|(task, ..)| *task == id) {
                    tasks.remove(i);
                    room.tell(Tell::Finished { task: id, ok: false, text: "Taken back.".into() });
                }
            }
            Event::Ask(Ask::Home { on }) => { a.home = on; if let Some(d) = desk { d.hands.home(on) } }
            Event::Ask(Ask::Flecten { lines, projects }) => { a.lines = lines; a.projects = projects; a.expect() }
            Event::Ask(Ask::CancelDownload) => setup::cancel_download(),
            Event::Ask(ask @ (Ask::Thought { .. } | Ask::ThoughtEnd { .. })) => {
                if let Some(head) = &a.head { head.thought(ask) }
            }
            Event::Ask(Ask::Passed { id, ok, text }) => if let Some(to) = passed.remove(&id) {
                if ok { a.tape.event(&format!("{} has it.", json!(to))) }
                else {
                    a.tape.event(&format!("Could not hand over to {}: {text}", json!(to)));
                    if turn.is_some() { news = true } else { start = !going }
                }
            },
            Event::Ask(Ask::Told { from, text }) => {
                a.tape.event(&format!("News from {}: {text}", json!(from)));
                if turn.is_some() { news = true } else { start = !going }
            }
            Event::Erase(id, at) => if timers.get(&id).is_some_and(|t| t.0 == at) {
                timers.remove(&id);
                if let Some(d) = desk { d.pen.erase(&id) }
            },
            Event::Ask(Ask::Ready) => {
                crate::hello(&room, &a.settings);
                a.tape.notes(&room);
                a.tape.replay(&room);
            }
            Event::Ask(Ask::Check { what }) => crate::check(what, false, a.settings.lang, h, room.clone(), tx.clone()),
            Event::Ask(Ask::Fix { what }) => crate::check(what, true, a.settings.lang, h, room.clone(), tx.clone()),
            // A late answer about a key or a model that was replaced says nothing about the one in use.
            Event::Checked(what, result, fix, asked) if what != "key" || asked.as_deref() == a.head.as_ref().map(|h| h.session()) => {
                if what == "key" {
                    a.needs = result.clone().err().unwrap_or_default();
                    // A key that does not work must not take away the one that did.
                    if let Some(old) = a.old_key.take() && result.is_err() {
                        a.settings.key = old;
                        let failed = a.head.take();
                        a.complete().await;
                        if let (Some(failed), Some(head)) = (failed, &a.head) { head.keep_spent(&failed) }
                    }
                }
                if fix && result.is_ok() { a.needs.clear(); a.complete().await; status = None }
                room.tell(Tell::Check { what, ok: result.is_ok(), text: result.err().unwrap_or_else(|| "Ready.".into()), progress: 1. });
            }
            Event::Ask(Ask::Study) => if let Some(head) = h {
                let known = a.tape.known();
                let (tx, lang) = (tx.clone(), json!(a.settings.lang).as_str().unwrap().to_owned());
                studying = Some(spawn(async move {
                    let out = tx.clone();
                    let r = study::run(head, &lang, &known, move |n| { let _ = out.unbounded_send(Event::Study(n)); }).await;
                    let _ = tx.unbounded_send(Event::Studied(r));
                }));
            } else { room.tell(Tell::Check { what: "study".into(), ok: false, text: a.say(Word::NoKey), progress: 1. }) },
            Event::Study(News::Doing(text)) => room.tell(Tell::Study { text }),
            Event::Study(News::Note(n)) => a.tape.note(n.replaces.as_deref().unwrap_or(""), &n.text, &n.when, &room),
            Event::Studied(result) => {
                studying = None;
                let text = match &result { Ok(()) => String::new(), Err(Ok(word)) => a.say(*word), Err(Err(e)) => format!("{} ({e})", a.say(Word::Offline)) };
                room.tell(Tell::Check { what: "study".into(), ok: result.is_ok(), text, progress: 1. });
            }
            Event::Ask(Ask::Note { old, new }) => {
                a.tape.note(&old, &new, &[], &room);
                // The running task still has the notes from before the change, so its past has to tell it.
                if a.about.get().is_some() {
                    a.tape.event(&match (&*old, &*new) {
                        ("", _) => format!("The user added a note for you: {}", json!(new)),
                        (_, "") => format!("The user removed your note: {}", json!(old)),
                        _ => format!("The user changed your note {} to {}", json!(old), json!(new)),
                    });
                }
            }
            Event::Ask(Ask::Set { name, value }) => {
                let key = a.settings.key.clone();
                let result = a.settings.set(&name, &value);
                if name == "key" && result.is_ok() && !a.settings.key.is_empty() && a.settings.key != key {
                    // Two changes in a row go back to the last one that was not refused.
                    a.old_key = a.old_key.take().or((!key.is_empty()).then_some(key));
                }
                if let Err(e) = result { a.needs = e } else {
                    if name == "usd_per_hour" { spent = -1. }
                    let old = if matches!(name.as_str(), "key" | "model") { a.head.take() } else { None };
                    if name == "key" { stop = Some("The key changed.") }
                    if name == "model" { stop = Some("The model changed.") }
                    a.needs.clear();
                    a.complete().await; status = None;
                    if let (Some(old), Some(head)) = (old, &a.head) { head.keep_spent(&old) }
                    if matches!(name.as_str(), "key" | "model") { crate::check("key".into(), false, a.settings.lang, a.head.clone(), room.clone(), tx.clone()) }
                }
                // Also after a refusal: the page already shows the new value.
                crate::hello(&room, &a.settings);
            }
            Event::Blind => a.needs = a.say(Word::Blind),
            Event::Body(BodyEvent::Locked(on)) => {
                locked = on;
                if on {
                    stop = Some("The screen is locked.");
                    listening = false;
                    if let Some(e) = &a.ears { let _ = e.listen(false); }
                }
            }
            Event::Body(BodyEvent::Lost) => {
                room.tell(Tell::State { state:"needs", text: a.say(Word::Lost) });
                room.show();
                stop = Some("The desktop was lost.");
            }
            Event::Ask(Ask::Quit) => stop = Some("Flamewake was turned off."),
            Event::Ask(Ask::Clear | Ask::Stop) | Event::Body(BodyEvent::Stop) => stop = Some("The user stopped it."),
            Event::Ask(Ask::Talk { on }) | Event::Body(BodyEvent::Talk(on)) => {
                // Nothing is heard behind a locked screen.
                let on = on && !locked;
                match a.ears.as_ref().ok_or_else(|| a.say(Word::NoEars)).and_then(|e| e.listen(on)) {
                    Ok(()) => {
                        listening = on;
                        if let Some(d) = desk {
                            if on && turn.is_none() && !going && spent < a.settings.usd_per_hour {
                                let (tx, body, private) = (tx.clone(), d.body.clone(), a.settings.private.clone());
                                spawn(async move {
                                    if let Some((pic, ..)) = picture(body, (Look::Screen, None), private, None).await { let _ = tx.unbounded_send(Event::Ahead(pic)); }
                                }).detach();
                            }
                        }
                    }
                    Err(e) => a.needs = e,
                }
            }
            Event::Heard(Heard::Failed(e)) => { a.needs = format!("{} ({e})", a.say(Word::NoMic)); listening = false; a.ears = None; stop = Some("The microphone failed.") }
            // The microphone is gone, the models stay: the next press of the talk key opens one again.
            Event::Heard(Heard::Lost(e)) => {
                if let Some(ears) = &a.ears { let _ = ears.listen(false); }
                listening = false;
                let text = format!("{} ({e})", a.say(Word::NoMic));
                if let Some(d) = desk { d.pen.brief("mic", &text) }
                room.tell(Tell::Answer { said, text });
            }
            // The microphone closes, and what was said until now is still recognized.
            Event::Heard(Heard::Behind) => {
                if let Some(ears) = &a.ears { let _ = ears.listen(false); }
                listening = false;
                if let Some(d) = desk { d.pen.brief("mic", &a.say(Word::Behind)) }
                room.tell(Tell::Behind);
            }
            Event::Heard(Heard::Silent) => {
                let text = a.say(Word::MicSilent);
                if let Some(d) = desk { d.pen.brief("mic", &text) }
                room.tell(Tell::Answer { said, text });
            }
            Event::Heard(Heard::Level(value)) => {
                if let Some(d) = desk { d.pen.level(value) }
                room.tell(Tell::Level { value });
            }
            Event::Heard(heard) => {
                let done = matches!(heard, Heard::Final(..));
                let (firm, loose, stamp) = match heard {
                    Heard::Final(text, stamp) => (text, String::new(), stamp), Heard::Partial { firm, loose, stamp } => (firm, loose, stamp), _ => unreachable!(),
                };
                // Said before a stop: shown as it was heard, but no work comes of it.
                let discard = a.ears.as_ref().is_some_and(|e| e.forgotten(stamp));
                let text = format!("{firm}{loose}");
                if let Some(d) = desk {
                    d.pen.heard(&firm, &loose, done);
                    if phrase.is_none() && !done && !discard {
                        let r = d.body.screen().0;
                        d.pen.lean(r.x + r.w / 2., r.y + r.h - 120.);
                    }
                }
                room.tell(Tell::Heard { firm, loose, done });
                if done {
                    if !discard && !text.is_empty() { words = Some(("task", text, phrase.unwrap_or(now))) }
                    phrase = None;
                } else if text.is_empty() { phrase = None } else if !discard { phrase.get_or_insert(now); }
            }
            Event::Ask(Ask::Say { text }) => words = Some(("typed", text, now)),
            Event::Watched(id, result) => if let Some(i) = watchers.iter().position(|w| w.1 == id) {
                let (w, _, _) = watchers.remove(i);
                if matches!(w.what, WaitFor::Still | WaitFor::Change) && let Some(id) = w.window { view = (Look::Window(id), None) }
                match result { Ok(text) => { a.tape.event(&text); start = true } Err(e) => failure = Some(e) }
            },
            Event::Home(v) if v == version && turn.is_none() => if let Some(d) = desk { d.pen.home() },
            Event::Next(v) if v == version => start = true,
            Event::Done(d) if d.version == version => if let Some(t) = &mut turn { t.done(d) },
            // The first words will come at this screen: the model reads everything in front of them now.
            Event::Ahead(pic) => if let Some(head) = h && desk.is_some() && turn.is_none() && !going && !locked {
                let url = format!("data:image/jpeg;base64,{}", BASE64_STANDARD.encode(&pic.jpeg));
                let messages = a.messages(Some(&url), "The user", true);
                spawn(async move { head.read_ahead(&messages).await }).detach();
            },
            Event::Picture(v, None) if v == version => { a.needs = a.say(Word::Dark); stop = Some("The picture was unavailable.") },
            Event::Picture(v, Some((pic, windows, actual))) if v == version => {
                let (d,t,head) = (desk.unwrap(), turn.as_mut().unwrap(), h.unwrap());
                view = actual;
                same = if previous.take() == Some(pic.hash) { same + 1 } else { 0 };
                if same == 4 { a.tape.event("The screen did not change after your last four actions.") }
                if same == 8 {
                    let text = a.say(Word::Stuck);
                    d.pen.show("status", ShowKind::Text, &[], &text);
                    room.tell(Tell::Answer { said, text });
                    stop = Some("The screen did not change.");
                } else {
                    news = false;
                    let text = t.describe(&pic, &windows, view, d, &watchers, &a);
                    let url = format!("data:image/jpeg;base64,{}", BASE64_STANDARD.encode(&pic.jpeg));
                    let messages = a.messages(Some(&url), &text, t.words.is_some());
                    if t.from.is_some() { t.words(&mut a) }
                    t.focus = windows.iter().find(|w| w.agent).map(|w| w.rect);
                    t.pic = Some(Rc::new(pic));
                    let tx = tx.clone();
                    t.task = Some(spawn(async move {
                        let r = head.think(&messages, &mut |p| { let _ = tx.unbounded_send(Event::Piece(v,p)); }).await;
                        let _ = tx.unbounded_send(Event::End(v,r));
                    }));
                }
            }
            Event::Piece(v, Out::Text(text)) if v == version => turn.as_mut().unwrap().text.push_str(&text),
            Event::Piece(v, Out::Again) if v == version => turn.as_mut().unwrap().text.clear(),
            Event::Piece(v, Out::Part(part)) if v == version && sorted(&turn.as_ref().unwrap().text).0 != "aside" => {
                let t = turn.as_mut().unwrap();
                t.words(&mut a);
                let (pic,d) = (t.pic.as_ref().unwrap(), a.desk.as_ref().unwrap());
                let (call, name, args, result) = match part {
                    Part::Open { call, dictate, .. } => {
                        if !t.hand {
                            let r = t.focus.unwrap_or(pic.area);
                            d.pen.lean(r.x + r.w / 2., r.y + r.h / 2.);
                        }
                        // The user sees what they dictate at their own cursor. Written anywhere else, the head has to look.
                        t.hand = true; t.again |= !dictate || a.home;
                        d.hands.push(v, part, pic.clone());
                        (call, if dictate { "dictate" } else { "hand" }, String::new(), String::new())
                    }
                    Part::Step(_) | Part::Close { .. } => {
                        d.hands.push(v, part, pic.clone());
                        continue
                    }
                    Part::Bash { call, .. } => (call, "bad", "{}".into(), "error: unknown tool".into()),
                    Part::Bad { call, why } => {
                        t.again = true;
                        if let Some(c) = t.calls.iter_mut().find(|c| c.call == call) {
                            (c.result, c.state) = (format!("error: {why}"), "failed");
                            d.hands.push(v, Part::Bad { call, why }, pic.clone());
                            continue
                        }
                        d.hands.push(v, Part::Bad { call, why: why.clone() }, pic.clone());
                        (call, "bad", "{}".into(), format!("error: {why}"))
                    }
                    Part::Show(s) => {
                        let points: Vec<_> = s.points.iter().map(|&(x,y)| pic.to_desktop(x,y)).collect();
                        timers.remove(&s.id);
                        if s.kind == ShowKind::Erase { d.pen.erase(&s.id) } else {
                            if !(a.home && s.kind == ShowKind::Text && points.is_empty()) { d.pen.show(&s.id, s.kind, &points, &s.text) }
                            if s.kind == ShowKind::Text && !s.text.is_empty() {
                                a.tape.answer(said, &s.text, &room);
                                if let Some((_, answer)) = &mut active { answer.clone_from(&s.text) }
                            }
                            if s.seconds > 0 {
                                let (tx,id,at) = (tx.clone(), s.id.clone(), Instant::now());
                                timers.insert(s.id.clone(), (at, spawn(async move {
                                    sleep(Duration::from_secs(s.seconds as u64)).await;
                                    let _ = tx.unbounded_send(Event::Erase(id, at));
                                })));
                            }
                        }
                        (s.call, "show", json!({"id":s.id,"kind":format!("{:?}",s.kind).to_lowercase(),"points":s.points,"text":s.text,"seconds":s.seconds}).to_string(), "shown".into())
                    }
                    Part::Pass(p) => {
                        let id = format!("{:032x}", rand::random::<u128>());
                        let args = json!({"to":p.to,"text":p.text}).to_string();
                        passed.insert(id.clone(), p.to.clone());
                        room.tell(Tell::Pass { id, to: p.to, text: p.text });
                        (p.call, "pass", args, "handed over, news will come".into())
                    }
                    Part::Note(n) => {
                        a.tape.note(n.replaces.as_deref().unwrap_or(""), &n.text, &n.when, &room);
                        (n.call, "note", json!({"text":n.text,"replaces":n.replaces,"when":n.when}).to_string(), "saved".into())
                    }
                    Part::Wait(w) => {
                        let args = json!({"for":format!("{:?}",w.what).to_lowercase(),"window":w.window,"area":w.area,"seconds":w.seconds,"question":w.question,"seen":w.seen}).to_string();
                        let call = w.call;
                        let result = if w.what == WaitFor::Look {
                            view = (w.window.map_or(Look::Screen, Look::Window), w.area);
                            t.again = true;
                            "the next picture shows it"
                        } else {
                            watchers.retain(|(old,_,_)| (old.what,old.window) != (w.what,w.window));
                            let (id,tx,body,wait) = (Instant::now(),tx.clone(),d.body.clone(),w.clone());
                            let prompt = (w.what == WaitFor::Thought).then(|| a.messages(None, &w.question, false));
                            watchers.push((w,id,spawn(async move {
                                let r = if let Some(p) = prompt {
                                    h.unwrap().ponder(&p).await.map(|answer| format!("Your thought about \"{}\": {answer}", wait.question))
                                } else { Ok(watch(&wait,id,body).await) };
                                let _ = tx.unbounded_send(Event::Watched(id,r));
                            })));
                            "waiting, you will get a picture when it is over"
                        };
                        (call, "wait", args, result.into())
                    }
                };
                t.calls.push(Call { call, name, args, result, state: "" });
            }
            Event::End(v, r) if v == version => {
                turn.as_mut().unwrap().task = None;
                if let Err(e) = r { failure = Some(e) } else { failures = 0 }
            }
            _ => {}
        }
        let hour = a.head.as_ref().map_or(0., |h| h.spent());
        let limit = a.settings.usd_per_hour;
        if ready || hour != spent { room.tell(Tell::Spent { hour, limit }); spent = hour }
        if stop.is_none() && hour >= limit && (turn.is_some() || going || active.is_some() || !watchers.is_empty()) { stop = Some("The spending limit was reached.") }
        let mut why = None;
        if let Some(e) = failure {
            failures += 1;
            let refused = e.refused;
            let e = if let Some(word) = refused { a.say(word) } else { format!("{} ({e})", a.say(Word::Offline)) };
            if failures >= 2 || refused.is_some() { a.needs = e.clone() }
            if let Some(d) = &a.desk { d.pen.show("error", ShowKind::Text, &[], &e) }
            why = Some(e.clone());
            room.tell(Tell::Answer { said, text:e });
            cooldown = Instant::now() + Duration::from_secs(5);
            stop = Some("The request failed.");
        }
        let interrupted = active.is_some() && words.is_some() && line_from.is_none();
        if interrupted { watchers.clear() }
        let desk = a.desk.as_ref();
        start = (start || words.is_some()) && !locked && stop.is_none() && hour < limit && desk.is_some() && a.head.is_some();
        if !start && let Some((kind, text, at)) = &words {
            a.tape.words(*at, *at, kind, text, line_from.as_deref(), &room);
        }
        if start || stop.is_some() {
            version += 1;
            going = false;
            if let Some(t) = &mut turn { t.task = None }
            if let Some(d) = desk {
                if next && start { d.hands.next(version) } else {
                    d.hands.version(version, stop.unwrap_or(if words.is_some() { "the user spoke" } else { "a wait ended" }));
                    d.hands.flush().await;
                    while let Ok(done) = results.try_recv() { if let Some(t) = &mut turn { t.done(done) } }
                    previous = None;
                }
            }
            if let Some(t) = turn.take() {
                // Words that nothing was done about yet are work too.
                unfinished |= t.again || t.words.is_some() && sorted(&t.text).0 != "aside";
                t.save(&mut a)
            }
            if stop.is_some() || interrupted {
                unfinished = false;
                news = false;
                if let Some((task, _)) = active.take() {
                    let reason = stop.unwrap_or("The user gave Flamewake something else to do.");
                    room.tell(Tell::Finished { task, ok: false, text: why.unwrap_or_else(|| reason.into()) });
                }
            }
            if quit {
                for (task, ..) in tasks {
                    room.tell(Tell::Finished { task, ok: false, text: "Flamewake was turned off.".into() });
                }
                a.tape.end();
                setup::cancel_download();
                // The drawing thread uses the graphics driver, which the end of the process unloads.
                if let Some(d) = &a.desk { d.pen.end() }
                return
            }
            if stop.is_some() {
                watchers.clear();
                if user_stop {
                    // The key is up: what is still being recognized was said before the stop.
                    if (!listening || phrase.is_some()) && let Some(e) = &a.ears { e.forget() }
                    phrase = None; timers.clear();
                    if let Some(d) = &a.desk { d.pen.snuff() }
                    if studying.take().is_some() { let _ = tx.unbounded_send(Event::Studied(Ok(()))); }
                    if clear { a.tape.end(); a.tape = Tape::open(false); view = (Look::Screen,None) }
                    else if !locked { a.tape.event("The user pressed stop. Do not continue until asked.") }
                }
            } else {
                let d = a.desk.as_ref().unwrap();
                if let Some((_,_,at)) = &words && said != *at { said = *at; view = (Look::Screen, None) }
                if words.is_some() && a.tape.refresh() { a.tape.notes(&room) }
                d.hands.said(said);
                if failures > 0 { a.needs.clear() }
                let (tx,body,private) = (tx.clone(),d.body.clone(),a.settings.private.clone());
                let task = spawn(async move {
                    if cooldown > Instant::now() { sleep(cooldown - Instant::now()).await }
                    let _ = tx.unbounded_send(Event::Picture(version, picture(body,view,private,None).await));
                });
                turn = Some(Turn { version, said, words, pic:None, focus:None, text:String::new(), calls:vec![],
                    task:Some(task), again:false, hand:false, from:line_from });
            }
        } else if turn.as_ref().is_some_and(|t| t.task.is_none() && t.calls.iter().all(|c| !c.args.is_empty())) {
            let mut t = turn.take().unwrap();
            if t.hand { previous = t.pic.as_ref().map(|p| p.hash) }
            let (sort, reply) = sorted(&t.text);
            let aside = sort == "aside" || sort == "dictation";
            if !aside { unfinished = t.again }
            // An answer in plain words instead of a call must reach the user too.
            let spoken = sort == "answer" || sort.is_empty() && !t.again;
            let shown = t.calls.iter().any(|c| c.name == "show");
            if spoken && !shown && !reply.is_empty() {
                let reply = reply.to_string();
                t.words(&mut a);
                a.tape.answer(said, &reply, &room);
                if let Some((_, answer)) = &mut active { answer.clone_from(&reply) }
                if !a.home && let Some(d) = &a.desk {
                    d.pen.brief("answer", &reply);
                }
            }
            let again = t.again || unfinished || (news && watchers.is_empty());
            going = again;
            // A model that said and did nothing has not done the task of a line: "Done." would be false.
            if !again && watchers.is_empty() && t.text.trim().is_empty() && t.calls.is_empty() && let Some((task, _)) = active.take() {
                room.tell(Tell::Finished { task, ok: false, text: "The model gave no answer.".into() });
            }
            t.save(&mut a);
            if a.head.as_ref().unwrap().prompt_tokens() > 40000 { a.tape.shrink() }
            let tx = tx.clone();
            spawn(async move {
                sleep(Duration::from_millis(if again { 120 } else { 2000 })).await;
                let _ = tx.unbounded_send(if again { Event::Next(version) } else { Event::Home(version) });
            }).detach();
        }
        let busy = turn.is_some() || going || !watchers.is_empty();
        if !busy && let Some((task, text)) = active.take() {
            room.tell(Tell::Finished { task, ok: true, text });
        }
        if !busy { a.about.take(); }
        if busy != awake { if let Some(d) = &a.desk { d.body.awake(busy) } awake = busy }
        let current = if let Some(why) = &a.settings.unread { Status::Needs(format!("{} ({why})", a.say(Word::NoSettings))) }
            else if a.head.is_none() { Status::Needs(a.say(Word::NoKey)) }
            else if hour >= limit { Status::Needs(a.say(Word::Limit)) }
            else if !a.needs.is_empty() { Status::Needs(a.needs.clone()) }
            else if turn.as_ref().is_some_and(|t| t.calls.iter().any(|c| c.args.is_empty())) { Status::Working }
            else if turn.is_some() || going { Status::Thinking } else if listening || phrase.is_some() { Status::Listening }
            else if busy { Status::Waiting } else { Status::Off };
        if ready || status.as_ref() != Some(&current) {
            if let Some(d) = &a.desk { d.pen.status(if a.head.is_some() { current.clone() } else { Status::Off }) }
            crate::tell_state(&room, &current);
            status = Some(current);
        }
    }
}

async fn receive(rx: &mut UnboundedReceiver<Event>, results: &mut UnboundedReceiver<Done>) -> Event {
    match select(rx.next(), results.next()).await {
        Either::Left((e,_)) => e.unwrap(), Either::Right((d,_)) => Event::Done(d.unwrap()),
    }
}

#[test]
fn a_line_waits_until_idle() {
    let mut tasks = VecDeque::from([("1".into(), "Mira".into(), "Read it".into())]);
    assert!(next_line(&mut tasks, true, false, false).is_none());
    assert!(next_line(&mut tasks, false, true, false).is_none());
    assert!(next_line(&mut tasks, false, false, true).is_none());
    assert!(matches!(next_line(&mut tasks, false, false, false),
        Some(Event::Line(id, from, text)) if id == "1" && from == "Mira" && text == "Read it"));
    assert!(tasks.is_empty());
}

#[test]
fn the_first_word_sorts() {
    for (text, sort, rest) in [
        ("aside:", "aside", ""), ("Aside:", "aside", ""), ("**aside:**", "aside", ""), ("**Aside**:\n", "aside", ""), ("`DICTATION:`", "dictation", ""),
        ("task: Открываю", "task", "Открываю"), ("**Answer:** It is **ready**", "answer", "It is **ready**"), ("done.", "done", "."), ("**Done.**", "done", ".**"),
        ("Done. The file is saved.", "", ""),
        // A word that is still arriving, or only begins like a sort.
        ("**asi", "", ""), ("Tas", "", ""), ("answers are here", "", ""), ("Ответ", "", ""),
    ] {
        let (got, after) = sorted(text);
        assert_eq!(got, sort, "{text}");
        if !sort.is_empty() { assert_eq!(after, rest, "{text}") }
    }
}
