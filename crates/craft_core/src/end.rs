//! End terrain generation.
//!
//! The End is a void with floating end stone islands. One large island sits at
//! the origin, where the stronghold portal lands the player, and smaller ones
//! drift farther out. Each island is a lens: a flat top and a body that tapers
//! to a point underneath, so it reads as floating rock instead of a column cut
//! off by the world floor.

use crate::blocks::b;
use crate::noise::Noise;
use crate::world::{Chunk, CHUNK_W};

/// Y of the flat top of the central island. The arrival platform is flush with
/// it and the player lands at `END_TOP + 1`.
pub const END_TOP: i32 = 66;
/// Distance from the origin where the central island ends.
const CENTER_RADIUS: f32 = 40.0;

pub struct EndGen {
    seed: u64,
    shape: Noise,
    detail: Noise,
}

impl EndGen {
    pub fn new(seed: u64) -> EndGen {
        EndGen {
            seed,
            shape: Noise::new(seed ^ 0x454E_445F_4953_4C45),
            detail: Noise::new(seed ^ 0x454E_445F_4445_5441),
        }
    }

    /// Top and bottom of the island at one column, or `None` for void.
    fn island(&self, x: i32, z: i32) -> Option<(i32, i32)> {
        let (wx, wz) = (x as f32, z as f32);
        let d = (wx * wx + wz * wz).sqrt();
        if d < CENTER_RADIUS {
            let edge = 1.0 - d / CENTER_RADIUS;
            // Flat near the middle so the arrival platform and its portal sit
            // on level ground; the rim rolls a little.
            let top = if d < 12.0 {
                END_TOP
            } else {
                END_TOP + (self.detail.fbm2(wx, wz, 2, 0.05) * 3.0) as i32
            };
            let thickness = 4 + (edge * 26.0) as i32;
            return Some((top, top - thickness));
        }
        // A gap around the central island keeps the two landmasses apart.
        if d < CENTER_RADIUS + 10.0 {
            return None;
        }
        let n = self.shape.fbm2(wx, wz, 3, 0.018);
        if n < 0.24 {
            return None;
        }
        let top = 52 + (n * 20.0) as i32;
        let thickness = 4 + ((n - 0.24) * 24.0) as i32;
        Some((top, top - thickness))
    }

    /// Generate one chunk. Reading the same seed and coordinates gives the same
    /// chunk, so a save only has to keep the edits.
    pub fn generate(&self, cx: i32, cz: i32) -> Chunk {
        let mut chunk = Chunk::new(cx, cz);
        let base_x = cx * CHUNK_W as i32;
        let base_z = cz * CHUNK_W as i32;

        for z in 0..CHUNK_W {
            for x in 0..CHUNK_W {
                let wx = base_x + x as i32;
                let wz = base_z + z as i32;
                let Some((top, bottom)) = self.island(wx, wz) else {
                    continue;
                };
                for y in bottom.max(1)..=top.min(crate::world::CHUNK_H as i32 - 2) {
                    chunk.set(x, y as usize, z, b::END_STONE);
                }
            }
        }

        // Six obsidian pillars ring the landing site, like the crystal towers
        // of the real End. They are low here: there is nothing to hold yet, and
        // a tall tower would hide the islands from the arrival point.
        for i in 0..6u32 {
            let angle = i as f32 * 1.0471976; // tau / 6
            let px = (crate::math::cos(angle) * 20.0) as i32;
            let pz = (crate::math::sin(angle) * 20.0) as i32;
            let (lx, lz) = (px - base_x, pz - base_z);
            if !(0..CHUNK_W as i32).contains(&lx) || !(0..CHUNK_W as i32).contains(&lz) {
                continue;
            }
            let height = 6 + (self.seed.wrapping_add(i as u64) % 5) as i32;
            for y in (END_TOP + 1)..=(END_TOP + height) {
                chunk.set(lx as usize, y as usize, lz as usize, b::OBSIDIAN);
            }
        }

        chunk.modified = false;
        chunk.dirty = true;
        chunk.dirty_sections = u32::MAX;
        chunk
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_end_is_floating_end_stone_with_void_around_it() {
        let c = EndGen::new(42).generate(0, 0);
        assert_eq!(c.get(0, END_TOP as usize, 0), b::END_STONE);
        assert_eq!(c.get(0, 0, 0), b::AIR, "the island is not floating");
        assert_eq!(
            c.get(15, (crate::world::CHUNK_H - 1) as usize, 15),
            b::AIR,
            "the End has a ceiling"
        );
        let mut stone = 0;
        for y in 0..crate::world::CHUNK_H {
            for z in 0..CHUNK_W {
                for x in 0..CHUNK_W {
                    match c.get(x, y, z) {
                        b::END_STONE => stone += 1,
                        b::GRASS | b::DIRT | b::STONE | b::WATER => {
                            panic!("overworld block in the End at {x} {y} {z}")
                        }
                        _ => {}
                    }
                }
            }
        }
        assert!(stone > 500, "too little end stone: {stone}");
    }

    #[test]
    fn outer_islands_exist_away_from_the_center() {
        let gen = EndGen::new(3);
        let mut islands = 0;
        for cz in 3..8 {
            for cx in 3..8 {
                let c = gen.generate(cx, cz);
                let mut found = false;
                for y in 45..=80 {
                    for z in 0..CHUNK_W {
                        for x in 0..CHUNK_W {
                            if c.get(x, y, z) == b::END_STONE {
                                found = true;
                            }
                        }
                    }
                }
                if found {
                    islands += 1;
                }
            }
        }
        assert!(islands > 0, "no outer island in 25 chunks");
    }

    #[test]
    fn the_same_seed_and_chunk_give_the_same_end() {
        let a = EndGen::new(9).generate(3, -2).to_bytes();
        let b = EndGen::new(9).generate(3, -2).to_bytes();
        assert_eq!(a, b);
    }
}
