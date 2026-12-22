//! The hearth: bottom centre of the screen, the whole face of the product. Flame, coals, eyes.

use super::math::*;
use std::f32::consts::TAU;
use super::{Frame, HEARTH, Inst, WAVE};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mood {
    Off,
    Listening,
    Thinking,
    Working,
    Waiting,
    Needs,
}

struct Wave {
    t0: f32,
    blue: f32,
}

pub struct Hearth {
    pub mood: Mood,
    /// Loudness of the voice, smoothed.
    level: f32,
    level_raw: f32,
    h: f32,
    h_v: f32,
    width: f32,
    unrest: f32,
    white: f32,
    spin: f32,
    bed: f32,
    blue: f32,
    eyes: f32,
    look: V2,
    blink: f32,
    next_blink: f32,
    flare: f32,
    breath: f32,
    presence: f32,
    waves: Vec<Wave>,
    t: f32,
    pub calm: bool,
    /// Where the spark is, for the eyes.
    pub spark: Option<V2>,
    stopped: f32,
    open: f32,
    wake: f32,
}

impl Hearth {
    pub fn new() -> Self {
        Self {
            mood: Mood::Off,
            level: 0.0,
            level_raw: 0.0,
            h: 0.0,
            h_v: 0.0,
            width: 1.0,
            unrest: 0.3,
            white: 0.0,
            spin: 0.0,
            bed: 0.0,
            blue: 0.0,
            eyes: 0.0,
            look: V2::ZERO,
            blink: 0.0,
            next_blink: 2.0,
            flare: 0.0,
            breath: 1.0,
            presence: 0.0,
            waves: Vec::new(),
            t: 0.0,
            calm: false,
            spark: None,
            stopped: 0.0,
            open: 1.0,
            wake: 0.0,
        }
    }

    pub fn set(&mut self, mood: Mood) {
        if mood == self.mood {
            return;
        }
        if self.mood == Mood::Off && mood != Mood::Off {
            self.waves.push(Wave { t0: self.t, blue: if mood == Mood::Needs { 1.0 } else { 0.0 } });
            self.h = 4.0;
            self.h_v = 200.0;
        }
        if mood == Mood::Needs {
            self.waves.push(Wave { t0: self.t, blue: 1.0 });
        }
        if self.mood == Mood::Waiting && mood != Mood::Off {
            self.wake = 1.0;
        }
        self.mood = mood;
    }

    pub fn level(&mut self, v: f32) {
        self.level_raw = v.clamp(0.0, 1.0);
    }

    pub fn flare(&mut self) {
        self.flare = 1.0;
    }

    /// Everything goes out in 160 ms.
    pub fn snuff(&mut self) {
        self.mood = Mood::Off;
        self.stopped = 0.16;
        self.h_v = -600.0;
    }

    pub fn visible(&self) -> bool {
        self.presence > 0.003 || self.mood != Mood::Off || !self.waves.is_empty()
    }

    pub fn animating(&self) -> Option<bool> {
        // Some(true): needs full rate; Some(false): slow is enough; None: nothing changes
        if !self.visible() {
            return None;
        }
        let fast = self.mood == Mood::Listening || self.mood == Mood::Thinking || self.mood == Mood::Needs || !self.waves.is_empty() || self.presence < 0.99 || self.flare > 0.01 || self.stopped > 0.0;
        if fast {
            return Some(true);
        }
        if self.calm && self.mood == Mood::Waiting {
            return None;
        }
        Some(false)
    }

    /// The top of the flame, where a drop tears off.
    pub fn top(&self, size: V2) -> V2 {
        v2(size.x * 0.5, size.y - self.h.max(self.bed) * 0.85 - 6.0)
    }

    pub fn step(&mut self, dt: f32, t: f32) {
        self.t = t;
        let (th, tw, tun, twhite, tspin, tbed, teyes, tblue, tlook) = match self.mood {
            Mood::Off => (0.0, 1.0, 0.3, 0.0, 0.0, 0.0, 0.0, 0.0, V2::ZERO),
            Mood::Listening => (62.0 * (0.85 + 0.6 * self.level), 1.0, 0.16 + 0.85 * self.level, 0.05 + 0.4 * self.level, 0.0, 0.0, 1.0, 0.0, v2(0.0, -1.0)),
            Mood::Thinking => (80.0, 0.6, 0.12, 0.7, 2.3, 0.0, 0.85, 0.0, v2(0.0, -2.0)),
            Mood::Working => (0.0, 1.0, 0.3, 0.0, 0.0, 24.0, 0.0, 0.0, V2::ZERO),
            Mood::Waiting => (0.0, 1.0, 0.3, 0.0, 0.0, 22.0, 0.0, 0.0, V2::ZERO),
            Mood::Needs => (58.0, 0.95, 0.2, 0.25, 0.0, 0.0, 1.0, 1.0, v2(0.0, 3.0)),
        };
        self.level = damp(self.level, self.level_raw, 30.0, dt);
        // the flame stands up with a little overshoot, and falls fast
        let w = if self.stopped > 0.0 { 70.0 } else { 30.0 };
        let z = if th > self.h { 0.5 } else { 1.0 };
        let a = -w * w * (self.h - th) - 2.0 * z * w * self.h_v;
        self.h_v += a * dt;
        self.h = (self.h + self.h_v * dt).max(0.0);
        if self.stopped > 0.0 {
            self.stopped -= dt;
        }
        self.width = damp(self.width, tw, 14.0, dt);
        self.unrest = damp(self.unrest, tun, 18.0, dt);
        self.white = damp(self.white, twhite, 10.0, dt);
        self.spin = damp(self.spin, tspin, 6.0, dt);
        self.bed = damp(self.bed, tbed, if self.stopped > 0.0 { 40.0 } else { 12.0 }, dt);
        self.blue = damp(self.blue, tblue, 9.0, dt);
        self.flare *= (-dt / 0.22).exp();
        // eyes: blink now and then, follow the spark while working
        let look = tlook;
        self.look = v2(damp(self.look.x, look.x, 14.0, dt), damp(self.look.y, look.y, 14.0, dt));
        if self.t > self.next_blink && self.blink <= 0.0 {
            self.blink = 0.15;
            self.next_blink = self.t + 2.2 + ((self.t * 7.31).sin().abs()) * 3.0;
        }
        let open = if self.blink > 0.0 {
            let k = 1.0 - self.blink / 0.15;
            ((k * 2.0 - 1.0).abs()).clamp(0.0, 1.0)
        } else {
            1.0
        };
        if self.blink > 0.0 {
            self.blink -= dt;
        }
        self.eyes = damp(self.eyes, teyes, 28.0, dt);
        self.wake *= (-dt / 0.25).exp();
        // coals breathe every 4 s; calm mode keeps them still
        let target = if self.calm { 0.8 } else { 0.78 + 0.22 * (t * TAU / 4.0 - 1.57).sin() };
        self.breath = target;
        let want = if self.mood == Mood::Off { 0.0 } else { 1.0 };
        self.presence = damp(self.presence, want, 20.0, dt);
        if self.mood == Mood::Off && self.h < 0.5 && self.bed < 0.5 {
            self.presence = 0.0;
        }
        self.waves.retain(|w| t - w.t0 < 0.9);
        self.open = open;
    }
}

impl Hearth {
    pub fn draw(&self, f: &mut Frame, size: V2, t: f32) {
        for w in &self.waves {
            let age = t - w.t0;
            let k = (age / 0.9).clamp(0.0, 1.0);
            let r = (age / 0.75).clamp(0.0, 1.0).powf(0.7) * size.x * 0.5;
            let a = (1.0 - k).powf(1.3) * smooth(0.0, 0.04, age);
            f.quad(
                Inst::new(WAVE, v2(size.x * 0.5, size.y - 32.0), v2(size.x * 0.5, 32.0), 0.0, 0.0)
                    .with(2, [r, 40.0 + 120.0 * k, 0.9 - 0.3 * k, a])
                    .with(3, [w.blue, 0.0, 0.0, 0.0]),
            );
        }
        if self.presence < 0.003 {
            return;
        }
        let breath = if self.mood == Mood::Off { 1.0 } else { self.breath };
        let h = self.h.max(0.0);
        let wd = 25.0 * self.width * (1.0 + 0.18 * self.level);
        let bedw = 66.0;
        let hx = (wd * 2.6).max(if self.bed > 0.5 { bedw * 1.12 } else { 0.0 }) + 18.0;
        let hy = (h * 1.28).max(self.bed * 1.5).max(34.0) + 10.0;
        let eyes = self.eyes * self.open;
        let _ = &self.spark;
        f.quad(
            Inst::new(HEARTH, v2(size.x * 0.5, size.y - hy), v2(hx, hy), 0.0, 0.0)
                .with(2, [h, wd, self.unrest, self.level])
                .with(3, [self.blue, self.spin, self.white, self.bed])
                .with(4, [eyes, self.look.x, self.look.y, self.flare])
                .with(5, [breath, bedw, self.wake, self.presence.min(1.0)]),
        );
    }
}
