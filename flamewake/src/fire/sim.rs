//! The state of everything on the glass, advanced by real time and turned into a `Frame`. No GPU in here.

use super::chips::{Answer, Burn, Fuse, Heard, Label, Lang, lit};
use super::hearth::{Hearth, Mood};
use super::marks::{MarkKind, Marks};
use super::math::*;
use super::particles::{Part, Particles};
use super::spark::Spark;
use super::text::{LABEL, Text, UI};
use super::Frame;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pace {
    /// Nothing changes: no frame is drawn.
    Idle,
    /// Slow things only (breathing coals): a frame every 33 ms is plenty.
    Slow,
    /// Something is moving: every refresh.
    Fast,
}

pub struct Upload {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
}

/// Distance of the chip stack above the bottom edge, fixed so chips do not ride the flame up and down.
const STACK: f32 = 104.0;

pub struct Sim {
    pub size: V2,
    pub t: f32,
    pub calm: bool,
    pub lang: Lang,
    rng: Rng,
    text: Text,
    pub spark: Spark,
    pub hearth: Hearth,
    pub parts: Particles,
    marks: Marks,
    doing: Option<Label>,
    ghosts: Vec<Label>,
    needs: Option<Label>,
    heard: Heard,
    fuse: Option<Fuse>,
    answers: Vec<Answer>,
    last_change: f32,
}

impl Sim {
    pub fn new(size: V2, scale: f32, calm: bool) -> Self {
        let mut hearth = Hearth::new();
        hearth.calm = calm;
        Self {
            size,
            t: 0.0,
            calm,
            lang: Lang::En,
            rng: Rng(0x9E3779B97F4A7C15),
            text: Text::new(scale),
            spark: Spark::new(),
            hearth,
            parts: Particles::default(),
            marks: Marks::default(),
            doing: None,
            ghosts: Vec::new(),
            needs: None,
            heard: Heard::new(),
            fuse: None,
            answers: Vec::new(),
            last_change: -10.0,
        }
    }

    fn touch(&mut self) {
        self.last_change = self.t;
    }

    pub fn pointer(&mut self, p: V2, at: f32) {
        let top = self.hearth.top(self.size);
        self.spark.pointer(p, at, top);
    }

    pub fn lean(&mut self, p: V2) {
        let top = self.hearth.top(self.size);
        self.spark.lean(p, top);
    }

    /// The first understood words: the spark tears off the hearth and hovers above it, awake.
    pub fn hover(&mut self) {
        let top = self.hearth.top(self.size);
        if !self.spark.shown() {
            self.spark.tear_off(top, v2(self.size.x * 0.5, self.size.y - 236.0));
        }
    }

    pub fn press(&mut self, down: bool) {
        self.spark.press(down, self.t, &mut self.parts, &mut self.rng, self.calm);
    }

    pub fn typed(&mut self, n: usize) {
        self.spark.typed(n, &mut self.parts, &mut self.rng, self.calm);
    }

    pub fn scroll(&mut self, dx: i32, dy: i32) {
        self.spark.scrolled(v2(dx as f32, dy as f32), &mut self.parts, &mut self.rng, self.calm);
    }

    pub fn home(&mut self) {
        let top = self.hearth.top(self.size);
        self.spark.home(self.t, top);
    }

    pub fn mood(&mut self, m: Mood) {
        self.hearth.set(m);
        self.spark.waiting = m == Mood::Waiting;
        if m != Mood::Needs {
            if let Some(mut l) = self.needs.take() {
                l.burn.leave(0.25);
                self.ghosts.push(l);
            }
        }
        self.touch();
    }

    pub fn needs(&mut self, s: &str) {
        self.mood(Mood::Needs);
        if self.needs.as_ref().is_some_and(|l| l.text == s) {
            return;
        }
        if let Some(l) = self.needs.take() {
            self.text.free(&l.piece.block);
        }
        self.needs = Some(Label::new(&mut self.text, s, UI, 560.0, self.t, true));
        self.touch();
    }

    pub fn level(&mut self, v: f32) {
        self.hearth.level(v);
    }

    pub fn doing(&mut self, s: &str) {
        if s.is_empty() {
            if let Some(mut l) = self.doing.take() {
                l.burn.leave(0.2);
                self.ghosts.push(l);
            }
        } else if self.doing.as_ref().is_none_or(|l| l.text != s) {
            let mut l = Label::new(&mut self.text, s, LABEL, 360.0, self.t, false);
            if let Some(old) = self.doing.take() {
                l.pos = old.pos;
                l.placed = old.placed;
                self.text.free(&old.piece.block);
            }
            self.doing = Some(l);
        }
        self.touch();
    }

    pub fn heard(&mut self, firm: &str, loose: &str, done: bool) {
        if firm.is_empty() && loose.is_empty() {
            self.heard.burn.leave(0.16);
        } else {
            if self.heard.empty() {
                self.heard.burn = Burn::new();
                self.heard.pos = v2(self.size.x * 0.5, self.size.y - STACK);
            }
            self.heard.set(&mut self.text, firm, loose, done, self.t);
            if !self.spark.shown() && self.hearth.mood != Mood::Off {
                self.hover();
            }
        }
        self.touch();
    }

    pub fn fuse(&mut self, doing: &str, left: f32, total: f32) {
        match &mut self.fuse {
            Some(f) if f.end.is_none() => f.update(left, total, self.t),
            _ => self.fuse = Some(Fuse::new(&mut self.text, doing, self.lang, left, total, self.t)),
        }
        self.touch();
    }

    pub fn fuse_end(&mut self, done: bool) {
        if let Some(f) = &mut self.fuse {
            f.finish(done, self.t);
        }
        self.touch();
    }

    pub fn show(&mut self, id: &str, kind: Option<MarkKind>, pts: &[V2], s: &str) {
        match kind {
            Some(k) if !pts.is_empty() => self.marks.show(&mut self.text, id, k, pts, s, self.t),
            _ if !s.is_empty() => {
                if let Some(i) = self.answers.iter().position(|a| a.id == id) {
                    self.text.free(&self.answers[i].piece.block);
                    self.answers.remove(i);
                }
                self.answers.push(Answer::new(&mut self.text, id, s, self.t));
            }
            _ => {}
        }
        self.touch();
    }

    pub fn erase(&mut self, id: &str) {
        self.marks.erase(id);
        for a in self.answers.iter_mut().filter(|a| a.id == id) {
            a.burn.leave(0.4);
        }
        self.touch();
    }

    /// Everything goes out at once.
    pub fn snuff(&mut self) {
        let top = self.hearth.top(self.size);
        if self.hearth.visible() && !self.calm {
            self.parts.spawn(Part::smoke(top + v2(0.0, 6.0), v2(14.0, -70.0), 1.1, 11.0, 3.0));
            self.parts.spawn(Part::smoke(top + v2(-3.0, 14.0), v2(-8.0, -55.0), 0.9, 8.0, 5.0));
        }
        self.hearth.snuff();
        self.spark.clear();
        self.marks.clear(0.16);
        for a in &mut self.answers {
            a.burn.leave(0.16);
        }
        if let Some(l) = self.doing.as_mut() {
            l.burn.leave(0.16);
        }
        if let Some(l) = self.needs.as_mut() {
            l.burn.leave(0.16);
        }
        self.heard.burn.leave(0.16);
        if let Some(f) = &mut self.fuse {
            f.finish(false, self.t);
        }
        self.touch();
    }

    pub fn set_calm(&mut self, on: bool) {
        self.calm = on;
        self.hearth.calm = on;
        if on {
            self.parts.clear();
        }
        self.touch();
    }

    pub fn set_lang(&mut self, l: Lang) {
        self.lang = l;
    }

    /// Letters rastered since the last call, to be written into the atlas.
    pub fn take_uploads(&mut self) -> Vec<Upload> {
        self.text.take_uploads()
    }

    fn flame(&self) -> V2 {
        v2(self.size.x * 0.5, self.size.y - 26.0)
    }

    pub fn step(&mut self, dt: f32) {
        self.t += dt;
        let t = self.t;
        self.hearth.step(dt, t);
        self.spark.step(dt, t, &mut self.parts, &mut self.rng, self.calm);
        if self.spark.swallowed {
            self.spark.swallowed = false;
            self.hearth.flare();
        }
        let flame = self.flame();
        self.marks.step(dt, t, &mut self.text, &mut self.parts, &mut self.rng, self.calm);

        // the stack above the hearth: words, then the sentence that needs the user, then the fuse
        let cx = self.size.x * 0.5;
        let mut y = self.size.y - STACK;
        if !self.heard.empty() {
            let tgt = v2(cx - self.heard.size.x * 0.5, y - self.heard.size.y);
            let (p, v) = spring2(self.heard.pos, self.heard.vel, tgt, 22.0, dt);
            self.heard.pos = p;
            self.heard.vel = v;
            self.heard.step(dt, t, &mut self.parts, &mut self.rng, flame, self.calm);
            y -= self.heard.size.y + 10.0;
            if self.heard.fed || self.heard.burn.gone() {
                self.text.free(&self.heard.piece.block);
                if std::mem::replace(&mut self.heard, Heard::new()).fed {
                    self.hearth.flare();
                }
            }
        }
        if let Some(l) = &mut self.needs {
            l.follow(v2(cx - l.size.x * 0.5, y - l.size.y), dt);
            l.burn.step(dt);
            y -= l.size.y + 10.0;
        }
        if let Some(f) = &mut self.fuse {
            f.pos = v2(cx - f.size.x * 0.5, y - f.size.y);
            f.step(dt, t, &mut self.parts, &mut self.rng, self.calm);
            if f.burn.v >= 1.0 && f.end.is_some() {
                for p in [&f.act, &f.esc, &f.cancel] {
                    self.text.free(&p.block);
                }
                self.fuse = None;
            }
        }
        if let Some(l) = &mut self.doing {
            let tip = self.spark.tip;
            let mut tgt = tip + v2(16.0, 24.0);
            if tgt.x + l.size.x > self.size.x - 8.0 {
                tgt.x = tip.x - 16.0 - l.size.x;
            }
            if tgt.y + l.size.y > self.size.y - 8.0 {
                tgt.y = tip.y - 24.0 - l.size.y;
            }
            l.follow(tgt, dt);
            l.burn.step(dt);
            if !self.spark.shown() && !l.burn.leaving {
                l.burn.leave(0.2);
            }
        }
        self.ghosts.iter_mut().for_each(|g| g.burn.step(dt));
        self.ghosts.retain(|g| {
            if g.burn.gone() {
                self.text.free(&g.piece.block);
            }
            !g.burn.gone()
        });
        // answers stack up from the lower right corner, newest at the bottom
        let mut yb = self.size.y - 24.0;
        for a in self.answers.iter_mut().rev() {
            yb -= a.size.y;
            a.follow(yb, dt);
            yb -= 12.0;
            a.burn.step(dt);
        }
        self.answers.retain(|a| {
            if a.burn.gone() {
                self.text.free(&a.piece.block);
            }
            !a.burn.gone()
        });
        self.parts.step(dt);
    }

    pub fn pace(&self) -> Pace {
        let t = self.t;
        let chips = t - self.last_change < 1.4
            || self.fuse.is_some()
            || self.doing.as_ref().is_some_and(|l| l.burn.moving() || t - self.last_change < 1.4)
            || !self.ghosts.is_empty()
            || (!self.heard.empty() && self.heard.burn.moving())
            || self.answers.iter().any(|a| a.burn.moving())
            || self.marks.animating(t);
        let fast = self.spark.moving() || self.parts.alive() || chips;
        match (fast, self.hearth.animating()) {
            (true, _) | (_, Some(true)) => Pace::Fast,
            (_, Some(false)) => Pace::Slow,
            _ => Pace::Idle,
        }
    }

    pub fn visible(&self) -> bool {
        self.spark.shown()
            || self.hearth.visible()
            || self.parts.alive()
            || self.marks.active()
            || !self.answers.is_empty()
            || self.fuse.is_some()
            || !self.heard.empty()
            || self.needs.is_some()
            || self.doing.is_some()
            || !self.ghosts.is_empty()
    }

    pub fn frame(&self, dt: f32, out: &mut Frame) {
        out.clear();
        let t = self.t;
        let flame = self.flame();
        let k = if self.hearth.mood == Mood::Off { 0.15 } else { 0.9 };
        self.hearth.draw(out, self.size, t);
        self.marks.draw(out, t, flame);
        for a in &self.answers {
            a.draw(out, t, self.size, flame);
        }
        let blue = if self.hearth.mood == Mood::Needs { 1.0 } else { 0.0 };
        if !self.heard.empty() {
            self.heard.draw(out, t, flame, lit(self.heard.pos + self.heard.size * 0.5, flame, 160.0) * k, blue);
        }
        if let Some(l) = &self.needs {
            l.draw(out, t, flame, lit(l.pos + l.size * 0.5, flame, 220.0) * k, [0.973, 0.925, 0.882]);
        }
        if let Some(f) = &self.fuse {
            f.draw(out, t, flame, lit(f.pos + f.size * 0.5, flame, 220.0) * k);
        }
        for g in &self.ghosts {
            g.draw(out, t, self.spark.tip, 0.6, [0.973, 0.925, 0.882]);
        }
        if !self.calm {
            self.spark.ribbon(out, t);
        }
        if let Some(l) = &self.doing {
            l.draw(out, t, self.spark.tip, 0.95, [0.973, 0.925, 0.882]);
        }
        self.spark.draw(out, t, dt, self.calm, self.size);
        self.parts.draw(out);
        self.spark.rings(out, t);
    }
}
