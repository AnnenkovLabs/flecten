//! Chips of soot with words on them: what it is doing, what it hears, the fuse, the sentence that needs the user, answer cards.
//! Heat of a word is decided here per word from its age and sent as numbers; cooling costs no new raster.

use super::math::*;
use super::particles::{Part, Particles};
use super::text::{Block, Face, LABEL, PAD, Text, UI, WORDS};
use super::{CHIP, Frame, Inst, WORD};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    Ru,
    Uk,
    En,
}

const TEXT: [f32; 3] = [0.973, 0.925, 0.882];
const ASH: [f32; 3] = [0.659, 0.592, 0.545];

#[derive(Clone, Copy)]
pub struct Life {
    pub born: f32,
    pub firm: Option<f32>,
}

#[derive(Clone)]
pub struct Piece {
    pub block: Block,
    pub life: Vec<Life>,
}

impl Piece {
    pub fn new(text: &mut Text, s: &str, face: Face, max_w: f32, t: f32, stagger: f32) -> Self {
        let block = text.block(s, face, max_w);
        let life = (0..block.words.len()).map(|i| Life { born: t + i as f32 * stagger, firm: Some(t + i as f32 * stagger + 0.12) }).collect();
        Self { block, life }
    }
}

/// How a piece is put on the glass this frame.
pub struct Put {
    pub origin: V2,
    pub burn: f32,
    /// Words fly towards this x as they burn, 0 to 1.
    pub funnel: Option<(f32, f32)>,
    pub drop: f32,
    pub lines: (usize, usize),
    pub color: [f32; 3],
    pub blue: f32,
    pub alpha: f32,
    /// Letters appear from the left, 0 to 1, over whole lines.
    pub reveal: Option<f32>,
}

impl Put {
    pub fn at(origin: V2) -> Self {
        Self { origin, burn: 0.0, funnel: None, drop: 0.0, lines: (0, usize::MAX), color: TEXT, blue: 0.0, alpha: 1.0, reveal: None }
    }
}

fn word_inst(b: &Block, x0: f32, x1: f32, line: usize, put: &Put, st: [f32; 4], dy: f32, extra: [f32; 4]) -> Inst {
    let s = b.scale;
    let m = 2.0;
    let sx0 = (b.slot[0] as f32 + PAD as f32 + x0 * s).floor() - m;
    let sx1 = (b.slot[0] as f32 + PAD as f32 + x1 * s).ceil() + m;
    let ly = (line - put.lines.0.min(line)) as f32;
    let lh = b.lines.get(line).map_or(0.0, |l| l.y1 - l.y0);
    let sy0 = b.slot[1] as f32 + PAD as f32 + b.lines.get(line).map_or(0.0, |l| l.y0) * s - m;
    let sh = lh * s + 2.0 * m;
    let ox = (put.origin.x * s).round() / s;
    let oy = (put.origin.y * s).round() / s;
    let (w, h) = ((sx1 - sx0) / s, sh / s);
    let mut left = ox + (sx0 - b.slot[0] as f32 - PAD as f32) / s;
    let top = oy + ly * lh - m / s + dy;
    let mut top = top;
    if let Some((cx, k)) = put.funnel {
        left += (cx - (left + w * 0.5)) * 0.62 * k;
        top += put.drop * k;
    }
    Inst::new(WORD, v2(left + w * 0.5, top + h * 0.5), v2(w * 0.5, h * 0.5), 0.0, put.burn)
        .with(2, [sx0, sy0, sx1 - sx0, sh])
        .with(3, st)
        .with(4, extra)
}

pub fn draw_words(f: &mut Frame, p: &Piece, put: &Put, t: f32) {
    let b = &p.block;
    for (i, w) in b.words.iter().enumerate() {
        if w.line < put.lines.0 || w.line > put.lines.1 {
            continue;
        }
        let l = p.life[i];
        let a = t - l.born;
        if a < 0.0 {
            continue;
        }
        let cool = l.firm.map_or(0.0, |tf| smooth(0.0, 0.45, t - tf));
        let heat = 0.76 + 0.24 * (-a / 0.15).exp();
        let dy = 2.0 * (1.0 - smooth(0.0, 0.14, a));
        let alpha = smooth(0.0, 0.07, a) * put.alpha;
        let reveal = put.reveal.unwrap_or(2.0);
        f.quad(word_inst(b, w.x0, w.x1, w.line, put, [heat, cool, cool, reveal], dy, [put.color[0], put.color[1], put.color[2], alpha]).with(5, [put.blue, 0.0, 0.0, 0.0]));
    }
}

/// Whole lines, firm, for cards: the letters burn in from the left.
pub fn draw_lines(f: &mut Frame, p: &Piece, put: &Put) {
    let b = &p.block;
    for (n, l) in b.lines.iter().enumerate() {
        f.quad(word_inst(b, 0.0, l.x1.max(1.0), n, put, [0.76, 1.0, 1.0, put.reveal.unwrap_or(2.0)], 0.0, [put.color[0], put.color[1], put.color[2], put.alpha]).with(5, [put.blue, 0.0, 0.0, 0.0]));
    }
}

pub struct ChipSpec {
    pub centre: V2,
    pub size: V2,
    pub radius: f32,
    pub burn: f32,
    /// Where the nearest flame is, and how strongly it lights the near edge.
    pub light: V2,
    pub strength: f32,
    pub blue: f32,
    pub flash: f32,
    pub alpha: f32,
    pub keycap: bool,
    /// Fuse progress 0 to 1, or negative for none, and where its head is relative to the centre.
    pub fuse: f32,
    pub head: V2,
}

impl ChipSpec {
    pub fn new(centre: V2, size: V2) -> Self {
        Self { centre, size, radius: 9.0, burn: 0.0, light: v2(0.0, 1.0), strength: 0.0, blue: 0.0, flash: 0.0, alpha: 0.96, keycap: false, fuse: -1.0, head: V2::ZERO }
    }
    pub fn draw(&self, f: &mut Frame) {
        let dir = (self.light - self.centre).norm();
        let m = 12.0;
        f.quad(
            Inst::new(CHIP, self.centre, self.size * 0.5 + v2(m, m), 0.0, self.burn)
                .with(2, [self.size.x, self.size.y, self.radius, self.fuse])
                .with(3, [dir.x, dir.y, self.strength, self.blue])
                .with(4, [self.flash, self.alpha, if self.keycap { 1.0 } else { 0.0 }, 0.0])
                .with(5, [self.head.x, self.head.y, 0.0, 0.0]),
        );
    }
}

/// How strongly a flame at `flame` lights a chip at `c`.
pub fn lit(c: V2, flame: V2, reach: f32) -> f32 {
    let d = (c - flame).len();
    (1.0 / (1.0 + (d / reach).powi(2))).clamp(0.0, 1.0)
}

/// A life from appearing to leaving by burning.
#[derive(Clone, Copy)]
pub struct Burn {
    pub v: f32,
    pub leaving: bool,
    pub speed_in: f32,
    pub speed_out: f32,
}

impl Burn {
    pub fn new() -> Self {
        Self { v: 1.0, leaving: false, speed_in: 1.0 / 0.22, speed_out: 1.0 / 0.32 }
    }
    pub fn step(&mut self, dt: f32) {
        if self.leaving {
            self.v = (self.v + dt * self.speed_out).min(1.0);
        } else {
            self.v = (self.v - dt * self.speed_in).max(0.0);
        }
    }
    pub fn gone(&self) -> bool {
        self.leaving && self.v >= 1.0
    }
    pub fn leave(&mut self, seconds: f32) {
        if !self.leaving {
            self.leaving = true;
            self.speed_out = 1.0 / seconds;
        }
    }
    pub fn moving(&self) -> bool {
        self.leaving || self.v > 0.0
    }
}

// ---------------------------------------------------------------- the label next to the spark, and short sentences

pub struct Label {
    pub text: String,
    pub piece: Piece,
    pub size: V2,
    pub pos: V2,
    vel: V2,
    pub burn: Burn,
    pub blue: bool,
    pub placed: bool,
}

impl Label {
    pub fn new(text: &mut Text, s: &str, face: Face, max_w: f32, t: f32, blue: bool) -> Self {
        let piece = Piece::new(text, s, face, max_w, t, 0.03);
        let size = v2(piece.block.w + 24.0, piece.block.h + 12.0 + if face.size > 14.0 { 2.0 } else { 0.0 });
        Self { text: s.to_string(), piece, size, pos: V2::ZERO, vel: V2::ZERO, burn: Burn::new(), blue, placed: false }
    }

    /// Follows its target with a soft spring, about 90 ms behind.
    pub fn follow(&mut self, target: V2, dt: f32) {
        if !self.placed {
            self.pos = target;
            self.placed = true;
        }
        let (p, v) = spring2(self.pos, self.vel, target, 24.0, dt);
        self.pos = p;
        self.vel = v;
    }

    pub fn draw(&self, f: &mut Frame, t: f32, flame: V2, strength: f32, color: [f32; 3]) {
        let c = self.pos + self.size * 0.5;
        let mut spec = ChipSpec::new(c, self.size);
        spec.burn = self.burn.v;
        spec.light = flame;
        spec.strength = strength;
        spec.blue = if self.blue { 1.0 } else { 0.0 };
        spec.draw(f);
        let mut put = Put::at(self.pos + v2(12.0, 6.0));
        put.burn = self.burn.v;
        put.color = color;
        put.blue = spec.blue;
        draw_words(f, &self.piece, &put, t);
    }
}

// ---------------------------------------------------------------- what the user is saying

pub struct Heard {
    pub piece: Piece,
    tokens: Vec<String>,
    text: String,
    pub done_at: Option<f32>,
    pub burn: Burn,
    pub size: V2,
    pub pos: V2,
    pub vel: V2,
    pub fed: bool,
    first_line: usize,
}

const FEED_AFTER: f32 = 1.2;
const FEED_TIME: f32 = 0.45;

impl Heard {
    pub fn new() -> Self {
        Self { piece: Piece { block: Block { slot: [0; 4], w: 0.0, h: 0.0, words: vec![], lines: vec![], scale: 1.0 }, life: vec![] }, tokens: vec![], text: String::new(), done_at: None, burn: Burn::new(), size: V2::ZERO, pos: V2::ZERO, vel: V2::ZERO, fed: false, first_line: 0 }
    }

    pub fn set(&mut self, text: &mut Text, firm: &str, loose: &str, done: bool, t: f32) {
        let toks: Vec<String> = firm.split_whitespace().chain(loose.split_whitespace()).map(str::to_string).collect();
        let nfirm = firm.split_whitespace().count();
        let joined = toks.join(" ");
        if joined != self.text {
            let old: Vec<(String, Life)> = self.tokens.iter().cloned().zip(self.piece.life.iter().copied()).collect();
            if !self.piece.block.lines.is_empty() {
                text.free(&self.piece.block);
            }
            let block = text.block(&joined, WORDS, 692.0);
            let life = toks.iter().enumerate().map(|(i, w)| old.get(i).filter(|o| &o.0 == w).map_or(Life { born: t, firm: None }, |o| o.1)).collect();
            self.piece = Piece { block, life };
            self.tokens = toks;
            self.text = joined;
            let n = self.piece.block.lines.len();
            self.first_line = n.saturating_sub(2);
            let shown = &self.piece.block.lines[self.first_line..];
            let wide = shown.iter().map(|l| l.x1).fold(0.0, f32::max);
            // steps of 40 keep the chip from changing its width with every word
            self.size = v2((((wide + 28.0) / 40.0).ceil() * 40.0).clamp(96.0, 720.0), shown.len() as f32 * WORDS.line + 18.0);
            self.burn.leaving = false;
        }
        for (i, l) in self.piece.life.iter_mut().enumerate() {
            if i < nfirm && l.firm.is_none() {
                l.firm = Some(t);
            }
        }
        if done {
            self.done_at.get_or_insert(t);
        } else {
            self.done_at = None;
        }
    }

    pub fn empty(&self) -> bool {
        self.text.is_empty()
    }

    pub fn step(&mut self, dt: f32, t: f32, parts: &mut Particles, rng: &mut Rng, hearth: V2, calm: bool) {
        self.burn.step(dt);
        if let Some(d) = self.done_at {
            let k = (t - d - FEED_AFTER) / FEED_TIME;
            if k > 0.0 && !calm && rng.next() < dt * 60.0 {
                let p = self.pos + v2(rng.range(0.0, self.size.x), self.size.y);
                parts.spawn(Part::ember(p, (hearth - p).norm() * 220.0, rng.range(0.25, 0.4), 1.5, 1.0));
            }
            if k >= 1.0 {
                self.fed = true;
            }
        }
    }

    pub fn draw(&self, f: &mut Frame, t: f32, flame: V2, strength: f32, blue: f32) {
        if self.text.is_empty() {
            return;
        }
        let mut e = 0.0;
        if let Some(d) = self.done_at {
            let k = ((t - d - FEED_AFTER) / FEED_TIME).clamp(0.0, 1.0);
            e = k * k;
        }
        let shift = v2(0.0, 46.0 * e);
        let c = self.pos + self.size * 0.5 + shift;
        let mut spec = ChipSpec::new(c, self.size);
        spec.burn = self.burn.v.max(e);
        spec.light = flame;
        spec.strength = strength;
        spec.blue = blue;
        spec.draw(f);
        let mut put = Put::at(self.pos + v2(14.0, 9.0) - v2(0.0, 0.0));
        put.origin = put.origin + shift * 0.0;
        put.burn = self.burn.v.max(e);
        put.funnel = Some((self.pos.x + self.size.x * 0.5, e));
        put.drop = 52.0;
        put.lines = (self.first_line, usize::MAX);
        draw_words(f, &self.piece, &put, t);
    }
}

// ---------------------------------------------------------------- the fuse

pub struct Fuse {
    pub act: Piece,
    pub esc: Piece,
    pub cancel: Piece,
    pub size: V2,
    left0: f32,
    t_call: f32,
    total: f32,
    pub burn: Burn,
    /// Some(done) once it is over, and when.
    pub end: Option<(bool, f32)>,
    pub pos: V2,
    ended_fx: bool,
}

pub fn cancel_word(l: Lang) -> &'static str {
    match l {
        Lang::Ru => "отменить",
        Lang::Uk => "скасувати",
        Lang::En => "cancel",
    }
}

impl Fuse {
    pub fn new(text: &mut Text, doing: &str, lang: Lang, left: f32, total: f32, t: f32) -> Self {
        let act = Piece::new(text, doing, UI, 420.0, t, 0.02);
        let esc = Piece::new(text, "Esc", LABEL, 60.0, t, 0.0);
        let cancel = Piece::new(text, cancel_word(lang), LABEL, 120.0, t, 0.0);
        let w = 14.0 + act.block.w + 16.0 + 2.0 * (esc.block.w + 12.0) + 4.0 + 10.0 + cancel.block.w + 14.0;
        // One line gives 40, a long message takes as many as it needs.
        Self { size: v2(w, act.block.h + 18.0), act, esc, cancel, left0: left, t_call: t, total, burn: Burn::new(), end: None, pos: V2::ZERO, ended_fx: false }
    }

    pub fn update(&mut self, left: f32, total: f32, t: f32) {
        self.left0 = left;
        self.total = total;
        self.t_call = t;
    }

    pub fn progress(&self, t: f32) -> f32 {
        if let Some((done, t0)) = self.end {
            if done {
                return 1.0;
            }
            let _ = t0;
        }
        let left = (self.left0 - (t - self.t_call)).max(0.0);
        if self.total <= 0.0 { 1.0 } else { (1.0 - left / self.total).clamp(0.0, 1.0) }
    }

    pub fn finish(&mut self, done: bool, t: f32) {
        if self.end.is_none() {
            let p = self.progress(t);
            self.left0 = (1.0 - p) * self.total;
            self.t_call = t;
            self.end = Some((done, t));
        }
    }

    fn head(&self, p: f32) -> V2 {
        let hs = self.size * 0.5;
        let r = 12.0f32;
        let (a, b) = (hs.x - r, hs.y - r);
        let total = 4.0 * a + 4.0 * b + TAU_F * r;
        let mut s = p * total;
        let hp = 0.5 * std::f32::consts::PI * r;
        let seg = [2.0 * a, hp, 2.0 * b, hp, 2.0 * a, hp, 2.0 * b, hp];
        let mut i = 0;
        while i < 7 && s > seg[i] {
            s -= seg[i];
            i += 1;
        }
        let corner = |cx: f32, cy: f32, a0: f32| v2(cx + r * (a0 + s / r).cos(), cy + r * (a0 + s / r).sin());
        match i {
            0 => v2(-a + s, -hs.y),
            1 => corner(a, -b, -std::f32::consts::FRAC_PI_2),
            2 => v2(hs.x, -b + s),
            3 => corner(a, b, 0.0),
            4 => v2(a - s, hs.y),
            5 => corner(-a, b, std::f32::consts::FRAC_PI_2),
            6 => v2(-hs.x, b - s),
            _ => corner(-a, -b, std::f32::consts::PI),
        }
    }

    pub fn step(&mut self, dt: f32, t: f32, parts: &mut Particles, rng: &mut Rng, calm: bool) {
        self.burn.step(dt);
        if self.end.is_none() {
            let p = self.progress(t);
            if !calm && p < 1.0 && rng.next() < dt * 50.0 {
                let h = self.pos + self.size * 0.5 + self.head(p);
                parts.spawn(Part::spark(h, v2(rng.range(-60.0, 60.0), -rng.range(60.0, 170.0)), rng.range(0.2, 0.45), 0.9, 1.0));
            }
            if p >= 1.0 {
                self.finish(true, t);
            }
        } else if let Some((done, t0)) = self.end {
            if !self.ended_fx {
                self.ended_fx = true;
                let h = self.pos + self.size * 0.5 + self.head(self.progress(t0));
                if !done && !calm {
                    for k in 0..7 {
                        parts.spawn(Part::smoke(h + v2(rng.range(-3.0, 3.0), -k as f32), v2(rng.range(-14.0, 14.0), -rng.range(30.0, 80.0)), rng.range(0.7, 1.1), rng.range(5.0, 9.0), rng.next() * 9.0));
                    }
                }
            }
            if !done {
                self.burn.leave(0.55);
                if !calm && rng.next() < dt * 70.0 {
                    let p = self.pos + v2(rng.range(0.0, self.size.x), self.size.y * 0.8);
                    parts.spawn(Part::ember(p, v2(rng.range(-20.0, 20.0), rng.range(20.0, 80.0)), rng.range(0.4, 0.8), 1.6, 0.8));
                }
            } else {
                // flash once, then go
                if t - t0 > 0.12 {
                    self.burn.leave(0.3);
                }
            }
        }
    }

    pub fn draw(&self, f: &mut Frame, t: f32, flame: V2, strength: f32) {
        let c = self.pos + self.size * 0.5;
        let p = self.progress(t);
        let mut spec = ChipSpec::new(c, self.size);
        spec.burn = self.burn.v;
        spec.light = flame;
        spec.strength = strength;
        spec.fuse = if matches!(self.end, Some((false, _))) { -1.0 } else { p };
        spec.head = self.head(p);
        if let Some((true, t0)) = self.end {
            spec.flash = (1.0 - ((t - t0) / 0.16)).clamp(0.0, 1.0);
        }
        spec.draw(f);
        let mut put = Put::at(self.pos + v2(14.0, 9.0));
        put.burn = self.burn.v;
        draw_words(f, &self.act, &put, t);
        let mut x = self.pos.x + 14.0 + self.act.block.w + 16.0;
        for _ in 0..2 {
            let w = self.esc.block.w + 12.0;
            let mut cap = ChipSpec::new(v2(x + w * 0.5, c.y), v2(w, 22.0));
            cap.radius = 6.0;
            cap.keycap = true;
            cap.burn = self.burn.v;
            cap.light = flame;
            cap.strength = strength * 0.5;
            cap.draw(f);
            let mut put = Put::at(v2(x + 6.0, c.y - 9.0));
            put.burn = self.burn.v;
            draw_words(f, &self.esc, &put, t);
            x += w + 4.0;
        }
        let mut put = Put::at(v2(x + 6.0, c.y - 9.0));
        put.burn = self.burn.v;
        put.color = ASH;
        draw_words(f, &self.cancel, &put, t);
    }
}

const TAU_F: f32 = std::f32::consts::TAU;

// ---------------------------------------------------------------- answers

pub struct Answer {
    pub id: String,
    pub piece: Piece,
    pub size: V2,
    pub y: f32,
    vy: f32,
    pub burn: Burn,
    t0: f32,
    placed: bool,
}

impl Answer {
    pub fn new(text: &mut Text, id: &str, s: &str, t: f32) -> Self {
        let mut piece = Piece::new(text, s, UI, 392.0, t, 0.0);
        piece.life.iter_mut().for_each(|l| l.firm = Some(l.born));
        let size = v2((piece.block.w + 28.0).max(120.0), piece.block.h + 24.0);
        Self { id: id.to_string(), piece, size, y: 0.0, vy: 0.0, burn: Burn::new(), t0: t, placed: false }
    }

    pub fn follow(&mut self, target: f32, dt: f32) {
        if !self.placed {
            self.y = target + 20.0;
            self.placed = true;
        }
        let (y, v) = spring(self.y, self.vy, target, 16.0, dt);
        self.y = y;
        self.vy = v;
    }

    pub fn draw(&self, f: &mut Frame, t: f32, screen: V2, flame: V2) {
        let pos = v2(screen.x - 24.0 - self.size.x, self.y);
        let mut spec = ChipSpec::new(pos + self.size * 0.5, self.size);
        spec.radius = 12.0;
        spec.burn = self.burn.v;
        spec.light = flame;
        spec.strength = 0.0;
        spec.draw(f);
        let mut put = Put::at(pos + v2(14.0, 12.0));
        put.burn = self.burn.v;
        put.reveal = Some(((t - self.t0 - 0.1) / 0.25).clamp(0.0, 1.0));
        draw_lines(f, &self.piece, &put);
    }
}
