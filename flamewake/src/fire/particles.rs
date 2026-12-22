//! Sparks, embers and smoke: at most 160, each a small stretched quad in the same pass.

use super::math::*;
use super::{Frame, Inst, PART};

pub const MAX: usize = 160;

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Spark,
    Ember,
    Smoke,
}

#[derive(Clone, Copy)]
pub struct Part {
    pub pos: V2,
    pub vel: V2,
    pub age: f32,
    pub life: f32,
    pub size: f32,
    pub heat: f32,
    pub kind: Kind,
    pub gravity: f32,
    pub blue: f32,
    pub seed: f32,
}

impl Part {
    pub fn spark(pos: V2, vel: V2, life: f32, size: f32, heat: f32) -> Self {
        Self { pos, vel, age: 0.0, life, size, heat, kind: Kind::Spark, gravity: 900.0, blue: 0.0, seed: 0.0 }
    }
    pub fn ember(pos: V2, vel: V2, life: f32, size: f32, heat: f32) -> Self {
        Self { kind: Kind::Ember, gravity: 380.0, ..Self::spark(pos, vel, life, size, heat) }
    }
    pub fn smoke(pos: V2, vel: V2, life: f32, size: f32, seed: f32) -> Self {
        Self { kind: Kind::Smoke, gravity: -70.0, seed, ..Self::spark(pos, vel, life, size, 0.0) }
    }
}

#[derive(Default)]
pub struct Particles {
    list: Vec<Part>,
    next: usize,
}

impl Particles {
    pub fn spawn(&mut self, p: Part) {
        if self.list.len() < MAX {
            self.list.push(p);
        } else {
            self.list[self.next] = p;
            self.next = (self.next + 1) % MAX;
        }
    }

    pub fn alive(&self) -> bool {
        !self.list.is_empty()
    }

    pub fn clear(&mut self) {
        self.list.clear();
    }

    pub fn step(&mut self, dt: f32) {
        for p in &mut self.list {
            p.age += dt;
            p.vel.y += p.gravity * dt;
            let drag = if p.kind == Kind::Smoke { 1.8 } else { 0.7 };
            p.vel = p.vel * (-drag * dt).exp();
            p.pos += p.vel * dt;
        }
        self.list.retain(|p| p.age < p.life);
        if self.list.len() < MAX {
            self.next = 0;
        }
    }

    pub fn draw(&self, f: &mut Frame) {
        for p in &self.list {
            let k = (p.age / p.life).clamp(0.0, 1.0);
            let (len, rad, alpha, heat) = match p.kind {
                Kind::Spark => (((p.vel.len() * 0.02).clamp(1.5, 26.0)) * (1.0 - 0.5 * k), p.size * (1.0 - 0.45 * k), (1.0 - k).powf(0.6), p.heat * (1.0 - 0.5 * k)),
                Kind::Ember => (0.0, p.size * (1.0 - 0.5 * k), (1.0 - k * k).max(0.0), p.heat * (1.0 - 0.8 * k)),
                Kind::Smoke => (0.0, p.size * (0.6 + 1.6 * k), 0.62 * (1.0 - k) * smooth(0.0, 0.1, k + 0.05), 0.0),
            };
            let dir = if len > 0.0 { p.vel.norm() } else { v2(1.0, 0.0) };
            let ang = dir.y.atan2(dir.x);
            let m = 3.0 + rad * 2.0;
            let half = v2(len * 0.5 + rad + m, rad * 1.6 + m);
            let half = if p.kind == Kind::Smoke { v2(rad * 1.1 + 2.0, rad * 1.1 + 2.0) } else { half };
            let centre = p.pos - dir * (len * 0.5);
            let style = match p.kind {
                Kind::Spark => 0.0,
                Kind::Ember => 1.0,
                Kind::Smoke => 2.0,
            };
            f.quad(
                Inst::new(PART, centre, half, if p.kind == Kind::Smoke { 0.0 } else { ang }, 0.0)
                    .with(2, [len, rad, heat, alpha])
                    .with(3, [style, p.blue, p.seed, len * 0.5]),
            );
        }
    }
}
