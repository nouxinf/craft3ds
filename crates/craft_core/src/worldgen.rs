//! World generation in the style of Minecraft Beta 1.8: fractal terrain with
//! distinct biomes, oceans and rivers, caves, ore veins and vegetation.
//!
//! Everything is a pure function of the world seed and the column position, so
//! trees and other features can straddle chunk borders without any cross-chunk
//! coupling: a chunk asks each nearby column "would you have a tree?" and writes
//! the parts that fall inside itself.
//!
//! Cost matters: a 16x16x128 column has to be produced in a few milliseconds on
//! a 268 MHz core. Caves therefore sample 3D noise on a coarse lattice and
//! interpolate, and the hot loops touch only integers and `f32`.

use crate::blocks::b;
use crate::noise::Noise;
use crate::rng::Rng;
use crate::world::{block_index, Chunk, CHUNK_H, CHUNK_W, SEA_LEVEL};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Biome {
    Ocean,
    River,
    Plains,
    Forest,
    Desert,
    Taiga,
    Swamp,
    ExtremeHills,
}

impl Biome {
    pub fn name(self) -> &'static str {
        match self {
            Biome::Ocean => "ocean",
            Biome::River => "river",
            Biome::Plains => "plains",
            Biome::Forest => "forest",
            Biome::Desert => "desert",
            Biome::Taiga => "taiga",
            Biome::Swamp => "swamp",
            Biome::ExtremeHills => "extreme_hills",
        }
    }

    pub fn from_index(i: u8) -> Biome {
        match i {
            0 => Biome::Ocean,
            1 => Biome::River,
            2 => Biome::Plains,
            3 => Biome::Forest,
            4 => Biome::Desert,
            5 => Biome::Taiga,
            6 => Biome::Swamp,
            _ => Biome::ExtremeHills,
        }
    }

    pub fn index(self) -> u8 {
        match self {
            Biome::Ocean => 0,
            Biome::River => 1,
            Biome::Plains => 2,
            Biome::Forest => 3,
            Biome::Desert => 4,
            Biome::Taiga => 5,
            Biome::Swamp => 6,
            Biome::ExtremeHills => 7,
        }
    }
}

pub struct WorldGen {
    pub seed: u64,
    elevation: Noise,
    detail: Noise,
    hill: Noise,
    temperature: Noise,
    humidity: Noise,
    river: Noise,
    cave: Noise,
    cave2: Noise,
    ravine: Noise,
    trees: Noise,
}

const CAVE_STEP: usize = 4;
const CAVE_XZ: usize = 5; // 0,4,8,12,16
const CAVE_Y: usize = CHUNK_H / CAVE_STEP + 1;

// Ravine profile: how far from the centre line is cut, at the rim and the floor.
const RAVINE_RIM: f32 = 0.07;
const RAVINE_FLOOR: f32 = 0.018;
const RAVINE_BOTTOM: i32 = 8;

const MINESHAFT_REGION: i32 = 8; // chunks
const MINESHAFT_REACH: i32 = 44; // blocks from the hub along each corridor

// Structures are anchored in world space rather than chunk space. A chunk
// checks the region it belongs to and the eight around it, then writes only
// the pieces that overlap it. That keeps every border identical without
// generating neighbouring chunks.
const VILLAGE_REGION: i32 = 12; // chunks (192 blocks)
const STRONGHOLD_REGION: i32 = 24; // chunks (384 blocks)
const DUNGEON_REGION: i32 = 6; // chunks (96 blocks)

impl WorldGen {
    pub fn new(seed: u64) -> WorldGen {
        WorldGen {
            seed,
            elevation: Noise::new(seed ^ 0x1111),
            detail: Noise::new(seed ^ 0x2222),
            hill: Noise::new(seed ^ 0x3333),
            temperature: Noise::new(seed ^ 0x4444),
            humidity: Noise::new(seed ^ 0x5555),
            river: Noise::new(seed ^ 0x6666),
            cave: Noise::new(seed ^ 0x7777),
            cave2: Noise::new(seed ^ 0x8888),
            ravine: Noise::new(seed ^ 0x6A6A),
            trees: Noise::new(seed ^ 0x9999),
        }
    }

    /// Distance from the centre line of a ravine, in noise units.
    fn ravine_line(&self, x: i32, z: i32) -> f32 {
        self.ravine.fbm2(x as f32, z as f32, 2, 0.0026).abs()
    }

    /// Continuous terrain elevation before biome carving.
    fn raw_height(&self, x: i32, z: i32) -> f32 {
        let fx = x as f32;
        let fz = z as f32;
        let elev = self.elevation.fbm2(fx, fz, 5, 0.0035);
        let detail = self.detail.fbm2(fx, fz, 3, 0.022);
        let hill = self.hill.fbm2(fx, fz, 2, 0.0016);
        // Mountains grow with a large-scale field so plains and hills blend.
        let amp = 5.0 + hill.max(0.0) * 42.0;
        let mut h = 66.0 + elev * amp + detail * 2.5;
        // Ocean floor: pull deep where the elevation field is very low.
        if elev < -0.32 {
            h -= (-0.32 - elev) * 30.0;
        }
        // Rivers: a thin band of near-zero river noise carves down to just below
        // sea level.
        let r = self.river.fbm2(fx, fz, 2, 0.0055);
        let r = if r < 0.0 { -r } else { r };
        if r < 0.045 {
            let carve = 1.0 - r / 0.045;
            h -= carve * 6.0;
        }
        h
    }

    pub fn biome_at(&self, x: i32, z: i32) -> Biome {
        let fx = x as f32;
        let fz = z as f32;
        let h = self.raw_height(x, z);
        if h < SEA_LEVEL as f32 - 2.0 {
            // Still water even when the column is a river bed.
            return Biome::Ocean;
        }
        let r = self.river.fbm2(fx, fz, 2, 0.0055);
        if r.abs() < 0.045 && h < 70.0 {
            return Biome::River;
        }
        let temp = self.temperature.fbm2(fx, fz, 2, 0.0022);
        let humid = self.humidity.fbm2(fx, fz, 2, 0.0026);
        if h > 84.0 {
            return Biome::ExtremeHills;
        }
        if temp > 0.28 && humid < 0.05 {
            return Biome::Desert;
        }
        if temp < -0.22 {
            return Biome::Taiga;
        }
        if humid > 0.30 && temp > -0.05 && h < 70.0 {
            return Biome::Swamp;
        }
        if humid < 0.02 {
            return Biome::Plains;
        }
        Biome::Forest
    }

    pub fn surface_height(&self, x: i32, z: i32) -> i32 {
        let mut h = self.raw_height(x, z);
        let biome = self.biome_at(x, z);
        // Deserts are flatter, swamps are low and wet, extreme hills are rugged.
        match biome {
            Biome::Desert => h = h * 0.75 + 66.0 * 0.25,
            Biome::Swamp => h = h.min(64.0),
            Biome::ExtremeHills => h += 6.0,
            // Water you cannot get under is not water: rivers and oceans both
            // need a bed deep enough to swim in, or the sea is a puddle one
            // block deep and the camera never goes below the surface.
            Biome::Ocean => h = h.min(SEA_LEVEL as f32 - 5.0),
            Biome::River => h = h.min(SEA_LEVEL as f32 - 3.0),
            _ => {}
        }
        h = h.clamp(3.0, (CHUNK_H - 8) as f32);
        h as i32
    }

    /// Generate one chunk. Light is computed separately by `light::relight_chunk`.
    pub fn generate(&self, cx: i32, cz: i32) -> Chunk {
        let mut chunk = Chunk::new(cx, cz);
        let base_x = cx * CHUNK_W as i32;
        let base_z = cz * CHUNK_W as i32;

        // Cache per-column surface data.
        let mut surf = [0i32; 256];
        let mut biome_of = [Biome::Plains; 256];
        for z in 0..CHUNK_W {
            for x in 0..CHUNK_W {
                let wx = base_x + x as i32;
                let wz = base_z + z as i32;
                surf[z * CHUNK_W + x] = self.surface_height(wx, wz);
                biome_of[z * CHUNK_W + x] = self.biome_at(wx, wz);
            }
        }

        // Coarse cave lattice, interpolated per block.
        let mut cave_grid = [0f32; CAVE_XZ * CAVE_Y * CAVE_XZ];
        let mut gi = 0;
        for yi in 0..CAVE_Y {
            for zi in 0..CAVE_XZ {
                for xi in 0..CAVE_XZ {
                    let wx = base_x + (xi * CAVE_STEP) as i32;
                    let wz = base_z + (zi * CAVE_STEP) as i32;
                    let wy = (yi * CAVE_STEP) as f32;
                    // Tunnels are the thin shells around a zero crossing of the
                    // noise field, which is what gives Minecraft's long,
                    // connected cave systems instead of isolated blobs.
                    let n = self.cave.fbm3(wx as f32, wy, wz as f32, 3, 0.016);
                    let warp = self.cave2.noise3(wx as f32 * 0.02, wy * 0.02, wz as f32 * 0.02) * 0.25;
                    cave_grid[gi] = (n + warp).abs();
                    gi += 1;
                }
            }
        }
        let cave_at = |x: usize, y: usize, z: usize| -> f32 {
            let gx = x / CAVE_STEP;
            let gy = y / CAVE_STEP;
            let gz = z / CAVE_STEP;
            let tx = (x % CAVE_STEP) as f32 / CAVE_STEP as f32;
            let ty = (y % CAVE_STEP) as f32 / CAVE_STEP as f32;
            let tz = (z % CAVE_STEP) as f32 / CAVE_STEP as f32;
            let idx = |xi: usize, yi: usize, zi: usize| {
                yi * CAVE_XZ * CAVE_XZ + zi * CAVE_XZ + xi
            };
            let x1 = (gx + 1).min(CAVE_XZ - 1);
            let y1 = (gy + 1).min(CAVE_Y - 1);
            let z1 = (gz + 1).min(CAVE_XZ - 1);
            let c000 = cave_grid[idx(gx, gy, gz)];
            let c100 = cave_grid[idx(x1, gy, gz)];
            let c010 = cave_grid[idx(gx, y1, gz)];
            let c110 = cave_grid[idx(x1, y1, gz)];
            let c001 = cave_grid[idx(gx, gy, z1)];
            let c101 = cave_grid[idx(x1, gy, z1)];
            let c011 = cave_grid[idx(gx, y1, z1)];
            let c111 = cave_grid[idx(x1, y1, z1)];
            let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
            let x00 = lerp(c000, c100, tx);
            let x10 = lerp(c010, c110, tx);
            let x01 = lerp(c001, c101, tx);
            let x11 = lerp(c011, c111, tx);
            let y0 = lerp(x00, x10, ty);
            let y1v = lerp(x01, x11, ty);
            lerp(y0, y1v, tz)
        };

        // --- terrain ------------------------------------------------------
        for z in 0..CHUNK_W {
            for x in 0..CHUNK_W {
                let h = surf[z * CHUNK_W + x];
                let biome = biome_of[z * CHUNK_W + x];
                let (top, filler) = surface_materials(biome);
                for y in 0..CHUNK_H as i32 {
                    let blk = if y == 0 {
                        b::BEDROCK
                    } else if y < 3 && Rng::from_pos(self.seed, base_x + x as i32, y, base_z + z as i32)
                        .chance(0.6)
                    {
                        b::BEDROCK
                    } else if y > h {
                        if y <= SEA_LEVEL { b::WATER } else { b::AIR }
                    } else if y == h {
                        if y <= SEA_LEVEL - 1 && biome == Biome::Ocean {
                            b::SAND
                        } else {
                            top
                        }
                    } else if y >= h - 3 {
                        filler
                    } else {
                        b::STONE
                    };
                    chunk.set(x, y as usize, z, blk);
                }
            }
        }

        // A cave must stay under the *lowest* ground nearby, not just under its
        // own column: on a slope the surface height of the column is well above
        // the ground a few blocks downhill, so carving to `h - 4` opened mouths
        // in the hillside that read as black holes in the world.
        let mut sealed = vec![0i32; CHUNK_W * CHUNK_W];
        for z in 0..CHUNK_W {
            for x in 0..CHUNK_W {
                let mut low = i32::MAX;
                for dz in -2i32..=2 {
                    for dx in -2i32..=2 {
                        let nx = (x as i32 + dx).clamp(0, CHUNK_W as i32 - 1) as usize;
                        let nz = (z as i32 + dz).clamp(0, CHUNK_W as i32 - 1) as usize;
                        low = low.min(surf[nz * CHUNK_W + nx]);
                    }
                }
                sealed[z * CHUNK_W + x] = low - 5;
            }
        }

        // --- caves --------------------------------------------------------
        for z in 0..CHUNK_W {
            for x in 0..CHUNK_W {
                let h = sealed[z * CHUNK_W + x];
                // Five blocks of rock under the lowest nearby ground, so an
                // entrance cannot open out of a hillside.
                let mut y = 4;
                while y < h.min(CHUNK_H as i32 - 1) {
                    let v = cave_at(x, y as usize, z);
                    if v < 0.085 {
                        let blk = chunk.get(x, y as usize, z);
                        if blk == b::STONE || blk == b::DIRT {
                            chunk.set(x, y as usize, z, if y < 10 { b::LAVA } else { b::AIR });
                        }
                    }
                    y += 1;
                }
            }
        }

        // --- ravines ------------------------------------------------------
        // A ravine is the same zero-crossing trick as a cave, but in two
        // dimensions: a narrow band of the field is cut from the surface down
        // to the lava layer, widening towards the rim so the walls slope.
        for z in 0..CHUNK_W {
            for x in 0..CHUNK_W {
                let h = surf[z * CHUNK_W + x];
                if h <= SEA_LEVEL + 6 {
                    continue;
                }
                let wx = base_x + x as i32;
                let wz = base_z + z as i32;
                let n = self.ravine_line(wx, wz);
                if n >= RAVINE_RIM {
                    continue;
                }
                let depth = (h - RAVINE_BOTTOM).max(1) as f32;
                let mut y = RAVINE_BOTTOM;
                while y <= h {
                    let t = ((y - RAVINE_BOTTOM) as f32 / depth).clamp(0.0, 1.0);
                    let width = RAVINE_FLOOR + (RAVINE_RIM - RAVINE_FLOOR) * t;
                    if n < width {
                        let blk = chunk.get(x, y as usize, z);
                        if blk != b::AIR && blk != b::BEDROCK && blk != b::WATER {
                            chunk.set(
                                x,
                                y as usize,
                                z,
                                if y <= RAVINE_BOTTOM + 1 {
                                    b::LAVA
                                } else {
                                    b::AIR
                                },
                            );
                        }
                    }
                    y += 1;
                }
            }
        }

        // --- abandoned mineshafts -----------------------------------------
        let rx = cx.div_euclid(MINESHAFT_REGION);
        let rz = cz.div_euclid(MINESHAFT_REGION);
        for mz in (rz - 1)..=(rz + 1) {
            for mx in (rx - 1)..=(rx + 1) {
                let Some((hx, hz, hy)) = self.mineshaft_hub(mx, mz) else {
                    continue;
                };
                self.carve_mineshaft(&mut chunk, &surf, hx, hz, hy);
            }
        }

        // --- ore veins ----------------------------------------------------
        self.generate_ores(&mut chunk, cx, cz);

        // --- surface decoration ------------------------------------------
        self.decorate(&mut chunk, &surf, &biome_of);

        // Structures go after decoration so a house clears the trees that
        // would otherwise grow through its floor. Every structure is derived
        // from a world-space anchor, so a chunk only has to write the part of
        // the plan that falls inside itself and neighbours agree at borders.
        self.generate_structures(&mut chunk, cx, cz);

        chunk.recalc_height();
        chunk.generated = true;
        chunk.dirty = true;
        chunk.dirty_sections = u32::MAX;
        chunk.modified = false;
        chunk
    }

    /// The single mineshaft hub in a region of chunks, if this region has one.
    fn mineshaft_hub(&self, rx: i32, rz: i32) -> Option<(i32, i32, i32)> {
        let mut rng = Rng::from_pos(self.seed ^ 0x5A5A, rx, 0, rz);
        if !rng.chance(0.7) {
            return None;
        }
        let span = MINESHAFT_REGION * CHUNK_W as i32;
        let hx = rx * span + rng.range_i(20, span - 20);
        let hz = rz * span + rng.range_i(20, span - 20);
        let hy = rng.range_i(18, 34);
        Some((hx, hz, hy))
    }

    fn carve_mineshaft(
        &self,
        chunk: &mut Chunk,
        surf: &[i32; 256],
        hx: i32,
        hz: i32,
        hy: i32,
    ) {
        let base_x = chunk.cx * CHUNK_W as i32;
        let base_z = chunk.cz * CHUNK_W as i32;
        // Most of the nine hubs around a chunk are nowhere near it. Bail out
        // before walking their corridors, or every chunk pays for all of them.
        if hx + MINESHAFT_REACH < base_x
            || hx - MINESHAFT_REACH >= base_x + CHUNK_W as i32
            || hz + MINESHAFT_REACH < base_z
            || hz - MINESHAFT_REACH >= base_z + CHUNK_W as i32
        {
            return;
        }
        // Main east-west corridor: three wide, three high, with a floor left
        // in place for the rails.
        for x in (hx - MINESHAFT_REACH)..=(hx + MINESHAFT_REACH) {
            for dz in -1..=1 {
                for dy in 0..=2 {
                    mine_carve(chunk, surf, base_x, base_z, x, hy + dy, hz + dz, hy);
                }
            }
            mine_rail(chunk, surf, base_x, base_z, x, hy, hz);
            if (x - hx).rem_euclid(7) == 0 {
                for dy in 0..=2 {
                    mine_place(chunk, base_x, base_z, x, hy + dy, hz - 2, b::PLANKS_OAK);
                    mine_place(chunk, base_x, base_z, x, hy + dy, hz + 2, b::PLANKS_OAK);
                }
                for dz in -1..=1 {
                    mine_place(chunk, base_x, base_z, x, hy + 2, hz + dz, b::PLANKS_OAK);
                }
            }
            if (x - hx).rem_euclid(11) == 0 {
                mine_place(chunk, base_x, base_z, x, hy, hz - 1, b::TORCH);
            }
        }
        // Cross corridor on the north-south axis.
        for z in (hz - MINESHAFT_REACH)..=(hz + MINESHAFT_REACH) {
            for dx in -1..=1 {
                for dy in 0..=2 {
                    mine_carve(chunk, surf, base_x, base_z, hx + dx, hy + dy, z, hy);
                }
            }
            mine_rail(chunk, surf, base_x, base_z, hx, hy, z);
            if (z - hz).rem_euclid(7) == 0 && z != hz {
                for dy in 0..=2 {
                    mine_place(chunk, base_x, base_z, hx - 2, hy + dy, z, b::PLANKS_OAK);
                    mine_place(chunk, base_x, base_z, hx + 2, hy + dy, z, b::PLANKS_OAK);
                }
                for dx in -1..=1 {
                    mine_place(chunk, base_x, base_z, hx + dx, hy + 2, z, b::PLANKS_OAK);
                }
            }
        }
        // A few lights in the crossing so a player can find the hub.
        for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            mine_place(chunk, base_x, base_z, hx + dx, hy, hz + dz, b::TORCH);
        }
    }

    fn generate_ores(&self, chunk: &mut Chunk, cx: i32, cz: i32) {
        let base_x = cx * CHUNK_W as i32;
        let base_z = cz * CHUNK_W as i32;
        let mut rng = Rng::from_pos(self.seed ^ 0xA5A5, cx, 0, cz);
        // (block, veins, vein size, min y, max y)
        const ORES: [(u16, u32, u32, i32, i32); 7] = [
            (b::COAL_ORE, 20, 12, 5, 100),
            (b::IRON_ORE, 16, 8, 5, 68),
            (b::GOLD_ORE, 3, 6, 5, 34),
            (b::REDSTONE_ORE, 6, 7, 5, 22),
            (b::DIAMOND_ORE, 2, 5, 5, 18),
            (b::LAPIS_ORE, 2, 6, 5, 32),
            (b::GRAVEL, 8, 14, 40, 110),
        ];
        for (blk, veins, size, min_y, max_y) in ORES {
            for _ in 0..veins {
                let mut ox = rng.below(CHUNK_W as u32) as i32;
                let mut oz = rng.below(CHUNK_W as u32) as i32;
                let mut oy = rng.range_i(min_y, max_y);
                for _ in 0..size {
                    if ox >= 0
                        && ox < 16
                        && oz >= 0
                        && oz < 16
                        && oy >= min_y
                        && oy <= max_y
                    {
                        let cur = chunk.get(ox as usize, oy as usize, oz as usize);
                        if cur == b::STONE {
                            chunk.set(ox as usize, oy as usize, oz as usize, blk);
                        }
                    }
                    // random walk
                    match rng.below(6) {
                        0 => ox += 1,
                        1 => ox -= 1,
                        2 => oy += 1,
                        3 => oy -= 1,
                        4 => oz += 1,
                        _ => oz -= 1,
                    }
                }
            }
        }
        let _ = (base_x, base_z);
    }

    fn decorate(&self, chunk: &mut Chunk, surf: &[i32; 256], biome_of: &[Biome; 256]) {
        let base_x = chunk.cx * CHUNK_W as i32;
        let base_z = chunk.cz * CHUNK_W as i32;

        // Plants inside this chunk.
        for z in 0..CHUNK_W {
            for x in 0..CHUNK_W {
                let h = surf[z * CHUNK_W + x];
                if h <= SEA_LEVEL {
                    continue;
                }
                // A ravine may have taken the surface away; do not plant on air.
                let ground = chunk.get(x, h as usize, z);
                if ground == b::AIR || ground == b::WATER || ground == b::LAVA {
                    continue;
                }
                let biome = biome_of[z * CHUNK_W + x];
                let wx = base_x + x as i32;
                let wz = base_z + z as i32;
                let above = chunk.get(x, (h + 1) as usize, z);
                if above != b::AIR {
                    continue;
                }
                let mut rng = Rng::from_pos(self.seed ^ 0xBEEF, wx, h, wz);
                match biome {
                    Biome::Desert => {
                        if rng.chance(0.006) {
                            let height = rng.range_i(1, 3);
                            for i in 1..=height {
                                if (h + i) < CHUNK_H as i32 {
                                    chunk.set(x, (h + i) as usize, z, b::CACTUS);
                                }
                            }
                        }
                        if rng.chance(0.002) {
                            chunk.set(x, (h + 1) as usize, z, b::DEAD_BUSH);
                        }
                    }
                    Biome::Swamp | Biome::Forest | Biome::Taiga | Biome::Plains => {
                        let grass_chance = match biome {
                            Biome::Swamp => 0.30,
                            Biome::Forest => 0.22,
                            Biome::Taiga => 0.10,
                            _ => 0.18,
                        };
                        if rng.chance(grass_chance) {
                            chunk.set(x, (h + 1) as usize, z, b::TALL_GRASS);
                        } else if rng.chance(0.012) {
                            chunk.set(x, (h + 1) as usize, z, b::DANDELION);
                        } else if rng.chance(0.012) {
                            chunk.set(x, (h + 1) as usize, z, b::ROSE);
                        } else if biome == Biome::Swamp && rng.chance(0.01) {
                            chunk.set(x, (h + 1) as usize, z, b::BROWN_MUSHROOM);
                        } else if biome == Biome::Swamp && rng.chance(0.01) {
                            chunk.set(x, (h + 1) as usize, z, b::RED_MUSHROOM);
                        }
                    }
                    _ => {}
                }
                // Sugar cane next to water.
                if rng.chance(0.02) {
                    let near_water = [(1i32, 0i32), (-1, 0), (0, 1), (0, -1)]
                        .iter()
                        .any(|(dx, dz)| {
                            let nx = wx + dx;
                            let nz = wz + dz;
                            let ny = self.surface_height(nx, nz);
                            ny <= SEA_LEVEL
                        });
                    if near_water {
                        for i in 1..=rng.range_i(1, 3) {
                            if (h + i) < CHUNK_H as i32 {
                                chunk.set(x, (h + i) as usize, z, b::SUGAR_CANE);
                            }
                        }
                    }
                }
            }
        }

        // Trees: consider columns slightly outside this chunk so canopies and
        // trunks that cross the border are generated exactly once, by the chunk
        // that owns each block.
        // One tree per jittered grid cell rather than one per column: at ten
        // percent per column a forest packed its canopies edge to edge, so a new
        // world opened with a solid leaf ceiling at head height and no sky. The
        // grid keeps trunks at least TREE_CELL - 2 * TREE_INSET apart, which
        // leaves real gaps whatever the biome.
        const TREE_CELL: i32 = 9;
        const TREE_INSET: i32 = 2;
        let cell_x0 = (base_x - 2).div_euclid(TREE_CELL);
        let cell_x1 = (base_x + CHUNK_W as i32 + 1).div_euclid(TREE_CELL);
        let cell_z0 = (base_z - 2).div_euclid(TREE_CELL);
        let cell_z1 = (base_z + CHUNK_W as i32 + 1).div_euclid(TREE_CELL);
        for cell_z in cell_z0..=cell_z1 {
            for cell_x in cell_x0..=cell_x1 {
                let mut rng = Rng::from_pos(self.seed ^ 0x7E7E, cell_x, 0, cell_z);
                let ox = rng.range_i(TREE_INSET, TREE_CELL - TREE_INSET - 1);
                let oz = rng.range_i(TREE_INSET, TREE_CELL - TREE_INSET - 1);
                let wx = cell_x * TREE_CELL + ox;
                let wz = cell_z * TREE_CELL + oz;
                let tx = wx - base_x;
                let tz = wz - base_z;
                if tx < -2 || tx > CHUNK_W as i32 + 1 || tz < -2 || tz > CHUNK_W as i32 + 1 {
                    continue;
                }
                let biome = self.biome_at(wx, wz);
                let density = tree_density(biome);
                if density <= 0.0 {
                    continue;
                }
                if !rng.chance(density) {
                    continue;
                }
                let kind = match biome {
                    Biome::Taiga => TreeKind::Spruce,
                    Biome::Forest => {
                        if rng.chance(0.25) {
                            TreeKind::Birch
                        } else {
                            TreeKind::Oak
                        }
                    }
                    _ => TreeKind::Oak,
                };
                let height = rng.range_i(4, 6) + if kind == TreeKind::Spruce { 2 } else { 0 };
                self.place_tree(chunk, tx, tz, height, kind, &mut rng);
            }
        }
    }

    fn place_tree(
        &self,
        chunk: &mut Chunk,
        tx: i32,
        tz: i32,
        height: i32,
        kind: TreeKind,
        rng: &mut Rng,
    ) {
        let wx = chunk.cx * CHUNK_W as i32 + tx;
        let wz = chunk.cz * CHUNK_W as i32 + tz;
        let ground = self.surface_height(wx, wz);
        // Check that the trunk is on solid ground and inside this chunk's write range.
        if ground <= SEA_LEVEL + 1 {
            return;
        }
        // A ravine opens the surface here, so a tree would hang over the gap.
        if ground > SEA_LEVEL + 6 && self.ravine_line(wx, wz) < RAVINE_RIM {
            return;
        }
        let (log, leaves) = match kind {
            TreeKind::Oak => (b::LOG_OAK, b::LEAVES_OAK),
            TreeKind::Birch => (b::LOG_BIRCH, b::LEAVES_BIRCH),
            TreeKind::Spruce => (b::LOG_SPRUCE, b::LEAVES_SPRUCE),
        };
        let set = |chunk: &mut Chunk, x: i32, y: i32, z: i32, blk: u16, replace_only_air: bool| {
            if x < 0 || z < 0 || x >= CHUNK_W as i32 || z >= CHUNK_W as i32 || y < 0 || y >= CHUNK_H as i32
            {
                return;
            }
            let cur = chunk.get(x as usize, y as usize, z as usize);
            if replace_only_air && cur != b::AIR && cur != b::LEAVES_OAK && cur != b::LEAVES_BIRCH && cur != b::LEAVES_SPRUCE {
                return;
            }
            chunk.set(x as usize, y as usize, z as usize, blk);
        };

        // Trunk
        for i in 0..height {
            set(chunk, tx, ground + 1 + i, tz, log, false);
        }
        // Canopy
        let top = ground + height;
        let radius: i32 = if kind == TreeKind::Spruce { 2 } else { 2 };
        for dy in -2i32..=1 {
            let r: i32 = if dy >= 1 { radius - 1 } else { radius };
            let yy = top + dy;
            for dz in -r..=r {
                for dx in -r..=r {
                    // Skip the corners of the widest layers for a rounder crown.
                    if dx.abs() == r && dz.abs() == r && (dy >= 0 || rng.chance(0.5)) {
                        continue;
                    }
                    if dx == 0 && dz == 0 && dy < 1 {
                        continue;
                    }
                    set(chunk, tx + dx, yy, tz + dz, leaves, true);
                }
            }
        }
    }

    // ------------------------------------------------------------------
    // Villages, strongholds and dungeons
    // ------------------------------------------------------------------

    /// World-space site for one village region. Returning `None` for an
    /// invalid site is intentional: villages only appear on dry, walkable
    /// ground, and every chunk can make the same decision without neighbours.
    fn village_site(&self, rx: i32, rz: i32) -> Option<(i32, i32, i32)> {
        let mut rng = Rng::from_pos(self.seed ^ 0x71A6E, rx, 0, rz);
        if !rng.chance(0.78) {
            return None;
        }
        let span = VILLAGE_REGION * CHUNK_W as i32;
        let x = rx * span + rng.range_i(42, span - 42);
        let z = rz * span + rng.range_i(42, span - 42);
        let h = self.surface_height(x, z);
        let biome = self.biome_at(x, z);
        if h <= SEA_LEVEL + 1 || matches!(biome, Biome::Ocean | Biome::River) {
            return None;
        }
        Some((x, z, h))
    }

    fn stronghold_site(&self, rx: i32, rz: i32) -> Option<(i32, i32, i32)> {
        let mut rng = Rng::from_pos(self.seed ^ 0x57A06, rx, 0, rz);
        if !rng.chance(0.82) {
            return None;
        }
        let span = STRONGHOLD_REGION * CHUNK_W as i32;
        let x = rx * span + span / 2 + rng.range_i(-90, 90);
        let z = rz * span + span / 2 + rng.range_i(-90, 90);
        let h = self.surface_height(x, z);
        let y = rng.range_i(24, 36);
        if h < y + 14 {
            return None;
        }
        Some((x, z, y))
    }

    fn dungeon_site(&self, rx: i32, rz: i32) -> Option<(i32, i32, i32)> {
        let mut rng = Rng::from_pos(self.seed ^ 0xD069E0, rx, 0, rz);
        if !rng.chance(0.62) {
            return None;
        }
        let span = DUNGEON_REGION * CHUNK_W as i32;
        let x = rx * span + rng.range_i(18, span - 18);
        let z = rz * span + rng.range_i(18, span - 18);
        let h = self.surface_height(x, z);
        let y = h - rng.range_i(18, 36);
        if y < 10 || h - y < 12 {
            return None;
        }
        Some((x, z, y))
    }

    fn generate_structures(&self, chunk: &mut Chunk, cx: i32, cz: i32) {
        let vx = cx.div_euclid(VILLAGE_REGION);
        let vz = cz.div_euclid(VILLAGE_REGION);
        for rz in (vz - 1)..=(vz + 1) {
            for rx in (vx - 1)..=(vx + 1) {
                self.apply_village(chunk, rx, rz);
            }
        }
        // A stronghold or dungeon is small compared with its region and its
        // anchor is inset far enough that it cannot reach a neighbouring
        // region, so only the region containing this chunk has to be checked.
        self.apply_stronghold(
            chunk,
            cx.div_euclid(STRONGHOLD_REGION),
            cz.div_euclid(STRONGHOLD_REGION),
        );
        self.apply_dungeon(
            chunk,
            cx.div_euclid(DUNGEON_REGION),
            cz.div_euclid(DUNGEON_REGION),
        );
    }

    fn apply_village(&self, chunk: &mut Chunk, rx: i32, rz: i32) {
        let Some((vx, vz, vy)) = self.village_site(rx, rz) else {
            return;
        };
        let base_x = chunk.cx * CHUNK_W as i32;
        let base_z = chunk.cz * CHUNK_W as i32;
        // The village's reach is bounded by the lots below; skip regions that
        // cannot touch this chunk before doing any work.
        if vx + 62 < base_x || vx - 62 >= base_x + CHUNK_W as i32
            || vz + 62 < base_z || vz - 62 >= base_z + CHUNK_W as i32
        {
            return;
        }
        let biome = self.biome_at(vx, vz);
        let (wall, roof) = match biome {
            Biome::Desert => (b::SANDSTONE, b::SANDSTONE),
            _ => (b::PLANKS_OAK, b::PLANKS_OAK),
        };
        let mut layout = Rng::from_pos(self.seed ^ 0x71A6E, vx, 1, vz);
        self.village_well(chunk, base_x, base_z, vx, vz, vy);

        // Fixed lots keep houses apart; the RNG only jitters their size and
        // which side the door faces.
        let lots = [(-32, -27), (20, -31), (-35, 18), (22, 22), (0, -42), (0, 36)];
        for (i, (ox, oz)) in lots.iter().enumerate() {
            let w = 7 + layout.range_i(0, 2);
            let d = 7 + layout.range_i(0, 2);
            let x = vx + ox - w / 2;
            let z = vz + oz - d / 2;
            let side = if ox.abs() > oz.abs() {
                if *ox > 0 { 2 } else { 0 }
            } else if *oz > 0 {
                3
            } else {
                1
            };
            self.village_house(
                chunk, base_x, base_z, x, z, w, d, vy, wall, roof, side,
            );
            if i == 0 || i == 3 {
                self.village_lamp(chunk, base_x, base_z, x - 2, z - 2, vy);
            }
        }
        self.village_farm(chunk, base_x, base_z, vx - 18, vz + 27, vy);
        self.village_lamp(chunk, base_x, base_z, vx + 28, vz - 20, vy);
        self.village_lamp(chunk, base_x, base_z, vx - 25, vz - 23, vy);
    }

    fn village_well(
        &self,
        chunk: &mut Chunk,
        base_x: i32,
        base_z: i32,
        vx: i32,
        vz: i32,
        y: i32,
    ) {
        for dz in -4..=4 {
            for dx in -4..=4 {
                self.level_village_column(chunk, base_x, base_z, vx + dx, vz + dz, y, b::COBBLESTONE);
            }
        }
        for dz in -2i32..=2 {
            for dx in -2i32..=2 {
                let edge = dx.abs() == 2 || dz.abs() == 2;
                let blk = if edge { b::COBBLESTONE } else { b::WATER };
                struct_set(chunk, base_x, base_z, vx + dx, y, vz + dz, blk);
            }
        }
        for (dx, dz) in [(-2, -2), (2, -2), (-2, 2), (2, 2)] {
            for dy in 1..=3 {
                struct_set(chunk, base_x, base_z, vx + dx, y + dy, vz + dz, b::FENCE_OAK);
            }
        }
        for dz in -2..=2 {
            for dx in -2..=2 {
                struct_set(chunk, base_x, base_z, vx + dx, y + 4, vz + dz, b::PLANKS_OAK);
            }
        }
    }

    fn village_house(
        &self,
        chunk: &mut Chunk,
        base_x: i32,
        base_z: i32,
        x0: i32,
        z0: i32,
        w: i32,
        d: i32,
        y: i32,
        wall: u16,
        roof: u16,
        door_side: u8,
    ) {
        // A one-block skirt around the footprint keeps the flattened garden
        // from ending in a sheer wall of dirt.
        for dz in -1..=d {
            for dx in -1..=w {
                self.level_village_column(chunk, base_x, base_z, x0 + dx, z0 + dz, y, b::COBBLESTONE);
            }
        }
        for dz in 0..d {
            for dx in 0..w {
                struct_set(chunk, base_x, base_z, x0 + dx, y, z0 + dz, b::PLANKS_OAK);
            }
        }
        for dy in 1..=3 {
            for dz in 0..d {
                for dx in 0..w {
                    let edge = dx == 0 || dz == 0 || dx == w - 1 || dz == d - 1;
                    if !edge {
                        continue;
                    }
                    let corner = (dx == 0 || dx == w - 1) && (dz == 0 || dz == d - 1);
                    let window = dy == 2
                        && ((dx == 0 || dx == w - 1) && dz == d / 2
                            || (dz == 0 || dz == d - 1) && dx == w / 2);
                    let blk = if corner {
                        b::LOG_OAK
                    } else if window {
                        b::GLASS_PANE
                    } else {
                        wall
                    };
                    struct_set(chunk, base_x, base_z, x0 + dx, y + dy, z0 + dz, blk);
                }
            }
        }
        // A flat plank roof with a one-block overhang.
        for dz in -1..=d {
            for dx in -1..=w {
                struct_set(chunk, base_x, base_z, x0 + dx, y + 4, z0 + dz, roof);
            }
        }
        // Door: the two-block oak door with its facing state.
        let (dx, dz, dir) = match door_side {
            0 => (0, d / 2, 2),
            1 => (w / 2, 0, 3),
            2 => (w - 1, d / 2, 0),
            _ => (w / 2, d - 1, 1),
        };
        let lower = crate::blocks::make_state(dir, false, false);
        struct_set_state(chunk, base_x, base_z, x0 + dx, y + 1, z0 + dz, b::DOOR_WOOD, lower);
        struct_set_state(chunk, base_x, base_z, x0 + dx, y + 2, z0 + dz, b::DOOR_WOOD, lower | crate::blocks::DOOR_UPPER);
        // Walkway out from the door.
        let step_dir = crate::blocks::DIR_NORMALS[dir as usize];
        let (pdx, pdz) = (step_dir[0], step_dir[2]);
        for step in 1..=5 {
            struct_set(chunk, base_x, base_z, x0 + dx + pdx * step, y, z0 + dz + pdz * step, b::GRAVEL);
        }
        struct_set(chunk, base_x, base_z, x0 + 1, y + 1, z0 + 1, b::TORCH);
        struct_set(chunk, base_x, base_z, x0 + w - 2, y + 1, z0 + d - 2, b::CRAFTING_TABLE);
    }

    fn village_farm(
        &self,
        chunk: &mut Chunk,
        base_x: i32,
        base_z: i32,
        x0: i32,
        z0: i32,
        y: i32,
    ) {
        for dz in -1..=7 {
            for dx in -1..=9 {
                self.level_village_column(chunk, base_x, base_z, x0 + dx, z0 + dz, y, b::DIRT);
            }
        }
        for dz in 0..7 {
            for dx in 0..9 {
                let edge = dx == 0 || dz == 0 || dx == 8 || dz == 6;
                if edge {
                    struct_set(chunk, base_x, base_z, x0 + dx, y + 1, z0 + dz, b::FENCE_OAK);
                } else if dx == 4 || dz == 3 {
                    struct_set(chunk, base_x, base_z, x0 + dx, y, z0 + dz, b::WATER);
                } else {
                    struct_set(chunk, base_x, base_z, x0 + dx, y, z0 + dz, b::FARMLAND);
                    struct_set(chunk, base_x, base_z, x0 + dx, y + 1, z0 + dz, b::WHEAT);
                }
            }
        }
    }

    fn village_lamp(
        &self,
        chunk: &mut Chunk,
        base_x: i32,
        base_z: i32,
        x: i32,
        z: i32,
        y: i32,
    ) {
        for dy in 0..=2 {
            struct_set(chunk, base_x, base_z, x, y + 1 + dy, z, b::FENCE_OAK);
        }
        struct_set(chunk, base_x, base_z, x, y + 4, z, b::TORCH);
    }

    fn level_village_column(
        &self,
        chunk: &mut Chunk,
        base_x: i32,
        base_z: i32,
        wx: i32,
        wz: i32,
        floor_y: i32,
        floor: u16,
    ) {
        let surf = self.surface_height(wx, wz);
        let top = (floor_y + 9).max(surf + 1);
        for y in (floor_y + 1)..=top {
            struct_air(chunk, base_x, base_z, wx, y, wz);
        }
        // Fill under the platform where the terrain drops away.
        if surf < floor_y {
            for y in (surf + 1)..floor_y {
                struct_set(chunk, base_x, base_z, wx, y, wz, b::DIRT);
            }
        }
        struct_set(chunk, base_x, base_z, wx, floor_y, wz, floor);
    }

    fn apply_stronghold(&self, chunk: &mut Chunk, rx: i32, rz: i32) {
        let Some((sx, sz, sy)) = self.stronghold_site(rx, rz) else {
            return;
        };
        let base_x = chunk.cx * CHUNK_W as i32;
        let base_z = chunk.cz * CHUNK_W as i32;
        if sx + 78 < base_x || sx - 78 >= base_x + CHUNK_W as i32
            || sz + 78 < base_z || sz - 78 >= base_z + CHUNK_W as i32
        {
            return;
        }
        let mut layout = Rng::from_pos(self.seed ^ 0x57A06, sx, 2, sz);
        self.stronghold_room(chunk, base_x, base_z, sx - 7, sz - 6, 15, 13, sy, 5);
        // Four wings make the stronghold readable from the central hall.
        for dir in 0..4u8 {
            let len = layout.range_i(18, 34);
            let wing_dir = crate::blocks::DIR_NORMALS[dir as usize];
            let (ox, oz) = (wing_dir[0], wing_dir[2]);
            let (w, d) = if ox != 0 { (len, 3) } else { (3, len) };
            let x0 = if ox > 0 { sx + 8 } else if ox < 0 { sx - 8 - len } else { sx - 1 };
            let z0 = if oz > 0 { sz + 7 } else if oz < 0 { sz - 7 - len } else { sz - 1 };
            self.stronghold_room(chunk, base_x, base_z, x0, z0, w, d, sy, 4);
            let (ex, ez) = if ox != 0 {
                (if ox > 0 { x0 + w } else { x0 - 9 }, sz - 4)
            } else {
                (sx - 4, if oz > 0 { z0 + d } else { z0 - 9 })
            };
            self.stronghold_room(chunk, base_x, base_z, ex, ez, 9, 9, sy, 5);
            if dir == 0 {
                // A small end-portal room, framed in obsidian. The portal is
                // decorative in this build; there is no End dimension yet.
                for dz in -1..=1 {
                    for dx in -1..=1 {
                        struct_set(chunk, base_x, base_z, ex + 4 + dx, sy + 1, ez + 4 + dz, b::PORTAL);
                    }
                }
                for dz in -2i32..=2 {
                    for dx in -2i32..=2 {
                        if dx.abs() == 2 || dz.abs() == 2 {
                            struct_set(chunk, base_x, base_z, ex + 4 + dx, sy + 1, ez + 4 + dz, b::OBSIDIAN);
                        }
                    }
                }
            }
        }
        // Library shelves along the central hall.
        for dz in -4..=4 {
            struct_set(chunk, base_x, base_z, sx - 5, sy + 1, sz + dz, b::BOOKSHELF);
            struct_set(chunk, base_x, base_z, sx + 5, sy + 1, sz + dz, b::BOOKSHELF);
        }
    }

    fn stronghold_room(
        &self,
        chunk: &mut Chunk,
        base_x: i32,
        base_z: i32,
        x0: i32,
        z0: i32,
        w: i32,
        d: i32,
        y: i32,
        height: i32,
    ) {
        for dz in 0..d {
            for dx in 0..w {
                struct_set(chunk, base_x, base_z, x0 + dx, y, z0 + dz, b::STONE_BRICKS);
                for dy in 1..height {
                    struct_air(chunk, base_x, base_z, x0 + dx, y + dy, z0 + dz);
                }
                struct_set(chunk, base_x, base_z, x0 + dx, y + height, z0 + dz, b::STONE_BRICKS);
            }
        }
        for dy in 0..=height {
            for dz in 0..d {
                for dx in 0..w {
                    if dx != 0 && dx != w - 1 && dz != 0 && dz != d - 1 {
                        continue;
                    }
                    let variant = stronghold_stone(self.seed, x0 + dx, y + dy, z0 + dz);
                    struct_set(chunk, base_x, base_z, x0 + dx, y + dy, z0 + dz, variant);
                }
            }
        }
        // Torches stand on the floor at the corners, not floating on walls.
        for (dx, dz) in [(1, 1), (w - 2, 1), (1, d - 2), (w - 2, d - 2)] {
            struct_set(chunk, base_x, base_z, x0 + dx, y + 1, z0 + dz, b::TORCH);
        }
    }

    fn apply_dungeon(&self, chunk: &mut Chunk, rx: i32, rz: i32) {
        let Some((sx, sz, sy)) = self.dungeon_site(rx, rz) else {
            return;
        };
        let base_x = chunk.cx * CHUNK_W as i32;
        let base_z = chunk.cz * CHUNK_W as i32;
        if sx + 8 < base_x || sx - 8 >= base_x + CHUNK_W as i32
            || sz + 8 < base_z || sz - 8 >= base_z + CHUNK_W as i32
        {
            return;
        }
        let x0 = sx - 3;
        let z0 = sz - 3;
        for dz in 0..7 {
            for dx in 0..7 {
                struct_set(chunk, base_x, base_z, x0 + dx, sy, z0 + dz, b::COBBLESTONE);
                for dy in 1..4 {
                    struct_air(chunk, base_x, base_z, x0 + dx, sy + dy, z0 + dz);
                }
                struct_set(chunk, base_x, base_z, x0 + dx, sy + 4, z0 + dz, b::COBBLESTONE);
            }
        }
        for dy in 0..=4 {
            for dz in 0..7 {
                for dx in 0..7 {
                    if dx != 0 && dx != 6 && dz != 0 && dz != 6 {
                        continue;
                    }
                    let blk = if (dx as u32 * 13 + dz as u32 * 7 + dy as u32) % 5 == 0 {
                        b::MOSSY_COBBLESTONE
                    } else {
                        b::COBBLESTONE
                    };
                    struct_set(chunk, base_x, base_z, x0 + dx, sy + dy, z0 + dz, blk);
                }
            }
        }
        struct_set(chunk, base_x, base_z, sx, sy + 1, sz, b::MOB_SPAWNER);
        for (dx, dz) in [(1, 1), (5, 1), (1, 5), (5, 5)] {
            struct_set(chunk, base_x, base_z, x0 + dx, sy + 1, z0 + dz, b::CHEST);
        }
        struct_set(chunk, base_x, base_z, x0 + 1, sy + 3, z0 + 3, b::TORCH);
        struct_set(chunk, base_x, base_z, x0 + 5, sy + 3, z0 + 3, b::TORCH);
    }
}

fn chunk_map(base_x: i32, base_z: i32, x: i32, z: i32) -> Option<(usize, usize)> {
    let tx = x - base_x;
    let tz = z - base_z;
    if tx < 0 || tx >= CHUNK_W as i32 || tz < 0 || tz >= CHUNK_W as i32 {
        return None;
    }
    Some((tx as usize, tz as usize))
}

/// Place a structure block at world coordinates, writing only if the cell is
/// inside this chunk. Bedrock, water and lava are never replaced: a village
/// or stronghold must not carve a hole into the sea or drain a lava lake.
fn struct_set(chunk: &mut Chunk, base_x: i32, base_z: i32, x: i32, y: i32, z: i32, blk: u16) {
    let Some((tx, tz)) = chunk_map(base_x, base_z, x, z) else {
        return;
    };
    if y < 0 || y >= CHUNK_H as i32 {
        return;
    }
    let cur = chunk.get(tx, y as usize, tz);
    if cur == b::BEDROCK || cur == b::WATER || cur == b::LAVA {
        return;
    }
    chunk.set(tx, y as usize, tz, blk);
}

fn struct_set_state(
    chunk: &mut Chunk,
    base_x: i32,
    base_z: i32,
    x: i32,
    y: i32,
    z: i32,
    blk: u16,
    state: u8,
) {
    let Some((tx, tz)) = chunk_map(base_x, base_z, x, z) else {
        return;
    };
    if y < 0 || y >= CHUNK_H as i32 {
        return;
    }
    let cur = chunk.get(tx, y as usize, tz);
    if cur == b::BEDROCK || cur == b::WATER || cur == b::LAVA {
        return;
    }
    chunk.set_state(tx, y as usize, tz, blk, state);
}

fn struct_air(chunk: &mut Chunk, base_x: i32, base_z: i32, x: i32, y: i32, z: i32) {
    let Some((tx, tz)) = chunk_map(base_x, base_z, x, z) else {
        return;
    };
    if y < 1 || y >= CHUNK_H as i32 {
        return;
    }
    let cur = chunk.get(tx, y as usize, tz);
    if cur == b::BEDROCK || cur == b::WATER || cur == b::LAVA {
        return;
    }
    chunk.set(tx, y as usize, tz, b::AIR);
}

/// Position-hashed stone brick variation, so a wall has moss without making
/// each chunk's result depend on the order in which it happened to write.
fn stronghold_stone(seed: u64, x: i32, y: i32, z: i32) -> u16 {
    let mut h = seed ^ 0x51A2_0BEEF;
    h = h.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (x as u32 as u64);
    h = h.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (y as u32 as u64);
    h = h.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (z as u32 as u64);
    match h % 17 {
        0 | 1 => b::MOSSY_STONE_BRICKS,
        2 => b::CRACKED_STONE_BRICKS,
        _ => b::STONE_BRICKS,
    }
}

fn mine_carve(
    chunk: &mut Chunk,
    surf: &[i32; 256],
    base_x: i32,
    base_z: i32,
    x: i32,
    y: i32,
    z: i32,
    hy: i32,
) {
    let Some((tx, tz)) = chunk_map(base_x, base_z, x, z) else {
        return;
    };
    if y < 1 || y >= CHUNK_H as i32 {
        return;
    }
    // Never open a hole in the ground above a mineshaft.
    if surf[tz * CHUNK_W + tx] <= hy + 4 {
        return;
    }
    let blk = chunk.get(tx, y as usize, tz);
    if blk == b::AIR || blk == b::BEDROCK || blk == b::WATER || blk == b::LAVA {
        return;
    }
    chunk.set(tx, y as usize, tz, b::AIR);
}

fn mine_place(
    chunk: &mut Chunk,
    base_x: i32,
    base_z: i32,
    x: i32,
    y: i32,
    z: i32,
    blk: u16,
) {
    let Some((tx, tz)) = chunk_map(base_x, base_z, x, z) else {
        return;
    };
    if y < 0 || y >= CHUNK_H as i32 {
        return;
    }
    let cur = chunk.get(tx, y as usize, tz);
    if cur == b::BEDROCK || cur == b::WATER || cur == b::LAVA {
        return;
    }
    chunk.set(tx, y as usize, tz, blk);
}

fn mine_rail(
    chunk: &mut Chunk,
    surf: &[i32; 256],
    base_x: i32,
    base_z: i32,
    x: i32,
    y: i32,
    z: i32,
) {
    let Some((tx, tz)) = chunk_map(base_x, base_z, x, z) else {
        return;
    };
    if y < 1 || y >= CHUNK_H as i32 {
        return;
    }
    if surf[tz * CHUNK_W + tx] <= y + 4 {
        return;
    }
    let below = chunk.get(tx, (y - 1) as usize, tz);
    if below == b::AIR || below == b::WATER || below == b::LAVA {
        return;
    }
    if chunk.get(tx, y as usize, tz) == b::AIR {
        chunk.set(tx, y as usize, tz, b::RAIL);
    }
}

fn surface_materials(biome: Biome) -> (u16, u16) {
    match biome {
        Biome::Desert => (b::SAND, b::SAND),
        // Sand, not gravel: a gravel bed reads as a sheet of bare stone lying
        // on the surface, which looks like the world has holes into the ground.
        Biome::Ocean | Biome::River => (b::SAND, b::SAND),
        Biome::Swamp => (b::GRASS, b::DIRT),
        Biome::ExtremeHills => (b::GRASS, b::DIRT),
        Biome::Taiga => (b::GRASS, b::DIRT),
        _ => (b::GRASS, b::DIRT),
    }
}

fn tree_density(biome: Biome) -> f32 {
    match biome {
        // Per 9x9 cell: a forest is still mostly trees, but with gaps.
        Biome::Forest => 0.65,
        Biome::Taiga => 0.55,
        Biome::Plains => 0.06,
        Biome::Swamp => 0.20,
        Biome::ExtremeHills => 0.12,
        _ => 0.0,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TreeKind {
    Oak,
    Birch,
    Spruce,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blocks;

    fn gen(seed: u64, cx: i32, cz: i32) -> Chunk {
        WorldGen::new(seed).generate(cx, cz)
    }

    #[test]
    fn deterministic_for_seed() {
        let a = gen(1234, 0, 0);
        let c = gen(1234, 0, 0);
        for y in 0..CHUNK_H {
            for i in 0..256 {
                assert_eq!(a.get(i % 16, y, i / 16), c.get(i % 16, y, i / 16));
            }
        }
    }

    #[test]
    fn different_seeds_differ() {
        let a = gen(1, 0, 0);
        let c = gen(2, 0, 0);
        let mut diff = 0;
        for y in 0..CHUNK_H {
            for i in 0..256 {
                if a.get(i % 16, y, i / 16) != c.get(i % 16, y, i / 16) {
                    diff += 1;
                }
            }
        }
        assert!(diff > 100, "seeds produced near-identical terrain: {diff}");
    }

    #[test]
    fn bedrock_floor_and_open_sky() {
        let c = gen(7, 0, 0);
        assert_eq!(c.get(0, 0, 0), b::BEDROCK);
        assert_eq!(c.get(0, CHUNK_H - 1, 0), b::AIR);
        assert!(c.non_air > 1000, "chunk is nearly empty: {}", c.non_air);
    }

    #[test]
    fn water_fills_up_to_sea_level() {
        // Find a column with an ocean-ish surface and check the water column.
        let g = WorldGen::new(99);
        let mut checked = false;
        for x in -320..320 {
            for z in -320..320 {
                let h = g.surface_height(x, z);
                if h < SEA_LEVEL - 4 && g.biome_at(x, z) == Biome::Ocean {
                    let cx = x >> 4;
                    let cz = z >> 4;
                    let c = g.generate(cx, cz);
                    let lx = (x & 15) as usize;
                    let lz = (z & 15) as usize;
                    assert_eq!(c.get(lx, (SEA_LEVEL - 1) as usize, lz), b::WATER);
                    assert_eq!(c.get(lx, (SEA_LEVEL + 1) as usize, lz), b::AIR);
                    checked = true;
                }
                if checked {
                    break;
                }
            }
            if checked {
                break;
            }
        }
        assert!(checked, "no ocean found in the search area");
    }

    #[test]
    fn chunks_agree_across_borders() {
        // Terrain is a pure function of position, so the surface must line up.
        let g = WorldGen::new(5);
        let a = g.generate(0, 0);
        let b = g.generate(1, 0);
        for z in 0..16 {
            let ah = a.height_at(15, z);
            let bh = b.height_at(0, z);
            assert!(
                (ah - bh).abs() <= 3,
                "border mismatch at z={z}: {ah} vs {bh}"
            );
        }
    }

    #[test]
    fn trees_place_wood_and_leaves() {
        let g = WorldGen::new(12345);
        let mut logs = 0;
        let mut leaves = 0;
        for cx in 0..3 {
            for cz in 0..3 {
                let c = g.generate(cx, cz);
                for y in 0..CHUNK_H {
                    for z in 0..16 {
                        for x in 0..16 {
                            match c.get(x, y, z) {
                                b::LOG_OAK | b::LOG_BIRCH | b::LOG_SPRUCE => logs += 1,
                                b::LEAVES_OAK | b::LEAVES_BIRCH | b::LEAVES_SPRUCE => leaves += 1,
                                _ => {}
                            }
                        }
                    }
                }
            }
        }
        assert!(logs > 0, "no trees generated");
        assert!(leaves > logs, "leaves {leaves} should outnumber logs {logs}");
    }

    #[test]
    fn ores_appear_with_respect_to_depth() {
        let g = WorldGen::new(2024);
        let mut diamonds = 0;
        let mut coal = 0;
        for cx in 0..4 {
            for cz in 0..4 {
                let c = g.generate(cx, cz);
                for y in 0..CHUNK_H {
                    for z in 0..16 {
                        for x in 0..16 {
                            match c.get(x, y, z) {
                                b::DIAMOND_ORE => {
                                    diamonds += 1;
                                    assert!(y < 20, "diamond at y={y}");
                                }
                                b::COAL_ORE => coal += 1,
                                _ => {}
                            }
                        }
                    }
                }
            }
        }
        assert!(coal > 0, "no coal");
        assert!(diamonds > 0, "no diamonds in 16 chunks");
    }

    #[test]
    fn caves_carve_some_air_underground() {
        let g = WorldGen::new(77);
        let c = g.generate(0, 0);
        let mut air_below_50 = 0;
        for y in 10..50 {
            for z in 0..16 {
                for x in 0..16 {
                    if c.get(x, y, z) == b::AIR {
                        air_below_50 += 1;
                    }
                }
            }
        }
        assert!(air_below_50 > 20, "caves carved only {air_below_50} blocks");
    }

    #[test]
    fn surface_is_made_of_known_materials() {
        let g = WorldGen::new(31337);
        let c = g.generate(0, 0);
        for z in 0..16 {
            for x in 0..16 {
                let wx = x as i32;
                let wz = z as i32;
                let h = g.surface_height(wx, wz);
                if h > SEA_LEVEL + 6 && g.ravine_line(wx, wz) < RAVINE_RIM {
                    continue; // a ravine is allowed to open this column
                }
                let h = c.height_at(x, z);
                let top = c.get(x, h as usize, z);
                assert!(
                    blocks::def(top).name != "air",
                    "column {x},{z} has air on top"
                );
            }
        }
    }

    #[test]
    fn biomes_are_mixed_over_a_wide_area() {
        let g = WorldGen::new(4242);
        let mut seen = [false; 8];
        for x in -2000..2000 {
            for z in -2000..2000 {
                seen[g.biome_at(x, z).index() as usize] = true;
                if seen.iter().all(|s| *s) {
                    break;
                }
            }
            if seen.iter().all(|s| *s) {
                break;
            }
        }
        let count = seen.iter().filter(|s| **s).count();
        assert!(count >= 5, "only {count} biomes generated");
    }

    /// Trunks must stand apart, so canopies cannot close into a leaf ceiling.
    #[test]
    fn trees_keep_their_distance() {
        let gen = WorldGen::new(7);
        let mut trunks: Vec<(i32, i32)> = Vec::new();
        for cx in -2..3 {
            for cz in -2..3 {
                let chunk = gen.generate(cx, cz);
                for z in 0..CHUNK_W {
                    for x in 0..CHUNK_W {
                        let ground = gen.surface_height(
                            cx * CHUNK_W as i32 + x as i32,
                            cz * CHUNK_W as i32 + z as i32,
                        );
                        if ground < 4 || ground >= CHUNK_H as i32 - 8 {
                            continue;
                        }
                        let id = chunk.get(x, ground as usize + 1, z);
                        if id == blocks::b::LOG_OAK
                            || id == blocks::b::LOG_BIRCH
                            || id == blocks::b::LOG_SPRUCE
                        {
                            let wx = cx * CHUNK_W as i32 + x as i32;
                            let wz = cz * CHUNK_W as i32 + z as i32;
                            if !trunks.iter().any(|&(px, pz)| px == wx && pz == wz) {
                                trunks.push((wx, wz));
                            }
                        }
                    }
                }
            }
        }
        assert!(trunks.len() > 10, "only {} trees in 25 chunks", trunks.len());
        for (i, &(ax, az)) in trunks.iter().enumerate() {
            for &(bx, bz) in trunks.iter().skip(i + 1) {
                let gap = (ax - bx).abs().max((az - bz).abs());
                assert!(
                    gap >= 4,
                    "two trees only {gap} blocks apart at {ax},{az} and {bx},{bz}"
                );
            }
        }
    }

    /// No cave air may sit within five blocks of the ground, or an entrance
    /// opens on a hillside as a black hole in the world.
    #[test]
    fn caves_stay_under_the_hill() {
        let gen = WorldGen::new(11);
        for cx in -1..2 {
            for cz in -1..2 {
                let chunk = gen.generate(cx, cz);
                for z in 0..CHUNK_W {
                    for x in 0..CHUNK_W {
                        let surf = gen.surface_height(
                            cx * CHUNK_W as i32 + x as i32,
                            cz * CHUNK_W as i32 + z as i32,
                        );
                        let wx = cx * CHUNK_W as i32 + x as i32;
                        let wz = cz * CHUNK_W as i32 + z as i32;
                        if surf > SEA_LEVEL + 6
                            && gen.ravine_line(wx, wz) < RAVINE_RIM
                        {
                            continue; // ravines are meant to reach the surface
                        }
                        let mut highest_air = None;
                        for y in (1..surf).rev() {
                            if chunk.get(x, y as usize, z) == blocks::b::AIR {
                                highest_air = Some(y);
                                break;
                            }
                        }
                        if let Some(y) = highest_air {
                            assert!(
                                surf - y >= 5,
                                "cave air at {},{},{} only {} below the surface",
                                cx * CHUNK_W as i32 + x as i32,
                                y,
                                cz * CHUNK_W as i32 + z as i32,
                                surf - y
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn ravines_open_the_surface_and_cut_deep() {
        let g = WorldGen::new(2025);
        let mut spot = None;
        'search: for z in (-600..600).step_by(6) {
            for x in (-600..600).step_by(6) {
                let h = g.surface_height(x, z);
                if h > SEA_LEVEL + 6 && g.ravine_line(x, z) < RAVINE_RIM {
                    spot = Some((x, z, h));
                    break 'search;
                }
            }
        }
        let (x, z, h) = spot.expect("no ravine in the search area");
        let c = g.generate(x.div_euclid(16), z.div_euclid(16));
        let lx = x.rem_euclid(16) as usize;
        let lz = z.rem_euclid(16) as usize;
        assert_eq!(
            c.get(lx, h as usize, lz),
            b::AIR,
            "ravine did not open its own rim"
        );
        let air = (RAVINE_BOTTOM..=h)
            .filter(|&y| c.get(lx, y as usize, lz) == b::AIR)
            .count();
        assert!(air > 20, "ravine only carved {air} air blocks");
    }

    #[test]
    fn mineshafts_have_rails_supports_and_lights() {
        let g = WorldGen::new(424242);
        let mut hub = None;
        'search: for rz in -4..=4 {
            for rx in -4..=4 {
                if let Some(h) = g.mineshaft_hub(rx, rz) {
                    hub = Some(h);
                    break 'search;
                }
            }
        }
        let (hx, hz, _hy) = hub.expect("no mineshaft hub in 81 regions");
        let cx0 = (hx - 10).div_euclid(16);
        let cx1 = (hx + 10).div_euclid(16);
        let cz0 = (hz - 10).div_euclid(16);
        let cz1 = (hz + 10).div_euclid(16);
        let (mut rails, mut planks, mut torches) = (0, 0, 0);
        for cx in cx0..=cx1 {
            for cz in cz0..=cz1 {
                let c = g.generate(cx, cz);
                for y in 0..CHUNK_H {
                    for z in 0..CHUNK_W {
                        for x in 0..CHUNK_W {
                            match c.get(x, y, z) {
                                b::RAIL => {
                                    rails += 1;
                                    let below = c.get(x, y.saturating_sub(1), z);
                                    assert_ne!(below, b::AIR, "rail floating at {x},{y},{z}");
                                }
                                b::PLANKS_OAK => planks += 1,
                                b::TORCH => torches += 1,
                                _ => {}
                            }
                        }
                    }
                }
            }
        }
        assert!(rails > 10, "mineshaft has only {rails} rails");
        assert!(planks > 0, "mineshaft has no support planks");
        assert!(torches > 0, "mineshaft has no lights");
    }

    fn find_village(g: &WorldGen) -> (i32, i32, i32) {
        for rz in -8..=8 {
            for rx in -8..=8 {
                if let Some(site) = g.village_site(rx, rz) {
                    return site;
                }
            }
        }
        panic!("no village site in 289 regions");
    }

    #[test]
    fn villages_generate_houses_wells_and_farms() {
        let g = WorldGen::new(123456);
        let (vx, vz, _) = find_village(&g);
        let (mut planks, mut cobble, mut water, mut wheat, mut doors) = (0, 0, 0, 0, 0);
        for cx in (vx - 48).div_euclid(16)..=(vx + 48).div_euclid(16) {
            for cz in (vz - 48).div_euclid(16)..=(vz + 48).div_euclid(16) {
                let c = g.generate(cx, cz);
                for y in 0..CHUNK_H {
                    for z in 0..CHUNK_W {
                        for x in 0..CHUNK_W {
                            match c.get(x, y, z) {
                                b::PLANKS_OAK => planks += 1,
                                b::COBBLESTONE | b::MOSSY_COBBLESTONE => cobble += 1,
                                b::WATER => water += 1,
                                b::WHEAT => wheat += 1,
                                b::DOOR_WOOD => doors += 1,
                                _ => {}
                            }
                        }
                    }
                }
            }
        }
        assert!(planks > 50, "village has only {planks} planks");
        assert!(cobble > 20, "village has only {cobble} cobblestone");
        assert!(water > 0, "village has no well water");
        assert!(wheat > 0, "village has no crops");
        assert!(doors > 0, "village has no doors");
    }

    #[test]
    fn strongholds_have_brick_rooms_and_a_portal_frame() {
        let g = WorldGen::new(98765);
        let mut site = None;
        'search: for rz in -4..=4 {
            for rx in -4..=4 {
                if let Some(s) = g.stronghold_site(rx, rz) {
                    site = Some(s);
                    break 'search;
                }
            }
        }
        let (sx, sz, _) = site.expect("no stronghold site in 81 regions");
        let (mut bricks, mut portal, mut bars) = (0, 0, 0);
        for cx in (sx - 70).div_euclid(16)..=(sx + 70).div_euclid(16) {
            for cz in (sz - 70).div_euclid(16)..=(sz + 70).div_euclid(16) {
                let c = g.generate(cx, cz);
                for y in 0..CHUNK_H {
                    for z in 0..CHUNK_W {
                        for x in 0..CHUNK_W {
                            match c.get(x, y, z) {
                                b::STONE_BRICKS | b::MOSSY_STONE_BRICKS | b::CRACKED_STONE_BRICKS => {
                                    bricks += 1
                                }
                                b::PORTAL => portal += 1,
                                b::IRON_BARS => bars += 1,
                                _ => {}
                            }
                        }
                    }
                }
            }
        }
        assert!(bricks > 200, "stronghold has only {bricks} brick blocks");
        assert!(portal >= 9, "stronghold portal frame has only {portal} blocks");
        let _ = bars;
    }

    #[test]
    fn dungeons_have_spawners_chests_and_cobble_walls() {
        let g = WorldGen::new(24680);
        let mut site = None;
        'search: for rz in -8..=8 {
            for rx in -8..=8 {
                if let Some(s) = g.dungeon_site(rx, rz) {
                    site = Some(s);
                    break 'search;
                }
            }
        }
        let (dx, dz, _) = site.expect("no dungeon site in 289 regions");
        let (mut spawners, mut chests, mut cobble) = (0, 0, 0);
        for cx in (dx - 8).div_euclid(16)..=(dx + 8).div_euclid(16) {
            for cz in (dz - 8).div_euclid(16)..=(dz + 8).div_euclid(16) {
                let c = g.generate(cx, cz);
                for y in 0..CHUNK_H {
                    for z in 0..CHUNK_W {
                        for x in 0..CHUNK_W {
                            match c.get(x, y, z) {
                                b::MOB_SPAWNER => spawners += 1,
                                b::CHEST => chests += 1,
                                b::COBBLESTONE => cobble += 1,
                                _ => {}
                            }
                        }
                    }
                }
            }
        }
        assert_eq!(spawners, 1, "dungeon should have one spawner");
        assert_eq!(chests, 4, "dungeon should have four chests");
        assert!(cobble > 40, "dungeon has only {cobble} cobblestone");
    }

    #[test]
    fn structures_are_identical_when_a_chunk_is_regenerated() {
        let g = WorldGen::new(123456);
        let (vx, vz, _) = find_village(&g);
        let cx = vx.div_euclid(16);
        let cz = vz.div_euclid(16);
        let a = g.generate(cx, cz);
        let b = g.generate(cx, cz);
        assert_eq!(a.to_bytes(), b.to_bytes(), "chunk is not reproducible");
    }
}
