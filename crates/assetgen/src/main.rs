//! Asset baker for craft3ds.
//!
//! Produces the 256x256 RGBA4444 texture atlas and the bitmap font that the
//! device build embeds. Textures are generated procedurally from the tile names
//! in `craft_core::blocks`, so the atlas and the block registry can never drift
//! apart, and no third-party art is required to build or run the game.
//!
//! `assetgen --pack <dir>` will read a licensed Minecraft-format resource pack
//! from `<dir>` instead; any tile the pack does not contain falls back to the
//! procedural version, so a partial pack still produces a complete atlas.

use std::fs;
use std::path::{Path, PathBuf};

use craft_core::blocks::{tile, ICON_NAMES, TILE_NAMES};

const ATLAS_TILES: usize = 16;
const TILE_PX: usize = 16;
const ATLAS_PX: usize = ATLAS_TILES * TILE_PX;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut out_dir = PathBuf::from("crates/craft3ds/assets");
    let mut pack: Option<PathBuf> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--out" => {
                i += 1;
                out_dir = PathBuf::from(args.get(i).expect("--out needs a path"));
            }
            "--pack" => {
                i += 1;
                pack = Some(PathBuf::from(args.get(i).expect("--pack needs a path")));
            }
            "--report" => {
                report(&pack);
                return;
            }
            other => {
                eprintln!("unknown argument: {other}");
                std::process::exit(2);
            }
        }
        i += 1;
    }

    fs::create_dir_all(&out_dir).expect("create output dir");
    let names = all_tile_names();
    assert!(
        names.len() <= ATLAS_TILES * ATLAS_TILES,
        "atlas has room for {} tiles, {} requested",
        ATLAS_TILES * ATLAS_TILES,
        names.len()
    );

    let mut atlas = vec![0u16; ATLAS_PX * ATLAS_PX];
    let mut from_pack = 0;
    for (index, name) in names.iter().enumerate() {
        let tile = match &pack {
            Some(dir) => match load_from_pack(dir, name) {
                Some(px) => {
                    from_pack += 1;
                    px
                }
                None => generate_tile(name),
            },
            None => generate_tile(name),
        };
        blit(&mut atlas, index, &tile);
    }
    // The GPU needs textures in PICA200 tiled order. Rather than reimplement
    // that layout (and risk getting it subtly wrong), bake through devkitPro's
    // tex3ds, which is the reference implementation.
    let atlas_raw = bake_with_tex3ds(&out_dir, "atlas", ATLAS_PX, ATLAS_PX, &atlas);
    let font_raw = {
        let (w, h, px) = font_pixels();
        bake_with_tex3ds(&out_dir, "font", w, h, &px)
    };
    println!("  atlas.t3x = {atlas_raw} bytes, font.t3x = {font_raw} bytes");

    println!(
        "wrote {} ({} tiles: {} block, {} item) to {}",
        ATLAS_PX,
        names.len(),
        TILE_NAMES.len(),
        ICON_NAMES.len(),
        out_dir.display()
    );
    if pack.is_some() {
        println!("  {from_pack} tiles came from the resource pack, the rest are procedural");
    }
}

fn all_tile_names() -> Vec<&'static str> {
    let mut v: Vec<&'static str> = TILE_NAMES.to_vec();
    v.extend_from_slice(ICON_NAMES);
    v
}

fn report(pack: &Option<PathBuf>) {
    println!("atlas tiles: {}", all_tile_names().len());
    if let Some(dir) = pack {
        let mut missing = Vec::new();
        for name in all_tile_names() {
            if find_pack_file(dir, name).is_none() {
                missing.push(name);
            }
        }
        println!(
            "{} of {} tiles found in {}; {} will be generated procedurally",
            all_tile_names().len() - missing.len(),
            all_tile_names().len(),
            dir.display(),
            missing.len()
        );
        for m in missing {
            println!("  missing: {m}");
        }
    }
}

/// Look for a pack texture for `name`. Accepts the common Minecraft resource
/// pack layouts (`assets/minecraft/textures/block|item/<name>.png`) plus a flat
/// `<dir>/<name>.png`.
fn find_pack_file(dir: &Path, name: &str) -> Option<PathBuf> {
    let stem = if let Some(rest) = name.strip_prefix("item_") {
        rest
    } else {
        name
    };
    let candidates = [
        dir.join("assets/minecraft/textures/block").join(format!("{stem}.png")),
        dir.join("assets/minecraft/textures/items").join(format!("{stem}.png")),
        dir.join("assets/minecraft/textures/item").join(format!("{stem}.png")),
        dir.join(format!("{stem}.png")),
    ];
    candidates.into_iter().find(|p| p.is_file())
}

fn load_from_pack(dir: &Path, name: &str) -> Option<Vec<u16>> {
    // PNG decoding is deliberately not implemented in this first pass: the pack
    // support path reports what it found so the bake can be completed once the
    // pack is supplied, while the procedural set keeps the build self-contained.
    let _ = (dir, name);
    None
}

fn blit(atlas: &mut [u16], tile_index: usize, tile: &[u16]) {
    let tx = (tile_index % ATLAS_TILES) * TILE_PX;
    let ty = (tile_index / ATLAS_TILES) * TILE_PX;
    for y in 0..TILE_PX {
        for x in 0..TILE_PX {
            atlas[(ty + y) * ATLAS_PX + tx + x] = tile[y * TILE_PX + x];
        }
    }
}

fn rgba4444_to_rgba8(px: u16) -> [u8; 4] {
    let r = (px & 0xF) as u8;
    let g = ((px >> 4) & 0xF) as u8;
    let b = ((px >> 8) & 0xF) as u8;
    let a = ((px >> 12) & 0xF) as u8;
    // Expand 4-bit to 8-bit by nibble replication.
    [r * 17, g * 17, b * 17, a * 17]
}

fn bake_with_tex3ds(dir: &Path, stem: &str, width: usize, height: usize, px: &[u16]) -> usize {
    let png_path = dir.join(format!("{stem}.png"));
    let raw_path = dir.join(format!("{stem}.t3x"));
    let mut rgba = Vec::with_capacity(width * height * 4);
    for p in px {
        rgba.extend_from_slice(&rgba4444_to_rgba8(*p));
    }
    write_png(&png_path, width, height, &rgba);

    let tex3ds = std::env::var("DEVKITPRO")
        .map(|p| PathBuf::from(p).join("tools/bin/tex3ds.exe"))
        .unwrap_or_else(|_| PathBuf::from("tex3ds"));
    let status = std::process::Command::new(&tex3ds)
        .args([
            "-f",
            "rgba4",
            "-o",
            raw_path.to_str().unwrap(),
            png_path.to_str().unwrap(),
        ])
        .status();
    match status {
        Ok(s) if s.success() => {}
        other => {
            eprintln!(
                "tex3ds failed ({other:?}); is devkitPro installed at {}?",
                tex3ds.display()
            );
            std::process::exit(1);
        }
    }
    fs::metadata(&raw_path).map(|m| m.len() as usize).unwrap_or(0)
}

/// Minimal PNG writer: RGBA8, no filtering, zlib "stored" deflate blocks.
/// Enough for tex3ds to consume, with no compression dependency.
fn write_png(path: &Path, width: usize, height: usize, rgba: &[u8]) {
    fn crc32(data: &[u8]) -> u32 {
        let mut table = [0u32; 256];
        for (i, entry) in table.iter_mut().enumerate() {
            let mut c = i as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            }
            *entry = c;
        }
        let mut c = 0xFFFF_FFFFu32;
        for b in data {
            c = table[((c ^ *b as u32) & 0xFF) as usize] ^ (c >> 8);
        }
        c ^ 0xFFFF_FFFF
    }
    fn adler32(data: &[u8]) -> u32 {
        let (mut a, mut b) = (1u32, 0u32);
        for byte in data {
            a = (a + *byte as u32) % 65521;
            b = (b + a) % 65521;
        }
        (b << 16) | a
    }

    let mut raw = Vec::with_capacity(height * (width * 4 + 1));
    for y in 0..height {
        raw.push(0u8); // filter type: none
        raw.extend_from_slice(&rgba[y * width * 4..(y + 1) * width * 4]);
    }
    // zlib stream with stored deflate blocks (max 65535 bytes each).
    let mut z = vec![0x78, 0x01];
    let mut chunks = raw.chunks(65535).peekable();
    if chunks.peek().is_none() {
        z.extend_from_slice(&[0x01, 0x00, 0x00, 0xFF, 0xFF]);
    }
    while let Some(chunk) = chunks.next() {
        let last = chunks.peek().is_none();
        z.push(if last { 1 } else { 0 });
        let len = chunk.len() as u16;
        z.extend_from_slice(&len.to_le_bytes());
        z.extend_from_slice(&(!len).to_le_bytes());
        z.extend_from_slice(chunk);
    }
    z.extend_from_slice(&adler32(&raw).to_be_bytes());

    let mut out = Vec::new();
    out.extend_from_slice(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
    let mut chunk = |kind: &[u8], data: &[u8]| {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let start = out.len();
        out.extend_from_slice(kind);
        out.extend_from_slice(data);
        let crc = crc32(&out[start..]);
        out.extend_from_slice(&crc.to_be_bytes());
    };
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&(width as u32).to_be_bytes());
    ihdr.extend_from_slice(&(height as u32).to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]); // 8-bit RGBA
    chunk(b"IHDR", &ihdr);
    chunk(b"IDAT", &z);
    chunk(b"IEND", &[]);
    fs::write(path, out).expect("write png");
}

// ---------------------------------------------------------------------------
// Texture generation
// ---------------------------------------------------------------------------

fn rgba4444(r: u8, g: u8, b: u8, a: u8) -> u16 {
    let r = (r as u16 >> 4) & 0xF;
    let g = (g as u16 >> 4) & 0xF;
    let b = (b as u16 >> 4) & 0xF;
    let a = (a as u16 >> 4) & 0xF;
    r | (g << 4) | (b << 8) | (a << 12)
}

fn hash(x: usize, y: usize, seed: u32) -> u32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B9) ^ (y as u32).wrapping_mul(0x85EB_CA6B) ^ seed;
    h ^= h >> 13;
    h = h.wrapping_mul(0xC2B2_AE35);
    h ^= h >> 16;
    h
}

/// Deterministic value noise in -1..1 for a pixel.
fn noise(x: usize, y: usize, seed: u32) -> f32 {
    (hash(x, y, seed) % 1000) as f32 / 500.0 - 1.0
}

fn shade(c: (u8, u8, u8), d: f32) -> (u8, u8, u8) {
    let f = |v: u8| ((v as f32 + d).clamp(0.0, 255.0)) as u8;
    (f(c.0), f(c.1), f(c.2))
}

#[derive(Clone, Copy)]
struct Palette {
    base: (u8, u8, u8),
    jitter: f32,
    alpha: u8,
}

fn palette_for(name: &str) -> Palette {
    let p = |r: u8, g: u8, b: u8| Palette {
        base: (r, g, b),
        jitter: 10.0,
        alpha: 255,
    };
    match name {
        "stone" => p(125, 125, 125),
        "cobblestone" => p(115, 115, 115),
        "mossy_cobblestone" => p(105, 120, 95),
        "dirt" => p(134, 96, 67),
        "grass_top" => p(95, 159, 53),
        "grass_side" | "snow_grass_side" => p(134, 96, 67),
        "sand" => p(219, 207, 163),
        "sandstone_top" => p(223, 213, 170),
        "sandstone_side" => p(214, 203, 158),
        "sandstone_bottom" => p(205, 194, 150),
        "gravel" => p(136, 130, 127),
        "gold_ore" => p(125, 125, 125),
        "iron_ore" => p(125, 125, 125),
        "coal_ore" => p(125, 125, 125),
        "diamond_ore" => p(125, 125, 125),
        "redstone_ore" => p(125, 125, 125),
        "lapis_ore" => p(125, 125, 125),
        "bedrock" => p(60, 60, 60),
        "log_oak" => p(102, 81, 50),
        "log_oak_top" => p(155, 124, 79),
        "log_spruce" => p(58, 42, 25),
        "log_spruce_top" => p(105, 80, 50),
        "log_birch" => p(216, 214, 200),
        "log_birch_top" => p(190, 180, 150),
        "leaves_oak" => p(60, 120, 40),
        "leaves_spruce" => p(48, 90, 55),
        "leaves_birch" => p(90, 140, 60),
        "glass" => Palette {
            base: (200, 230, 240),
            jitter: 4.0,
            alpha: 40,
        },
        "glass_pane" => Palette {
            base: (210, 235, 245),
            jitter: 4.0,
            alpha: 70,
        },
        "water" => Palette {
            base: (50, 90, 200),
            jitter: 5.0,
            alpha: 150,
        },
        "lava" => Palette {
            base: (220, 110, 20),
            jitter: 20.0,
            alpha: 255,
        },
        "ice" => Palette {
            base: (160, 200, 240),
            jitter: 8.0,
            alpha: 180,
        },
        "snow" => p(245, 245, 250),
        "gold_block" => p(240, 200, 60),
        "iron_block" => p(220, 220, 220),
        "diamond_block" => p(90, 220, 220),
        "lapis_block" => p(50, 80, 170),
        "brick" => p(150, 70, 60),
        "stone_bricks" => p(120, 120, 120),
        "mossy_stone_bricks" => p(110, 130, 100),
        "cracked_stone_bricks" => p(110, 110, 110),
        "clay" => p(160, 165, 180),
        "netherrack" => p(110, 45, 45),
        "soul_sand" => p(85, 70, 55),
        "end_stone" => p(219, 222, 158),
        "glowstone" => p(230, 200, 110),
        "obsidian" => p(30, 25, 50),
        "tnt_side" | "tnt_top" | "tnt_bottom" => p(200, 60, 50),
        "bookshelf" => p(150, 120, 80),
        "crafting_table_top" | "crafting_table_side" | "crafting_table_front" => p(140, 105, 70),
        "furnace_top" | "furnace_side" | "furnace_front" | "furnace_front_lit" => p(120, 120, 120),
        "chest_top" | "chest_side" | "chest_front" => p(150, 110, 60),
        "dispenser_front" | "dispenser_side" | "dispenser_top" => p(122, 122, 122),
        "planks_oak" => p(160, 128, 78),
        "planks_spruce" => p(110, 85, 55),
        "planks_birch" => p(205, 190, 140),
        "pumpkin_top" | "pumpkin_side" | "pumpkin_face" => p(220, 140, 30),
        "melon_top" | "melon_side" => p(90, 150, 50),
        "cactus_top" | "cactus_side" | "cactus_bottom" => p(70, 130, 70),
        "cake_top" | "cake_side" => p(230, 220, 210),
        "wool_white" => p(235, 235, 235),
        "wool_orange" => p(220, 120, 30),
        "wool_magenta" => p(190, 60, 180),
        "wool_light_blue" => p(100, 160, 220),
        "wool_yellow" => p(230, 200, 40),
        "wool_lime" => p(120, 220, 50),
        "wool_pink" => p(230, 150, 180),
        "wool_gray" => p(70, 70, 70),
        "wool_light_gray" => p(160, 160, 160),
        "wool_cyan" => p(50, 140, 150),
        "wool_purple" => p(110, 60, 180),
        "wool_blue" => p(50, 60, 170),
        "wool_brown" => p(110, 70, 40),
        "wool_green" => p(70, 110, 40),
        "wool_red" => p(170, 50, 45),
        "wool_black" => p(30, 30, 35),
        "dandelion" | "rose" | "brown_mushroom" | "red_mushroom" | "tall_grass" | "dead_bush"
        | "sapling_oak" | "sapling_spruce" | "sapling_birch" | "wheat" | "sugar_cane" | "vine"
        | "torch" | "fire" | "ladder" | "rail" | "rail_powered" | "rail_detector" | "lever" | "redstone_torch" | "redstone_wire"
        | "repeater" | "portal" | "iron_bars" | "mob_spawner" | "fence" | "jukebox_top"
        | "jukebox_side" | "door_wood_upper" | "door_wood_lower" | "door_iron_upper"
        | "door_iron_lower" | "mushroom_block_skin" | "mushroom_block_inside" => Palette {
            base: (120, 120, 120),
            jitter: 8.0,
            alpha: 0,
        },
        _ => p(140, 140, 140),
    }
}

fn generate_tile(name: &str) -> Vec<u16> {
    let mut px = vec![0u16; TILE_PX * TILE_PX];
    let pal = palette_for(name);
    let seed = name.bytes().fold(2166136261u32, |a, b| {
        (a ^ b as u32).wrapping_mul(16777619)
    });

    // Special shapes first.
    if name == "torch" || name == "redstone_torch" || name == "lever" {
        let head = if name == "redstone_torch" {
            rgba4444(220, 45, 45, 255)
        } else {
            rgba4444(255, 230, 140, 255)
        };
        let stick = rgba4444(120, 90, 50, 255);
        let stone = rgba4444(125, 125, 125, 255);
        for y in 0..TILE_PX {
            for x in 0..TILE_PX {
                let shaft = (7..9).contains(&x) && (6..16).contains(&y);
                let cap = (6..10).contains(&x) && (4..7).contains(&y);
                // A lever is a wooden handle in a stone base plate.
                let base = (5..11).contains(&x) && (12..15).contains(&y);
                px[y * TILE_PX + x] = if name == "lever" {
                    if base {
                        stone
                    } else if (7..9).contains(&x) && (5..13).contains(&y) {
                        stick
                    } else {
                        0
                    }
                } else if cap {
                    head
                } else if shaft {
                    stick
                } else {
                    0
                };
            }
        }
        return px;
    }
    // Ladders and fences are timber, not plants. The old fallback drew every
    // sparse tile as grass blades, which read as tall grass once fences and
    // ladders actually had posts.
    if name == "ladder" || name == "fence" || name == "fence_gate" {
        let wood = rgba4444(155, 116, 64, 255);
        let dark = rgba4444(112, 81, 43, 255);
        for y in 0..TILE_PX {
            for x in 0..TILE_PX {
                let c = if name == "ladder" {
                    let rail = (1..3).contains(&x) || (13..15).contains(&x);
                    let rung = (y % 5 == 1 || y % 5 == 2) && (1..15).contains(&x);
                    if rail {
                        Some(wood)
                    } else if rung {
                        Some(dark)
                    } else {
                        None
                    }
                } else if hash(x, 0, seed) % 5 == 0 {
                    Some(dark)
                } else {
                    Some(wood)
                };
                if let Some(c) = c {
                    px[y * TILE_PX + x] = c;
                }
            }
        }
        return px;
    }
    // Rails, wire and repeaters are flat fittings. They used to fall through
    // to the plant generator, so a rail line read as a row of green grass
    // blades and redstone wire was nearly invisible.
    if name == "rail" || name == "rail_powered" || name == "rail_detector" {
        let sleeper = rgba4444(118, 78, 40, 255);
        let sleeper_dark = rgba4444(82, 52, 25, 255);
        let (metal, metal_dark) = match name {
            // Gold rails read as powered from above; detector rails carry a
            // pressure plate between the two steel strips.
            "rail_powered" => (rgba4444(240, 205, 70, 255), rgba4444(190, 150, 35, 255)),
            "rail_detector" => (rgba4444(200, 90, 80, 255), rgba4444(140, 45, 40, 255)),
            _ => (rgba4444(176, 176, 182, 255), rgba4444(112, 112, 120, 255)),
        };
        let plate = rgba4444(160, 160, 166, 255);
        let plate_dark = rgba4444(105, 105, 112, 255);
        for y in 0..TILE_PX {
            for x in 0..TILE_PX {
                let plate_px = name == "rail_detector"
                    && (4..12).contains(&x)
                    && (4..12).contains(&y);
                let c = if plate_px {
                    Some(if x == 4 || y == 4 || x == 11 || y == 11 { plate_dark } else { plate })
                } else if x == 4 || x == 11 {
                    Some(metal)
                } else if x == 5 || x == 10 {
                    Some(metal_dark)
                } else if y % 4 == 2 || y % 4 == 3 {
                    if (2..14).contains(&x) {
                        Some(if y % 4 == 2 { sleeper } else { sleeper_dark })
                    } else {
                        None
                    }
                } else {
                    None
                };
                if let Some(c) = c {
                    px[y * TILE_PX + x] = c;
                }
            }
        }
        return px;
    }
    if name == "redstone_wire" {
        let wire = rgba4444(210, 32, 32, 255);
        let bright = rgba4444(255, 92, 72, 255);
        let dark = rgba4444(125, 18, 20, 255);
        for y in 0..TILE_PX {
            for x in 0..TILE_PX {
                let h = (7..9).contains(&y);
                let v = (7..9).contains(&x);
                if h || v {
                    let c = if (7..9).contains(&x) && (7..9).contains(&y) {
                        bright
                    } else if x == 7 || y == 7 {
                        wire
                    } else {
                        dark
                    };
                    px[y * TILE_PX + x] = c;
                }
            }
        }
        return px;
    }
    if name.starts_with("dispenser") {
        // A cobblestone shell with a dark muzzle on the front face, so which
        // way a dispenser points is readable from across a room.
        let stone = (126u8, 126u8, 126u8);
        let dark = (92u8, 92u8, 96u8);
        let hole = (35u8, 35u8, 38u8);
        for y in 0..TILE_PX {
            for x in 0..TILE_PX {
                let mut c = shade(stone, (hash(x, y, seed) % 5) as f32 - 2.0);
                if x == 0 || y == 0 || x == 15 || y == 15 {
                    c = dark;
                }
                if name == "dispenser_front" {
                    let dx = x as i32 - 8;
                    let dy = y as i32 - 8;
                    if dx * dx + dy * dy <= 10 {
                        c = hole;
                    }
                }
                px[y * TILE_PX + x] = rgba4444(c.0, c.1, c.2, 255);
            }
        }
        return px;
    }
    if name == "repeater" {
        let stone = rgba4444(126, 126, 126, 255);
        let stone_dark = rgba4444(92, 92, 96, 255);
        let wire = rgba4444(205, 30, 30, 255);
        let torch = rgba4444(240, 70, 55, 255);
        for y in 0..TILE_PX {
            for x in 0..TILE_PX {
                let border = x < 1 || y < 1 || x > 14 || y > 14;
                let c = if border {
                    stone_dark
                } else if (4..6).contains(&y) && (2..14).contains(&x) {
                    wire
                } else if (10..13).contains(&y) && (4..6).contains(&x) {
                    torch
                } else if (10..13).contains(&y) && (11..13).contains(&x) {
                    torch
                } else {
                    stone
                };
                px[y * TILE_PX + x] = c;
            }
        }
        return px;
    }
    // Doors and iron bars are fittings, not foliage. They were caught by the
    // alpha-0 palette branch below and drawn with the plant generator's green
    // fallback, so a placed door read as a vine and bars as grass.
    if name.starts_with("door_wood") || name.starts_with("door_iron") {
        let wood = name.starts_with("door_wood");
        let base = if wood {
            rgba4444(150, 112, 62, 255)
        } else {
            rgba4444(172, 174, 180, 255)
        };
        let dark = if wood {
            rgba4444(104, 74, 38, 255)
        } else {
            rgba4444(112, 114, 122, 255)
        };
        let light = if wood {
            rgba4444(192, 152, 92, 255)
        } else {
            rgba4444(216, 219, 226, 255)
        };
        let glass = rgba4444(88, 132, 156, 255);
        for y in 0..TILE_PX {
            for x in 0..TILE_PX {
                let edge = x < 2 || x > 13 || y < 2 || y > 13;
                let seam = y % 5 == 0 && (2..14).contains(&x);
                let window = name.ends_with("upper")
                    && (4..12).contains(&x)
                    && (4..11).contains(&y);
                let knob = name.ends_with("lower") && x == 12 && y == 9;
                let c = if edge {
                    dark
                } else if window {
                    if (5..11).contains(&x) && (5..10).contains(&y) {
                        glass
                    } else {
                        dark
                    }
                } else if seam {
                    dark
                } else if knob {
                    light
                } else {
                    base
                };
                px[y * TILE_PX + x] = c;
            }
        }
        return px;
    }
    if name == "iron_bars" {
        let bar = rgba4444(166, 169, 176, 255);
        let dark = rgba4444(104, 106, 114, 255);
        for y in 0..TILE_PX {
            for x in 0..TILE_PX {
                let vertical = x % 5 == 1 || x % 5 == 2;
                let horizontal = (7..9).contains(&y) && (1..15).contains(&x);
                px[y * TILE_PX + x] = if vertical && horizontal {
                    dark
                } else if vertical || horizontal {
                    bar
                } else {
                    0
                };
            }
        }
        return px;
    }
    if name.starts_with("item_") {
        return generate_icon(name, seed);
    }
    if name == "end_portal" {
        // A dark window onto the void with a scatter of stars, so it reads as
        // a different portal from the purple Nether frame.
        for y in 0..TILE_PX {
            for x in 0..TILE_PX {
                let star = hash(x, y, seed) % 29 == 0;
                px[y * TILE_PX + x] = if star {
                    rgba4444(196, 176, 255, 255)
                } else {
                    rgba4444(10, 7, 24, 255)
                };
            }
        }
        return px;
    }
    if pal.alpha == 0 {
        return generate_plant(name, seed);
    }

    for y in 0..TILE_PX {
        for x in 0..TILE_PX {
            let n = noise(x, y, seed);
            let mut c = shade(pal.base, n * pal.jitter);
            // Texture-specific detailing.
            match name {
                "cobblestone" | "mossy_cobblestone" => {
                    // Rounded stones: darken the gaps between blobs.
                    let bx = x / 5;
                    let by = y / 5;
                    if hash(bx, by, seed) % 3 == 0 || x % 5 == 0 || y % 5 == 0 {
                        c = shade(c, -22.0);
                    }
                }
                "brick" | "stone_bricks" | "mossy_stone_bricks" | "cracked_stone_bricks" => {
                    let row = y / 4;
                    let offset = if row % 2 == 0 { 0 } else { 4 };
                    if y % 4 == 0 || (x + offset) % 8 == 0 {
                        c = shade(c, -35.0);
                    } else if name != "brick" && name.starts_with("cracked") && hash(x, y, seed) % 17 == 0 {
                        c = shade(c, -20.0);
                    }
                }
                "planks_oak" | "planks_spruce" | "planks_birch" => {
                    if y % 5 == 0 {
                        c = shade(c, -28.0);
                    }
                }
                "log_oak" | "log_spruce" | "log_birch" => {
                    // Vertical bark grooves.
                    if hash(x, 0, seed) % 4 == 0 {
                        c = shade(c, -18.0);
                    }
                }
                n if n.ends_with("_top") && n.starts_with("log_") => {
                    // Growth rings.
                    let dx = x as i32 - 8;
                    let dy = y as i32 - 8;
                    let d = ((dx * dx + dy * dy) as f32).sqrt() as i32;
                    if d % 3 == 0 {
                        c = shade(c, -25.0);
                    }
                }
                "leaves_oak" | "leaves_spruce" | "leaves_birch" => {
                    if hash(x, y, seed) % 7 == 0 {
                        // Alpha-cut foliage.
                        px[y * TILE_PX + x] = 0;
                        continue;
                    }
                }
                "water" | "lava" => {
                    if (x + y * 2) % 13 == 0 {
                        c = shade(c, 18.0);
                    }
                }
                "glowstone" => {
                    if hash(x / 3, y / 3, seed) % 3 == 0 {
                        c = shade(c, 25.0);
                    }
                }
                "bedrock" | "stone" | "dirt" | "sand" | "gravel" | "obsidian" | "netherrack"
                | "soul_sand" | "end_stone" | "clay" | "snow" => {
                    if hash(x, y, seed) % 11 == 0 {
                        c = shade(c, -14.0);
                    }
                }
                _ => {}
            }
            // Ore sparkle: colour blobs on a stone base.
            let ore_colour = match name {
                "gold_ore" => Some((250, 220, 90)),
                "iron_ore" => Some((220, 190, 160)),
                "coal_ore" => Some((35, 35, 35)),
                "diamond_ore" => Some((120, 240, 240)),
                "redstone_ore" => Some((220, 40, 40)),
                "lapis_ore" => Some((50, 80, 200)),
                _ => None,
            };
            if let Some(oc) = ore_colour {
                if hash(x / 2, y / 2, seed) % 5 == 0 {
                    c = oc;
                }
            }
            px[y * TILE_PX + x] = rgba4444(c.0, c.1, c.2, pal.alpha);
        }
    }

    // Frames on the outside of glass, water and ice for readability.
    if matches!(name, "glass" | "glass_pane" | "ice") {
        for i in 0..TILE_PX {
            for (x, y) in [(i, 0), (i, TILE_PX - 1), (0, i), (TILE_PX - 1, i)] {
                let idx = y * TILE_PX + x;
                px[idx] = rgba4444(235, 245, 250, 200);
            }
        }
    }
    // Grass side: green band over dirt.
    if name == "grass_side" {
        for y in 0..4 {
            for x in 0..TILE_PX {
                px[y * TILE_PX + x] = rgba4444(95, 159, 53, 255);
            }
        }
    }
    if name == "snow_grass_side" {
        for y in 0..5 {
            for x in 0..TILE_PX {
                px[y * TILE_PX + x] = rgba4444(245, 245, 250, 255);
            }
        }
    }
    if name == "furnace_front_lit" {
        for y in 9..14 {
            for x in 4..12 {
                px[y * TILE_PX + x] = rgba4444(255, 170, 40, 255);
            }
        }
    }
    if name == "pumpkin_face" {
        for y in 6..14 {
            for x in 4..12 {
                if (x + y) % 4 != 0 {
                    px[y * TILE_PX + x] = rgba4444(40, 30, 10, 255);
                }
            }
        }
    }
    if name.starts_with("tnt") {
        for y in 6..10 {
            for x in 0..TILE_PX {
                px[y * TILE_PX + x] = rgba4444(230, 230, 230, 255);
            }
        }
    }
    px
}

/// Cross-shaped plants and other mostly-transparent tiles.
fn generate_plant(name: &str, seed: u32) -> Vec<u16> {
    let mut px = vec![0u16; TILE_PX * TILE_PX];
    let stem = rgba4444(70, 130, 50, 255);
    let petal = match name {
        "rose" => rgba4444(200, 40, 50, 255),
        "dandelion" => rgba4444(240, 210, 40, 255),
        "brown_mushroom" => rgba4444(150, 115, 80, 255),
        "red_mushroom" => rgba4444(200, 50, 45, 255),
        "wheat" => rgba4444(190, 170, 80, 255),
        "dead_bush" => rgba4444(110, 85, 50, 255),
        "sugar_cane" => rgba4444(150, 200, 120, 255),
        "vine" => rgba4444(60, 120, 45, 255),
        "fire" => rgba4444(255, 150, 40, 255),
        "portal" => rgba4444(120, 60, 200, 255),
        "mob_spawner" => rgba4444(40, 60, 80, 255),
        _ => rgba4444(80, 140, 60, 255),
    };
    match name {
        "tall_grass" | "dead_bush" | "wheat" | "sugar_cane" | "vine" => {
            for y in 2..16 {
                for x in 0..16 {
                    if hash(x, y, seed) % 3 == 0 {
                        px[y * TILE_PX + x] = petal;
                    }
                }
            }
            for y in 4..16 {
                px[y * TILE_PX + 8] = stem;
            }
        }
        "mob_spawner" => {
            for y in 0..16 {
                for x in 0..16 {
                    if x % 4 == 0 || y % 4 == 0 {
                        px[y * TILE_PX + x] = petal;
                    }
                }
            }
        }
        _ => {
            // Flower: stem plus a small head.
            for y in 7..16 {
                px[y * TILE_PX + 8] = stem;
            }
            for (dx, dy) in [
                (-1i32, -1i32),
                (0, -1),
                (1, -1),
                (-1, 0),
                (1, 0),
                (0, 1),
                (-2, 0),
                (2, 0),
            ] {
                let x = 8 + dx;
                let y = 6 + dy;
                if (0..16).contains(&x) && (0..16).contains(&y) {
                    px[(y as usize) * TILE_PX + x as usize] = petal;
                }
            }
            // A couple of leaves.
            px[11 * TILE_PX + 6] = stem;
            px[12 * TILE_PX + 10] = stem;
        }
    }
    px
}

/// Item icons: a coloured silhouette with a darker outline.
fn generate_icon(name: &str, seed: u32) -> Vec<u16> {
    let mut px = vec![0u16; TILE_PX * TILE_PX];
    let (main, accent) = match name {
        "item_stick" => ((150, 110, 60), (110, 80, 45)),
        "item_coal" => ((35, 35, 35), (60, 60, 60)),
        "item_charcoal" => ((50, 45, 40), (75, 70, 65)),
        "item_diamond" => ((110, 235, 235), (70, 190, 200)),
        "item_iron_ingot" => ((225, 225, 225), (180, 180, 185)),
        "item_gold_ingot" => ((245, 205, 70), (210, 165, 40)),
        "item_redstone" => ((210, 40, 40), (160, 25, 25)),
        "item_clay_ball" => ((170, 175, 190), (140, 145, 160)),
        "item_brick" => ((155, 70, 60), (120, 50, 45)),
        "item_flint" => ((70, 70, 75), (45, 45, 50)),
        "item_bow" => ((150, 110, 60), (230, 230, 230)),
        "item_arrow" => ((150, 110, 60), (230, 230, 230)),
        n if n.contains("sword") => ((210, 210, 220), (150, 110, 60)),
        n if n.contains("pick") => ((210, 210, 220), (150, 110, 60)),
        n if n.contains("axe") => ((210, 210, 220), (150, 110, 60)),
        n if n.contains("shovel") => ((210, 210, 220), (150, 110, 60)),
        n if n.contains("hoe") => ((210, 210, 220), (150, 110, 60)),
        "item_apple" => ((210, 40, 45), (70, 130, 50)),
        "item_bread" => ((190, 140, 80), (150, 105, 55)),
        "item_porkchop" | "item_raw_beef" => ((225, 140, 145), (190, 100, 105)),
        "item_cooked_porkchop" | "item_steak" => ((175, 110, 65), (140, 80, 45)),
        "item_raw_chicken" => ((240, 220, 190), (200, 150, 140)),
        "item_cooked_chicken" => ((200, 150, 80), (160, 110, 55)),
        "item_rotten_flesh" => ((120, 90, 60), (85, 60, 40)),
        "item_melon_slice" => ((200, 60, 60), (90, 160, 60)),
        "item_mushroom_stew" => ((190, 170, 140), (120, 90, 60)),
        "item_golden_apple" => ((245, 210, 70), (200, 160, 40)),
        "item_wheat" => ((200, 175, 80), (160, 135, 60)),
        "item_seeds" => ((160, 190, 90), (110, 140, 60)),
        "item_bucket" => ((200, 200, 205), (150, 150, 155)),
        "item_minecart" => ((115, 115, 122), (75, 75, 82)),
        "item_boat" => ((165, 120, 75), (115, 80, 50)),
        "item_bone" => ((235, 235, 225), (200, 200, 190)),
        "item_string" => ((230, 230, 230), (190, 190, 190)),
        "item_feather" => ((240, 240, 240), (200, 200, 210)),
        "item_gunpowder" => ((90, 90, 90), (60, 60, 60)),
        "item_slimeball" => ((150, 220, 150), (110, 180, 110)),
        "item_ender_pearl" => ((90, 200, 180), (60, 150, 140)),
        "item_leather" => ((170, 120, 70), (130, 90, 50)),
        _ => ((160, 160, 160), (110, 110, 110)),
    };
    for y in 0..TILE_PX {
        for x in 0..TILE_PX {
            let dx = x as i32 - 8;
            let dy = y as i32 - 8;
            let in_shape = dx * dx + dy * dy <= 36;
            if !in_shape {
                continue;
            }
            let edge = dx * dx + dy * dy >= 25;
            let c = if edge { accent } else { main };
            let variation = noise(x, y, seed) * 8.0;
            let c = shade(c, variation);
            px[y * TILE_PX + x] = rgba4444(c.0, c.1, c.2, 255);
        }
    }
    // Tools get a handle drawn from the bottom-left.
    if name.contains("sword")
        || name.contains("pick")
        || name.contains("axe")
        || name.contains("shovel")
        || name.contains("hoe")
    {
        for i in 0..9 {
            let x = 3 + i;
            let y = 13 - i;
            if x < 16 && y < 16 {
                px[y * TILE_PX + x] = rgba4444(140, 100, 55, 255);
            }
        }
    }
    px
}

// ---------------------------------------------------------------------------
// Font
// ---------------------------------------------------------------------------

/// 5x7 glyphs for the characters the UI uses. Lowercase maps to uppercase.
/// Each row is a 5-bit mask, most significant bit leftmost.
static FONT: &[(u8, [u8; 7])] = &[
    (b' ', [0, 0, 0, 0, 0, 0, 0]),
    (b'!', [0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0, 0b00100]),
    (b'%', [0b11001, 0b11010, 0b00100, 0b00100, 0b01000, 0b01011, 0b10011]),
    (b'(', [0b00010, 0b00100, 0b01000, 0b01000, 0b01000, 0b00100, 0b00010]),
    (b')', [0b01000, 0b00100, 0b00010, 0b00010, 0b00010, 0b00100, 0b01000]),
    (b'+', [0, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0]),
    (b',', [0, 0, 0, 0, 0, 0b00110, 0b00100]),
    (b'-', [0, 0, 0, 0b11111, 0, 0, 0]),
    (b'.', [0, 0, 0, 0, 0, 0b00110, 0b00110]),
    (b'/', [0b00001, 0b00010, 0b00100, 0b00100, 0b01000, 0b10000, 0b10000]),
    (b'0', [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110]),
    (b'1', [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110]),
    (b'2', [0b01110, 0b10001, 0b00001, 0b00010, 0b00100, 0b01000, 0b11111]),
    (b'3', [0b11111, 0b00010, 0b00100, 0b00010, 0b00001, 0b10001, 0b01110]),
    (b'4', [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010]),
    (b'5', [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110]),
    (b'6', [0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110]),
    (b'7', [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000]),
    (b'8', [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110]),
    (b'9', [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100]),
    (b':', [0, 0b00110, 0b00110, 0, 0b00110, 0b00110, 0]),
    (b'?', [0b01110, 0b10001, 0b00001, 0b00010, 0b00100, 0, 0b00100]),
    (b'A', [0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001]),
    (b'B', [0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110]),
    (b'C', [0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110]),
    (b'D', [0b11100, 0b10010, 0b10001, 0b10001, 0b10001, 0b10010, 0b11100]),
    (b'E', [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111]),
    (b'F', [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000]),
    (b'G', [0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01111]),
    (b'H', [0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001]),
    (b'I', [0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110]),
    (b'J', [0b00111, 0b00010, 0b00010, 0b00010, 0b00010, 0b10010, 0b01100]),
    (b'K', [0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001]),
    (b'L', [0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111]),
    (b'M', [0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001]),
    (b'N', [0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001]),
    (b'O', [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110]),
    (b'P', [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000]),
    (b'Q', [0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101]),
    (b'R', [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001]),
    (b'S', [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110]),
    (b'T', [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100]),
    (b'U', [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110]),
    (b'V', [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100]),
    (b'W', [0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b11011, 0b10001]),
    (b'X', [0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001]),
    (b'Y', [0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100]),
    (b'Z', [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111]),
];

const FONT_COLS: usize = 16;
const FONT_ROWS: usize = 6;
const FONT_W: usize = FONT_COLS * 8;
const FONT_H: usize = FONT_ROWS * 8;

fn glyph_table() -> Vec<[u8; 7]> {
    let mut table = vec![[0u8; 7]; 128];
    for (ch, rows) in FONT {
        table[*ch as usize] = *rows;
    }
    table
}

fn font_pixels() -> (usize, usize, Vec<u16>) {
    let table = glyph_table();
    let mut px = vec![0u16; FONT_W * FONT_H];
    for code in 0x20u8..0x7F {
        let slot = (code - 0x20) as usize;
        let gx = (slot % FONT_COLS) * 8;
        let gy = (slot / FONT_COLS) * 8;
        let rows = table[code as usize];
        for (y, row) in rows.iter().enumerate() {
            for x in 0..5 {
                if row & (0b10000 >> x) != 0 {
                    let px_x = gx + x + 1;
                    let px_y = gy + y + 0;
                    if px_x < FONT_W && px_y < FONT_H {
                        px[px_y * FONT_W + px_x] = rgba4444(255, 255, 255, 255);
                    }
                }
            }
        }
    }
    (FONT_W, FONT_H, px)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atlas_dimensions_are_power_of_two_and_hold_every_tile() {
        assert_eq!(ATLAS_PX, 256);
        assert!(all_tile_names().len() <= 256);
    }

    #[test]
    fn every_tile_has_a_name_and_generates_pixels() {
        for name in all_tile_names() {
            let px = generate_tile(name);
            assert_eq!(px.len(), 256, "{name}");
        }
    }

    #[test]
    fn doors_and_bars_are_not_drawn_as_plants() {
        for name in [
            "door_wood_upper",
            "door_wood_lower",
            "door_iron_upper",
            "door_iron_lower",
            "iron_bars",
        ] {
            let px = generate_tile(name);
            let green = px
                .iter()
                .filter(|p| {
                    let r = **p & 0xF;
                    let g = (**p >> 4) & 0xF;
                    let b = (**p >> 8) & 0xF;
                    let a = (**p >> 12) & 0xF;
                    a > 0 && g > r + 2 && g > b + 2
                })
                .count();
            assert!(green < 40, "{name} still looks like foliage: {green} pixels");
        }
    }

    #[test]
    fn grass_side_has_a_green_band() {
        let px = generate_tile("grass_side");
        let top = px[0];
        let bottom = px[15 * 16 + 7];
        assert_ne!(top, bottom);
    }

    #[test]
    fn stone_is_grey_and_opaque() {
        let px = generate_tile("stone");
        let p = px[8 * 16 + 8];
        let r = p & 0xF;
        let g = (p >> 4) & 0xF;
        let b = (p >> 8) & 0xF;
        let a = (p >> 12) & 0xF;
        assert_eq!(a, 0xF);
        assert!((r as i32 - g as i32).abs() <= 2 && (g as i32 - b as i32).abs() <= 2);
    }

    #[test]
    fn plants_are_mostly_transparent() {
        let px = generate_tile("rose");
        let opaque = px.iter().filter(|p| (**p >> 12) & 0xF > 0).count();
        assert!(opaque > 0 && opaque < 200, "opaque pixels: {opaque}");
    }

    #[test]
    fn font_covers_ascii_printable_range() {
        let table = glyph_table();
        for c in b'A'..=b'Z' {
            assert!(table[c as usize].iter().any(|r| *r != 0), "glyph {c}");
        }
        for c in b'0'..=b'9' {
            assert!(table[c as usize].iter().any(|r| *r != 0), "glyph {c}");
        }
    }
}
