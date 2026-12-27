//! Executes what the head decided: gestures, typing, the countdown before things that cannot be undone.

use crate::action::{Part, Step};
use crate::body::{Body, Button, Look, Refused, WindowId};
use crate::agent::{listed, picture};
use crate::eyes::Pic;
use crate::head::Head;
use crate::pen::{Lang, Pen};
use crate::room::{Room, Tell};
use crate::words::{Word, say};
use compio::time::sleep;
use futures_channel::{mpsc::{self, UnboundedSender}, oneshot};
use base64::prelude::*;
use futures_util::{StreamExt, future::{Either, select}};
use serde_json::json;
use std::{cell::{Cell, RefCell}, collections::HashSet, pin::pin, rc::Rc, time::{Duration, Instant}};

#[derive(Clone, Debug, PartialEq)]
pub struct Done {
    pub version: u64,
    pub call: usize,
    pub args: String,
    pub result: String,
    pub state: &'static str,
}

enum Input {
    Part(u64, u64, Part, Rc<Pic>, Rc<Cell<usize>>),
    Release,
    Flush(oneshot::Sender<()>),
}

pub struct Hands {
    tx: UnboundedSender<Input>,
    state: Rc<State>,
    said: Cell<u64>,
    count: RefCell<Rc<Cell<usize>>>,
}

struct State {
    body: Rc<Body>,
    pen: Pen,
    room: Room,
    version: Cell<u64>,
    why: RefCell<String>,
    home: Cell<bool>,
    pointer: Cell<(f64, f64)>,
    /// The task and the windows the user was shown for it.
    shown: RefCell<(u64, HashSet<WindowId>)>,
    /// What aiming needs: the model, and the programs it never sees.
    head: RefCell<Option<Rc<Head>>>,
    private: RefCell<Vec<String>>,
    lang: Cell<Lang>,
}

struct Call {
    version: u64,
    said: u64,
    call: usize,
    seen: String,
    doing: String,
    dictate: bool,
    total: Rc<Cell<usize>>,
    steps: Vec<Step>,
    completed: usize,
    /// The pointer stands where an aim found its thing on a fresh picture, not on coordinates read from the head's.
    aimed: bool,
    /// All that a dictation was to type.
    text: String,
    /// The window of the user that a dictation types into.
    window: Option<WindowId>,
    /// Why the call stopped, and the step it was at.
    refusal: Option<(Refused, String)>,
}

/// The most that every system types in one request, so a refusal in the middle repeats only that piece.
const PIECE: usize = 20;

fn pieces(mut text: &str) -> Vec<&str> {
    let alone = |c: char| matches!(c, '\n' | '\r' | '\t');
    let mut out = Vec::new();
    loop {
        let end = if text.starts_with("\r\n") { 2 } else if text.starts_with(alone) { 1 } else {
            let mut units = 0;
            text.char_indices().find(|&(_, c)| { units += c.len_utf16(); units > PIECE || alone(c) }).map_or(text.len(), |(at, _)| at)
        };
        let (piece, rest) = text.split_at(end);
        out.push(piece);
        if rest.is_empty() { return out }
        text = rest;
    }
}

#[test]
fn a_long_dictation_goes_in_pieces_that_lose_nothing() {
    for text in ["", "Привет", "Двадцать с лишним знаков одной строкой и ещё немного.\r\nВторая\tстрока\n", "🙂🙂🙂🙂🙂🙂🙂🙂🙂🙂🙂"] {
        let got = pieces(text);
        assert_eq!(got.concat(), text);
        assert!(got.iter().all(|p| p.encode_utf16().count() <= PIECE), "{got:?}");
    }
    assert_eq!(pieces("a\r\nb"), ["a", "\r\n", "b"]);
}

/// Other usual names of a key.
fn dom(key: &str) -> &str {
    match key {
        "Super" | "Win" | "Windows" | "Cmd" | "Command" | "OS" => "Meta",
        "Return" => "Enter", "Esc" => "Escape", "Ctrl" => "Control", "Option" => "Alt", "Del" => "Delete",
        "Up" => "ArrowUp", "Down" => "ArrowDown", "Left" => "ArrowLeft", "Right" => "ArrowRight",
        _ => key,
    }
}

impl Call {
    fn act(&self, room: &Room, text: &str, state: &'static str, why: &str) {
        room.tell(Tell::Act { said: self.said, id: format!("c{}_{}", self.version, self.call),
            text: text.into(), state, why: why.into() });
    }

    fn finish(mut self, s: &State, done: &UnboundedSender<Done>, cancelled: bool) {
        let refusal = self.refusal.take();
        // Nothing else shows that a dictation did not arrive, and its words would be lost.
        if let (true, false, Some((reason, _))) = (self.dictate, s.home.get(), &refusal) {
            let word = match reason {
                Refused::UserBusy => Word::NotTypedBusy,
                Refused::Gone => Word::NotTypedGone,
                Refused::Locked => Word::NotTypedLocked,
                _ => Word::NotTyped,
            };
            s.pen.brief("dictation", &format!("{} {}", say(s.lang.get(), word), self.text));
        }
        let (state, result) = if cancelled {
            ("cancelled", "cancelled by the user".into())
        } else if self.version != s.version.get() {
            ("cancelled", format!("stopped after {} of {} steps because {}", self.completed, self.total.get(), s.why.borrow()))
        } else if let Some((reason, tried)) = refusal {
            let why = match reason {
                Refused::UserBusy => "the user is typing in the same program, do something else or wait",
                Refused::Gone => "your keyboard or pointer is in no window, or the window is gone. Look, then click into the window you want first",
                Refused::Moved => "the window is not where the picture had it: it moved, another one is over that place, or it was on another desktop and now stands on the user's screen. Nothing was pressed there. Look at the next picture and do it again from that one",
                Refused::Missing => "this thing is not there, so nothing was pressed. Look at the next picture and go on from what it shows",
                Refused::Earlier => "an earlier call of this answer was refused, so nothing of this one was done. Look at the next picture and go on from what it shows",
                Refused::Locked => "the screen is locked",
                Refused::Unsupported => "there is no such key or desktop shortcut, or this program does not take it. Do not repeat it, look into the list of shortcuts or go another way",
                Refused::NoAnswer => "the desktop did not answer in time, so it is not known whether this reached it. Look at the next picture before you do any of it again",
            };
            ("failed", format!("refused at {tried}: {why}"))
        } else { ("done", "done".into()) };
        self.act(&s.room, &self.doing, state, if state == "failed" { &result } else { "" });
        let args = if self.dictate {
            let mut text = String::new();
            for step in self.steps { if let Step::Text(t) = step { text.push_str(&t) } }
            json!({"text":text})
        } else { json!({"seen":self.seen,"doing":self.doing,"steps":self.steps}) };
        let _ = done.unbounded_send(Done { version: self.version, call: self.call, args: args.to_string(), result, state });
    }
}

impl Hands {
    pub fn start(body: Rc<Body>, pen: Pen, room: Room, done: UnboundedSender<Done>) -> Self {
        let (tx, mut rx) = mpsc::unbounded();
        let r = body.screen().0;
        let state = Rc::new(State { body, pen, room, version: Cell::new(0), why: RefCell::default(),
            home: Cell::new(false), pointer: Cell::new((r.x + r.w / 2., r.y + r.h / 2.)),
            shown: RefCell::default(), head: RefCell::default(), private: RefCell::default(), lang: Cell::new(Lang::En) });
        let s = state.clone();
        compio::runtime::spawn(async move {
            let mut active: Option<Call> = None;
            let mut buttons = HashSet::new();
            let mut released = false;
            // The answer in which something was refused: the rest of it was written for a screen that is not there.
            let mut failed = None;
            while let Some(input) = rx.next().await {
                match input {
                    Input::Release => {
                        if !released { s.release(&mut buttons).await }
                        released = false;
                        if let Some(c) = active.take() { c.finish(&s, &done, false) }
                    }
                    Input::Flush(reply) => { let _ = reply.send(()); }
                    Input::Part(version, said, part, pic, total) if version == s.version.get() => match part {
                        Part::Open { call, seen, doing, dictate } => {
                            let c = Call { version, said, call, seen, doing, dictate, total, steps: vec![], completed: 0, aimed: false,
                                text: String::new(), window: None,
                                refusal: (failed == Some(version)).then(|| (Refused::Earlier, "the start".into())) };
                            s.pen.doing(&c.doing);
                            c.act(&s.room, &c.doing, "now", "");
                            if c.refusal.is_some() && !c.dictate { c.finish(&s, &done, false) } else { active = Some(c) }
                        }
                        Part::Step(step) => if let Some(c) = active.as_mut() {
                            if let (true, Step::Text(t)) = (c.dictate, &step) { c.text.push_str(t) }
                            // A refused dictation only collects the rest of its words, to show them.
                            if c.refusal.is_some() { continue }
                            let confirm = matches!(step, Step::Confirm(_));
                            let tried = json!(step).to_string();
                            c.refusal = s.step(c, &pic, step, &mut buttons).await.err().map(|e| (e, tried));
                            let stopped = version != s.version.get();
                            if c.refusal.is_some() { failed = Some(version) }
                            // Also after a refusal: a key left down would change what is pressed next.
                            if stopped || c.refusal.is_some() { s.release(&mut buttons).await }
                            released |= stopped;
                            if stopped || c.refusal.is_some() && !c.dictate {
                                active.take().unwrap().finish(&s, &done, confirm && stopped);
                            }
                        },
                        Part::Bad { .. } => {
                            failed = Some(version);
                            s.release(&mut buttons).await;
                            if let Some(c) = active.take() { c.finish(&s, &done, false) }
                        }
                        Part::Close { .. } => if let Some(c) = active.take() { c.finish(&s, &done, false) },
                        _ => {}
                    },
                    _ => {}
                }
            }
            s.release(&mut buttons).await;
        }).detach();
        Self { tx, state, said: Cell::new(0), count: RefCell::default() }
    }

    pub fn version(&self, version: u64, why: &str) {
        self.state.version.set(version);
        self.state.why.replace(why.into());
        let _ = self.tx.unbounded_send(Input::Release);
    }
    pub fn next(&self, version: u64) { self.state.version.set(version) }
    pub(crate) fn said(&self, id: u64) { self.said.set(id) }
    pub(crate) async fn flush(&self) {
        let (tx, rx) = oneshot::channel();
        let _ = self.tx.unbounded_send(Input::Flush(tx));
        let _ = rx.await;
    }
    pub fn push(&self, version: u64, part: Part, pic: Rc<Pic>) {
        if matches!(part, Part::Open { .. }) { self.count.replace(Rc::default()); }
        let count = self.count.borrow().clone();
        if matches!(part, Part::Step(_)) { count.set(count.get() + 1) }
        let _ = self.tx.unbounded_send(Input::Part(version, self.said.get(), part, pic, count));
    }
    /// The user's keyboard is in the page of Flamewake itself: a dictation goes where the agent's keyboard is.
    pub fn home(&self, on: bool) { self.state.home.set(on) }
    pub fn sees(&self, head: Option<Rc<Head>>, private: Vec<String>, lang: Lang) {
        self.state.lang.set(lang);
        self.state.head.replace(head);
        self.state.private.replace(private);
    }
    pub fn pointer(&self) -> (f64, f64) { self.state.pointer.get() }
}

impl State {
    async fn release(&self, buttons: &mut HashSet<Button>) {
        self.body.release().await;
        for _ in buttons.drain() { self.pen.press(false) }
    }

    async fn pause(&self, version: u64, ms: u64) {
        let end = Instant::now() + Duration::from_millis(ms);
        while version == self.version.get() && Instant::now() < end {
            sleep((end - Instant::now()).min(Duration::from_millis(20))).await;
        }
    }

    async fn user_window(&self) -> Option<WindowId> {
        self.body.windows().await.ok()?.into_iter().find(|w| w.user).map(|w| w.id)
    }

    /// Right before a press: the window under the pointer is the one its coordinates were read from.
    async fn still_there(&self, pic: &Pic) -> Result<(), Refused> {
        let mut now = self.body.windows().await?;
        now.retain(listed);
        pic.still_at(self.pointer.get(), &now)
    }

    async fn confirm(&self, c: &Call, text: &str) -> bool {
        let fuse = |left| self.room.tell(Tell::Fuse { text: text.into(), left, total: 5. });
        c.act(&self.room, text, "now", "");
        self.pen.fuse(text, 5., 5.);
        fuse(5.);
        self.pause(c.version, 5000).await;
        let ok = c.version == self.version.get();
        self.pen.fuse_end(ok);
        fuse(0.);
        if ok { c.act(&self.room, &c.doing, "now", "") }
        ok
    }

    /// Where the thing called `what` is right now. The head's first guess comes from the whole picture and is often a row off,
    /// so it looks again, at a small fresh part around the guess with the guess marked. When it is not there, at everything.
    /// Estimated from 40 of 136 buttons: a point 60 %, the first box 78 %, with this 94 %.
    async fn aim(&self, pic: &Pic, what: &str, near: [i32; 4]) -> Option<(f64, f64)> {
        let head = self.head.borrow().clone()?;
        let look = pic.window.map_or(Look::Screen, Look::Window);
        let middle = |[l, t, r, b]: [i32; 4]| ((l + r) / 2, (t + b) / 2);
        let (x, y) = middle(near);
        let (x, y) = pic.to_desktop(x, y);
        self.pen.lean(x, y);
        let (x, y) = pic.to_frame(x, y);
        // A sixth of what the guess was made from, and never too small to recognize anything.
        let side = |shown: f64, whole: f64| (((shown / 6.).max(200.) / whole * 1000.) as i32).min(1000);
        let (w, h) = (side(pic.area.w, pic.frame.w), side(pic.area.h, pic.frame.h));
        let (l, t) = ((x as i32 - w / 2).clamp(0, 1000 - w), (y as i32 - h / 2).clamp(0, 1000 - h));
        for (part, cross) in [(Some([l, t, l + w, t + h]), Some((x, y))), (None, None)] {
            let private = self.private.borrow().clone();
            let (now, ..) = picture(self.body.clone(), (look, part), private, cross).await?;
            let url = format!("data:image/jpeg;base64,{}", BASE64_STANDARD.encode(&now.jpeg));
            if let Some(found) = head.find(&url, what, cross.is_some()).await.ok()? {
                // A guess inside the box is on the thing already. The box may be the whole tab when the thing is the cross on it.
                let guess = (now.frame.x + x / 1000. * now.frame.w, now.frame.y + y / 1000. * now.frame.h);
                let (gx, gy) = now.to_picture(guess.0, guess.1);
                let [l, t, r, b] = found;
                if cross.is_some() && (l..=r).contains(&gx) && (t..=b).contains(&gy) { return Some(guess) }
                let (x, y) = middle(found);
                return Some(now.to_desktop(x, y))
            }
        }
        None
    }

    async fn step(&self, c: &mut Call, pic: &Pic, step: Step, buttons: &mut HashSet<Button>) -> Result<(), Refused> {
        let v = c.version;
        let (x, y) = self.pointer.get();
        let (mut i, mut n, mut delay) = (0u64, 1, 0);
        let mut progress = None;
        let mut busy = None;
        // Work happens where the user sees it. Once for each task: a user who goes to another desktop later is not followed.
        if let (Some(id), false, Step::Aim { .. } | Step::Move(..) | Step::Text(_) | Step::Wheel(..)) = (pic.window, c.dictate, &step) {
            let first = {
                let mut shown = self.shown.borrow_mut();
                if shown.0 != c.said { *shown = (c.said, HashSet::new()) }
                shown.1.insert(id)
            };
            if first { self.body.bring(id).await? }
        }
        let target = match &step {
            Step::Move(a, b) => pic.to_desktop(*a, *b),
            Step::Aim { what, near } => {
                // New words or a stop do not wait for the answer.
                let found = match select(pin!(self.aim(pic, what, *near)), pin!(self.pause(v, 10_000))).await {
                    Either::Left((found, _)) => found,
                    Either::Right(_) => None,
                };
                if v != self.version.get() { return Ok(()) }
                found.ok_or(Refused::Missing)?
            }
            _ => (x, y),
        };
        let pieces = if let Step::Text(text) = &step { pieces(text) } else { vec![] };
        if !pieces.is_empty() { n = pieces.len() as u64 }
        let mut follow = c.dictate && c.steps.is_empty() && !self.home.get();
        while v == self.version.get() {
            let result = match &step {
                Step::Confirm(text) => {
                    if !self.confirm(c, text).await { return Ok(()) }
                    Ok(())
                }
                Step::Wait(ms) => {
                    let start = Instant::now();
                    self.pause(v, *ms as u64).await;
                    if v != self.version.get() {
                        c.steps.push(Step::Wait(start.elapsed().as_millis() as u32));
                        return Ok(())
                    }
                    Ok(())
                }
                Step::Move(..) | Step::Aim { .. } => {
                    let (to_x, to_y) = target;
                    let (dx, dy) = (to_x - x, to_y - y);
                    let ms = (40 + (dx.hypot(dy) / 12.) as u64).clamp(if buttons.is_empty() { 40 } else { 120 }, 160);
                    n = ms.div_ceil(8);
                    let t = ((i + 1) * 8).min(ms) as f64 / ms as f64;
                    let k = t * t * (3. - 2. * t);
                    let (px, py) = (x + dx * k, y + dy * k);
                    if busy.is_none() { self.pause(v, (ms - i * 8).min(8)).await }
                    if v != self.version.get() { break }
                    self.body.point(pic.window, px, py).await.map(|()| {
                        self.pen.pointer(px, py);
                        self.pointer.set((px, py));
                        let (a, b) = pic.to_picture(px, py);
                        progress = Some(Step::Move(a, b));
                    })
                }
                Step::By(a, b) => {
                    let (dx, dy) = (*a as f64, *b as f64);
                    n = (dx.hypot(dy) / 40.).ceil().max(1.) as u64;
                    let (sx, sy) = (dx / n as f64, dy / n as f64);
                    delay = 8;
                    self.body.nudge(sx, sy).await.map(|()| {
                        let (ax, ay) = (sx * (i + 1) as f64, sy * (i + 1) as f64);
                        self.pointer.set((x + ax, y + ay));
                        self.pen.pointer(x + ax, y + ay);
                        progress = Some(Step::By(ax.round() as i32, ay.round() as i32));
                    })
                }
                Step::Wheel(a, b) => {
                    let horizontal = a.unsigned_abs() as u64;
                    n = horizontal + b.unsigned_abs() as u64;
                    if n == 0 { return Ok(()) }
                    let (dx, dy) = if i < horizontal { (a.signum(), 0) } else { (0, b.signum()) };
                    delay = 15;
                    self.body.wheel(dx, dy).await.map(|()| {
                        self.pen.scroll(dx, dy);
                        progress = Some(Step::Wheel((i + 1).min(horizontal) as i32 * a.signum(),
                            (i + 1).saturating_sub(horizontal) as i32 * b.signum()));
                    })
                }
                Step::Down(name) | Step::Up(name) => {
                    let name = dom(name);
                    let down = matches!(step, Step::Down(_));
                    let button = match name {
                        "left" => Some(Button::Left), "right" => Some(Button::Right),
                        "middle" => Some(Button::Middle), "back" => Some(Button::Back),
                        "forward" => Some(Button::Forward), _ => None,
                    };
                    if let Some(button) = button {
                        delay = 30;
                        let there = if down && !c.aimed { self.still_there(pic).await } else { Ok(()) };
                        match there {
                            Ok(()) => self.body.button(button, down).await.map(|()| {
                                let changed = if down { buttons.insert(button) } else { buttons.remove(&button) };
                                if changed { self.pen.press(down) }
                            }),
                            refused => refused,
                        }
                    } else {
                        delay = 12;
                        self.body.key(name, down).await
                    }
                }
                Step::Text(_) if follow => {
                    let followed = self.body.follow_user().await;
                    if followed.is_ok() { c.window = self.user_window().await }
                    followed
                }
                Step::Text(_) => {
                    let piece = pieces[i as usize];
                    self.body.text(piece).await.map(|()| {
                        self.pen.typed(piece.chars().count());
                        progress = Some(Step::Text(pieces[..=i as usize].concat()));
                    })
                }
            };
            if let Err(e) = result {
                if e == Refused::UserBusy && busy.get_or_insert_with(Instant::now).elapsed() < Duration::from_secs(3) {
                    self.pause(v, 100).await;
                    continue
                }
                // What a shortcut opens needs a moment.
                let opened = c.steps.iter().any(|s| matches!(s, Step::Down(k) if dom(k) == "Meta"));
                if e == Refused::Gone && opened && i == 0 && matches!(step, Step::Text(_) | Step::Down(_))
                    && busy.get_or_insert_with(Instant::now).elapsed() < Duration::from_secs(3) {
                    self.pause(v, 100).await;
                    continue
                }
                // Hyprland takes the agent's keyboard back at a key of the user: in the same window it goes on from here.
                if e == Refused::Gone && c.window.is_some()
                    && busy.get_or_insert_with(Instant::now).elapsed() < Duration::from_secs(3)
                    && self.user_window().await == c.window {
                    follow = true;
                    self.pause(v, 100).await;
                    continue
                }
                if let Some(p) = progress { c.steps.push(p) }
                return Err(e)
            }
            busy = None;
            if follow { follow = false; continue }
            i += 1;
            if i == n {
                if matches!(step, Step::Aim { .. } | Step::Move(..) | Step::By(..)) { c.aimed = matches!(step, Step::Aim { .. }) }
                c.steps.push(step);
                c.completed += 1;
                self.pause(v, delay).await;
                return Ok(())
            }
            self.pause(v, delay).await;
        }
        if let Some(p) = progress { c.steps.push(p) }
        Ok(())
    }
}
