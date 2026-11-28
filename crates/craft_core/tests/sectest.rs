use craft_core::light;
use craft_core::mesh;
use craft_core::world::{ChunkPos, World};
use craft_core::worldgen::WorldGen;

/// Section meshes are copied into a fixed power-of-two buffer that tops out at
/// 1 MB, and an overflow would write past the allocation into the next
/// section's vertices. Keep generation and meshing inside that limit.
#[test]
fn section_mesh_fits_its_buffer() {
    const LIMIT: usize = 1_000_000;
    let mut worst = (0usize, 0u64, 0i32, 0i32, 0usize);
    for seed in 0..8u64 {
        let gen = WorldGen::new(seed);
        let mut world = World::new(seed);
        for cx in -1..2 {
            for cz in -1..2 {
                let mut chunk = gen.generate(cx, cz);
                light::relight_chunk(&mut chunk);
                world.insert_chunk(chunk);
            }
        }
        for cx in -1..2 {
            for cz in -1..2 {
                for sy in 0..8usize {
                    let (opaque, trans) = mesh::build_section(&world, ChunkPos(cx, cz), sy, 1.0);
                    for m in [&opaque, &trans] {
                        let bytes = m.verts.len().max(m.indices.len()) * 24;
                        if bytes > worst.0 {
                            worst = (bytes, seed, cx, cz, sy);
                        }
                    }
                }
            }
        }
    }
    assert!(
        worst.0 <= LIMIT,
        "section mesh of {} bytes at seed {} chunk {},{} sy {} overflows the largest buffer",
        worst.0, worst.1, worst.2, worst.3, worst.4
    );
}
