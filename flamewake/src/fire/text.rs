//! Letters: parley lays them out with the bundled Geologica, vello_cpu draws them into the atlas, only when the text changes.
//! Each block is drawn twice in one texel: red is the soft face (SHRP 0), green the sharp one (SHRP 100).

use super::gpu::ATLAS;
use super::sim::Upload;
use parley::{
    FontContext, FontFamily, FontFamilyName, FontFeatures, FontVariations, LayoutContext, LineHeight, PositionedLayoutItem, StyleProperty,
    fontique::{Blob, Collection, CollectionOptions, SourceCache},
};
use vello_cpu::color::{AlphaColor, Srgb};
use vello_cpu::kurbo::Affine;
use vello_cpu::{Glyph, Pixmap, RenderContext, Resources};

#[derive(Clone, Copy)]
pub struct Face {
    pub size: f32,
    pub line: f32,
    /// Weight of the soft face, hot words. The sharp face is the one given in `sharp`.
    pub soft: f32,
    pub sharp: f32,
}

pub const LABEL: Face = Face { size: 13.0, line: 18.0, soft: 450.0, sharp: 400.0 };
pub const UI: Face = Face { size: 15.0, line: 22.0, soft: 450.0, sharp: 400.0 };
pub const WORDS: Face = Face { size: 17.0, line: 24.0, soft: 450.0, sharp: 400.0 };

/// Space round the letters inside the atlas, in physical pixels.
pub const PAD: u32 = 2;

#[derive(Clone, Copy, Debug)]
pub struct Word {
    pub x0: f32,
    pub x1: f32,
    pub line: usize,
}

#[derive(Clone, Debug)]
pub struct Line {
    pub y0: f32,
    pub y1: f32,
    pub x1: f32,
}

#[derive(Clone, Debug)]
pub struct Block {
    /// Atlas rectangle in physical pixels, padding included.
    pub slot: [u32; 4],
    /// Logical size of the text itself.
    pub w: f32,
    pub h: f32,
    pub words: Vec<Word>,
    pub lines: Vec<Line>,
    pub scale: f32,
}

struct Band {
    y: u32,
    h: u32,
    used: bool,
}

pub struct Text {
    fonts: FontContext,
    lcx: LayoutContext<()>,
    res: Resources,
    bands: Vec<Band>,
    next_y: u32,
    uploads: Vec<Upload>,
    pub scale: f32,
}

impl Text {
    pub fn new(scale: f32) -> Self {
        let mut fonts = FontContext { collection: Collection::new(CollectionOptions { shared: false, system_fonts: false }), source_cache: SourceCache::default() };
        fonts.collection.register_fonts(Blob::from(include_bytes!("../../assets/Geologica.ttf").to_vec()), None);
        Self { fonts, lcx: LayoutContext::new(), res: Resources::new(), bands: Vec::new(), next_y: 0, uploads: Vec::new(), scale }
    }

    pub fn take_uploads(&mut self) -> Vec<Upload> {
        std::mem::take(&mut self.uploads)
    }

    fn lay(&mut self, text: &str, face: Face, wght: f32, shrp: f32, max_w: f32) -> parley::Layout<()> {
        let vars = format!("'wght' {wght}, 'SHRP' {shrp}");
        let mut b = self.lcx.ranged_builder(&mut self.fonts, text, 1.0, true);
        b.push_default(StyleProperty::FontFamily(FontFamily::Single(FontFamilyName::Named("Geologica".into()))));
        b.push_default(StyleProperty::FontSize(face.size));
        b.push_default(StyleProperty::LineHeight(LineHeight::Absolute(face.line)));
        b.push_default(StyleProperty::FontVariations(FontVariations::from(vars.as_str())));
        b.push_default(StyleProperty::FontFeatures(FontFeatures::from("tnum")));
        let mut l = b.build(text);
        l.break_all_lines(Some(max_w));
        l
    }

    fn paint(&mut self, l: &parley::Layout<()>, w: u32, h: u32) -> Vec<u8> {
        let mut ctx = RenderContext::new(w as u16, h as u16);
        let s = self.scale as f64;
        ctx.set_transform(Affine::scale(s) * Affine::translate((PAD as f64 / s, PAD as f64 / s)));
        ctx.set_paint(AlphaColor::<Srgb>::from_rgba8(255, 255, 255, 255));
        for line in l.lines() {
            for item in line.items() {
                let PositionedLayoutItem::GlyphRun(gr) = item else { continue };
                let run = gr.run();
                let glyphs = gr.positioned_glyphs().map(|g| Glyph { id: g.id, x: g.x, y: g.y });
                let coords: Vec<i16> = run.normalized_coords().iter().map(|c| c.to_bits()).collect();
                let _ = ctx.glyph_run(&mut self.res, run.font()).font_size(run.font_size()).hint(false).normalized_coords(&coords).fill_glyphs(glyphs);
            }
        }
        ctx.flush();
        let mut pm = Pixmap::new(w as u16, h as u16);
        ctx.render(&mut pm, &mut self.res);
        pm.data_as_u8_slice().chunks_exact(4).map(|p| p[3]).collect()
    }

    pub fn block(&mut self, text: &str, face: Face, max_w: f32) -> Block {
        let sharp = self.lay(text, face, face.sharp, 100.0, max_w);
        let soft = self.lay(text, face, face.soft, 0.0, max_w);
        let (w, h) = (sharp.width().ceil().max(1.0), sharp.height().ceil().max(1.0));
        let (pw, ph) = ((w * self.scale).ceil() as u32 + 2 * PAD, (h * self.scale).ceil() as u32 + 2 * PAD);
        let (pw, ph) = (pw.min(ATLAS), ph.min(ATLAS));
        let (a_soft, a_sharp) = (self.paint(&soft, pw, ph), self.paint(&sharp, pw, ph));
        let mut rgba = vec![0u8; (pw * ph * 4) as usize];
        for i in 0..(pw * ph) as usize {
            rgba[i * 4] = a_soft[i];
            rgba[i * 4 + 1] = a_sharp[i];
        }
        let y = self.alloc(ph);
        self.uploads.push(Upload { x: 0, y, w: pw, h: ph, rgba });
        // words: runs of letters between spaces, found through their clusters
        let mut words = Vec::new();
        let mut start = None;
        let ends = text.char_indices().map(|(i, c)| (i, c.is_whitespace())).chain(std::iter::once((text.len(), true)));
        let mut last = 0;
        for (i, ws) in ends {
            match (start, ws) {
                (None, false) => start = Some(i),
                (Some(s), true) => {
                    let (a, b) = (parley::layout::Cluster::from_byte_index(&sharp, s), parley::layout::Cluster::from_byte_index(&sharp, last));
                    if let (Some(a), Some(b)) = (a, b) {
                        words.push(Word { x0: a.visual_offset().unwrap_or(0.0), x1: b.visual_offset().unwrap_or(0.0) + b.advance(), line: a.path().line_index() });
                    }
                    start = None;
                }
                _ => {}
            }
            last = i;
        }
        let lines = sharp
            .lines()
            .enumerate()
            .map(|(i, l)| Line { y0: i as f32 * face.line, y1: (i + 1) as f32 * face.line, x1: l.metrics().advance })
            .collect();
        Block { slot: [0, y, pw, ph], w, h, words, lines, scale: self.scale }
    }

    pub fn free(&mut self, b: &Block) {
        if let Some(band) = self.bands.iter_mut().find(|x| x.y == b.slot[1]) {
            band.used = false;
        }
    }

    fn alloc(&mut self, h: u32) -> u32 {
        if let Some(b) = self.bands.iter_mut().find(|b| !b.used && b.h >= h && b.h <= h * 2) {
            b.used = true;
            return b.y;
        }
        if self.next_y + h > ATLAS {
            // shortcut: a full atlas reuses any free band that is big enough, then starts over; upgrade to a real packer if texts ever pile up
            if let Some(b) = self.bands.iter_mut().find(|b| !b.used && b.h >= h) {
                b.used = true;
                return b.y;
            }
            self.next_y = 0;
            self.bands.clear();
        }
        let y = self.next_y;
        self.bands.push(Band { y, h, used: true });
        self.next_y += h;
        y
    }
}
