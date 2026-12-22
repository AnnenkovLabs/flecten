//! The fire: a simulation of everything drawn over the desktop, and the GPU that draws it.
//! `sim` knows no GPU, `gpu` knows no meaning. Look and motion: docs/DESIGN.md.

pub mod gpu;
pub mod marks;
pub mod chips;
pub mod sim;
pub mod text;
pub mod particles;
mod spark;
pub mod hearth;

pub mod math;

use bytemuck::{Pod, Zeroable};
use std::ops::Range;

pub use math::V2;

/// Kinds of quads, the same numbers as in `quad.wgsl`.
pub const BLADE: f32 = 0.0;
pub const HEARTH: f32 = 1.0;
pub const WAVE: f32 = 2.0;
pub const CHIP: f32 = 3.0;
pub const WORD: f32 = 4.0;
pub const PART: f32 = 5.0;
pub const RING: f32 = 6.0;

/// One quad for the ubershader. `v[0]` is centre and half size, `v[1]` is cos, sin, kind, burn; the rest depends on the kind.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Inst {
    pub v: [[f32; 4]; 12],
}

impl Inst {
    pub fn new(kind: f32, centre: V2, half: V2, angle: f32, burn: f32) -> Self {
        let mut i = Self::zeroed();
        i.v[0] = [centre.x, centre.y, half.x, half.y];
        i.v[1] = [angle.cos(), angle.sin(), kind, burn];
        i
    }
    pub fn with(mut self, slot: usize, a: [f32; 4]) -> Self {
        self.v[slot] = a;
        self
    }
}

/// A vertex of a flame ribbon or a burning line.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Vert {
    pub pos: [f32; 2],
    /// Pixels from the centre line, signed.
    pub side: f32,
    /// Pixels travelled along the line.
    pub along: f32,
    /// Seconds since this part of the line was lit.
    pub age: f32,
    /// Half width of the core in pixels.
    pub hw: f32,
    pub seed: f32,
    /// Fraction burnt away, 0 whole.
    pub burn: f32,
    pub style: f32,
    pub heat: f32,
    pub pad: [f32; 2],
}

#[derive(Clone, Debug)]
pub enum Cmd {
    Quads(Range<u32>),
    Strip(Range<u32>),
}

/// Everything for one picture, in painting order.
#[derive(Default)]
pub struct Frame {
    pub insts: Vec<Inst>,
    pub verts: Vec<Vert>,
    pub cmds: Vec<Cmd>,
}

impl Frame {
    pub fn clear(&mut self) {
        self.insts.clear();
        self.verts.clear();
        self.cmds.clear();
    }
    pub fn quad(&mut self, i: Inst) {
        let n = self.insts.len() as u32;
        self.insts.push(i);
        match self.cmds.last_mut() {
            Some(Cmd::Quads(r)) if r.end == n => r.end = n + 1,
            _ => self.cmds.push(Cmd::Quads(n..n + 1)),
        }
    }
    /// Adds triangles (a multiple of three vertices).
    pub fn strip(&mut self, v: &[Vert]) {
        if v.is_empty() {
            return;
        }
        let n = self.verts.len() as u32;
        self.verts.extend_from_slice(v);
        let end = n + v.len() as u32;
        match self.cmds.last_mut() {
            Some(Cmd::Strip(r)) if r.end == n => r.end = end,
            _ => self.cmds.push(Cmd::Strip(n..end)),
        }
    }
}

/// What the renderer needs to know about the surface.
#[derive(Clone, Copy, Debug)]
pub struct View {
    /// Logical size.
    pub w: f32,
    pub h: f32,
    /// Physical pixels per logical pixel.
    pub scale: f32,
    pub time: f32,
}
