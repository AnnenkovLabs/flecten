//! Everything the agent draws over the desktop, as fire. Callers send facts, the drawing thread makes them alive.
//! Look and motion: docs/DESIGN.md, "On the desktop". The drawing itself is in `fire/`.

use crate::action::ShowKind;
use crate::body::Glass;
#[path = "fire/mod.rs"]
mod fire;

use fire::chips::Lang as FireLang;
use fire::gpu::Gpu;
use fire::hearth::Mood;
use fire::marks::MarkKind;
use fire::math::{V2, v2};
use fire::sim::{Pace, Sim};
use fire::{Frame, View};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Lang {
    Ru,
    Uk,
    En,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    /// Microphone off, nothing to do. Nothing is drawn.
    Off,
    Listening,
    Thinking,
    Working,
    /// Waits for something on the screen or for time.
    Waiting,
    /// Blue: the user has to do something. The sentence is shown.
    Needs(String),
}

enum Msg {
    Pointer(f64, f64, Instant),
    Doing(String),
    Lean(f64, f64),
    Press(bool),
    Scroll(i32, i32),
    Typed(usize),
    Home,
    Status(Status),
    Level(f32),
    Heard(String, String, bool),
    Fuse(String, f32, f32),
    FuseEnd(bool),
    Show(String, ShowKind, Vec<(f64, f64)>, String),
    Erase(String),
    Snuff,
    Calm(bool),
    Lang(Lang),
    End,
}

/// All methods only send a message and return at once. Positions are desktop coordinates.
#[derive(Clone)]
pub struct Pen {
    tx: Sender<Msg>,
    thread: Rc<Cell<Option<JoinHandle<()>>>>,
}

impl Pen {
    /// Starts the drawing thread. `blind` is called when this computer cannot draw over the desktop.
    pub fn new(glass: Glass, lang: Lang, calm: bool, blind: impl FnOnce() + Send + 'static) -> Self {
        let (tx, rx) = channel();
        let thread = std::thread::Builder::new().name("pen".into()).spawn(move || run(glass, lang, calm, rx, blind)).expect("pen thread");
        Self { tx, thread: Rc::new(Cell::new(Some(thread))) }
    }
    /// Stops drawing and waits until the graphics driver is let go.
    pub fn end(&self) {
        self.send(Msg::End);
        if let Some(thread) = self.thread.take() { let _ = thread.join(); }
    }
    fn send(&self, m: Msg) {
        let _ = self.tx.send(m);
    }
    /// The real position of the agent's pointer. Called for every small move.
    pub fn pointer(&self, x: f64, y: f64) {
        self.send(Msg::Pointer(x, y, Instant::now()));
    }
    /// The words next to the spark. Empty hides them.
    pub fn doing(&self, text: &str) {
        self.send(Msg::Doing(text.to_string()));
    }
    /// The agent will work around here soon: the spark leaves the hearth or leans that way. Never a click.
    pub fn lean(&self, x: f64, y: f64) {
        self.send(Msg::Lean(x, y));
    }
    /// A mouse button of the agent really went down or up.
    pub fn press(&self, down: bool) {
        self.send(Msg::Press(down));
    }
    pub fn scroll(&self, dx: i32, dy: i32) {
        self.send(Msg::Scroll(dx, dy));
    }
    /// So many characters were really typed.
    pub fn typed(&self, chars: usize) {
        self.send(Msg::Typed(chars));
    }
    /// The spark flies back into the hearth.
    pub fn home(&self) {
        self.send(Msg::Home);
    }
    pub fn status(&self, status: Status) {
        self.send(Msg::Status(status));
    }
    /// Loudness of the voice, 0 to 1.
    pub fn level(&self, value: f32) {
        self.send(Msg::Level(value));
    }
    /// What the user is saying. `done` means the phrase is over and goes into the fire soon. All empty: gone now.
    pub fn heard(&self, firm: &str, loose: &str, done: bool) {
        self.send(Msg::Heard(firm.to_string(), loose.to_string(), done));
    }
    /// The act, seconds left and seconds in all. The fuse burns on by itself between calls.
    pub fn fuse(&self, doing: &str, left: f32, total: f32) {
        self.send(Msg::Fuse(doing.to_string(), left, total));
    }
    /// The fuse is over: burnt down and done, or snuffed by the user.
    pub fn fuse_end(&self, done: bool) {
        self.send(Msg::FuseEnd(done));
    }
    /// A mark or answer. Text without points is an answer card.
    pub fn show(&self, id: &str, kind: ShowKind, points: &[(f64, f64)], text: &str) {
        self.send(Msg::Show(id.to_string(), kind, points.to_vec(), text.to_string()));
    }
    /// Text at the pointer that goes away by itself, after the time it takes to read.
    pub fn brief(&self, id: &'static str, text: &str) {
        self.show(id, ShowKind::Text, &[], text);
        let (pen, ms) = (self.clone(), 4000 + 60 * text.chars().count() as u64);
        compio::runtime::spawn(async move {
            compio::time::sleep(std::time::Duration::from_millis(ms)).await;
            pen.erase(id);
        }).detach();
    }
    pub fn erase(&self, id: &str) {
        self.send(Msg::Erase(id.to_string()));
    }
    /// Everything goes out at once: the user pressed stop.
    pub fn snuff(&self) {
        self.send(Msg::Snuff);
    }
    pub fn calm(&self, on: bool) {
        self.send(Msg::Calm(on));
    }
    pub fn lang(&self, lang: Lang) {
        self.send(Msg::Lang(lang));
    }
}

fn fire_lang(l: Lang) -> FireLang {
    match l {
        Lang::Ru => FireLang::Ru,
        Lang::Uk => FireLang::Uk,
        Lang::En => FireLang::En,
    }
}

/// The drawing thread: sleeps on its channel when nothing moves, draws one frame per refresh when something does.
struct Drawer {
    sim: Sim,
    origin: V2,
    start: Instant,
    /// Wall time the simulation has not lived through because nothing moved.
    skew: f32,
    last: f32,
}

impl Drawer {
    fn secs(&self, at: Instant) -> f32 {
        at.saturating_duration_since(self.start).as_secs_f32() - self.skew
    }

    fn apply(&mut self, m: Msg) {
        let local = |x: f64, y: f64, o: V2| v2(x as f32 - o.x, y as f32 - o.y);
        let o = self.origin;
        match m {
            Msg::Pointer(x, y, at) => {
                let t = self.secs(at).max(self.sim.t - 0.05);
                self.sim.pointer(local(x, y, o), t.min(self.sim.t + 0.5));
            }
            Msg::Doing(s) => self.sim.doing(&s),
            Msg::Lean(x, y) => self.sim.lean(local(x, y, o)),
            Msg::Press(d) => self.sim.press(d),
            Msg::Scroll(x, y) => self.sim.scroll(x, y),
            Msg::Typed(n) => self.sim.typed(n),
            Msg::Home => self.sim.home(),
            Msg::Status(s) => match s {
                Status::Off => self.sim.mood(Mood::Off),
                Status::Listening => self.sim.mood(Mood::Listening),
                Status::Thinking => self.sim.mood(Mood::Thinking),
                Status::Working => self.sim.mood(Mood::Working),
                Status::Waiting => self.sim.mood(Mood::Waiting),
                Status::Needs(t) => self.sim.needs(&t),
            },
            Msg::Level(v) => self.sim.level(v),
            Msg::Heard(a, b, d) => self.sim.heard(&a, &b, d),
            Msg::Fuse(s, l, t) => self.sim.fuse(&s, l, t),
            Msg::FuseEnd(d) => self.sim.fuse_end(d),
            Msg::Show(id, kind, pts, text) => {
                let pts: Vec<V2> = pts.iter().map(|p| local(p.0, p.1, o)).collect();
                match kind {
                    ShowKind::Box => self.sim.show(&id, Some(MarkKind::Box), &pts, &text),
                    ShowKind::Circle => self.sim.show(&id, Some(MarkKind::Circle), &pts, &text),
                    ShowKind::Arrow => self.sim.show(&id, Some(MarkKind::Arrow), &pts, &text),
                    ShowKind::Line => self.sim.show(&id, Some(MarkKind::Line), &pts, &text),
                    ShowKind::Text if !pts.is_empty() => self.sim.show(&id, Some(MarkKind::Note), &pts, &text),
                    ShowKind::Text => self.sim.show(&id, None, &[], &text),
                    ShowKind::Erase => self.sim.erase(&id),
                }
            }
            Msg::Erase(id) => self.sim.erase(&id),
            Msg::Snuff => self.sim.snuff(),
            Msg::Calm(on) => self.sim.set_calm(on),
            Msg::Lang(l) => self.sim.set_lang(fire_lang(l)),
            // The loop returns on it.
            Msg::End => {}
        }
    }

    /// Moves the simulation to now, in steps no longer than 25 ms so a late frame does not slow time down.
    /// A long sleep is not lived through: the simulation continues where it stopped.
    fn advance(&mut self) -> f32 {
        let wall = self.start.elapsed().as_secs_f32();
        let mut dt = wall - self.skew - self.sim.t;
        if dt > 0.5 {
            self.skew += dt - 0.016;
            dt = 0.016;
        }
        let dt = dt.max(0.0);
        let n = (dt / 0.025).ceil();
        for _ in 0..n as usize {
            self.sim.step(dt / n);
        }
        dt
    }
}

fn run(glass: Glass, lang: Lang, calm: bool, rx: Receiver<Msg>, blind: impl FnOnce()) {
    let scale = glass.scale as f32;
    let size = v2(glass.w as f32 / scale, glass.h as f32 / scale);
    // OpenGL is left out: its driver objects outlive the display when the program ends.
    // On Windows a surface made from the window itself is always opaque, one made from a visual can be transparent.
    let mut options = wgpu::BackendOptions::default();
    options.dx12.presentation_system = wgpu::Dx12SwapchainKind::DxgiFromVisual;
    options.vulkan.swapchain_kind = wgpu::VulkanSwapchainKind::DxgiFromVisual;
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor { backends: wgpu::Backends::PRIMARY, backend_options: options, ..wgpu::InstanceDescriptor::new_without_display_handle() });
    let surface = instance.create_surface(glass.pane.clone()).expect("surface");
    let ready = Gpu::new(&instance, Some(&surface), None)
        .and_then(|gpu| gpu.surface_config(&surface, glass.w, glass.h).map(|config| (gpu, config)));
    let Some((mut gpu, config)) = ready else {
        // The window stays hidden but alive: on Windows the keyboard is heard through it.
        eprintln!("The overlay cannot be transparent on this computer, so it is not drawn.");
        blind();
        while !matches!(rx.recv(), Ok(Msg::End) | Err(_)) {}
        return;
    };
    surface.configure(&gpu.device, &config);
    let mut sim = Sim::new(size, scale, calm);
    sim.set_lang(fire_lang(lang));
    let mut d = Drawer { sim, origin: v2(glass.x as f32, glass.y as f32), start: Instant::now(), skew: 0.0, last: 0.0 };
    let mut frame = Frame::default();
    let mut shown = false;
    let mut hidden_since = Instant::now();
    let mut last_draw = Instant::now();
    let mut dirty = false;
    loop {
        // wait for something to do: a message, or the next frame when slow things move
        let pace = d.sim.pace();
        let visible = d.sim.visible();
        let asleep = pace == Pace::Idle && !dirty;
        let msg = match (pace, visible || dirty) {
            (Pace::Fast, _) => rx.try_recv().ok(),
            (Pace::Slow, _) => match rx.recv_timeout(Duration::from_millis(33).saturating_sub(last_draw.elapsed())) {
                Ok(m) => Some(m),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            },
            (Pace::Idle, true) if !dirty => match rx.recv() {
                Ok(m) => Some(m),
                Err(_) => return,
            },
            (Pace::Idle, true) => rx.try_recv().ok(),
            (Pace::Idle, false) => {
                // nothing is shown: after 300 ms the surface goes away and the thread sleeps for good
                let wait = Duration::from_millis(300).saturating_sub(hidden_since.elapsed());
                if shown && wait.is_zero() {
                    glass.pane.show(false);
                    shown = false;
                }
                let r = if shown { rx.recv_timeout(wait) } else { rx.recv().map_err(|_| RecvTimeoutError::Disconnected) };
                match r {
                    Ok(m) => Some(m),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            }
        };
        if let Some(m) = msg {
            if matches!(m, Msg::End) { return }
            if asleep {
                // woken after a sleep: time starts again from now, so the message stamps are in step with it
                d.skew = d.start.elapsed().as_secs_f32() - d.sim.t;
            }
            d.apply(m);
            while let Ok(m) = rx.try_recv() {
                if matches!(m, Msg::End) { return }
                d.apply(m);
            }
            dirty = true;
        }
        if !dirty && pace == Pace::Idle {
            continue;
        }
        if d.sim.pace() == Pace::Idle && !dirty {
            continue;
        }
        let dt = d.advance();
        d.last = d.sim.t;
        if !d.sim.visible() {
            if d.sim.pace() == Pace::Idle {
                dirty = false;
            }
        } else {
            hidden_since = Instant::now();
            if !shown {
                glass.pane.show(true);
                shown = true;
            }
        }
        if !shown {
            // No frame paces the loop while nothing can be seen.
            std::thread::sleep(Duration::from_millis(8));
            dirty = false;
            continue;
        }
        d.sim.frame(dt, &mut frame);
        for u in d.sim.take_uploads() {
            gpu.upload(u.x, u.y, u.w, u.h, &u.rgba);
        }
        let tex = match surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(t) => t,
            wgpu::CurrentSurfaceTexture::Suboptimal(t) => {
                surface.configure(&gpu.device, &config);
                t
            }
            _ => {
                surface.configure(&gpu.device, &config);
                continue;
            }
        };
        let view = tex.texture.create_view(&Default::default());
        gpu.draw(&view, View { w: size.x, h: size.y, scale, time: d.sim.t }, &frame);
        gpu.queue.present(tex);
        last_draw = Instant::now();
        if d.sim.pace() == Pace::Idle {
            dirty = false;
        }
    }
}
