//! Sky light and block light.
//!
//! Both channels are nibble arrays living in the chunk. Propagation is a plain
//! breadth-first flood fill; it runs once per chunk when it is generated or
//! loaded, and locally after a block edit.

use crate::blocks::{self, b};
use crate::world::{
    pack_pos, unpack_pos, Chunk, LightQueue, CHUNK_AREA, CHUNK_H, CHUNK_W, SECTIONS, SECTION_H,
};

/// Recompute both light channels for one chunk from its block data.
///
/// Only blocks inside this chunk are considered, so light can be slightly dark
/// on chunk borders; when an edit sits on a border the caller marks the
/// neighbouring section for a mesh rebuild, which re-culls the faces there.
///
/// Returns the sections (one bit per 16-block band) whose light actually moved,
/// so the renderer rebuilds only those meshes instead of the whole chunk.
pub fn relight_chunk(chunk: &mut Chunk) -> u32 {
    // The flood resets values before rebuilding them, so watching the writes
    // says nothing about the outcome: compare the light arrays before and after
    // with the arrays themselves to learn which sections really changed.
    let sky_before = chunk.sky_bytes().to_vec();
    let light_before = chunk.block_light_bytes().to_vec();
    relight_into(chunk);
    let per_section = SECTION_H * CHUNK_AREA / 2;
    let mut changed = 0u32;
    for sy in 0..SECTIONS {
        let lo = sy * per_section;
        let hi = lo + per_section;
        if chunk.sky_bytes()[lo..hi] != sky_before[lo..hi]
            || chunk.block_light_bytes()[lo..hi] != light_before[lo..hi]
        {
            changed |= 1u32 << sy;
        }
    }
    changed
}

/// Relight a chunk and lift the sky light to `ambient` everywhere.
///
/// The Nether has no sky of its own, but it is not pitch black either: this is
/// the dim glow of the lava and the glowstone, applied as a floor so every
/// face reads without a torch. The return value is the same section mask that
/// `relight_chunk` gives, so only the meshes that changed are rebuilt.
pub fn relight_chunk_ambient(chunk: &mut Chunk, ambient: u8) -> u32 {
    let sky_before = chunk.sky_bytes().to_vec();
    let light_before = chunk.block_light_bytes().to_vec();
    relight_into(chunk);
    for y in 0..CHUNK_H {
        for z in 0..CHUNK_W {
            for x in 0..CHUNK_W {
                if chunk.sky_light(x, y, z) < ambient {
                    chunk.set_sky_light(x, y, z, ambient);
                }
            }
        }
    }
    let per_section = SECTION_H * CHUNK_AREA / 2;
    let mut changed = 0u32;
    for sy in 0..SECTIONS {
        let lo = sy * per_section;
        let hi = lo + per_section;
        if chunk.sky_bytes()[lo..hi] != sky_before[lo..hi]
            || chunk.block_light_bytes()[lo..hi] != light_before[lo..hi]
        {
            changed |= 1u32 << sy;
        }
    }
    changed
}

fn relight_into(chunk: &mut Chunk) {
    let mut queue = LightQueue::new();

    // --- sky light -------------------------------------------------------
    for z in 0..CHUNK_W {
        for x in 0..CHUNK_W {
            let mut level: u8 = 15;
            for y in (0..CHUNK_H).rev() {
                let blk = chunk.get(x, y, z);
                let filter = blocks::light_filter(blk);
                if filter >= 15 {
                    level = 0;
                } else if filter > 1 {
                    level = level.saturating_sub(filter - 1);
                }
                chunk.set_sky_light(x, y, z, level);
                if level > 1 {
                    queue.push(pack_pos(x, y, z));
                }
            }
        }
    }
    spread(chunk, &mut queue, true);

    // --- block light -----------------------------------------------------
    for y in 0..CHUNK_H {
        for z in 0..CHUNK_W {
            for x in 0..CHUNK_W {
                let e = blocks::light_emission(chunk.get(x, y, z));
                chunk.set_block_light(x, y, z, e);
                if e > 0 {
                    queue.push(pack_pos(x, y, z));
                }
            }
        }
    }
    spread(chunk, &mut queue, false);
}

fn spread(chunk: &mut Chunk, queue: &mut LightQueue, sky: bool) {
    while let Some(p) = queue.pop() {
        let (x, y, z) = unpack_pos(p);
        let level = if sky {
            chunk.sky_light(x, y, z)
        } else {
            chunk.block_light(x, y, z)
        };
        if level <= 1 {
            continue;
        }
        for (dx, dy, dz) in [
            (1i32, 0i32, 0i32),
            (-1, 0, 0),
            (0, 1, 0),
            (0, -1, 0),
            (0, 0, 1),
            (0, 0, -1),
        ] {
            let nx = x as i32 + dx;
            let ny = y as i32 + dy;
            let nz = z as i32 + dz;
            if nx < 0 || ny < 0 || nz < 0 || nx >= 16 || ny >= CHUNK_H as i32 || nz >= 16 {
                continue;
            }
            let (nx, ny, nz) = (nx as usize, ny as usize, nz as usize);
            let filter = blocks::light_filter(chunk.get(nx, ny, nz)).max(1);
            let target = level.saturating_sub(filter);
            let current = if sky {
                chunk.sky_light(nx, ny, nz)
            } else {
                chunk.block_light(nx, ny, nz)
            };
            if target > current && target > 0 {
                if sky {
                    chunk.set_sky_light(nx, ny, nz, target);
                } else {
                    chunk.set_block_light(nx, ny, nz, target);
                }
                queue.push(pack_pos(nx, ny, nz));
            }
        }
    }
}

/// Remove light that no longer has a source after a block edit, then re-flood.
/// This is the "clear and relight" approach: correct, and cheap enough because
/// it only runs for the edited chunk.
pub fn relight_after_edit(chunk: &mut Chunk) {
    relight_chunk(chunk);
}

/// Brightness in 0..=255 for a light level and the current time of day.
#[inline]
pub fn sky_brightness(level: u8, daylight: f32) -> u8 {
    // Beta 1.8-ish curve: light 15 is full daylight, 0 is the minimum ambient.
    let base = 0.06 + 0.94 * (level as f32 / 15.0);
    let v = base * daylight.max(0.12);
    (v * 255.0) as u8
}

#[inline]
pub fn block_brightness(level: u8) -> u8 {
    // Block light is warm and does not fall off with daylight.
    ((level as f32 / 15.0) * 255.0) as u8
}

#[inline]
pub fn combined_brightness(sky: u8, block: u8, daylight: f32) -> u8 {
    sky_brightness(sky, daylight).max(block_brightness(block))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::Chunk;

    #[test]
    fn open_sky_is_full_brightness() {
        let mut c = Chunk::new(0, 0);
        for y in 0..CHUNK_H {
            c.set(0, y, 0, b::AIR);
        }
        relight_chunk(&mut c);
        assert_eq!(c.sky_light(0, 127, 0), 15);
        assert_eq!(c.sky_light(0, 0, 0), 15);
    }

    #[test]
    fn relight_reports_only_the_sections_it_changed() {
        let mut c = Chunk::new(0, 0);
        c.set(8, 64, 8, b::STONE);
        assert_ne!(relight_chunk(&mut c), 0);
        // The same blocks again move no light, so no mesh needs rebuilding.
        // This is what keeps a block edit from rebuilding the whole chunk.
        assert_eq!(relight_chunk(&mut c), 0);
    }

    #[test]
    fn roof_blocks_skylight() {
        let mut c = Chunk::new(0, 0);
        c.set(0, 64, 0, b::STONE);
        relight_chunk(&mut c);
        // Light spills in from the open columns around the single roofed one, so
        // it is dimmed rather than black; a full roof must be fully dark.
        assert!(c.sky_light(0, 63, 0) < 15);
        assert_eq!(c.sky_light(0, 65, 0), 15);

        let mut full = Chunk::new(0, 0);
        for z in 0..16 {
            for x in 0..16 {
                full.set(x, 64, z, b::STONE);
            }
        }
        relight_chunk(&mut full);
        assert_eq!(full.sky_light(0, 63, 0), 0);
        assert_eq!(full.sky_light(8, 63, 8), 0);
        assert_eq!(full.sky_light(8, 65, 8), 15);
    }

    #[test]
    fn block_light_falls_off_one_level_per_block() {
        let mut c = Chunk::new(0, 0);
        c.set(4, 69, 4, b::GLOWSTONE);
        relight_chunk(&mut c);
        assert_eq!(c.block_light(4, 69, 4), 15);
        assert_eq!(c.block_light(3, 69, 4), 14);
        assert_eq!(c.block_light(2, 69, 4), 13);
        assert_eq!(c.block_light(0, 69, 4), 11);
    }

    #[test]
    fn light_spreads_horizontally_under_a_roof() {
        let mut c = Chunk::new(0, 0);
        // Roof over the whole chunk.
        for z in 0..16 {
            for x in 0..16 {
                c.set(x, 70, z, b::STONE);
            }
        }
        // A hole for light to fall through.
        c.set(8, 70, 8, b::AIR);
        relight_chunk(&mut c);
        let under_hole = c.sky_light(8, 69, 8);
        // Six blocks away, so one level lost per step of the flood fill.
        let six_away = c.sky_light(2, 69, 8);
        // The far corner is sixteen steps away: out of range, so dark.
        let corner = c.sky_light(0, 69, 0);
        assert!(under_hole > 10, "under hole = {under_hole}");
        assert!(six_away > 0 && six_away < under_hole, "falloff {six_away} vs {under_hole}");
        assert_eq!(corner, 0, "light should not reach the far corner");
    }

    #[test]
    fn torches_emit_block_light() {
        let mut c = Chunk::new(0, 0);
        for z in 0..16 {
            for x in 0..16 {
                c.set(x, 70, z, b::STONE);
            }
        }
        c.set(4, 69, 4, b::TORCH);
        relight_chunk(&mut c);
        let at = c.block_light(4, 69, 4);
        assert!(at >= 13, "torch light {at}");
        let next = c.block_light(5, 69, 4);
        assert!(next > 0 && next < at, "falloff {next} vs {at}");
        let far = c.block_light(15, 69, 15);
        assert!(far < next);
    }

    #[test]
    fn opaque_walls_stop_block_light() {
        let mut c = Chunk::new(0, 0);
        c.set(4, 69, 4, b::GLOWSTONE);
        // A full wall, so light cannot wrap around the edge of a single block.
        for z in 0..16 {
            for y in 60..80 {
                c.set(5, y, z, b::STONE);
            }
        }
        relight_chunk(&mut c);
        assert_eq!(c.block_light(3, 69, 4), 14);
        assert_eq!(c.block_light(5, 69, 4), 0);
        assert_eq!(c.block_light(6, 69, 4), 0);
        assert_eq!(c.block_light(7, 69, 4), 0);
    }
}
