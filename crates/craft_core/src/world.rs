//! Chunk storage, lighting and block access.
//!
//! Layout: a chunk is 16x16 columns of 128 blocks. Blocks are stored as 8-bit
//! indices into a per-chunk palette, so a full chunk costs 32 KB of block data
//! plus two 16 KB nibble light arrays: 64 KB, which is what makes a 6-chunk
//! render distance fit in the old 3DS's 64 MB application memory.
//!
//! Index order is `y * 256 + z * 16 + x`, so a horizontal slice is contiguous
//! and the vertical column walk used by lighting stays in one cache line group.

use crate::blocks::{self, b, Shape};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};

/// Count of chunk-dirty marks since boot. A mesh queue that never drains shows
/// up here as a number that climbs while no block is edited, which is how the
/// permanent-remesh case was found.
static DIRTY_MARKS: AtomicU32 = AtomicU32::new(0);

pub fn dirty_marks() -> u32 {
    DIRTY_MARKS.load(Ordering::Relaxed)
}

pub const CHUNK_W: usize = 16;
pub const CHUNK_H: usize = 128;
pub const CHUNK_AREA: usize = CHUNK_W * CHUNK_W;
pub const CHUNK_VOL: usize = CHUNK_AREA * CHUNK_H;
/// Height of one render section: the unit the renderer rebuilds.
pub const SECTION_H: usize = 16;
pub const SECTIONS: usize = CHUNK_H / SECTION_H;
pub const SECTION_VOL: usize = 16 * 16 * 16;

/// First four bytes of a chunk blob that carries block states.
const CHUNK_MAGIC: &[u8; 4] = b"CSB2";
/// Beta 1.8 sea level.
pub const SEA_LEVEL: i32 = 63;

#[inline]
pub fn block_index(x: usize, y: usize, z: usize) -> usize {
    y * CHUNK_AREA + z * CHUNK_W + x
}

#[inline]
fn nibble_get(arr: &[u8], i: usize) -> u8 {
    let byte = arr[i >> 1];
    if i & 1 == 0 {
        byte & 0x0F
    } else {
        byte >> 4
    }
}

#[inline]
fn nibble_set(arr: &mut [u8], i: usize, v: u8) {
    let v = v & 0x0F;
    let byte = &mut arr[i >> 1];
    if i & 1 == 0 {
        *byte = (*byte & 0xF0) | v;
    } else {
        *byte = (*byte & 0x0F) | (v << 4);
    }
}

pub struct Chunk {
    pub cx: i32,
    pub cz: i32,
    blocks: Vec<u8>,
    /// Block id in the low 16 bits, state byte in bits 16..24. Keeping the
    /// state in the palette leaves the per-block array one byte wide, so a
    /// chunk's block data does not grow at all.
    palette: Vec<u32>,
    sky: Vec<u8>,
    block_light: Vec<u8>,
    /// Highest non-air block per column, used for sky light and spawning.
    pub height: [u8; CHUNK_AREA],
    /// Set when the mesh must be rebuilt.
    pub dirty: bool,
    /// Sections whose mesh is stale, one bit per 16-block band. A block edit
    /// touches one or two of them, and queueing all eight per placed block was
    /// most of the cost of building.
    pub dirty_sections: u32,
    /// Set when the chunk has been modified since generation (for saving).
    pub modified: bool,
    pub generated: bool,
    /// Count of non-air blocks, used to skip empty sections quickly.
    pub non_air: u32,
}

impl Chunk {
    pub fn new(cx: i32, cz: i32) -> Chunk {
        let mut palette = Vec::with_capacity(16);
        palette.push(b::AIR as u32);
        Chunk {
            cx,
            cz,
            blocks: vec![0; CHUNK_VOL],
            palette,
            sky: vec![0; CHUNK_VOL / 2],
            block_light: vec![0; CHUNK_VOL / 2],
            height: [0; CHUNK_AREA],
            dirty: true,
            dirty_sections: u32::MAX,
            modified: false,
            generated: false,
            non_air: 0,
        }
    }

    #[inline]
    fn palette_index(&mut self, entry: u32) -> u8 {
        if let Some(i) = self.palette.iter().position(|&p| p == entry) {
            return i as u8;
        }
        if self.palette.len() >= 256 {
            // Cannot happen with the shipped block set (well under 100 types per
            // chunk), but never corrupt the world if it somehow does.
            debug_assert!(false, "chunk palette overflow");
            return 0;
        }
        self.palette.push(entry);
        (self.palette.len() - 1) as u8
    }

    #[inline]
    pub fn get(&self, x: usize, y: usize, z: usize) -> u16 {
        let i = block_index(x, y, z);
        (self.palette[self.blocks[i] as usize] & 0xFFFF) as u16
    }

    /// State byte of one block (direction, half, wall; see `blocks::STATE_*`).
    #[inline]
    pub fn state(&self, x: usize, y: usize, z: usize) -> u8 {
        let i = block_index(x, y, z);
        (self.palette[self.blocks[i] as usize] >> 16) as u8
    }

    #[inline]
    pub fn set(&mut self, x: usize, y: usize, z: usize, block: u16) {
        self.set_state(x, y, z, block, 0);
    }

    /// Set a block and its state byte.
    #[inline]
    pub fn set_state(&mut self, x: usize, y: usize, z: usize, block: u16, state: u8) {
        let i = block_index(x, y, z);
        let idx = self.palette_index(block as u32 | (state as u32) << 16);
        let old = self.blocks[i];
        if old == idx {
            return;
        }
        let was_air = self.palette[old as usize] & 0xFFFF == b::AIR as u32;
        let is_air = block == b::AIR;
        if was_air && !is_air {
            self.non_air += 1;
        } else if !was_air && is_air {
            self.non_air = self.non_air.saturating_sub(1);
        }
        self.blocks[i] = idx;
        // Keep the heightmap current for sky light and spawn search.
        if is_air {
            if self.height[z * CHUNK_W + x] as usize <= y {
                let mut ny = y;
                while ny > 0 {
                    ny -= 1;
                    if self.get(x, ny, z) != b::AIR {
                        break;
                    }
                }
                self.height[z * CHUNK_W + x] = ny as u8;
            }
        } else if y > self.height[z * CHUNK_W + x] as usize {
            self.height[z * CHUNK_W + x] = y as u8;
        }
        self.dirty = true;
        self.dirty_sections |= 1u32 << (y / SECTION_H);
        self.modified = true;
    }

    #[inline]
    pub fn sky_light(&self, x: usize, y: usize, z: usize) -> u8 {
        nibble_get(&self.sky, block_index(x, y, z))
    }
    #[inline]
    pub fn set_sky_light(&mut self, x: usize, y: usize, z: usize, v: u8) {
        nibble_set(&mut self.sky, block_index(x, y, z), v);
    }
    #[inline]
    pub fn block_light(&self, x: usize, y: usize, z: usize) -> u8 {
        nibble_get(&self.block_light, block_index(x, y, z))
    }
    #[inline]
    pub fn set_block_light(&mut self, x: usize, y: usize, z: usize, v: u8) {
        nibble_set(&mut self.block_light, block_index(x, y, z), v);
    }

    /// Raw nibble light arrays, so a relight can be compared with what was
    /// there before it ran.
    pub fn sky_bytes(&self) -> &[u8] {
        &self.sky
    }

    pub fn block_light_bytes(&self) -> &[u8] {
        &self.block_light
    }

    /// Light actually used by the mesher: the brighter of the two channels.
    #[inline]
    pub fn max_light(&self, x: usize, y: usize, z: usize) -> u8 {
        self.sky_light(x, y, z).max(self.block_light(x, y, z))
    }

    /// Highest non-air block in a column, or 0.
    pub fn height_at(&self, x: usize, z: usize) -> i32 {
        self.height[z * CHUNK_W + x] as i32
    }

    pub fn recalc_height(&mut self) {
        for z in 0..CHUNK_W {
            for x in 0..CHUNK_W {
                let mut y = CHUNK_H - 1;
                loop {
                    if self.get(x, y, z) != b::AIR {
                        break;
                    }
                    if y == 0 {
                        break;
                    }
                    y -= 1;
                }
                self.height[z * CHUNK_W + x] = y as u8;
            }
        }
    }

    /// Serialise to bytes: magic, palette, block indices and both light layers.
    ///
    /// The magic marks the format where palette entries carry a state byte.
    /// Chunks written before it have no magic and are read by the old path.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(12 + self.palette.len() * 4 + CHUNK_VOL * 3 / 2);
        out.extend_from_slice(CHUNK_MAGIC);
        out.extend_from_slice(&(self.palette.len() as u32).to_le_bytes());
        for p in &self.palette {
            out.extend_from_slice(&p.to_le_bytes());
        }
        out.extend_from_slice(&self.blocks);
        out.extend_from_slice(&self.sky);
        out.extend_from_slice(&self.block_light);
        out
    }

    pub fn from_bytes(cx: i32, cz: i32, data: &[u8]) -> Option<Chunk> {
        let (palette, blocks, sky, block_light) = if data.len() >= 8
            && &data[0..4] == CHUNK_MAGIC
        {
            let plen = u32::from_le_bytes(data[4..8].try_into().ok()?) as usize;
            let expect = 8 + plen * 4 + CHUNK_VOL * 2;
            if data.len() != expect || plen == 0 || plen > 256 {
                return None;
            }
            let mut palette = Vec::with_capacity(plen);
            for i in 0..plen {
                let o = 8 + i * 4;
                palette.push(u32::from_le_bytes([
                    data[o],
                    data[o + 1],
                    data[o + 2],
                    data[o + 3],
                ]));
            }
            let o = 8 + plen * 4;
            (
                palette,
                data[o..o + CHUNK_VOL].to_vec(),
                data[o + CHUNK_VOL..o + CHUNK_VOL + CHUNK_VOL / 2].to_vec(),
                data[o + CHUNK_VOL + CHUNK_VOL / 2..o + CHUNK_VOL * 2].to_vec(),
            )
        } else {
            // Old format: u16 palette and no state byte.
            if data.len() < 2 {
                return None;
            }
            let plen = u16::from_le_bytes([data[0], data[1]]) as usize;
            let expect = 2 + plen * 2 + CHUNK_VOL * 2;
            if data.len() != expect || plen == 0 || plen > 256 {
                return None;
            }
            let mut palette = Vec::with_capacity(plen);
            for i in 0..plen {
                let o = 2 + i * 2;
                palette.push(u16::from_le_bytes([data[o], data[o + 1]]) as u32);
            }
            let o = 2 + plen * 2;
            (
                palette,
                data[o..o + CHUNK_VOL].to_vec(),
                data[o + CHUNK_VOL..o + CHUNK_VOL + CHUNK_VOL / 2].to_vec(),
                data[o + CHUNK_VOL + CHUNK_VOL / 2..o + CHUNK_VOL * 2].to_vec(),
            )
        };
        let mut c = Chunk {
            cx,
            cz,
            blocks,
            palette,
            sky,
            block_light,
            height: [0; CHUNK_AREA],
            dirty: true,
            dirty_sections: u32::MAX,
            modified: false,
            generated: true,
            non_air: 0,
        };
        c.recalc_height();
        for i in 0..CHUNK_VOL {
            if c.palette[c.blocks[i] as usize] & 0xFFFF != b::AIR as u32 {
                c.non_air += 1;
            }
        }
        Some(c)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct ChunkPos(pub i32, pub i32);

impl ChunkPos {
    #[inline]
    pub fn from_block(x: i32, z: i32) -> ChunkPos {
        ChunkPos(x >> 4, z >> 4)
    }
}

/// A cheap hash for chunk coordinates.
///
/// Meshing reads blocks through the chunk map tens of thousands of times per
/// section, and the default SipHash over a two-field key dominated the frame
/// time on this CPU. Chunk coordinates are already well distributed, so a
/// multiply-xor mix is plenty and costs a few instructions.
#[derive(Default)]
pub struct ChunkHasher(u64);

impl std::hash::Hasher for ChunkHasher {
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = (self.0 ^ b as u64).wrapping_mul(0x100_0000_01b3);
        }
    }

    fn write_i32(&mut self, i: i32) {
        self.0 = (self.0 ^ i as u32 as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        self.0 ^= self.0 >> 29;
    }

    fn write_u8(&mut self, i: u8) {
        self.write_i32(i as i32);
    }

    fn write_u32(&mut self, i: u32) {
        self.write_i32(i as i32);
    }

    fn finish(&self) -> u64 {
        self.0
    }
}

pub type ChunkMap = HashMap<ChunkPos, Chunk, std::hash::BuildHasherDefault<ChunkHasher>>;

pub struct World {
    pub chunks: ChunkMap,
    pub seed: u64,
}

impl World {
    pub fn new(seed: u64) -> World {
        World {
            chunks: ChunkMap::default(),
            seed,
        }
    }

    pub fn chunk(&self, pos: ChunkPos) -> Option<&Chunk> {
        self.chunks.get(&pos)
    }

    pub fn chunk_mut(&mut self, pos: ChunkPos) -> Option<&mut Chunk> {
        self.chunks.get_mut(&pos)
    }

    pub fn insert_chunk(&mut self, chunk: Chunk) {
        self.chunks.insert(ChunkPos(chunk.cx, chunk.cz), chunk);
    }

    /// Block at world coordinates. Unloaded columns read as air.
    #[inline]
    pub fn get_block(&self, x: i32, y: i32, z: i32) -> u16 {
        if y < 0 || y >= CHUNK_H as i32 {
            return b::AIR;
        }
        let pos = ChunkPos::from_block(x, z);
        match self.chunks.get(&pos) {
            Some(c) => c.get((x & 15) as usize, y as usize, (z & 15) as usize),
            None => b::AIR,
        }
    }

    pub fn is_loaded(&self, x: i32, z: i32) -> bool {
        self.chunks.contains_key(&ChunkPos::from_block(x, z))
    }

    #[inline]
    pub fn sky_light(&self, x: i32, y: i32, z: i32) -> u8 {
        if y < 0 || y >= CHUNK_H as i32 {
            return 0;
        }
        match self.chunks.get(&ChunkPos::from_block(x, z)) {
            Some(c) => c.sky_light((x & 15) as usize, y as usize, (z & 15) as usize),
            // Unloaded neighbours read as fully lit so chunk borders do not
            // look like a dark wall while the world streams in.
            None => 15,
        }
    }

    #[inline]
    pub fn block_light(&self, x: i32, y: i32, z: i32) -> u8 {
        if y < 0 || y >= CHUNK_H as i32 {
            return 0;
        }
        match self.chunks.get(&ChunkPos::from_block(x, z)) {
            Some(c) => c.block_light((x & 15) as usize, y as usize, (z & 15) as usize),
            None => 0,
        }
    }

    /// State byte of one block; unloaded columns read as the default state.
    #[inline]
    pub fn get_state(&self, x: i32, y: i32, z: i32) -> u8 {
        if y < 0 || y >= CHUNK_H as i32 {
            return 0;
        }
        match self.chunks.get(&ChunkPos::from_block(x, z)) {
            Some(c) => c.state((x & 15) as usize, y as usize, (z & 15) as usize),
            None => 0,
        }
    }

    /// Set a block with the default state. Returns true when the world changed.
    pub fn set_block(&mut self, x: i32, y: i32, z: i32, block: u16) -> bool {
        self.set_block_state(x, y, z, block, 0)
    }

    /// Set a block and its state byte (see `blocks::STATE_*`).
    pub fn set_block_state(&mut self, x: i32, y: i32, z: i32, block: u16, state: u8) -> bool {
        if y < 0 || y >= CHUNK_H as i32 {
            return false;
        }
        let pos = ChunkPos::from_block(x, z);
        let (lx, ly, lz) = ((x & 15) as usize, y as usize, (z & 15) as usize);
        if let Some(c) = self.chunks.get_mut(&pos) {
            let old = c.get(lx, ly, lz);
            if old == block && c.state(lx, ly, lz) == state {
                return false;
            }
            c.set_state(lx, ly, lz, block, state);
            // Rebuild the neighbouring chunk's section when the edit sits on a
            // border, since its faces cull against this block.
            let band = 1u32 << (y as usize / SECTION_H);
            if lx == 0 {
                self.mark_sections(pos.0 - 1, pos.1, band);
            }
            if lx == 15 {
                self.mark_sections(pos.0 + 1, pos.1, band);
            }
            if lz == 0 {
                self.mark_sections(pos.0, pos.1 - 1, band);
            }
            if lz == 15 {
                self.mark_sections(pos.0, pos.1 + 1, band);
            }
            true
        } else {
            false
        }
    }

    pub fn mark_dirty(&mut self, cx: i32, cz: i32) {
        self.mark_sections(cx, cz, u32::MAX);
    }

    /// Mark only these sections (one bit per 16-block band) of a chunk stale.
    pub fn mark_sections(&mut self, cx: i32, cz: i32, sections: u32) {
        DIRTY_MARKS.fetch_add(1, Ordering::Relaxed);
        if let Some(c) = self.chunks.get_mut(&ChunkPos(cx, cz)) {
            c.dirty = true;
            c.dirty_sections |= sections;
        }
    }

    pub fn mark_all_dirty(&mut self) {
        for c in self.chunks.values_mut() {
            c.dirty = true;
            c.dirty_sections = u32::MAX;
        }
    }

    /// Ground height at a column: the y of the topmost solid block.
    pub fn surface_y(&self, x: i32, z: i32) -> Option<i32> {
        let c = self.chunk(ChunkPos::from_block(x, z))?;
        Some(c.height_at((x & 15) as usize, (z & 15) as usize))
    }

    /// Find the first air block above the surface that fits a 2-block tall
    /// entity, for spawning.
    pub fn spawn_y(&self, x: i32, z: i32) -> Option<i32> {
        let h = self.surface_y(x, z)?;
        let below = self.get_block(x, h, z);
        // Leaves and plants are not "ground": accepting them put the player
        // inside a tree canopy, where the first view is the inside of a leaf.
        let d = blocks::def(below);
        if below == b::AIR || blocks::is_liquid(below) || !d.solid {
            return None;
        }
        if d.shape == Shape::Cross
            || matches!(below, b::LEAVES_OAK | b::LEAVES_BIRCH | b::LEAVES_SPRUCE)
        {
            return None;
        }
        if self.get_block(x, h + 1, z) != b::AIR || self.get_block(x, h + 2, z) != b::AIR {
            return None;
        }
        Some(h + 1)
    }

    pub fn unload(&mut self, pos: ChunkPos) -> Option<Chunk> {
        self.chunks.remove(&pos)
    }

    pub fn loaded_count(&self) -> usize {
        self.chunks.len()
    }
}

/// Binary heap-free flood fill used by both light channels.
pub struct LightQueue {
    data: Vec<u32>,
    head: usize,
}

impl LightQueue {
    pub fn new() -> LightQueue {
        LightQueue {
            data: Vec::with_capacity(1024),
            head: 0,
        }
    }
    pub fn clear(&mut self) {
        self.data.clear();
        self.head = 0;
    }
    pub fn push(&mut self, packed: u32) {
        self.data.push(packed);
    }
    pub fn pop(&mut self) -> Option<u32> {
        if self.head < self.data.len() {
            let v = self.data[self.head];
            self.head += 1;
            Some(v)
        } else {
            None
        }
    }
    pub fn is_empty(&self) -> bool {
        self.head >= self.data.len()
    }
}

impl Default for LightQueue {
    fn default() -> Self {
        Self::new()
    }
}

#[inline]
pub fn pack_pos(x: usize, y: usize, z: usize) -> u32 {
    (x as u32) | ((z as u32) << 5) | ((y as u32) << 10)
}
#[inline]
pub fn unpack_pos(p: u32) -> (usize, usize, usize) {
    ((p & 31) as usize, (p >> 10) as usize, ((p >> 5) & 31) as usize)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_get_roundtrip() {
        let mut c = Chunk::new(0, 0);
        assert_eq!(c.get(0, 0, 0), b::AIR);
        c.set(3, 70, 5, b::STONE);
        assert_eq!(c.get(3, 70, 5), b::STONE);
        assert_eq!(c.non_air, 1);
        c.set(3, 70, 5, b::AIR);
        assert_eq!(c.non_air, 0);
    }

    #[test]
    fn heightmap_tracks_edits() {
        let mut c = Chunk::new(0, 0);
        c.set(2, 10, 2, b::STONE);
        assert_eq!(c.height_at(2, 2), 10);
        c.set(2, 10, 2, b::AIR);
        assert_eq!(c.height_at(2, 2), 0);
        c.set(2, 20, 2, b::DIRT);
        c.set(2, 15, 2, b::DIRT);
        assert_eq!(c.height_at(2, 2), 20);
        c.set(2, 20, 2, b::AIR);
        assert_eq!(c.height_at(2, 2), 15);
    }

    #[test]
    fn palette_grows_but_stays_small() {
        let mut c = Chunk::new(0, 0);
        for (i, blk) in [b::STONE, b::DIRT, b::GRASS, b::SAND].iter().enumerate() {
            c.set(i, 5, 0, *blk);
        }
        // 4 blocks + air
        assert_eq!(c.palette.len(), 5);
        assert_eq!(c.get(0, 5, 0), b::STONE);
        assert_eq!(c.get(3, 5, 0), b::SAND);
    }

    #[test]
    fn nibble_light_roundtrip() {
        let mut c = Chunk::new(0, 0);
        c.set_sky_light(1, 2, 3, 15);
        c.set_sky_light(2, 2, 3, 7);
        assert_eq!(c.sky_light(1, 2, 3), 15);
        assert_eq!(c.sky_light(2, 2, 3), 7);
        assert_eq!(c.sky_light(3, 2, 3), 0);
        c.set_block_light(5, 5, 5, 12);
        assert_eq!(c.max_light(5, 5, 5), 12);
    }

    #[test]
    fn save_roundtrip() {
        let mut c = Chunk::new(3, -2);
        c.set(1, 64, 1, b::GRASS);
        c.set(2, 64, 1, b::WATER);
        c.set_sky_light(1, 64, 1, 9);
        let bytes = c.to_bytes();
        let d = Chunk::from_bytes(3, -2, &bytes).expect("parse");
        assert_eq!(d.get(1, 64, 1), b::GRASS);
        assert_eq!(d.get(2, 64, 1), b::WATER);
        assert_eq!(d.sky_light(1, 64, 1), 9);
        assert_eq!(d.height_at(1, 1), 64);
    }

    #[test]
    fn a_state_byte_costs_no_block_memory() {
        let mut c = Chunk::new(0, 0);
        for i in 0..16usize {
            let s = blocks::make_state((i % 4) as u8, i % 2 == 0, false);
            c.set_state(i, 40, 0, b::OAK_STAIRS, s);
        }
        // One byte per block, as before states existed, and the palette is
        // capped at 256 entries of four bytes: never more than a kilobyte.
        assert_eq!(c.blocks.len(), CHUNK_VOL);
        assert!(c.palette.len() * 4 <= 1024);
        assert_eq!(c.state(3, 40, 0), blocks::make_state(3, false, false));
    }

    #[test]
    fn state_survives_a_save_roundtrip() {
        let mut c = Chunk::new(0, 0);
        let state = blocks::make_state(2, true, false);
        c.set_state(3, 40, 3, b::OAK_STAIRS, state);
        c.set_state(4, 40, 3, b::OAK_STAIRS, blocks::make_state(1, false, false));
        let bytes = c.to_bytes();
        let d = Chunk::from_bytes(0, 0, &bytes).expect("parse");
        assert_eq!(d.get(3, 40, 3), b::OAK_STAIRS);
        assert_eq!(d.state(3, 40, 3), state);
        // Two facings of one block are two palette entries, not two blocks.
        assert_eq!(d.get(4, 40, 3), b::OAK_STAIRS);
        assert_eq!(d.state(4, 40, 3), blocks::make_state(1, false, false));
    }

    #[test]
    fn old_save_blobs_still_load() {
        // The format before block states: a u16 palette and no magic.
        let mut old = Vec::new();
        let palette = [b::AIR, b::STONE];
        old.extend_from_slice(&(palette.len() as u16).to_le_bytes());
        for p in palette {
            old.extend_from_slice(&p.to_le_bytes());
        }
        let mut blocks = vec![0u8; CHUNK_VOL];
        blocks[block_index(8, 64, 8)] = 1;
        old.extend_from_slice(&blocks);
        old.extend_from_slice(&vec![0u8; CHUNK_VOL / 2]);
        old.extend_from_slice(&vec![0u8; CHUNK_VOL / 2]);
        let c = Chunk::from_bytes(2, -3, &old).expect("old blob");
        assert_eq!(c.get(8, 64, 8), b::STONE);
        assert_eq!(c.state(8, 64, 8), 0);
        assert_eq!(c.get(8, 65, 8), b::AIR);
        assert_eq!((c.cx, c.cz), (2, -3));
    }

    #[test]
    fn set_block_state_marks_the_same_sections() {
        let mut c = Chunk::new(0, 0);
        c.dirty_sections = 0;
        c.set_state(1, 40, 1, b::OAK_STAIRS, 1);
        assert_eq!(c.dirty_sections, 1 << (40 / SECTION_H));
        // A state-only change still dirties the section.
        c.dirty_sections = 0;
        c.set_state(1, 40, 1, b::OAK_STAIRS, 2);
        assert_eq!(c.dirty_sections, 1 << (40 / SECTION_H));
        assert_eq!(c.state(1, 40, 1), 2);
    }

    #[test]
    fn world_state_defaults_to_zero() {
        let mut w = World::new(1);
        w.insert_chunk(Chunk::new(0, 0));
        assert_eq!(w.get_state(2, 30, 2), 0);
        assert!(w.set_block_state(2, 30, 2, b::OAK_STAIRS, 3));
        assert_eq!(w.get_block(2, 30, 2), b::OAK_STAIRS);
        assert_eq!(w.get_state(2, 30, 2), 3);
        // set_block keeps writing the default state.
        assert!(w.set_block(2, 30, 2, b::STONE));
        assert_eq!(w.get_state(2, 30, 2), 0);
    }

    #[test]
    fn world_coords_map_to_chunks() {
        let mut w = World::new(1);
        w.insert_chunk(Chunk::new(0, 0));
        w.insert_chunk(Chunk::new(-1, 0));
        assert!(w.set_block(15, 30, 15, b::STONE));
        assert!(w.set_block(-1, 30, 0, b::DIRT));
        assert_eq!(w.get_block(15, 30, 15), b::STONE);
        assert_eq!(w.get_block(-1, 30, 0), b::DIRT);
        assert_eq!(w.get_block(500, 30, 500), b::AIR);
        // out of range y is air
        assert_eq!(w.get_block(15, -5, 15), b::AIR);
        assert_eq!(w.get_block(15, 200, 15), b::AIR);
    }

    #[test]
    fn edits_mark_neighbour_borders_dirty() {
        let mut w = World::new(1);
        w.insert_chunk(Chunk::new(0, 0));
        w.insert_chunk(Chunk::new(1, 0));
        w.chunk_mut(ChunkPos(1, 0)).unwrap().dirty = false;
        w.set_block(15, 10, 3, b::STONE);
        assert!(w.chunk(ChunkPos(1, 0)).unwrap().dirty);
    }

    #[test]
    fn an_edit_dirties_one_section_not_the_whole_chunk() {
        let mut w = World::new(1);
        w.insert_chunk(Chunk::new(0, 0));
        w.chunk_mut(ChunkPos(0, 0)).unwrap().dirty_sections = 0;
        w.set_block(8, 40, 8, b::STONE);
        // y 40 is in section 2, and nothing else in the chunk can have changed.
        assert_eq!(w.chunk(ChunkPos(0, 0)).unwrap().dirty_sections, 1 << 2);
    }
}
