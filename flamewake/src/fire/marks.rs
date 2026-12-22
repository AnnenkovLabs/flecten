//! Marks: a circle, box, arrow or line drawn by a burning point in 300 ms, a white line that cools to flame and then stands still.

use super::chips::{Burn, Label, lit};
use super::math::*;
use super::particles::{Part, Particles};
use super::text::{LABEL, Text};
use super::{Frame, Inst, PART, Vert};
use std::f32::consts::{PI, TAU};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MarkKind {
    Box,
    Circle,
    Arrow,
    Line,
    /// Only words, at a point.
    Note,
}

const DRAW: f32 = 0.3;

pub struct Mark {
    id: String,
    strokes: Vec<Vec<V2>>,
    starts: Vec<f32>,
    total: f32,
    t0: f32,
    burn: Burn,
    label: Option<Label>,
    seed: f32,
}

#[derive(Default)]
pub struct Marks {
    list: Vec<Mark>,
}

fn resample(pts: &[V2], step: f32) -> Vec<V2> {
    let mut out = vec![pts[0]];
    for w in pts.windows(2) {
        let n = ((w[1] - w[0]).len() / step).ceil().max(1.0) as usize;
        for k in 1..=n {
            out.push(w[0].lerp(w[1], k as f32 / n as f32));
        }
    }
    out
}

fn paths(kind: MarkKind, p: &[V2]) -> Vec<Vec<V2>> {
    let (a, b) = (p[0], *p.get(1).unwrap_or(&p[0]));
    let (x0, y0, x1, y1) = (a.x.min(b.x), a.y.min(b.y), a.x.max(b.x), a.y.max(b.y));
    match kind {
        MarkKind::Line => vec![resample(p, 3.0)],
        MarkKind::Arrow => {
            let d = (a - b).norm();
            let barb = |s: f32| b + d.rot(s) * 15.0;
            vec![resample(&[a, b], 3.0), resample(&[b, barb(0.5)], 3.0), resample(&[b, barb(-0.5)], 3.0)]
        }
        MarkKind::Box => {
            let (x0, y0, x1, y1) = (x0 - 6.0, y0 - 6.0, x1 + 6.0, y1 + 6.0);
            let r = 9.0f32.min((x1 - x0) * 0.5).min((y1 - y0) * 0.5);
            let mut q = vec![v2(x0 + r, y0), v2(x1 - r, y0)];
            let arc = |c: V2, a0: f32, q: &mut Vec<V2>| {
                for k in 1..=6 {
                    let a = a0 + k as f32 / 6.0 * PI * 0.5;
                    q.push(c + v2(a.cos(), a.sin()) * r);
                }
            };
            arc(v2(x1 - r, y0 + r), -PI * 0.5, &mut q);
            q.push(v2(x1, y1 - r));
            arc(v2(x1 - r, y1 - r), 0.0, &mut q);
            q.push(v2(x0 + r, y1));
            arc(v2(x0 + r, y1 - r), PI * 0.5, &mut q);
            q.push(v2(x0, y0 + r));
            arc(v2(x0 + r, y0 + r), PI, &mut q);
            vec![resample(&q, 3.0)]
        }
        MarkKind::Circle => {
            let k = 0.6;
            let (rx, ry) = (((x1 - x0) * k).max(8.0) + 6.0, ((y1 - y0) * k).max(8.0) + 6.0);
            let c = v2((x0 + x1) * 0.5, (y0 + y1) * 0.5);
            let n = (((rx + ry) * 0.5 * TAU / 3.0) as usize).clamp(24, 240);
            vec![(0..=n).map(|i| { let a = -PI * 0.5 + i as f32 / n as f32 * TAU; c + v2(a.cos() * rx, a.sin() * ry) }).collect()]
        }
        MarkKind::Note => vec![],
    }
}

impl Marks {
    pub fn show(&mut self, text: &mut Text, id: &str, kind: MarkKind, pts: &[V2], label: &str, t: f32) {
        if pts.is_empty() {
            return;
        }
        self.erase(id);
        let strokes = paths(kind, pts);
        let mut starts = vec![];
        let mut total = 0.0;
        for s in &strokes {
            starts.push(total);
            total += s.windows(2).map(|w| (w[1] - w[0]).len()).sum::<f32>();
        }
        let label = (!label.is_empty()).then(|| {
            let mut l = Label::new(text, label, LABEL, 260.0, t + 0.2, false);
            let (a, b) = (pts[0], *pts.get(1).unwrap_or(&pts[0]));
            l.pos = match kind {
                MarkKind::Note => a,
                MarkKind::Box | MarkKind::Circle => v2((a.x + b.x) * 0.5 - l.size.x * 0.5, a.y.min(b.y) - l.size.y - 14.0),
                _ => {
                    let d = (a - b).norm();
                    let c = a + d * (l.size.len() * 0.5 + 8.0);
                    c - l.size * 0.5
                }
            };
            l.placed = true;
            l
        });
        self.list.push(Mark { id: id.to_string(), strokes, starts, total: total.max(1.0), t0: t, burn: Burn::new(), label, seed: (self.list.len() as f32 * 0.37 + 0.11).fract() });
    }

    pub fn erase(&mut self, id: &str) {
        for m in self.list.iter_mut().filter(|m| m.id == id) {
            m.burn.leave(0.4);
        }
    }

    pub fn clear(&mut self, seconds: f32) {
        for m in &mut self.list {
            m.burn.leave(seconds);
        }
    }

    pub fn active(&self) -> bool {
        !self.list.is_empty()
    }

    pub fn animating(&self, t: f32) -> bool {
        self.list.iter().any(|m| m.burn.moving() || t - m.t0 < DRAW + 1.0)
    }

    pub fn step(&mut self, dt: f32, t: f32, text: &mut Text, parts: &mut Particles, rng: &mut Rng, calm: bool) {
        for m in &mut self.list {
            m.burn.step(dt);
            if m.burn.gone() {
                if let Some(l) = &m.label {
                    text.free(&l.piece.block);
                }
            }
            let k = (t - m.t0) / DRAW;
            if !calm && (0.0..1.0).contains(&k) {
                if let Some(h) = head(m, k) {
                    if rng.next() < dt * 140.0 {
                        parts.spawn(Part::spark(h, v2(rng.range(-90.0, 90.0), -rng.range(30.0, 150.0)), rng.range(0.2, 0.45), 0.9, 1.0));
                    }
                }
            }
            if let Some(l) = &mut m.label {
                l.burn.leaving = m.burn.leaving;
                l.burn.v = l.burn.v.max(if m.burn.leaving { m.burn.v } else { 0.0 });
                l.burn.step(dt);
            }
        }
        self.list.retain(|m| !m.burn.gone());
    }

    pub fn draw(&self, f: &mut Frame, t: f32, flame: V2) {
        for m in &self.list {
            let k = ((t - m.t0) / DRAW).clamp(0.0, 1.0);
            let reach = m.total * k;
            let mut verts: Vec<Vert> = Vec::new();
            for (j, s) in m.strokes.iter().enumerate() {
                let mut run: Vec<(V2, f32)> = vec![];
                let mut acc = m.starts[j];
                for (i, p) in s.iter().enumerate() {
                    if i > 0 {
                        acc += (*p - s[i - 1]).len();
                    }
                    if acc > reach {
                        if let (Some(&(q, sa)), true) = (run.last(), i > 0) {
                            let u = ((reach - sa) / (acc - sa)).clamp(0.0, 1.0);
                            run.push((q.lerp(*p, u), reach));
                        }
                        break;
                    }
                    run.push((*p, acc));
                }
                if m.starts[j] > reach {
                    continue;
                }
                let hw = 1.7;
                let mg = 3.5;
                let rows: Vec<[Vert; 2]> = run
                    .iter()
                    .enumerate()
                    .map(|(i, (p, a))| {
                        let dir = if i + 1 < run.len() { run[i + 1].0 - *p } else { *p - run[i.saturating_sub(1)].0 };
                        let n = dir.norm().perp();
                        let age = (t - m.t0) - a / m.total * DRAW;
                        let mk = |side: f32| Vert { pos: (*p + n * side).arr(), side, along: *a, age, hw, seed: m.seed, burn: m.burn.v, style: 1.0, heat: 0.0, pad: [0.0; 2] };
                        [mk(-(hw + mg)), mk(hw + mg)]
                    })
                    .collect();
                for w in rows.windows(2) {
                    verts.extend_from_slice(&[w[0][0], w[0][1], w[1][0], w[0][1], w[1][1], w[1][0]]);
                }
            }
            f.strip(&verts);
            if k < 1.0 {
                if let Some(h) = head(m, k) {
                    f.quad(Inst::new(PART, h, v2(9.0, 9.0), 0.0, 0.0).with(2, [0.0, 3.0, 1.25, 1.0]).with(3, [1.0, 0.0, 0.0, 0.0]));
                }
            }
            if let Some(l) = &m.label {
                let c = l.pos + l.size * 0.5;
                l.draw(f, t, flame, lit(c, flame, 500.0) * 0.4, [0.973, 0.925, 0.882]);
            }
        }
    }
}

fn head(m: &Mark, k: f32) -> Option<V2> {
    let reach = m.total * k;
    for (j, s) in m.strokes.iter().enumerate() {
        let end = m.starts.get(j + 1).copied().unwrap_or(m.total);
        if reach <= end {
            let mut acc = m.starts[j];
            for w in s.windows(2) {
                let l = (w[1] - w[0]).len();
                if acc + l >= reach {
                    return Some(w[0].lerp(w[1], ((reach - acc) / l.max(1e-4)).clamp(0.0, 1.0)));
                }
                acc += l;
            }
            return s.last().copied();
        }
    }
    None
}
