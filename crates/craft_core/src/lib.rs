//! Platform-agnostic simulation core for craft3ds.
//!
//! Nothing here knows about the Nintendo 3DS: it builds and its tests run on the
//! host, which is what keeps the world generation, lighting, meshing, physics
//! and save format verifiable without a device.
//!
//! Performance rules for this crate, driven by the target hardware (single
//! 268 MHz ARM11 core, 16 KB L1 caches, no NEON):
//!
//! * `f32` only. `f64` is software-emulated on this CPU.
//! * No allocation in per-tick or per-frame paths; buffers are owned and reused.
//! * Data-oriented layout with contiguous vertical slices.

// The block/tile registry is expanded recursively by a small macro; the tile
// list has grown past the default expansion budget as Beta 1.8 blocks are added.
#![recursion_limit = "512"]

pub mod blocks;
pub mod cache;
pub mod end;
pub mod fluids;
pub mod game;
pub mod items;
pub mod light;
pub mod math;
pub mod mesh;
pub mod nether;
pub mod noise;
pub mod rng;
pub mod sim;
pub mod world;
pub mod worldgen;

pub use game::Game;
pub use world::World;

/// Version string reported in the pause screen and save files.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
