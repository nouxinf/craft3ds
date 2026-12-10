//! Nether terrain generation.
//!
//! The Nether is a roofed world of netherrack over a lava sea. Caverns come
//! from the zero crossing of a 3D noise field, so they run long and connect
//! instead of ending in round blobs. Soul sand banks sit on the low floors and
//! glowstone hangs from the roof, which is what lights the caverns.

use crate::blocks::b;
use crate::noise::Noise;
use crate::rng::Rng;
use crate::world::{Chunk, CHUNK_H, CHUNK_W};

/// Top of the lava sea.
pub const NETHER_SEA: i32 = 31;
/// First layer of the solid bedrock roof.
pub const NETHER_ROOF: i32 = 124;

/// Caverns are sampled on a coarse lattice and interpolated, like the
/// overworld caves: the noise call count is what costs time on the 3DS.
const STEP: usize = 4;
const NX: usize = CHUNK_W / STEP + 1;
const NY: usize = CHUNK_H / STEP + 1;

pub struct NetherGen {
    seed: u64,
    cave: Noise,
    patch: Noise,
    glow: Noise,
}

impl NetherGen {
    pub fn new(seed: u64) -> NetherGen {
        NetherGen {
            seed,
            cave: Noise::new(seed ^ 0x4E45_5448_4552),
            patch: Noise::new(seed ^ 0x50A7_C4B4_9E21),
            glow: Noise::new(seed ^ 0x6105_570E_3A11),
        }
    }

    /// Generate one chunk. Reading the same seed and coordinates gives the same
    /// chunk, so a save only has to keep the edits.
    pub fn generate(&self, cx: i32, cz: i32) -> Chunk {
        let mut chunk = Chunk::new(cx, cz);
        let base_x = cx * CHUNK_W as i32;
        let base_z = cz * CHUNK_W as i32;

        let mut grid = [0f32; NX * NY * NX];
        let mut gi = 0;
        for yi in 0..NY {
            for zi in 0..NX {
                for xi in 0..NX {
                    let wx = (base_x + (xi * STEP) as i32) as f32;
                    let wy = (yi * STEP) as f32;
                    let wz = (base_z + (zi * STEP) as i32) as f32;
                    grid[gi] = self.cave.fbm3(wx, wy, wz, 3, 0.020);
                    gi += 1;
                }
            }
        }
        let idx = |xi: usize, yi: usize, zi: usize| yi * NX * NX + zi * NX + xi;
        let field = |x: usize, y: usize, z: usize| -> f32 {
            let gx = x / STEP;
            let gy = y / STEP;
            let gz = z / STEP;
            let tx = (x % STEP) as f32 / STEP as f32;
            let ty = (y % STEP) as f32 / STEP as f32;
            let tz = (z % STEP) as f32 / STEP as f32;
            let x1 = (gx + 1).min(NX - 1);
            let y1 = (gy + 1).min(NY - 1);
            let z1 = (gz + 1).min(NX - 1);
            let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
            let x00 = lerp(grid[idx(gx, gy, gz)], grid[idx(x1, gy, gz)], tx);
            let x10 = lerp(grid[idx(gx, y1, gz)], grid[idx(x1, y1, gz)], tx);
            let x01 = lerp(grid[idx(gx, gy, z1)], grid[idx(x1, gy, z1)], tx);
            let x11 = lerp(grid[idx(gx, y1, z1)], grid[idx(x1, y1, z1)], tx);
            lerp(lerp(x00, x10, ty), lerp(x01, x11, ty), tz)
        };

        for z in 0..CHUNK_W {
            for x in 0..CHUNK_W {
                let wx = base_x + x as i32;
                let wz = base_z + z as i32;
                let mut rock = Rng::from_pos(self.seed, wx, 0, wz);
                for y in 0..CHUNK_H {
                    let blk = if y == 0 || y + 1 == CHUNK_H {
                        b::BEDROCK
                    } else if y <= 2 && rock.chance(0.5) {
                        b::BEDROCK
                    } else if y as i32 >= NETHER_ROOF && rock.chance(0.6) {
                        b::BEDROCK
                    } else {
                        // The open shells are the caverns. Everything under the
                        // sea level of the Nether fills with lava.
                        if field(x, y, z).abs() < 0.10 {
                            if (y as i32) <= NETHER_SEA {
                                b::LAVA
                            } else {
                                b::AIR
                            }
                        } else {
                            b::NETHERRACK
                        }
                    };
                    chunk.set(x, y, z, blk);
                }

                // Soul sand lies on the low floors, where it is reachable from
                // the lava sea.
                if self.patch.fbm2(wx as f32, wz as f32, 2, 0.05) > 0.34 {
                    for y in (NETHER_SEA as usize + 1)..=52 {
                        if chunk.get(x, y, z) == b::NETHERRACK
                            && chunk.get(x, y + 1, z) == b::AIR
                        {
                            chunk.set(x, y, z, b::SOUL_SAND);
                        }
                    }
                }
                // Glowstone hangs from the roof of a cavern, one cluster per
                // column at most.
                if self.glow.fbm2(wx as f32, wz as f32, 2, 0.09) > 0.30 {
                    for y in (96..NETHER_ROOF as usize).rev() {
                        if chunk.get(x, y, z) == b::NETHERRACK
                            && chunk.get(x, y - 1, z) == b::AIR
                        {
                            chunk.set(x, y, z, b::GLOWSTONE);
                            break;
                        }
                    }
                }
            }
        }

        // The generator produced the chunk, so it is not an edit that has to be
        // written to the save.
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
    fn the_nether_is_roofed_netherrack_over_a_lava_sea() {
        let c = NetherGen::new(42).generate(0, 0);
        assert_eq!(c.get(0, 0, 0), b::BEDROCK, "floor is not bedrock");
        assert_eq!(
            c.get(5, CHUNK_H - 1, 5),
            b::BEDROCK,
            "roof is not bedrock"
        );
        let (mut rack, mut lava) = (0, 0);
        for y in 2..NETHER_ROOF as usize {
            for z in 0..CHUNK_W {
                for x in 0..CHUNK_W {
                    match c.get(x, y, z) {
                        b::NETHERRACK => rack += 1,
                        b::LAVA => lava += 1,
                        // No overworld materials may leak into the Nether.
                        b::GRASS | b::WATER | b::DIRT | b::SAND => {
                            panic!("overworld block {} at {x} {y} {z}", c.get(x, y, z))
                        }
                        _ => {}
                    }
                }
            }
        }
        assert!(rack > 1000, "too little netherrack: {rack}");
        assert!(lava > 0, "the lava sea is missing");
    }

    #[test]
    fn the_same_seed_and_chunk_give_the_same_nether() {
        let a = NetherGen::new(9).generate(3, -2).to_bytes();
        let b = NetherGen::new(9).generate(3, -2).to_bytes();
        assert_eq!(a, b);
    }
}
