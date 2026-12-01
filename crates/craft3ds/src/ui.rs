//! Immediate-mode 2D drawing and the game's interface screens.
//!
//! Everything is drawn as textured triangles through the flat shader, so the
//! whole interface costs one or two draw calls per frame. Icons come from the
//! block atlas, text from the baked bitmap font.

use craft_core::blocks::{self, tile};
use craft_core::items;

use crate::gfx::FlatVertex;

pub type Color = [u8; 4];

pub const WHITE: Color = [255, 255, 255, 255];
pub const BLACK: Color = [0, 0, 0, 255];
pub const GREY: Color = [150, 150, 150, 255];
pub const SHADOW: Color = [0, 0, 0, 140];
pub const PANEL: Color = [30, 30, 40, 210];
pub const PANEL_LIGHT: Color = [60, 60, 75, 220];
pub const GREEN: Color = [120, 220, 120, 255];
pub const RED: Color = [230, 90, 90, 255];
pub const YELLOW: Color = [240, 220, 100, 255];

fn solid_uv() -> [f32; 2] {
    // Fills are drawn texture-modulated, so the sampled texel must be pure
    // white: sampling the grey stone tile crushed every dark panel colour to
    // near-invisibility and washed out the rest.
    let t = tile::WOOL_WHITE as f32;
    let tx = (t % 16.0) * 16.0 + 8.0;
    let ty = (t / 16.0).floor() * 16.0 + 8.0;
    // Same bottom-up storing as the terrain atlas: flip V to hit this tile.
    [tx / 256.0, (256.0 - ty) / 256.0]
}

#[derive(Default)]
pub struct Painter {
    /// Untextured fills (panels, hearts, frames). They are drawn through the
    /// plain colour pass: modulating by an atlas texel made every dark fill
    /// nearly invisible and washed the rest out.
    pub verts: Vec<FlatVertex>,
    /// Atlas-textured quads (icons, sprites).
    pub tex_verts: Vec<FlatVertex>,
    /// Font-textured quads. Kept separate because a batch can only bind one
    /// texture, and text and shapes are interleaved all over the interface.
    pub font_verts: Vec<FlatVertex>,
    target_font: bool,
    target_tex: bool,
}

impl Painter {
    pub fn new() -> Painter {
        Painter {
            verts: Vec::with_capacity(4096),
            tex_verts: Vec::with_capacity(2048),
            font_verts: Vec::with_capacity(2048),
            target_font: false,
            target_tex: false,
        }
    }

    pub fn clear(&mut self) {
        self.verts.clear();
        self.tex_verts.clear();
        self.font_verts.clear();
        self.target_font = false;
        self.target_tex = false;
    }

    /// Raw textured quad from atlas UV coordinates.
    pub fn quad(&mut self, x: f32, y: f32, w: f32, h: f32, uv: [f32; 4], color: Color) {
        let (u0, v0, u1, v1) = (uv[0], uv[1], uv[2], uv[3]);
        let p = |px: f32, py: f32, u: f32, v: f32| FlatVertex::new(px, py, u, v, color);
        let dst = if self.target_font {
            &mut self.font_verts
        } else if self.target_tex {
            &mut self.tex_verts
        } else {
            &mut self.verts
        };
        dst.push(p(x, y, u0, v0));
        dst.push(p(x + w, y, u1, v0));
        dst.push(p(x + w, y + h, u1, v1));
        dst.push(p(x, y, u0, v0));
        dst.push(p(x + w, y + h, u1, v1));
        dst.push(p(x, y + h, u0, v1));
    }

    pub fn solid(&mut self, x: f32, y: f32, w: f32, h: f32, color: Color) {
        let uv = solid_uv();
        self.quad(x, y, w, h, [uv[0], uv[1], uv[0], uv[1]], color);
    }

    pub fn frame_rect(&mut self, x: f32, y: f32, w: f32, h: f32, thickness: f32, color: Color) {
        self.solid(x, y, w, thickness, color);
        self.solid(x, y + h - thickness, w, thickness, color);
        self.solid(x, y, thickness, h, color);
        self.solid(x + w - thickness, y, thickness, h, color);
    }

    /// Draw a block or item icon.
    pub fn icon(&mut self, item: u16, x: f32, y: f32, size: f32, color: Color) {
        let t = items::icon_of(item) as f32;
        let tx = (t % 16.0) * 16.0;
        let ty = (t / 16.0).floor() * 16.0;
        // Inset by half a texel so neighbouring tiles cannot bleed in.
        let fy = 256.0 - ty - 16.0;
        let (u0, v0) = (tx / 256.0, (fy + 16.0) / 256.0);
        let (u1, v1) = ((tx + 16.0) / 256.0, fy / 256.0);
        self.target_tex = true;
        self.quad(x, y, size, size, [u0, v0, u1, v1], color);
        self.target_tex = false;
    }

    /// Draw one character. Returns the advance width.
    pub fn glyph(&mut self, ch: char, x: f32, y: f32, scale: f32, color: Color) -> f32 {
        let code = ch as u32;
        let code = if code < 32 || code > 126 { b'?' as u32 } else { code };
        // Lowercase maps onto the uppercase glyphs the font provides.
        let code = if (b'a' as u32..=b'z' as u32).contains(&code) {
            code - 32
        } else {
            code
        };
        let slot = code - 32;
        let col = (slot % 16) as f32;
        let row = (slot / 16) as f32;
        let u0 = (col * 8.0 + 1.0) / 128.0;
        // The font sheet is stored bottom-up like the atlas, so the V range runs
        // from the cell's top down to its bottom.
        let v0 = (64.0 - row * 8.0) / 64.0;
        let u1 = (col * 8.0 + 6.0) / 128.0;
        let v1 = (64.0 - row * 8.0 - 7.0) / 64.0;
        self.target_font = true;
        // The sheet is stored bottom-up, so the top of the quad samples the
        // cell's *upper* V; passing the range the other way round (done before
        // the framebuffer orientation was understood) renders every glyph
        // upside down.
        self.quad(x, y, 5.0 * scale, 7.0 * scale, [u0, v0, u1, v1], color);
        self.target_font = false;
        6.0 * scale
    }

    pub fn text(&mut self, s: &str, x: f32, y: f32, scale: f32, color: Color) -> f32 {
        let mut cx = x;
        for ch in s.chars() {
            if ch == '\n' {
                continue;
            }
            cx += self.glyph(ch, cx, y, scale, color);
        }
        cx - x
    }

    pub fn text_shadow(&mut self, s: &str, x: f32, y: f32, scale: f32, color: Color) -> f32 {
        // A one-pixel offset shadow: cheap, and much more legible on the small
        // high-density screen.
        self.text(s, x + scale, y + scale, scale, SHADOW);
        self.text(s, x, y, scale, color)
    }

    pub fn text_width(&self, s: &str, scale: f32) -> f32 {
        s.chars().count() as f32 * 6.0 * scale
    }
}

/// A recipe row shown on the crafting screen.
pub struct RecipeRow {
    pub index: usize,
    pub result: u16,
    pub count: u8,
    pub craftable: bool,
}

/// Build the crafting screen contents for the current inventory.
pub fn recipe_rows(inv: &items::Inventory) -> Vec<RecipeRow> {
    let mut out = Vec::new();
    for (i, r) in items::SHAPED.iter().enumerate() {
        let (ok, _) = items::can_craft(inv, r);
        out.push(RecipeRow {
            index: i,
            result: r.result.item,
            count: r.result.count,
            craftable: ok,
        });
    }
    for (i, r) in items::SHAPELESS.iter().enumerate() {
        let ok = items::can_craft_shapeless(inv, r);
        out.push(RecipeRow {
            index: items::SHAPED.len() + i,
            result: r.result.item,
            count: r.result.count,
            craftable: ok,
        });
    }
    out
}

/// Display name for a block or item id, with a friendly fallback. Item ids use
/// underscores internally; the screen must read "PICK STONE", not
/// "PICK_STONE" (the font draws `_` as a chevron pair).
pub fn label(id: u16) -> String {
    let n = items::name_of(id);
    if n.is_empty() || n == "unknown" {
        "?".to_string()
    } else {
        n.replace('_', " ")
    }
}

/// Short description of a block for the debug overlay.
pub fn block_label(id: u16) -> &'static str {
    blocks::def(id).name
}
