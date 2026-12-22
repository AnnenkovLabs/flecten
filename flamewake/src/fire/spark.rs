//! The spark: the agent's own pointer, a blade of fire whose tip is exactly the point it clicks.

use super::math::*;
use std::f32::consts::{PI, TAU};
use super::particles::{Part, Particles};
use super::{BLADE, Frame, Inst, RING};
use std::collections::VecDeque;

pub const LEN: f32 = 30.0;
const REST_AXIS: V2 = v2(0.34, 0.94);
const TRAIL: f32 = 0.14;
const MAX_RIBBON: f32 = 320.0;

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Hidden,
    /// No real pointer yet: a spring carries the tip.
    Free,
    /// The tip is the real pointer, plus a short offset that dies out so nothing jumps.
    Pointer,
    /// Flying back into the hearth along an arc.
    Home { t0: f32, from: V2, bulge: V2, to: V2 },
}

struct Ring {
    at: V2,
    t0: f32,
}

pub struct Spark {
    mode: Mode,
    pub tip: V2,
    real: V2,
    off: V2,
    off_v: V2,
    free_v: V2,
    target: V2,
    hist: VecDeque<(f32, V2)>,
    pub vel: V2,
    prev_vel: V2,
    axis: f32,
    axis_v: f32,
    shed: u8,
    stretch: f32,
    stretch_v: f32,
    flat: f32,
    flat_v: f32,
    press_until: f32,
    pub held: bool,
    coal: f32,
    pub boost: f32,
    drop: f32,
    pub alpha: f32,
    burn: f32,
    phase: f32,
    drip: f32,
    rings: Vec<Ring>,
    /// Set when the spark has flown into the hearth, so the hearth can flare once.
    pub swallowed: bool,
    pub waiting: bool,
}

impl Spark {
    pub fn new() -> Self {
        Self {
            mode: Mode::Hidden,
            tip: V2::ZERO,
            real: V2::ZERO,
            off: V2::ZERO,
            off_v: V2::ZERO,
            free_v: V2::ZERO,
            target: V2::ZERO,
            hist: VecDeque::new(),
            vel: V2::ZERO,
            prev_vel: V2::ZERO,
            axis: REST_AXIS.y.atan2(REST_AXIS.x),
            axis_v: 0.0,
            shed: 0,
            stretch: 0.0,
            stretch_v: 0.0,
            flat: 0.0,
            flat_v: 0.0,
            press_until: 0.0,
            held: false,
            coal: 0.0,
            boost: 0.0,
            drop: 0.0,
            alpha: 1.0,
            burn: 0.0,
            phase: 0.0,
            drip: 0.0,
            rings: Vec::new(),
            swallowed: false,
            waiting: false,
        }
    }

    pub fn shown(&self) -> bool {
        self.mode != Mode::Hidden
    }


    /// Tears off the hearth as a drop and hovers.
    pub fn tear_off(&mut self, from: V2, hover: V2) {
        if self.mode == Mode::Hidden || matches!(self.mode, Mode::Home { .. }) {
            self.tip = from;
            self.free_v = v2(0.0, -260.0);
            self.drop = 1.0;
            self.burn = 0.0;
            self.hist.clear();
            self.stretch = 0.0;
            self.swallowed = false;
        }
        self.mode = Mode::Free;
        self.target = hover;
    }

    pub fn lean(&mut self, to: V2, from: V2) {
        if self.mode == Mode::Hidden || matches!(self.mode, Mode::Home { .. }) {
            self.tear_off(from, to);
        } else {
            if self.mode == Mode::Pointer {
                self.free_v = self.vel;
            }
            self.mode = Mode::Free;
        }
        self.target = to;
    }

    pub fn pointer(&mut self, p: V2, at: f32, hearth: V2) {
        if self.mode == Mode::Hidden || matches!(self.mode, Mode::Home { .. }) {
            self.tear_off(hearth, p);
        }
        if self.mode == Mode::Free {
            self.off = self.tip - p;
            self.off_v = self.free_v;
            self.mode = Mode::Pointer;
        }
        self.real = p;
        self.tip = p + self.off;
        self.push(at, self.tip);
    }

    fn push(&mut self, at: f32, p: V2) {
        if self.hist.back().is_none_or(|b| at >= b.0) {
            self.hist.push_back((at, p));
        }
        while self.hist.front().is_some_and(|f| f.0 < at - 0.4) {
            self.hist.pop_front();
        }
    }

    /// The tip as it was `ago` seconds before `t`.
    fn at(&self, t: f32, ago: f32) -> V2 {
        let when = t - ago;
        let mut prev: Option<&(f32, V2)> = None;
        for s in &self.hist {
            if s.0 >= when {
                return match prev {
                    Some(p) if s.0 > p.0 => p.1.lerp(s.1, (when - p.0) / (s.0 - p.0)),
                    _ => s.1,
                };
            }
            prev = Some(s);
        }
        self.tip
    }

    pub fn home(&mut self, t: f32, to: V2) {
        if self.mode == Mode::Hidden || matches!(self.mode, Mode::Home { .. }) {
            return;
        }
        let d = to - self.tip;
        let bulge = d.perp().norm() * (d.len() * 0.28) + v2(0.0, -d.len() * 0.12);
        self.mode = Mode::Home { t0: t, from: self.tip, bulge, to };
        self.held = false;
    }

    pub fn press(&mut self, down: bool, t: f32, parts: &mut Particles, rng: &mut Rng, calm: bool) {
        if self.mode == Mode::Hidden {
            return;
        }
        if down {
            self.held = true;
            self.press_until = t + 0.09;
            self.rings.push(Ring { at: self.tip, t0: t });
            if !calm {
                for _ in 0..5 {
                    let a = rng.range(0.0, TAU);
                    parts.spawn(Part::spark(self.tip, v2(a.cos(), a.sin()) * rng.range(60.0, 220.0), rng.range(0.18, 0.4), 1.1, 0.95));
                }
            }
        } else {
            self.held = false;
        }
    }

    pub fn typed(&mut self, n: usize, parts: &mut Particles, rng: &mut Rng, calm: bool) {
        if self.mode == Mode::Hidden {
            return;
        }
        self.boost = 1.0;
        if calm {
            return;
        }
        let k = n.clamp(2, 5);
        for _ in 0..k {
            parts.spawn(Part::spark(self.tip + v2(rng.range(-3.0, 3.0), 0.0), v2(rng.range(-70.0, 70.0), -rng.range(150.0, 330.0)), rng.range(0.35, 0.7), 1.0, 1.0));
        }
    }

    pub fn scrolled(&mut self, d: V2, parts: &mut Particles, rng: &mut Rng, calm: bool) {
        if self.mode == Mode::Hidden {
            return;
        }
        self.boost = self.boost.max(0.6);
        if !calm {
            for _ in 0..3 {
                parts.spawn(Part::spark(self.tip + v2(rng.range(-5.0, 5.0), rng.range(-5.0, 5.0)), v2(rng.range(-30.0, 30.0), -d.y.signum() * rng.range(120.0, 240.0)), rng.range(0.25, 0.5), 0.9, 1.0));
            }
        }
    }

    pub fn clear(&mut self) {
        *self = Self::new();
    }

    /// Fast moving things need frames, and so does anything still settling.
    pub fn moving(&self) -> bool {
        match self.mode {
            Mode::Hidden => false,
            Mode::Free => true,
            Mode::Pointer => self.off.len() > 0.05 || self.vel.len() > 2.0 || self.flat.abs() > 0.002 || self.boost > 0.01 || self.held || !self.rings.is_empty() || self.stretch.abs() > 0.01 || self.stretch_v.abs() > 0.05 || self.axis_v.abs() > 0.01,
            Mode::Home { .. } => true,
        }
    }

    pub fn step(&mut self, dt: f32, t: f32, parts: &mut Particles, rng: &mut Rng, calm: bool) {
        if self.mode == Mode::Hidden {
            return;
        }
        self.phase += dt;
        match self.mode {
            Mode::Free => {
                let (p, v) = spring2(self.tip, self.free_v, self.target, 11.0, dt);
                self.tip = p;
                self.free_v = v;
                // the drop opens into a blade as it leaves
                let d = damp(self.drop, 0.0, 12.0, dt);
                self.drop = if (self.tip - self.target).len() < 400.0 && self.tip.y < self.target.y + 400.0 { d } else { self.drop };
                self.push(t, self.tip);
            }
            Mode::Pointer => {
                let (o, ov) = spring2(self.off, self.off_v, V2::ZERO, 48.0, dt);
                self.off = o;
                self.off_v = ov;
                if self.off.len() < 0.02 && self.off_v.len() < 1.0 {
                    self.off = V2::ZERO;
                    self.off_v = V2::ZERO;
                }
                self.tip = self.real + self.off;
                let d = damp(self.drop, 0.0, 16.0, dt);
                self.drop = d;
                self.push(t, self.tip);
            }
            Mode::Home { t0, from, bulge, to } => {
                let k = ((t - t0) / 0.42).clamp(0.0, 1.0);
                let e = k * k * (3.0 - 2.0 * k);
                let a = from.lerp(to, e);
                self.tip = a + bulge * (4.0 * e * (1.0 - e));
                self.drop = smooth(0.35, 0.85, k);
                self.push(t, self.tip);
                if k >= 1.0 {
                    self.mode = Mode::Hidden;
                    self.swallowed = true;
                    return;
                }
            }
            _ => {}
        }

        // velocity over the last 22 ms
        let back = self.at(t, 0.022);
        self.prev_vel = self.vel;
        self.vel = (self.tip - back) * (1.0 / 0.022);
        let speed = self.vel.len();

        // the tongue streams back behind the flight; the tip stays where it is
        let k = smooth(120.0, 1200.0, speed);
        let rest = REST_AXIS.norm();
        let want = if speed > 60.0 { rest.lerp(-self.vel.norm(), k).norm() } else { rest };
        let want_a = want.y.atan2(want.x);
        let mut da = want_a - self.axis;
        while da > PI {
            da -= TAU;
        }
        while da < -PI {
            da += TAU;
        }
        if speed > 500.0 {
            // in flight the tip leads: the axis follows the opposite of the velocity almost at once
            self.axis += da * (1.0 - (-70.0 * dt).exp());
            self.axis_v = 0.0;
        } else {
            // swings back to rest in about 120 ms with one soft overshoot
            let (w0, z) = (36.0f32, 0.5f32);
            let e = -da;
            self.axis_v += (-w0 * w0 * e - 2.0 * z * w0 * self.axis_v) * dt;
            self.axis = want_a + e + self.axis_v * dt;
        }
        // length times 1 + speed/900, at most five times
        let want_s = (speed / 900.0).min(4.0);
        if want_s > self.stretch {
            self.stretch = damp(self.stretch, want_s, 45.0, dt);
            self.stretch_v = 0.0;
        } else {
            let (w0, z) = (34.0f32, 0.55f32);
            self.stretch_v += (-w0 * w0 * (self.stretch - want_s) - 2.0 * z * w0 * self.stretch_v) * dt;
            self.stretch = (self.stretch + self.stretch_v * dt).max(-0.12);
        }

        // press: flatten, hold, spring back once
        let target_flat = if self.held || t < self.press_until { 1.0 } else { 0.0 };
        let (f, fv) = if target_flat > self.flat {
            (damp(self.flat, target_flat, 70.0, dt), 0.0)
        } else {
            // underdamped: one overshoot on release
            let w0 = 44.0f32;
            let z = 0.38f32;
            let a = -w0 * w0 * (self.flat - target_flat) - 2.0 * z * w0 * self.flat_v;
            let fv = self.flat_v + a * dt;
            (self.flat + fv * dt, fv)
        };
        self.flat = f;
        self.flat_v = fv;
        if self.flat.abs() < 0.001 && self.flat_v.abs() < 0.01 && target_flat == 0.0 {
            self.flat = 0.0;
            self.flat_v = 0.0;
        }
        self.coal = damp(self.coal, if self.waiting { 1.0 } else { 0.0 }, 9.0, dt);
        self.boost *= (-dt / 0.12).exp();
        if self.boost < 0.005 {
            self.boost = 0.0;
        }
        self.rings.retain(|r| t - r.t0 < 0.26);

        if calm {
            return;
        }
        // a few small round embers fall off a flight, then they are gone
        if speed < 300.0 {
            self.shed = 0;
        } else if speed > 1500.0 && self.shed < 7 && rng.next() < (dt * 60.0).min(1.0) {
            self.shed += 1;
            let p = self.at(t, rng.range(0.0, 0.05));
            parts.spawn(Part::ember(p, v2(rng.range(-40.0, 40.0), rng.range(-40.0, 10.0)), rng.range(0.14, 0.24), rng.range(1.0, 1.5), 1.0));
        }
        // while held it drips embers
        if self.held {
            self.drip += dt * 13.0;
            while self.drip > 1.0 {
                self.drip -= 1.0;
                let tail = self.tip + v2(self.axis.cos(), self.axis.sin()) * (LEN * 0.8);
                parts.spawn(Part::ember(tail, v2(rng.range(-12.0, 12.0), rng.range(10.0, 50.0)), rng.range(0.5, 0.9), rng.range(1.3, 2.0), 0.85));
            }
        }
    }

    pub fn draw(&self, f: &mut Frame, t: f32, dt: f32, calm: bool, size: V2) {
        if self.mode == Mode::Hidden {
            return;
        }
        let a = v2(self.axis.cos(), self.axis.sin());
        let sf = if calm { 0.0 } else { self.stretch };
        let stretch = (sf / 4.0).clamp(0.0, 1.0);
        let len = LEN * (1.0 + sf);
        let width = 5.2 / (1.0 + sf.max(0.0)).sqrt();
        let bend = 0.15 * (1.0 - 0.6 * stretch);
        // the path flown during the shutter, relative to the tip
        let shutter = (1.0f32 / 90.0).max(dt * 0.9);
        let speed = self.vel.len();
        let blur = !calm && speed > 220.0;
        let mut pts = [V2::ZERO; 8];
        let mut lo = V2::ZERO;
        let mut hi = V2::ZERO;
        if blur {
            for (k, p) in pts.iter_mut().enumerate() {
                let ago = shutter * (1.0 - k as f32 / 7.0);
                *p = self.at(t, ago) - self.tip;
                lo = v2(lo.x.min(p.x), lo.y.min(p.y));
                hi = v2(hi.x.max(p.x), hi.y.max(p.y));
            }
        }
        let tail = a * (len * 1.05);
        let m = 9.0;
        lo = v2(lo.x.min(tail.x - width * 3.0).min(-m), lo.y.min(tail.y - width * 3.0).min(-m));
        hi = v2(hi.x.max(tail.x + width * 3.0).max(m), hi.y.max(tail.y + width * 3.0).max(m));
        lo = lo - v2(m, m);
        hi = hi + v2(m, m);
        let half = (hi - lo) * 0.5;
        let centre = self.tip + (lo + hi) * 0.5;
        let tip_rel = -(lo + hi) * 0.5;
        let _ = size;
        let mut inst = Inst::new(BLADE, centre, half, 0.0, self.burn)
            .with(2, [len, width, bend, self.coal])
            .with(3, [tip_rel.x, tip_rel.y, a.x, a.y])
            .with(4, [self.boost, self.flat, if self.held { 1.0 } else { 0.0 }, self.phase])
            .with(5, [stretch, if blur { 0.85 } else { 0.0 }, self.drop, self.alpha]);
        for j in 0..4 {
            inst = inst.with(6 + j, [pts[2 * j].x, pts[2 * j].y, pts[2 * j + 1].x, pts[2 * j + 1].y]);
        }
        f.quad(inst);
    }

    /// The ribbon of flame along the last 140 ms of the real path, at most 320 px long.
    pub fn ribbon(&self, f: &mut Frame, t: f32) {
        if self.mode == Mode::Hidden || self.hist.len() < 2 {
            return;
        }
        let mut pts: Vec<(V2, f32)> = vec![(self.tip, 0.0)];
        let mut len = 0.0;
        for s in self.hist.iter().rev() {
            let age = t - s.0;
            if age <= 0.0005 {
                continue;
            }
            let (last, la) = *pts.last().unwrap();
            let seg = (last - s.1).len();
            if age > TRAIL || len + seg > MAX_RIBBON {
                // the cut end is interpolated so it does not pop
                let k = ((TRAIL - la) / (age - la)).min((MAX_RIBBON - len) / seg.max(1e-3)).clamp(0.0, 1.0);
                pts.push((last.lerp(s.1, k), mix(la, age, k)));
                break;
            }
            if seg < 0.4 {
                continue;
            }
            len += seg;
            pts.push((s.1, age));
        }
        if pts.len() < 2 || len < 5.0 {
            return;
        }
        let dense = smooth_path(&pts, 4.0);
        let mut rows: Vec<[super::Vert; 2]> = Vec::with_capacity(dense.len());
        let mut along = 0.0;
        for (i, (p, age)) in dense.iter().enumerate() {
            if i > 0 {
                along += (*p - dense[i - 1].0).len();
            }
            let k = (age / TRAIL).max(along / MAX_RIBBON).clamp(0.0, 1.0);
            // a mitred join: the normal is the mean of both neighbouring directions
            let a = if i > 0 { (*p - dense[i - 1].0).norm() } else { V2::ZERO };
            let b = if i + 1 < dense.len() { (dense[i + 1].0 - *p).norm() } else { V2::ZERO };
            let n = (a + b).norm().perp();
            let hw = 5.0 * (1.0 - k).powf(1.3) + 0.15;
            let m = hw + 5.0;
            let mk = |side: f32| super::Vert { pos: (*p + n * side).arr(), side, along, age: *age, hw, seed: 0.37, burn: 0.0, style: 0.0, heat: k, pad: [0.0; 2] };
            rows.push([mk(-m), mk(m)]);
        }
        let mut verts = Vec::with_capacity(rows.len() * 6);
        for w in rows.windows(2) {
            verts.extend_from_slice(&[w[0][0], w[0][1], w[1][0], w[0][1], w[1][1], w[1][0]]);
        }
        f.strip(&verts);
    }

    pub fn rings(&self, f: &mut Frame, t: f32) {
        for r in &self.rings {
            let k = ((t - r.t0) / 0.24).clamp(0.0, 1.0);
            let e = 1.0 - (1.0 - k).powi(3);
            let rad = 4.0 + 26.0 * e;
            let hw = 2.0 * (1.0 - k) + 0.5;
            f.quad(
                Inst::new(RING, r.at, v2(rad + 8.0, rad + 8.0), 0.0, 0.0)
                    .with(2, [rad, hw, 1.0 - 0.45 * k, (1.0 - k).powf(0.7)])
                    .with(3, [r.t0 * 7.0, 0.0, 0.0, 0.0]),
            );
        }
    }
}

/// Chaikin corner cutting twice, then points every `step` pixels at most. No overshoot, so no loops.
fn smooth_path(p: &[(V2, f32)], step: f32) -> Vec<(V2, f32)> {
    let mut q = p.to_vec();
    for _ in 0..2 {
        if q.len() < 3 {
            break;
        }
        let mut n = vec![q[0]];
        for w in q.windows(2) {
            n.push((w[0].0.lerp(w[1].0, 0.25), mix(w[0].1, w[1].1, 0.25)));
            n.push((w[0].0.lerp(w[1].0, 0.75), mix(w[0].1, w[1].1, 0.75)));
        }
        n.push(q[q.len() - 1]);
        q = n;
    }
    let mut out = Vec::new();
    for w in q.windows(2) {
        let n = (((w[1].0 - w[0].0).len() / step).ceil() as usize).clamp(1, 24);
        for s in 0..n {
            let u = s as f32 / n as f32;
            out.push((w[0].0.lerp(w[1].0, u), mix(w[0].1, w[1].1, u)));
        }
    }
    out.push(q[q.len() - 1]);
    out
}
