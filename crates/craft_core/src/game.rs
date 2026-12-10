//! Game state: the tick loop, block interaction, mob spawning and save files.
//!
//! The platform layer owns timing and drawing; this module owns everything that
//! has to behave the same on the device and in host tests.

use std::collections::{HashMap, HashSet, VecDeque};

use crate::blocks::{self, b, Shape};
use crate::end::{EndGen, END_TOP};
use crate::fluids::{self, FluidChange};
use crate::items::{self, Inventory, ItemKind, Stack, INVENTORY_SLOTS};
use crate::light;
use crate::math::{floor_i, v3, Aabb, Vec3};
use crate::nether::NetherGen;
use crate::rng::Rng;
use crate::sim::{self, Entity, GameMode, MobKind, Player, RayHit};
use crate::world::{Chunk, ChunkPos, World, CHUNK_H, SEA_LEVEL, SECTION_H};
use crate::worldgen::WorldGen;

pub const DAY_TICKS: f32 = 24000.0;
pub const TICK: f32 = 1.0 / 20.0;
/// Liquid cells advanced per game tick. A broken dam drains over a few seconds
/// instead of stalling a frame, and a still lake costs nothing at all.
pub const FLUID_BUDGET: usize = 48;

const NEIGHBOURS6: [(i32, i32, i32); 6] = [
    (1, 0, 0),
    (-1, 0, 0),
    (0, 1, 0),
    (0, -1, 0),
    (0, 0, 1),
    (0, 0, -1),
];

/// Floor light for the Nether, in the same 0..15 units as a torch. The roof
/// cuts every sky ray, so without this a cavern away from lava is black.
const NETHER_AMBIENT: u8 = 8;
/// The End has no sky either, but its pale stone must still read without a
/// torch: a brighter floor than the Nether, because nothing there glows.
const END_AMBIENT: u8 = 11;

pub const CHEST_SLOTS: usize = 27;
/// Dispensers hold one row, like Beta 1.8's nine-slot barrel.
pub const DISPENSER_SLOTS: usize = 9;
/// Seconds one item takes to smelt, matching Beta 1.8's ten-second cook.
const SMELT_SECONDS: f32 = 10.0;

#[derive(Clone, Copy, Debug, Default)]
pub struct Furnace {
    pub input: Stack,
    pub fuel: Stack,
    pub output: Stack,
    /// Seconds of burn left in the current fuel item.
    pub burn: f32,
    pub burn_max: f32,
    /// Seconds of cooking progress towards one smelt.
    pub cook: f32,
}

impl Furnace {
    fn can_smelt(&self) -> bool {
        if self.input.is_empty() {
            return false;
        }
        let Some(out) = items::smelt(self.input.item) else {
            return false;
        };
        self.output.is_empty()
            || (self.output.item == out && self.output.count < items::max_stack(out))
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ContainerKind {
    Chest,
    Furnace,
    Dispenser,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ContainerRef {
    pub kind: ContainerKind,
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

/// A screen the platform layer should open after an interaction.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum OpenUi {
    Crafting,
    Container(ContainerRef),
    Sign { x: i32, y: i32, z: i32 },
}

#[derive(Clone, Debug)]
pub struct BreakState {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub progress: f32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Input {
    /// -1..1 forward/back.
    pub forward: f32,
    /// -1..1 left/right.
    pub strafe: f32,
    pub jump: bool,
    pub sneak: bool,
    pub attack: bool,
    pub use_item: bool,
    pub look_dx: f32,
    pub look_dy: f32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Stats {
    pub blocks_broken: u32,
    pub blocks_placed: u32,
    pub mobs_killed: u32,
    /// Entity-ticks on which a mob actually changed its position: proof that
    /// the simulation moves mobs instead of leaving them standing.
    pub mob_steps: u64,
    pub ticks: u64,
    /// Diagnostic counters for the "use" (place/eat) input: frames on which it
    /// was held, calls that reached `use_held`, and calls that found no target.
    pub use_frames: u32,
    pub use_calls: u32,
    pub use_fail: u32,
    /// Liquid cells whose flow state changed this session.
    pub fluid_updates: u32,
    /// TNT blocks that have gone off this session.
    pub tnt_exploded: u32,
}

/// Mid-morning, as a fraction of the 24-hour clock. A fresh world and a resumed
/// one both start here when the save was left in the dark.
const MORNING: f32 = 0.32;

/// How many bytes of edited-but-unloaded chunks may be kept for the next save.
/// A serialized chunk is about 66 KB (blocks plus both light channels), so this
/// holds roughly thirty edits; beyond it the oldest one is dropped, exactly as
/// an unsaved edit would be. The store is small on purpose: the linear heap is
/// what the section cache competes with.
const DETACHED_BUDGET: usize = 2 * 1024 * 1024;

/// How far up or down a resumed camera may look. A save that quit staring at
/// its feet reopened on a screenful of near ground, which reads as a broken
/// renderer; this only settles the first frame after loading, live look input
/// keeps its full range.
const RESUME_PITCH_LIMIT: f32 = 0.18;

/// A minecart is a small platform that only travels on rails. It is kept out of
/// `entities` because it has no AI, no health and no mob model.
#[derive(Clone, Debug)]
pub struct Minecart {
    pub pos: Vec3,
    /// 0 runs along X, 1 along Z.
    pub axis: u8,
    pub speed: f32,
    /// Detector rail currently held down by this cart, so it can be released
    /// after the cart rolls on.
    pub detector: Option<(i32, i32, i32)>,
}

/// A boat floats on the surface of a water block and carries the player.
#[derive(Clone, Debug)]
pub struct Boat {
    pub pos: Vec3,
    pub yaw: f32,
}

/// A simple arrow projectile. It is not a full mob-like entity: it only needs
/// a position, velocity and a lifetime, and it is resolved against blocks and
/// mobs every tick.
pub struct Arrow {
    pub pos: Vec3,
    pub vel: Vec3,
    pub life: f32,
    pub damage: f32,
}

/// An item thrown out by a dispenser (or any future dropper). It falls, rests
/// on the first solid block and is collected when the player walks over it.
pub struct ItemDrop {
    pub pos: Vec3,
    pub vel: Vec3,
    pub stack: Stack,
    pub life: f32,
}

/// A painting is not a block: it hangs across as many wall cells as it fits
/// and remembers the whole canvas, so a 4x2 picture is one object that comes
/// down in one piece. `dir` is the wall face it hangs on (0 = +X, 1 = +Z,
/// 2 = -X, 3 = -Z) and (x, y, z) is the lowest, nearest cell it covers.
#[derive(Clone, Debug)]
pub struct Painting {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub dir: u8,
    pub w: u8,
    pub h: u8,
    /// 0 small, 1 medium, 2 large: which canvas texture it uses.
    pub variant: u8,
}

/// A puff of experience dropped by a dead mob. It falls, then flies to a
/// nearby player and is absorbed on contact.
pub struct XpOrb {
    pub pos: Vec3,
    pub vel: Vec3,
    pub amount: u16,
    pub life: f32,
}

impl Painting {
    /// Whether this painting covers the given cell (not the wall behind it).
    pub fn covers(&self, x: i32, y: i32, z: i32) -> bool {
        let dy = y - self.y;
        if dy < 0 || dy >= self.h as i32 {
            return false;
        }
        if self.dir % 2 == 0 {
            z >= self.z && z < self.z + self.w as i32 && x == self.x
        } else {
            x >= self.x && x < self.x + self.w as i32 && z == self.z
        }
    }
}

pub struct Game {
    /// The world the player is in: the overworld, or the Nether after a
    /// portal. The other one is parked in `overworld`/`nether`.
    pub world: World,
    /// The overworld while the player is in the Nether.
    overworld: World,
    /// The Nether while the player is in the overworld.
    nether: World,
    /// The End while the player is somewhere else.
    end: World,
    pub gen: WorldGen,
    nether_gen: NetherGen,
    end_gen: EndGen,
    pub player: Player,
    pub entities: Vec<Entity>,
    pub inventory: Inventory,
    pub rng: Rng,
    pub seed: u64,
    /// 0.0 = sunrise, 0.25 = noon, 0.5 = sunset, 0.75 = midnight.
    pub time_of_day: f32,
    pub daylight: f32,
    pub breaking: Option<BreakState>,
    pub spawn: Vec3,
    pub messages: Vec<(&'static str, f32)>,
    pub stats: Stats,
    pub passive_cap: usize,
    pub hostile_cap: usize,
    pub spawn_timer: f32,
    /// Set when the player wants the world saved (pause screen / autosave).
    pub dirty_save: bool,
    /// Most recent world edit, so a headless run can prove what it did.
    pub last_placed: Option<(i32, i32, i32, u16)>,
    pub last_broken: Option<(i32, i32, i32, u16)>,
    /// Where the last use action tried to put a block, even if it was refused.
    pub last_target: Option<(i32, i32, i32)>,
    /// Why the last placement was refused, for the diagnostic proof line.
    pub last_place_fail: Option<&'static str>,
    /// Seconds until the next swing or placement may fire. Without these,
    /// holding the button acts on every 1/20 s tick.
    attack_cooldown: f32,
    use_cooldown: f32,
    use_was_down: bool,
    /// Source of `Entity::id`. Entities are not saved, so this only has to be
    /// unique within a session.
    next_entity_id: u64,
    /// Edited chunks that were unloaded before the next save, serialized so a
    /// build survives being walked away from. Keyed by dimension and position,
    /// because both worlds share the x/z range. Written by `to_bytes` and put
    /// back by `generate_chunk`; bounded by `DETACHED_BUDGET`.
    detached: HashMap<(u8, ChunkPos), Vec<u8>>,
    /// Order in which entries entered `detached`, so the budget drops the oldest.
    detached_order: VecDeque<(u8, ChunkPos)>,
    detached_bytes: usize,
    /// Chunk coordinates unloaded at least once, and the distinct ones since
    /// generated again. Diagnostics for the streaming/unload path: a sweep that
    /// never unloads, or never reloads, is visible in these instead of assumed.
    unloaded_ever: HashSet<ChunkPos>,
    reloaded: HashSet<ChunkPos>,
    pub unload_events: u32,
    pub reload_events: u32,
    /// Liquid cells waiting for a flow update, and the membership set that
    /// keeps the same cell from being queued twice.
    fluid_queue: VecDeque<(i32, i32, i32)>,
    fluid_queued: HashSet<(i32, i32, i32)>,
    fluid_changes: Vec<FluidChange>,
    /// Chest contents keyed by block position. A chest gets an entry when it is
    /// first opened, so a placed-and-never-touched chest costs nothing.
    pub chests: HashMap<(i32, i32, i32), Box<[Stack; CHEST_SLOTS]>>,
    pub dispensers: HashMap<(i32, i32, i32), Box<[Stack; DISPENSER_SLOTS]>>,
    /// Items ejected by dispensers and lying in the world.
    pub drops: Vec<ItemDrop>,
    /// Experience orbs dropped by mobs and waiting to be collected.
    pub xp_orbs: Vec<XpOrb>,
    pub furnaces: HashMap<(i32, i32, i32), Furnace>,
    /// Player-written sign text, keyed by the block position.
    pub signs: HashMap<(i32, i32, i32), String>,
    /// Pressure plates currently held down, so leaving one releases it.
    plates_on: HashSet<(i32, i32, i32)>,
    /// True while `world` is the Nether, so the renderer can use its own sky
    /// and the spawner its own mobs.
    pub in_nether: bool,
    /// True while `world` is the End. The three dimensions take turns in
    /// `world`; the other two wait in `overworld`/`nether`/`end`.
    pub in_end: bool,
    /// Where the player stood when the portal took them in.
    return_pos: Vec3,
    /// Where the stronghold portal put the player; the End exit returns here.
    end_return_pos: Vec3,
    /// Short cooldown so the destination portal does not bounce them straight
    /// back.
    portal_cooldown: f32,
    pub minecarts: Vec<Minecart>,
    /// Index into `minecarts` while the player is riding one.
    pub riding: Option<usize>,
    pub boats: Vec<Boat>,
    /// Paintings hanging on walls.
    pub paintings: Vec<Painting>,
    /// Arrows in flight.
    pub arrows: Vec<Arrow>,
    /// Seconds a bow has been drawn, 0..1, and whether the string is held.
    pub bow_draw: f32,
    pub bow_drawing: bool,
    /// Index into `boats` while the player is riding one.
    pub riding_boat: Option<usize>,
    /// Lit TNT and the seconds left on its fuse.
    tnt_fuses: HashMap<(i32, i32, i32), f32>,
    /// Set by using a block; the platform layer drains it and opens the screen.
    open_ui: Option<OpenUi>,
}

impl Game {
    pub fn new(seed: u64) -> Game {
        let gen = WorldGen::new(seed);
        let world = World::new(seed);
        let nether = World::new(seed);
        let end = World::new(seed);
        let nether_gen = NetherGen::new(seed);
        let end_gen = EndGen::new(seed);
        let mut game = Game {
            world,
            overworld: World::new(seed),
            nether,
            end,
            gen,
            nether_gen,
            end_gen,
            player: Player::new(v3(8.0, 80.0, 8.0)),
            entities: Vec::new(),
            inventory: Inventory::default(),
            rng: Rng::new(seed ^ 0xC0FFEE),
            seed,
            // Mid-morning: the first thing a player sees is the landscape in
            // daylight, not a dark screen that could be anything.
            time_of_day: MORNING,
            daylight: 1.0,
            breaking: None,
            spawn: v3(8.0, 80.0, 8.0),
            messages: Vec::new(),
            stats: Stats::default(),
            passive_cap: 16,
            hostile_cap: 24,
            spawn_timer: 0.0,
            dirty_save: true,
            last_placed: None,
            last_broken: None,
            last_target: None,
            last_place_fail: None,
            attack_cooldown: 0.0,
            use_cooldown: 0.0,
            use_was_down: false,
            next_entity_id: 1,
            detached: HashMap::new(),
            detached_order: VecDeque::new(),
            detached_bytes: 0,
            unloaded_ever: HashSet::new(),
            reloaded: HashSet::new(),
            unload_events: 0,
            reload_events: 0,
            fluid_queue: VecDeque::new(),
            fluid_queued: HashSet::new(),
            fluid_changes: Vec::new(),
            chests: HashMap::new(),
            dispensers: HashMap::new(),
            drops: Vec::new(),
            furnaces: HashMap::new(),
            signs: HashMap::new(),
            plates_on: HashSet::new(),
            in_nether: false,
            in_end: false,
            return_pos: v3(0.0, 0.0, 0.0),
            end_return_pos: v3(0.0, 0.0, 0.0),
            portal_cooldown: 0.0,
            minecarts: Vec::new(),
            riding: None,
            boats: Vec::new(),
            paintings: Vec::new(),
            xp_orbs: Vec::new(),
            arrows: Vec::new(),
            bow_draw: 0.0,
            bow_drawing: false,
            riding_boat: None,
            tnt_fuses: HashMap::new(),
            open_ui: None,
        };
        // Generate the spawn area and find dry land, so the player never starts
        // inside an ocean or falls through unloaded chunks.
        for cz in -2..=2 {
            for cx in -2..=2 {
                game.generate_chunk(ChunkPos(cx, cz));
            }
        }
        if let Some((x, y, z)) = game.find_spawn() {
            game.player.body.pos = v3(x as f32 + 0.5, y as f32, z as f32 + 0.5);
            game.spawn = game.player.body.pos;
        }
        // Starting kit, like a fresh survival world with a couple of tools.
        game.inventory.add(Stack::new(items::PICK_STONE, 1));
        game.update_daylight();
        game
    }

    /// Search outwards from the origin for a column of dry land with room to
    /// stand. Returns the position of the feet.
    fn find_spawn(&mut self) -> Option<(i32, i32, i32)> {
        // Prefer grass with dry ground around it. Taking the first dry column
        // from the origin put the player on a cliff over the water, so the
        // opening view of every new world was a wall of water two blocks away.
        // Grass with open ground around it opens on trees, sand and hills.
        let mut fallback: Option<(i32, i32, i32)> = None;
        for r in 0..48i32 {
            for dx in -r..=r {
                for dz in -r..=r {
                    if dx.abs().max(dz.abs()) != r {
                        continue;
                    }
                    let x = 8 + dx;
                    let z = 8 + dz;
                    let Some(y) = self.world.spawn_y(x, z) else {
                        continue;
                    };
                    if y <= SEA_LEVEL {
                        continue;
                    }
                    if fallback.is_none() {
                        fallback = Some((x, y, z));
                    }
                    if self.world.get_block(x, y - 1, z) != b::GRASS {
                        continue;
                    }
                    // Open sky above your head: spawning under a canopy fills
                    // the first view with leaves and hides the landscape.
                    if self.world.sky_light(x, y, z) < 15 {
                        continue;
                    }
                    // Nothing in six blocks overhead, leaves included: a canopy
                    // above the camera paints the top half of the first frame
                    // green and reads as a broken sky.
                    if (1..=6).any(|dy| self.world.get_block(x, y + dy, z) != b::AIR) {
                        continue;
                    }
                    let dry = (-12..=12).all(|ox| {
                        (-12..=12).all(|oz| match self.world.surface_y(x + ox, z + oz) {
                            Some(h) => !blocks::is_liquid(self.world.get_block(x + ox, h, z + oz)),
                            None => false,
                        })
                    });
                    if !dry {
                        continue;
                    }
                    // Do not open on a bare stone flat: the ground around the
                    // player should read as a landscape, not a quarry.
                    let soft = (-3..=3).all(|ox| {
                        (-3..=3).all(|oz| match self.world.surface_y(x + ox, z + oz) {
                            Some(h) => matches!(
                                self.world.get_block(x + ox, h, z + oz),
                                b::GRASS
                                    | b::SAND
                                    | b::DIRT
                                    | b::STONE
                                    | b::GRAVEL
                                    | b::COBBLESTONE
                            ),
                            None => false,
                        })
                    });
                    if soft {
                        return Some((x, y, z));
                    }
                }
            }
        }
        fallback
    }

    pub fn generate_chunk(&mut self, pos: ChunkPos) {
        if self.world.chunks.contains_key(&pos) {
            return;
        }
        // A chunk that was edited and then unloaded comes back from the detached
        // store, not from the seed: walking away and back must not undo a build.
        let mut from_store = false;
        let mut chunk = match self.take_detached(self.dim(), pos) {
            Some(blob) => match Chunk::from_bytes(pos.0, pos.1, &blob) {
                Some(chunk) => {
                    from_store = true;
                    chunk
                }
                None => self.generate_terrain(pos),
            },
            None => self.generate_terrain(pos),
        };
        if self.unloaded_ever.contains(&pos) {
            self.reload_events += 1;
            self.reloaded.insert(pos);
        }
        let ambient = self.ambient_light();
        if ambient > 0 {
            light::relight_chunk_ambient(&mut chunk, ambient);
        } else {
            light::relight_chunk(&mut chunk);
        }
        if from_store {
            // Its blocks are the saved edit; only the light may have gone stale
            // while the chunk was away, so it is rebuilt above and every section
            // is queued for a fresh mesh by the normal dirty sweep.
            chunk.modified = true;
            chunk.dirty = true;
            chunk.dirty_sections = u32::MAX;
        }
        self.world.insert_chunk(chunk);
        for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            self.world.mark_dirty(pos.0 + dx, pos.1 + dz);
        }
    }

    /// Chunk positions within `radius` that still need generating, nearest first.
    pub fn missing_chunks(&self, center: ChunkPos, radius: i32) -> Vec<ChunkPos> {
        let mut out = Vec::new();
        for dz in -radius..=radius {
            for dx in -radius..=radius {
                if dx * dx + dz * dz > radius * radius + radius {
                    continue;
                }
                let p = ChunkPos(center.0 + dx, center.1 + dz);
                if !self.world.chunks.contains_key(&p) {
                    out.push(p);
                }
            }
        }
        out.sort_by_key(|p| (p.0 - center.0).pow(2) + (p.1 - center.1).pow(2));
        out
    }

    /// Unload chunks outside the retention radius, returning how many went away.
    ///
    /// An edited chunk is not simply dropped: it is serialized into `detached`,
    /// so a build the player walked away from is still there on return and in
    /// the next save. Without this, `to_bytes` (which only sees loaded chunks)
    /// silently forgot every build farther than the retention radius.
    pub fn unload_far(&mut self, center: ChunkPos, radius: i32) -> usize {
        let keep = radius + 2;
        let doomed: Vec<ChunkPos> = self
            .world
            .chunks
            .keys()
            .copied()
            .filter(|p| {
                let dx = p.0 - center.0;
                let dz = p.1 - center.1;
                dx * dx + dz * dz > keep * keep
            })
            .collect();
        let n = doomed.len();
        for p in doomed {
            let Some(chunk) = self.world.unload(p) else {
                continue;
            };
            self.unload_events += 1;
            self.unloaded_ever.insert(p);
            if chunk.modified {
                self.detach(self.dim(), p, chunk.to_bytes());
            }
        }
        n
    }

    fn detach(&mut self, dim: u8, pos: ChunkPos, blob: Vec<u8>) {
        if let Some(old) = self.detached.insert((dim, pos), blob) {
            self.detached_bytes = self.detached_bytes.saturating_sub(old.len());
        }
        self.detached_order.retain(|p| *p != (dim, pos));
        self.detached_bytes += self
            .detached
            .get(&(dim, pos))
            .map(|b| b.len())
            .unwrap_or(0);
        self.detached_order.push_back((dim, pos));
        while self.detached_bytes > DETACHED_BUDGET {
            let Some(old) = self.detached_order.pop_front() else {
                break;
            };
            if let Some(blob) = self.detached.remove(&old) {
                self.detached_bytes -= blob.len();
            }
        }
    }

    fn take_detached(&mut self, dim: u8, pos: ChunkPos) -> Option<Vec<u8>> {
        let blob = self.detached.remove(&(dim, pos))?;
        self.detached_bytes -= blob.len();
        self.detached_order.retain(|p| *p != (dim, pos));
        Some(blob)
    }

    /// 0 = overworld, 1 = Nether, 2 = End. Used for the detached store and the
    /// save, so the three worlds never trade edits at the same chunk
    /// coordinates.
    fn dim(&self) -> u8 {
        if self.in_end {
            2
        } else if self.in_nether {
            1
        } else {
            0
        }
    }

    /// The light floor for the active world, or 0 for the overworld's sky.
    fn ambient_light(&self) -> u8 {
        if self.in_end {
            END_AMBIENT
        } else if self.in_nether {
            NETHER_AMBIENT
        } else {
            0
        }
    }

    fn generate_terrain(&self, pos: ChunkPos) -> Chunk {
        if self.in_end {
            self.end_gen.generate(pos.0, pos.1)
        } else if self.in_nether {
            self.nether_gen.generate(pos.0, pos.1)
        } else {
            self.gen.generate(pos.0, pos.1)
        }
    }

    pub fn detached_len(&self) -> usize {
        self.detached.len()
    }

    pub fn detached_bytes(&self) -> usize {
        self.detached_bytes
    }

    /// Distinct chunk coordinates generated again after being unloaded.
    pub fn reload_count(&self) -> usize {
        self.reloaded.len()
    }

    pub fn reloaded_coords(&self) -> Vec<ChunkPos> {
        let mut out: Vec<ChunkPos> = self.reloaded.iter().copied().collect();
        out.sort_by_key(|p| (p.0, p.1));
        out
    }

    pub fn update_daylight(&mut self) {
        // `time_of_day` is a fraction of the 24-hour clock, so 0.5 is noon. The
        // light used to run half a day out of step with that clock: the world
        // was bright at midnight and dark from early afternoon, which made a
        // fresh world look like an unexplained grey void. Daylight follows the
        // clock now: dawn from 05:17, full day 07:12 to 16:48, dusk to 18:43.
        let t = self.time_of_day;
        let day = if t < 0.22 || t > 0.78 {
            0.0
        } else if t < 0.30 {
            (t - 0.22) / 0.08
        } else if t < 0.70 {
            1.0
        } else {
            (0.78 - t) / 0.08
        };
        // The floor is what a player can still see by: at 0.13 the ground was
        // almost black and hostile mobs were invisible until they hit you.
        self.daylight = 0.30 + 0.70 * day.clamp(0.0, 1.0);
    }

    pub fn is_night(&self) -> bool {
        self.daylight < 0.35
    }

    pub fn tick(&mut self, input: &Input) {
        self.stats.ticks += 1;
        let dt = TICK;

        // Time of day.
        self.time_of_day = (self.time_of_day + dt / (DAY_TICKS * TICK)).fract();
        self.update_daylight();

        // Look.
        self.player.yaw += input.look_dx;
        self.player.pitch = (self.player.pitch - input.look_dy).clamp(-1.55, 1.55);

        // Sneak cancels sprint; otherwise double-tapping forward sprints (handled
        // by the platform layer setting `player.sprinting`).
        self.player.sneaking = input.sneak;
        if input.sneak {
            self.player.sprinting = false;
        }
        // Sword block: use held with a sword up guards instead of eating or
        // placing. It halves damage (Player::damage) and slows the walk.
        self.player.blocking = input.use_item
            && !self.player.dead
            && items::is_sword(self.inventory.held().item)
            && self.riding_boat.is_none()
            && self.riding.is_none();

        if !self.player.dead {
            if self.riding_boat.is_some() {
                self.tick_boat(input);
            } else if self.riding.is_some() {
                self.tick_ride(input);
            } else {
                self.player.tick_move(
                    &self.world,
                    input.forward,
                    input.strafe,
                    input.jump,
                    input.sneak,
                );
            }
        }

        self.attack_cooldown = (self.attack_cooldown - dt).max(0.0);
        self.use_cooldown = (self.use_cooldown - dt).max(0.0);
        // A mob in the crosshair takes the swing; the block behind it is only
        // broken when the swing did not connect with a mob.
        if input.attack && !self.player.dead {
            if self.attack_cooldown <= 0.0 && self.attack_entity() {
                self.attack_cooldown = 0.35;
                self.breaking = None;
            } else {
                self.update_breaking(dt);
            }
        } else {
            self.breaking = None;
        }
        if input.use_item {
            self.stats.use_frames += 1;
        }
        let use_pressed = input.use_item && !self.use_was_down;
        self.use_was_down = input.use_item;
        // A bow is the one use action that reads how long the button is held:
        // it draws while held and fires a stronger arrow on release.
        let holding_bow =
            self.inventory.held().item == items::BOW && input.use_item && !self.player.dead;
        if holding_bow {
            self.bow_drawing = true;
            self.bow_draw = (self.bow_draw + dt).min(1.0);
            self.use_cooldown = 0.0;
        } else {
            if self.bow_drawing {
                let charge = self.bow_draw;
                self.bow_drawing = false;
                self.bow_draw = 0.0;
                if !self.player.dead && charge > 0.0 {
                    self.fire_bow(charge);
                }
            }
            if input.use_item && !self.player.dead && self.use_cooldown <= 0.0 {
                // Creative building is a stream: after a block actually lands,
                // the next one only waits a frame, so holding place lays a run
                // of blocks instead of one every quarter second. Everything else
                // (eating, a target that refuses a block, survival) keeps the
                // slower pace.
                let placed = self.use_held_edge(use_pressed);
                // Boarding (or leaving) a vehicle must not repeat on the next
                // frame of the same held use press: the creative build delay is
                // short enough that a held button would mount and immediately
                // step off.
                self.use_cooldown = if self.riding_boat.is_some() || self.riding.is_some() {
                    0.25
                } else if placed && self.player.mode == GameMode::Creative {
                    0.025
                } else {
                    0.25
                };
            }
        }

        // Entities.
        let player_pos = self.player.body.pos;
        let mut stepped = 0u64;
        // In creative nothing hunts you. Without this a zombie that spawned
        // twenty blocks out walks straight into the camera within seconds, and
        // the first thing a new world shows is a hostile filling the screen.
        let hunted = self.player.mode != GameMode::Creative;
        for e in self.entities.iter_mut() {
            let target = if e.is_hostile() && hunted {
                Some(player_pos)
            } else {
                None
            };
            let was = e.body.pos;
            e.tick(&self.world, target, dt, &mut self.rng);
            if (e.body.pos.x - was.x).abs() + (e.body.pos.z - was.z).abs() > 0.01 {
                stepped += 1;
            }
            if e.attack_hit && !self.player.dead {
                let dmg = e.kind.attack();
                // Only a hit that actually lands knocks the player around: a
                // creative player, or one still flashing from the previous hit,
                // was being shoved with no damage taken, which read as the game
                // moving the camera on its own.
                if dmg > 0.0 && self.player.damage(dmg) {
                    self.player.body.vel.y = 4.0;
                    let push = e.body.pos.sub(player_pos).normalized();
                    self.player.body.vel.x += push.x * 4.0;
                    self.player.body.vel.z += push.z * 4.0;
                }
            }
            // Hostile mobs burn in daylight.
            if e.is_hostile() && self.daylight > 0.9 && e.age > 2.0 {
                let cx = floor_i(e.body.pos.x);
                let cy = floor_i(e.body.pos.y + e.body.height);
                let cz = floor_i(e.body.pos.z);
                if self.world.sky_light(cx, cy, cz) >= 15 {
                    e.damage(dt * 1.5);
                }
            }
        }
        self.stats.mob_steps += stepped;
        self.despawn_and_spawn(dt);

        self.tick_pressure_plates();
        // Liquid disturbed earlier flows a bounded number of cells per tick.
        self.tick_fluids();
        self.tick_furnaces(dt);
        self.tick_tnt(dt);

        self.tick_arrows(dt);
        self.tick_drops(dt);
        self.tick_xp_orbs(dt);
        self.tick_portal(dt);
        // Messages fade.
        for m in self.messages.iter_mut() {
            m.1 -= dt;
        }
        self.messages.retain(|m| m.1 > 0.0);
    }

    /// Lift the player out of solid ground. A save records the position but not
    /// the terrain (chunks are regenerated from the seed), so a position from
    /// an older generator can land inside a block: the camera then renders the
    /// inside of the ground and the player cannot move. Cheap enough to run
    /// every frame, and it only acts when the feet are actually inside a block.
    pub fn unstick_player(&mut self) {
        let p = self.player.body.pos;
        if self.body_fits_at(p.x, p.y, p.z) {
            return;
        }
        // Lift to the first height where the whole body fits, not just the
        // feet: a save made in an older world can leave the camera inside a
        // hillside, where looking around hits the block it is embedded in and
        // walking is blocked. The scan is fine-grained and stops at the first
        // free spot, so a body that is only a fraction of a block inside is
        // nudged out instead of being thrown a whole block into the air (which
        // made an idle player rise and fall forever).
        let step = 1.0 / 16.0;
        let mut y = p.y;
        // A save can be inside a hillside, and a body can be buried by falling
        // sand, so scan further than the few blocks a walking player needs:
        // giving up three blocks up left the camera embedded in solid rock.
        let ceiling = (p.y + 24.0).min(CHUNK_H as f32);
        while y < ceiling {
            y += step;
            if self.body_fits_at(p.x, y, p.z) {
                self.player.body.pos.y = y;
                self.player.body.vel.y = 0.0;
                return;
            }
        }
    }

    /// Make the first frame after loading a save one a player can orient in.
    ///
    /// Saves record the camera and the world clock as they were. Quitting at
    /// midnight with the view pointed at your feet reopened the game on a dark
    /// screen of near ground, which reads as a rendering fault rather than as
    /// night or as saved state. Only the resume state is settled here: the
    /// clock really does advance to morning, and live look input keeps its full
    /// pitch range.
    fn settle_resume_view(&mut self) {
        if self.is_night() {
            self.time_of_day = MORNING;
            self.update_daylight();
        }
        // Look at the horizon instead of at the block under your feet.
        self.player.pitch = self
            .player
            .pitch
            .clamp(-RESUME_PITCH_LIMIT, RESUME_PITCH_LIMIT);
    }

    /// Whether the player's feet-to-head box at `p` is free of solid blocks.
    ///
    /// This tests the real box rather than the blocks its feet happen to sit in:
    /// a body resting on a block top lands a float's breadth inside it, and
    /// calling that "stuck" lifted the player a whole block on every landing.
    fn body_fits_at(&self, px: f32, py: f32, pz: f32) -> bool {
        const TOL: f32 = 1e-3;
        let hw = self.player.body.width * 0.5;
        for (ox, oz) in [(-hw, -hw), (hw, -hw), (-hw, hw), (hw, hw)] {
            let (bx, bz) = (floor_i(px + ox), floor_i(pz + oz));
            if !self.world.is_loaded(bx, bz) {
                return false;
            }
        }
        let body = Aabb::entity(
            v3(px, py + TOL, pz),
            self.player.body.width,
            self.player.body.height - 2.0 * TOL,
        );
        !sim::collides(&self.world, body)
    }

    /// One step of the dig action at the crosshair, for callers that have no
    /// held-button state to feed through `Input` (the touch DIG button).
    pub fn update_breaking(&mut self, dt: f32) {
        let eye = self.player.eye();
        let dir = self.player.look_dir();
        // A painting hangs in front of a wall and has no collision, so it is
        // resolved before the block ray or the wall would break behind it.
        if let Some(i) = self.painting_hit(eye, dir, 5.0) {
            let p = self.paintings.remove(i);
            if self.player.mode != GameMode::Creative {
                let item = match p.variant {
                    0 => b::PAINTING_SMALL,
                    1 => b::PAINTING_MEDIUM,
                    _ => b::PAINTING_LARGE,
                };
                self.inventory.add(Stack::new(item, 1));
            }
            self.breaking = None;
            self.dirty_save = true;
            self.message("Painting removed");
            return;
        }
        let hit = match sim::raycast(&self.world, eye, dir, 5.0) {
            Some(h) => h,
            None => {
                self.breaking = None;
                return;
            }
        };
        // Creative breaks on contact: no hold time and no tool rules.
        if self.player.mode == GameMode::Creative {
            self.break_block(hit.x, hit.y, hit.z);
            self.breaking = None;
            return;
        }
        let held = self.inventory.held();
        let block = self.world.get_block(hit.x, hit.y, hit.z);
        let on_ground = self.player.body.on_ground;
        let time = match items::break_time(block, held.item, on_ground) {
            Some(t) => t,
            None => {
                self.breaking = None;
                return;
            }
        };
        match &mut self.breaking {
            Some(st) if st.x == hit.x && st.y == hit.y && st.z == hit.z => {
                st.progress += dt / time;
                if st.progress >= 1.0 {
                    self.break_block(hit.x, hit.y, hit.z);
                    self.breaking = None;
                }
            }
            _ => {
                self.breaking = Some(BreakState {
                    x: hit.x,
                    y: hit.y,
                    z: hit.z,
                    progress: 0.0,
                });
            }
        }
    }

    pub fn break_block(&mut self, x: i32, y: i32, z: i32) {
        let block = self.world.get_block(x, y, z);
        if block == b::AIR {
            return;
        }
        // Removing the wall takes the canvas with it, exactly as in Beta.
        self.remove_paintings_at(x, y, z);
        let def = blocks::def(block);
        if def.hardness < 0.0 && self.player.mode != GameMode::Creative {
            return;
        }
        let held = self.inventory.held();
        let creative = self.player.mode == GameMode::Creative;
        let old_state = self.world.get_state(x, y, z);
        self.world.set_block(x, y, z, b::AIR);
        self.drop_container(x, y, z, block);
        self.signs.remove(&(x, y, z));
        // A two-block bed breaks as one piece.
        if block == b::BED {
            let dir = (old_state & blocks::STATE_DIR_MASK) as usize;
            let n = blocks::DIR_NORMALS[dir];
            let (ox, oz) = if old_state & blocks::STATE_WALL != 0 {
                (x - n[0], z - n[2])
            } else {
                (x + n[0], z + n[2])
            };
            if self.world.get_block(ox, y, oz) == b::BED {
                self.world.set_block(ox, y, oz, b::AIR);
                self.relight_at(ox, y, oz);
                self.schedule_fluids_around(ox, y, oz);
            }
        }
        // A two-block door breaks as one piece.
        if matches!(block, b::DOOR_WOOD | b::DOOR_IRON) {
            let other_y = if old_state & blocks::DOOR_UPPER != 0 {
                y - 1
            } else {
                y + 1
            };
            if self.world.get_block(x, other_y, z) == block {
                self.world.set_block(x, other_y, z, b::AIR);
                self.relight_at(x, other_y, z);
                self.schedule_fluids_around(x, other_y, z);
            }
        }
        self.last_broken = Some((x, y, z, block));
        self.stats.blocks_broken += 1;
        // Light and meshes around the edit.
        self.relight_at(x, y, z);
        // Removing a block can bend or flatten the rails beside it.
        self.refresh_rails_around(x, y, z);
        // Removing a block can open a path for a neighbouring liquid.
        self.schedule_fluids_around(x, y, z);
        // And it can cut a redstone circuit.
        if self.redstone_near(x, y, z) {
            self.update_redstone_at(x, y, z);
        }
        if !creative {
            match def.drop {
                blocks::Drop::Nothing => {}
                blocks::Drop::SelfBlock => {
                    self.inventory.add(Stack::new(block, 1));
                }
                blocks::Drop::Block(other) => {
                    self.inventory.add(Stack::new(other, 1));
                }
                blocks::Drop::Item(item) => {
                    self.inventory.add(Stack::new(item, 1));
                }
                blocks::Drop::SelfOrShears(item) => {
                    let shears = match items::item_def(held.item) {
                        Some(d) => d.kind,
                        None => ItemKind::Material,
                    };
                    let is_shears = matches!(shears, ItemKind::Tool { tool: blocks::Tool::Shears, .. });
                    if is_shears {
                        self.inventory.add(Stack::new(block, 1));
                    } else if self.rng.chance(0.06) {
                        self.inventory.add(Stack::new(item, 1));
                    }
                }
            }
            if self.inventory.damage_held(1) {
                self.message("Tool broke!");
            }
        }
        self.dirty_save = true;
    }

    /// Relight after a scripted edit. Real block breaks go through the same
    /// path; harness removals used to skip it and leave a stale dark column.
    pub fn relight_block(&mut self, x: i32, y: i32, z: i32) {
        self.relight_at(x, y, z);
    }

    fn relight_at(&mut self, x: i32, y: i32, z: i32) {
        let pos = ChunkPos::from_block(x, z);
        let band = 1u32 << (y as usize / SECTION_H);
        // The edited section always needs a new mesh; the relight reports the
        // others whose light actually moved. It used to rebuild every section
        // of the chunk and of all four neighbours, forty meshes per block,
        // which is what made placing feel slow.
        let mut sections = band;
        let ambient = self.ambient_light();
        if let Some(c) = self.world.chunks.get_mut(&pos) {
            sections |= if ambient > 0 {
                light::relight_chunk_ambient(c, ambient)
            } else {
                light::relight_chunk(c)
            };
        }
        self.world.mark_sections(pos.0, pos.1, sections);
        // Light never crosses a chunk border here, so a neighbour only needs its
        // faces re-culled, and only when the edit sits on that border.
        let (lx, lz) = (x & 15, z & 15);
        for (dx, dz, edge) in [
            (1, 0, lx == 15),
            (-1, 0, lx == 0),
            (0, 1, lz == 15),
            (0, -1, lz == 0),
        ] {
            if edge {
                self.world.mark_sections(pos.0 + dx, pos.1 + dz, band);
            }
        }
    }

    /// Advance every furnace in a loaded chunk. Burn time and cook progress
    /// are real seconds, so a fuel item's tick value from `items` is divided by
    /// twenty here.
    fn tick_furnaces(&mut self, dt: f32) {
        let mut toggled: Vec<((i32, i32, i32), bool)> = Vec::new();
        for (&pos, f) in self.furnaces.iter_mut() {
            if !self.world.is_loaded(pos.0, pos.2) {
                continue;
            }
            let was_lit = f.burn > 0.0;
            if f.burn > 0.0 {
                f.burn = (f.burn - dt).max(0.0);
            }
            let can = f.can_smelt();
            if f.burn <= 0.0 && can && f.fuel.count > 0 {
                let ticks = items::is_fuel(f.fuel.item);
                if ticks > 0 {
                    f.burn = ticks as f32 / 20.0;
                    f.burn_max = f.burn;
                    f.fuel.count -= 1;
                    if f.fuel.count == 0 {
                        f.fuel = Stack::EMPTY;
                    }
                }
            }
            if f.burn > 0.0 && f.can_smelt() {
                f.cook += dt;
                if f.cook >= SMELT_SECONDS {
                    f.cook = 0.0;
                    if let Some(out) = items::smelt(f.input.item) {
                        if f.output.is_empty() {
                            f.output = Stack::new(out, 1);
                        } else {
                            f.output.count += 1;
                        }
                        f.input.count -= 1;
                        if f.input.count == 0 {
                            f.input = Stack::EMPTY;
                        }
                    }
                }
            } else {
                f.cook = (f.cook - dt * 2.0).max(0.0);
            }
            let lit = f.burn > 0.0;
            if lit != was_lit {
                toggled.push((pos, lit));
            }
        }
        for (pos, lit) in toggled {
            let here = self.world.get_block(pos.0, pos.1, pos.2);
            if here == b::FURNACE || here == b::FURNACE_LIT {
                let want = if lit { b::FURNACE_LIT } else { b::FURNACE };
                if self.world.set_block(pos.0, pos.1, pos.2, want) {
                    self.relight_at(pos.0, pos.1, pos.2);
                }
            }
        }
    }

    fn redstone_near(&self, x: i32, y: i32, z: i32) -> bool {
        let is_part = |id: u16| {
            matches!(
                id,
                b::REDSTONE_WIRE
                    | b::REPEATER
                    | b::LEVER
                    | b::REDSTONE_TORCH
                    | b::STONE_PRESSURE_PLATE
                    | b::WOOD_PRESSURE_PLATE
                    | b::STONE_BUTTON
                    | b::WOOD_BUTTON
                    | b::PISTON
                    | b::STICKY_PISTON
                    | b::DISPENSER
                    | b::POWERED_RAIL
                    | b::DETECTOR_RAIL
            )
        };
        if is_part(self.world.get_block(x, y, z)) {
            return true;
        }
        NEIGHBOURS6.iter().any(|d| {
            is_part(self.world.get_block(x + d.0, y + d.1, z + d.2))
        })
    }

    /// Re-derive the shape of every rail touching an edit. Rails are laid as
    /// straight pieces and turn, bend or climb as their neighbours change.
    fn refresh_rails_around(&mut self, x: i32, y: i32, z: i32) {
        self.refresh_rail_at(x, y, z);
        for d in blocks::DIR_NORMALS {
            let (nx, nz) = (x + d[0], z + d[2]);
            self.refresh_rail_at(nx, y, nz);
            // A rail whose higher neighbour was just removed has to flatten.
            self.refresh_rail_at(nx, y - 1, nz);
        }
    }

    fn refresh_rail_at(&mut self, x: i32, y: i32, z: i32) {
        let id = self.world.get_block(x, y, z);
        if !blocks::is_rail(id) || !self.world.is_loaded(x, z) {
            return;
        }
        let state = self.world.get_state(x, y, z);
        let mut conn = [false; 4];
        let mut slope: Option<u8> = None;
        for dir in 0..4usize {
            let n = blocks::DIR_NORMALS[dir];
            let (nx, nz) = (x + n[0], z + n[2]);
            // Any rail beside this one joins it; the neighbour is refreshed in
            // the same pass, so a line of freshly-laid NS pieces turns EW even
            // though each started with the default shape.
            if blocks::is_rail(self.world.get_block(nx, y, nz)) {
                conn[dir] = true;
            }
            // A rail one block up makes this one climb towards it, as long as
            // there is headroom over this cell for the ramp.
            let above = self.world.get_block(nx, y + 1, nz);
            if blocks::is_rail(above) && self.world.get_block(x, y + 1, z) == b::AIR {
                slope = Some(dir as u8);
                conn[dir] = true;
            }
        }
        let shape = match slope {
            Some(d) => blocks::rail_slope_shape(d),
            None => blocks::rail_shape_from_connections(conn),
        };
        let want = (state & !blocks::RAIL_SHAPE_MASK) | shape;
        if want != state && self.world.set_block_state(x, y, z, id, want) {
            self.dirty_save = true;
        }
    }

    /// A powered rail follows redstone the same way pistons and dispensers do.
    fn update_rails_around(&mut self, x: i32, y: i32, z: i32) {
        let mut candidates = vec![(x, y, z)];
        for d in NEIGHBOURS6 {
            candidates.push((x + d.0, y + d.1, z + d.2));
        }
        for (rx, ry, rz) in candidates {
            if self.world.get_block(rx, ry, rz) != b::POWERED_RAIL {
                continue;
            }
            let powered = self.piston_powered_at(rx, ry, rz);
            let state = self.world.get_state(rx, ry, rz);
            let want = if powered {
                state | blocks::RAIL_POWERED
            } else {
                state & !blocks::RAIL_POWERED
            };
            if want != state && self.world.set_block_state(rx, ry, rz, b::POWERED_RAIL, want) {
                self.dirty_save = true;
            }
        }
    }

    /// Follow redstone power into the pistons next to an update. Pistons are
    /// not part of the wire graph, so they are checked as consumers after the
    /// wire values settle.
    fn update_pistons_around(&mut self, x: i32, y: i32, z: i32) {
        let mut candidates = vec![(x, y, z)];
        for d in NEIGHBOURS6 {
            candidates.push((x + d.0, y + d.1, z + d.2));
        }
        for (px, py, pz) in candidates {
            let id = self.world.get_block(px, py, pz);
            if !matches!(id, b::PISTON | b::STICKY_PISTON) {
                continue;
            }
            let powered = self.piston_powered_at(px, py, pz);
            let state = self.world.get_state(px, py, pz);
            let was_powered = state & blocks::LEVER_ON != 0;
            if powered && !was_powered {
                self.set_piston_powered(px, py, pz, id, state, true);
            } else if !powered && was_powered {
                self.set_piston_powered(px, py, pz, id, state, false);
            }
        }
    }

    /// Dispensers are consumers like pistons: a rising power edge fires one
    /// item, and a held signal does not empty the barrel.
    fn update_dispensers_around(&mut self, x: i32, y: i32, z: i32) {
        let mut candidates = vec![(x, y, z)];
        for d in NEIGHBOURS6 {
            candidates.push((x + d.0, y + d.1, z + d.2));
        }
        for (dx, dy, dz) in candidates {
            if self.world.get_block(dx, dy, dz) != b::DISPENSER {
                continue;
            }
            let powered = self.piston_powered_at(dx, dy, dz);
            let state = self.world.get_state(dx, dy, dz);
            let was = state & blocks::LEVER_ON != 0;
            let want = if powered {
                state | blocks::LEVER_ON
            } else {
                state & !blocks::LEVER_ON
            };
            if powered && !was {
                if self.world.set_block_state(dx, dy, dz, b::DISPENSER, want) {
                    self.dirty_save = true;
                    self.dispense(dx, dy, dz, state);
                }
            } else if !powered && was && self.world.set_block_state(dx, dy, dz, b::DISPENSER, want) {
                self.dirty_save = true;
            }
        }
    }

    fn dispense(&mut self, x: i32, y: i32, z: i32, state: u8) {
        if !self.dispensers.contains_key(&(x, y, z)) {
            self.dispensers
                .insert((x, y, z), Box::new([Stack::EMPTY; DISPENSER_SLOTS]));
        }
        let taken = {
            let slots = self.dispensers.get_mut(&(x, y, z)).unwrap();
            let Some(index) = slots.iter().position(|s| !s.is_empty()) else {
                return;
            };
            let mut stack = slots[index];
            stack.count -= 1;
            if stack.count == 0 {
                slots[index] = Stack::EMPTY;
            } else {
                slots[index] = stack;
            }
            stack
        };
        let dir = (state & blocks::STATE_DIR_MASK) as usize;
        let n = blocks::DIR_NORMALS[dir];
        let front = v3(
            x as f32 + 0.5 + n[0] as f32 * 0.7,
            y as f32 + 0.5,
            z as f32 + 0.5 + n[2] as f32 * 0.7,
        );
        if taken.item == items::ARROW {
            self.arrows.push(Arrow {
                pos: front,
                vel: v3(n[0] as f32 * 22.0, 0.5, n[2] as f32 * 22.0),
                life: 5.0,
                damage: 4.0,
            });
        } else {
            self.drops.push(ItemDrop {
                pos: front,
                vel: v3(n[0] as f32 * 4.0, 2.0, n[2] as f32 * 4.0),
                stack: taken,
                life: 120.0,
            });
        }
        self.dirty_save = true;
    }

    fn piston_powered_at(&self, x: i32, y: i32, z: i32) -> bool {
        for d in NEIGHBOURS6 {
            let (nx, ny, nz) = (x + d.0, y + d.1, z + d.2);
            let id = self.world.get_block(nx, ny, nz);
            let state = self.world.get_state(nx, ny, nz);
            let on = match id {
                b::LEVER
                | b::STONE_BUTTON
                | b::WOOD_BUTTON
                | b::STONE_PRESSURE_PLATE
                | b::WOOD_PRESSURE_PLATE => state & blocks::LEVER_ON != 0,
                b::REDSTONE_TORCH => true,
                b::REDSTONE_WIRE | b::REPEATER => blocks::wire_power(state) > 0,
                _ => false,
            };
            if on {
                return true;
            }
        }
        false
    }

    fn can_move_piston_block(&self, id: u16) -> bool {
        id != b::AIR
            && !blocks::is_liquid(id)
            && blocks::def(id).hardness >= 0.0
            && !matches!(
                id,
                b::OBSIDIAN
                    | b::BEDROCK
                    | b::CHEST
                    | b::FURNACE
                    | b::FURNACE_LIT
                    | b::PISTON
                    | b::STICKY_PISTON
            )
    }

    fn set_piston_powered(
        &mut self,
        x: i32,
        y: i32,
        z: i32,
        id: u16,
        state: u8,
        powered: bool,
    ) {
        if powered {
            if !self.piston_extend(x, y, z, id, state) {
                return;
            }
        } else if !self.piston_retract(x, y, z, id, state) {
            return;
        }
        let mut new_state = state & !blocks::LEVER_ON;
        if powered {
            new_state |= blocks::LEVER_ON | blocks::GATE_OPEN;
        }
        if self.world.set_block_state(x, y, z, id, new_state) {
            self.dirty_save = true;
        }
    }

    fn piston_extend(&mut self, x: i32, y: i32, z: i32, _id: u16, state: u8) -> bool {
        let dir = (state & blocks::STATE_DIR_MASK) as usize;
        let n = blocks::DIR_NORMALS[dir];
        let mut blocks: Vec<(i32, i32, i32, u16, u8)> = Vec::new();
        let mut air: Option<(i32, i32, i32)> = None;
        for step in 1..=12 {
            let p = (x + n[0] * step, y, z + n[2] * step);
            if !self.world.is_loaded(p.0, p.2) {
                return false;
            }
            let bid = self.world.get_block(p.0, p.1, p.2);
            if bid == b::AIR {
                air = Some(p);
                break;
            }
            if !self.can_move_piston_block(bid) {
                return false;
            }
            blocks.push((p.0, p.1, p.2, bid, self.world.get_state(p.0, p.1, p.2)));
        }
        let Some(air) = air else { return false };
        // Move the farthest block into the empty cell first, then work back
        // towards the piston so no source cell is overwritten prematurely.
        for (bx, by, bz, bid, bstate) in blocks.into_iter().rev() {
            let tx = bx + n[0];
            let tz = bz + n[2];
            if !self.world.set_block_state(tx, by, tz, bid, bstate) {
                return false;
            }
            self.world.set_block(bx, by, bz, b::AIR);
        }
        let _ = air;
        self.dirty_save = true;
        true
    }

    fn piston_retract(&mut self, x: i32, y: i32, z: i32, id: u16, state: u8) -> bool {
        if id == b::STICKY_PISTON {
            let dir = (state & blocks::STATE_DIR_MASK) as usize;
            let n = blocks::DIR_NORMALS[dir];
            let p = (x + n[0] * 2, y, z + n[2] * 2);
            let target = (x + n[0], y, z + n[2]);
            let bid = self.world.get_block(p.0, p.1, p.2);
            if self.can_move_piston_block(bid)
                && self.world.get_block(target.0, target.1, target.2) == b::AIR
            {
                let bstate = self.world.get_state(p.0, p.1, p.2);
                self.world.set_block_state(target.0, target.1, target.2, bid, bstate);
                self.world.set_block(p.0, p.1, p.2, b::AIR);
                self.dirty_save = true;
            }
        }
        true
    }

    /// Release a drawn bow. Charge 0..1 scales both arrow speed and damage; a
    /// tap still looses a weak arrow. Creative does not spend arrows.
    fn fire_bow(&mut self, charge: f32) -> bool {
        if self.player.mode != GameMode::Creative {
            let Some(slot) = self
                .inventory
                .slots
                .iter_mut()
                .find(|s| s.item == items::ARROW && s.count > 0)
            else {
                self.message("No arrows");
                self.stats.use_fail += 1;
                return false;
            };
            slot.count -= 1;
            if slot.count == 0 {
                *slot = Stack::EMPTY;
            }
        }
        let charge = charge.clamp(0.15, 1.0);
        let dir = self.player.look_dir();
        self.arrows.push(Arrow {
            pos: self.player.eye().add(dir.mul(0.6)),
            vel: dir.mul(10.0 + 30.0 * charge),
            life: 5.0,
            damage: 1.0 + 5.0 * charge,
        });
        self.message("Arrow shot");
        self.dirty_save = true;
        true
    }

    fn tick_arrows(&mut self, dt: f32) {
        if self.arrows.is_empty() {
            return;
        }
        let mut i = 0;
        while i < self.arrows.len() {
            let (pos, life, damage) = {
                let a = &mut self.arrows[i];
                a.vel.y -= 12.0 * dt;
                a.pos = a.pos.add(a.vel.mul(dt));
                a.life -= dt;
                (a.pos, a.life, a.damage)
            };
            let mut remove = life <= 0.0;
            if blocks::def(self.world.get_block(floor_i(pos.x), floor_i(pos.y), floor_i(pos.z))).solid {
                remove = true;
            }
            if !remove {
                for e in self.entities.iter_mut().filter(|e| e.alive) {
                    if e.body.pos.sub(pos).len() < 0.6 {
                        e.damage(damage);
                        remove = true;
                        break;
                    }
                }
            }
            if remove {
                self.arrows.swap_remove(i);
            } else {
                i += 1;
            }
        }
    }

    /// Ejected items fall, settle on the ground and are collected by walking
    /// over them. Dispensers used to delete anything that was not an arrow.
    fn tick_drops(&mut self, dt: f32) {
        if self.drops.is_empty() {
            return;
        }
        for d in self.drops.iter_mut() {
            d.life -= dt;
            d.vel.y -= 18.0 * dt;
            let step = d.vel.mul(dt);
            let nx = d.pos.x + step.x;
            let nz = d.pos.z + step.z;
            if !blocks::def(self.world.get_block(floor_i(nx), floor_i(d.pos.y + 0.1), floor_i(nz))).solid {
                d.pos.x = nx;
                d.pos.z = nz;
            } else {
                d.vel.x = 0.0;
                d.vel.z = 0.0;
            }
            let ny = d.pos.y + step.y;
            if blocks::def(self.world.get_block(floor_i(d.pos.x), floor_i(ny), floor_i(d.pos.z))).solid {
                d.vel.x *= 0.6;
                d.vel.z *= 0.6;
                d.vel.y = 0.0;
            } else {
                d.pos.y = ny;
            }
        }
        let chest = self.player.body.pos.add(v3(0.0, 0.8, 0.0));
        let mut i = 0;
        while i < self.drops.len() {
            let near = self.drops[i].pos.sub(chest).len() < 1.6;
            if near {
                let left = self.inventory.add(self.drops[i].stack);
                if left == 0 {
                    self.drops.swap_remove(i);
                    continue;
                }
                self.drops[i].stack.count = left;
            }
            if self.drops[i].life <= 0.0 {
                self.drops.swap_remove(i);
                continue;
            }
            i += 1;
        }
    }

    fn tick_portal(&mut self, dt: f32) {
        self.portal_cooldown = (self.portal_cooldown - dt).max(0.0);
        if self.portal_cooldown > 0.0 {
            return;
        }
        let p = self.player.body.pos;
        let mut in_end_portal = false;
        let mut in_nether_portal = false;
        for (x, y, z) in [
            (floor_i(p.x), floor_i(p.y + 0.5), floor_i(p.z)),
            (floor_i(p.x), floor_i(p.y + 1.6), floor_i(p.z)),
        ] {
            match self.world.get_block(x, y, z) {
                b::END_PORTAL => in_end_portal = true,
                b::PORTAL => in_nether_portal = true,
                _ => {}
            }
        }
        if !in_end_portal && !in_nether_portal {
            return;
        }
        if self.in_end {
            // Only the exit portal works here; a Nether portal built in the
            // End would otherwise be a second way home with no return point.
            if !in_end_portal {
                return;
            }
            self.portal_cooldown = 2.0;
            self.leave_end();
        } else if in_end_portal {
            if self.in_nether {
                return;
            }
            self.portal_cooldown = 2.0;
            self.enter_end();
        } else {
            self.portal_cooldown = 2.0;
            if self.in_nether {
                self.leave_nether();
            } else {
                self.enter_nether();
            }
        }
        self.player.body.vel = v3(0.0, 0.0, 0.0);
        self.dirty_save = true;
    }

    /// Park the overworld, generate the Nether around the scaled arrival point
    /// (one Nether block per eight overworld blocks, as in Beta 1.8), and stand
    /// the player in front of a fresh portal.
    fn enter_nether(&mut self) {
        if self.in_end {
            return;
        }
        self.return_pos = self.player.body.pos;
        self.park_world();
        let nether = std::mem::replace(&mut self.nether, World::new(self.seed));
        self.overworld = std::mem::replace(&mut self.world, nether);
        self.in_nether = true;
        // Mobs, arrows and drops belong to the world they were made in. They
        // are not saved, so the cleanest switch is to let them go rather than
        // leave an overworld sheep standing in the Nether.
        self.entities.clear();
        self.arrows.clear();
        self.drops.clear();
        self.xp_orbs.clear();
        let tx = floor_i(self.return_pos.x / 8.0);
        let tz = floor_i(self.return_pos.z / 8.0);
        for dz in -1..=1 {
            for dx in -1..=1 {
                self.generate_chunk(ChunkPos((tx >> 4) + dx, (tz >> 4) + dz));
            }
        }
        let (x, y, z) = self.nether_landing(tx, tz);
        self.build_nether_portal(x, y, z);
        self.player.body.pos = v3(x as f32 + 0.5, y as f32, z as f32 + 1.6);
        self.message("Entered the Nether");
    }

    fn leave_nether(&mut self) {
        self.park_world();
        let over = std::mem::replace(&mut self.overworld, World::new(self.seed));
        self.nether = std::mem::replace(&mut self.world, over);
        self.in_nether = false;
        self.entities.clear();
        self.arrows.clear();
        self.drops.clear();
        self.xp_orbs.clear();
        // Step off the return portal, or its cooldown would send the player
        // straight back in and the exit would look like a door that does not
        // open.
        let mut p = self.return_pos;
        let (px, py, pz) = (floor_i(p.x), floor_i(p.y), floor_i(p.z));
        if self.world.get_block(px, py, pz) == b::PORTAL
            || self.world.get_block(px, py + 1, pz) == b::PORTAL
        {
            for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let (x, z) = (px + dx, pz + dz);
                if self.world.get_block(x, py, z) == b::AIR
                    && self.world.get_block(x, py + 1, z) == b::AIR
                {
                    p = v3(x as f32 + 0.5, p.y, z as f32 + 0.5);
                    break;
                }
            }
        }
        self.player.body.pos = p;
        self.message("Returned from the Nether");
    }

    /// Park the overworld, load the End around the landing site on the central
    /// island and build the exit portal there.
    fn enter_end(&mut self) {
        self.end_return_pos = self.player.body.pos;
        self.park_world();
        let end = std::mem::replace(&mut self.end, World::new(self.seed));
        self.overworld = std::mem::replace(&mut self.world, end);
        self.in_end = true;
        self.in_nether = false;
        self.entities.clear();
        self.arrows.clear();
        self.drops.clear();
        self.xp_orbs.clear();
        for cz in -1..=1 {
            for cx in -1..=1 {
                self.generate_chunk(ChunkPos(cx, cz));
            }
        }
        self.build_end_arrival();
        self.player.body.pos = v3(0.5, (END_TOP + 1) as f32, 0.5);
        // Face the open island, not the exit portal, so the first view is the
        // dimension and not a wall of starfield.
        self.player.yaw = 0.0;
        self.player.pitch = 0.0;
        self.message("Entered the End");
    }

    fn leave_end(&mut self) {
        self.park_world();
        let over = std::mem::replace(&mut self.overworld, World::new(self.seed));
        self.end = std::mem::replace(&mut self.world, over);
        self.in_end = false;
        self.in_nether = false;
        self.entities.clear();
        self.arrows.clear();
        self.drops.clear();
        self.xp_orbs.clear();
        // The stronghold portal is where the player came in, so they would
        // stand inside it on return. Step to the nearest free floor beside it
        // or the exit would bounce them straight back.
        let mut p = self.end_return_pos;
        let (px, py, pz) = (floor_i(p.x), floor_i(p.y), floor_i(p.z));
        'find: for r in 1..=3i32 {
            for dz in -r..=r {
                for dx in -r..=r {
                    if dx.abs().max(dz.abs()) != r {
                        continue;
                    }
                    let (x, z) = (px + dx, pz + dz);
                    if self.world.get_block(x, py, z) == b::AIR
                        && self.world.get_block(x, py + 1, z) == b::AIR
                        && blocks::def(self.world.get_block(x, py - 1, z)).solid
                    {
                        p = v3(x as f32 + 0.5, p.y, z as f32 + 0.5);
                        break 'find;
                    }
                }
            }
        }
        self.player.body.pos = p;
        self.message("Returned from the End");
    }

    /// Level the arrival platform on the central island, then open the exit
    /// portal three blocks in front of the landing spot. Farther away it stays
    /// out of the first view and still takes a few steps to reach.
    fn build_end_arrival(&mut self) {
        let (x, y, z) = (0, END_TOP + 1, 0);
        for dz in -2..=2 {
            for dx in -2..=2 {
                self.world.set_block(x + dx, y - 1, z + dz, b::OBSIDIAN);
                for dy in 0..3 {
                    self.world.set_block(x + dx, y + dy, z + dz, b::AIR);
                }
            }
        }
        self.world.set_block(x, y - 1, z + 3, b::OBSIDIAN);
        for dy in 0..=1 {
            self.world.set_block(x, y + dy, z + 3, b::END_PORTAL);
        }
        self.relight_at(x, y, z + 3);
    }

    /// Keep only the chunks around the player in the world being left. The
    /// parked world must not hold a whole second copy of the streaming window
    /// in the 64 MB budget; edited chunks go to the detached store instead.
    fn park_world(&mut self) {
        let center = ChunkPos::from_block(
            floor_i(self.player.body.pos.x),
            floor_i(self.player.body.pos.z),
        );
        let dim = self.dim();
        let doomed: Vec<ChunkPos> = self
            .world
            .chunks
            .keys()
            .copied()
            .filter(|p| (p.0 - center.0).abs() > 2 || (p.1 - center.1).abs() > 2)
            .collect();
        for p in doomed {
            if let Some(chunk) = self.world.unload(p) {
                if chunk.modified {
                    self.detach(dim, p, chunk.to_bytes());
                }
            }
        }
    }

    /// First safe floor near the scaled arrival point: a solid block with three
    /// air blocks above it, above the lava sea. The roof makes `surface_y`
    /// useless here, so each column is scanned by hand.
    fn nether_landing(&mut self, tx: i32, tz: i32) -> (i32, i32, i32) {
        for r in 0..8i32 {
            for dz in -r..=r {
                for dx in -r..=r {
                    if dx.abs().max(dz.abs()) != r {
                        continue;
                    }
                    let (x, z) = (tx + dx, tz + dz);
                    for y in (34..=110).rev() {
                        if !blocks::def(self.world.get_block(x, y, z)).solid {
                            continue;
                        }
                        if self.world.get_block(x, y + 1, z) == b::AIR
                            && self.world.get_block(x, y + 2, z) == b::AIR
                            && self.world.get_block(x, y + 3, z) == b::AIR
                        {
                            return (x, y + 1, z);
                        }
                    }
                }
            }
        }
        // No cavern floor close by: carve a small room out of the rock.
        let y = 48;
        for yy in y..=y + 4 {
            for dz in -3..=3 {
                for dx in -3..=3 {
                    self.world.set_block(tx + dx, yy, tz + dz, b::AIR);
                }
            }
        }
        for dz in -4..=4 {
            for dx in -4..=4 {
                self.world.set_block(tx + dx, y - 1, tz + dz, b::NETHERRACK);
            }
        }
        (tx, y, tz)
    }

    /// Obsidian frame with a 2x3 portal, a solid floor in front of it and room
    /// to stand, so the arrival is never inside rock or over lava.
    fn build_nether_portal(&mut self, x: i32, y: i32, z: i32) {
        for dy in -1..=3 {
            self.world.set_block(x - 1, y + dy, z, b::OBSIDIAN);
            self.world.set_block(x + 2, y + dy, z, b::OBSIDIAN);
        }
        for dx in -1..=2 {
            self.world.set_block(x + dx, y - 1, z, b::OBSIDIAN);
            self.world.set_block(x + dx, y + 3, z, b::OBSIDIAN);
        }
        for dy in 0..=2 {
            self.world.set_block(x, y + dy, z, b::PORTAL);
            self.world.set_block(x + 1, y + dy, z, b::PORTAL);
        }
        for dz in 1..=2 {
            for dx in -1..=2 {
                for dy in 0..=3 {
                    self.world.set_block(x + dx, y + dy, z + dz, b::AIR);
                }
                self.world.set_block(x + dx, y - 1, z + dz, b::NETHERRACK);
            }
        }
        self.relight_at(x, y, z + 1);
    }

    fn tick_pressure_plates(&mut self) {
        let p = self.player.body.pos;
        let x = floor_i(p.x);
        let y = floor_i(p.y + 2.0 / 16.0);
        let z = floor_i(p.z);
        let plate = self.world.get_block(x, y, z);
        let standing = matches!(plate, b::STONE_PRESSURE_PLATE | b::WOOD_PRESSURE_PLATE)
            && !self.player.flying;
        let current = if standing { Some((x, y, z)) } else { None };
        let mut changed: Vec<(i32, i32, i32)> = Vec::new();
        // Release every plate the player has left, including the one they were
        // on before stepping directly onto another.
        for key in self.plates_on.iter().copied().collect::<Vec<_>>() {
            if Some(key) == current {
                continue;
            }
            let id = self.world.get_block(key.0, key.1, key.2);
            if !matches!(id, b::STONE_PRESSURE_PLATE | b::WOOD_PRESSURE_PLATE) {
                continue;
            }
            let state = self.world.get_state(key.0, key.1, key.2);
            if state & blocks::LEVER_ON != 0
                && self.world.set_block_state(
                    key.0,
                    key.1,
                    key.2,
                    id,
                    state & !blocks::LEVER_ON,
                )
            {
                changed.push(key);
            }
        }
        self.plates_on.retain(|key| Some(*key) == current);
        if let Some(key) = current {
            let state = self.world.get_state(key.0, key.1, key.2);
            if state & blocks::LEVER_ON == 0
                && self.world.set_block_state(
                    key.0,
                    key.1,
                    key.2,
                    plate,
                    state | blocks::LEVER_ON,
                )
            {
                self.plates_on.insert(key);
                changed.push(key);
            } else {
                self.plates_on.insert(key);
            }
        }
        for key in changed {
            self.dirty_save = true;
            self.update_redstone_at(key.0, key.1, key.2);
        }
    }

    fn toggle_lever(&mut self, x: i32, y: i32, z: i32) -> bool {
        if self.world.get_block(x, y, z) != b::LEVER {
            return false;
        }
        let state = self.world.get_state(x, y, z) ^ blocks::LEVER_ON;
        if self.world.set_block_state(x, y, z, b::LEVER, state) {
            self.dirty_save = true;
            self.update_redstone_at(x, y, z);
            true
        } else {
            false
        }
    }

    /// Recompute the wire/repeater network touching one cell.
    ///
    /// A redstone network is small, so a fixed point over its cells is both
    /// cheaper and easier to reason about than scheduling power updates. Power
    /// starts at 15 at a lever or torch and loses one per wire; a repeater is a
    /// diode that only feeds the cell in front of it.
    fn update_redstone_at(&mut self, x: i32, y: i32, z: i32) {
        let is_net = |id: u16| matches!(id, b::REDSTONE_WIRE | b::REPEATER);
        let mut cells: Vec<(i32, i32, i32)> = Vec::new();
        let mut seen: HashSet<(i32, i32, i32)> = HashSet::new();
        let mut queue: VecDeque<(i32, i32, i32)> = VecDeque::new();
        let mut seed = |p: (i32, i32, i32),
                        cells: &mut Vec<(i32, i32, i32)>,
                        seen: &mut HashSet<(i32, i32, i32)>,
                        queue: &mut VecDeque<(i32, i32, i32)>| {
            if is_net(self.world.get_block(p.0, p.1, p.2)) && seen.insert(p) {
                cells.push(p);
                queue.push_back(p);
            }
        };
        seed((x, y, z), &mut cells, &mut seen, &mut queue);
        for d in NEIGHBOURS6 {
            seed((x + d.0, y + d.1, z + d.2), &mut cells, &mut seen, &mut queue);
        }
        while let Some(p) = queue.pop_front() {
            for d in NEIGHBOURS6 {
                let n = (p.0 + d.0, p.1 + d.1, p.2 + d.2);
                if !self.world.is_loaded(n.0, n.2) {
                    continue;
                }
                if is_net(self.world.get_block(n.0, n.1, n.2)) && seen.insert(n) {
                    cells.push(n);
                    queue.push_back(n);
                }
            }
        }
        if cells.is_empty() {
            self.update_pistons_around(x, y, z);
            self.update_dispensers_around(x, y, z);
            self.update_rails_around(x, y, z);
            return;
        }

        let mut power: HashMap<(i32, i32, i32), u8> =
            cells.iter().map(|p| (*p, 0)).collect();
        for _ in 0..16 {
            let snap = power.clone();
            let mut changed = false;
            for &p in &cells {
                let id = self.world.get_block(p.0, p.1, p.2);
                let state = self.world.get_state(p.0, p.1, p.2);
                let new = if id == b::REDSTONE_WIRE {
                    let mut best = 0u8;
                    for d in NEIGHBOURS6 {
                        let n = (p.0 + d.0, p.1 + d.1, p.2 + d.2);
                        let nid = self.world.get_block(n.0, n.1, n.2);
                        let ns = self.world.get_state(n.0, n.1, n.2);
                        let v = match nid {
                            b::LEVER
                            | b::STONE_BUTTON
                            | b::WOOD_BUTTON
                            | b::STONE_PRESSURE_PLATE
                            | b::WOOD_PRESSURE_PLATE => {
                                if ns & blocks::LEVER_ON != 0 {
                                    15
                                } else {
                                    0
                                }
                            }
                            b::REDSTONE_TORCH => 15,
                            b::DETECTOR_RAIL => {
                                if ns & blocks::RAIL_POWERED != 0 {
                                    15
                                } else {
                                    0
                                }
                            }
                            b::REDSTONE_WIRE => {
                                snap.get(&n).copied().unwrap_or(0).saturating_sub(1)
                            }
                            b::REPEATER => {
                                let nrm = blocks::DIR_NORMALS
                                    [(ns & blocks::STATE_DIR_MASK) as usize];
                                let front = (n.0 + nrm[0], n.1, n.2 + nrm[2]);
                                if front == p {
                                    snap.get(&n).copied().unwrap_or(0)
                                } else {
                                    0
                                }
                            }
                            _ => 0,
                        };
                        best = best.max(v);
                    }
                    best
                } else {
                    // Repeater: powered by the cell behind it.
                    let nrm = blocks::DIR_NORMALS[(state & blocks::STATE_DIR_MASK) as usize];
                    let back = (p.0 - nrm[0], p.1, p.2 - nrm[2]);
                    let mut on = false;
                    for d in NEIGHBOURS6 {
                        let n = (p.0 + d.0, p.1 + d.1, p.2 + d.2);
                        if n != back {
                            continue;
                        }
                        let nid = self.world.get_block(n.0, n.1, n.2);
                        let ns = self.world.get_state(n.0, n.1, n.2);
                        on = match nid {
                            b::LEVER
                            | b::STONE_BUTTON
                            | b::WOOD_BUTTON
                            | b::STONE_PRESSURE_PLATE
                            | b::WOOD_PRESSURE_PLATE => ns & blocks::LEVER_ON != 0,
                            b::REDSTONE_TORCH => true,
                            b::DETECTOR_RAIL => ns & blocks::RAIL_POWERED != 0,
                            b::REDSTONE_WIRE => snap.get(&n).copied().unwrap_or(0) > 0,
                            b::REPEATER => snap.get(&n).copied().unwrap_or(0) > 0,
                            _ => false,
                        };
                    }
                    if on {
                        15
                    } else {
                        0
                    }
                };
                if new != snap[&p] {
                    changed = true;
                }
                power.insert(p, new);
            }
            if !changed {
                break;
            }
        }

        self.update_pistons_around(x, y, z);
        self.update_dispensers_around(x, y, z);
        self.update_rails_around(x, y, z);
        for &p in &cells {
            let id = self.world.get_block(p.0, p.1, p.2);
            let state = self.world.get_state(p.0, p.1, p.2);
            let pw = power[&p];
            if id == b::REDSTONE_WIRE {
                let want = blocks::wire_state(pw);
                if want != state && self.world.set_block_state(p.0, p.1, p.2, id, want) {
                    self.dirty_save = true;
                }
            } else if id == b::REPEATER {
                let want = (state & !blocks::REPEATER_POWERED)
                    | if pw > 0 {
                        blocks::REPEATER_POWERED
                    } else {
                        0
                    };
                if want != state && self.world.set_block_state(p.0, p.1, p.2, id, want) {
                    self.dirty_save = true;
                }
            }
        }

        // Wire is the only thing that drives mechanisms beside it. Doors are
        // opened by power and closed again when it goes away.
        for &p in &cells {
            if self.world.get_block(p.0, p.1, p.2) != b::REDSTONE_WIRE {
                continue;
            }
            let powered = power[&p] > 0;
            for d in NEIGHBOURS6 {
                let n = (p.0 + d.0, p.1 + d.1, p.2 + d.2);
                match self.world.get_block(n.0, n.1, n.2) {
                    b::TNT if powered => self.ignite_tnt(n.0, n.1, n.2, 4.0),
                    b::DOOR_WOOD | b::DOOR_IRON => {
                        self.set_door_powered(n.0, n.1, n.2, powered)
                    }
                    _ => {}
                }
            }
        }
    }

    fn set_door_powered(&mut self, x: i32, y: i32, z: i32, open: bool) {
        let id = self.world.get_block(x, y, z);
        if !matches!(id, b::DOOR_WOOD | b::DOOR_IRON) {
            return;
        }
        let state = self.world.get_state(x, y, z);
        let base_y = if state & blocks::DOOR_UPPER != 0 {
            y - 1
        } else {
            y
        };
        let mut changed = false;
        for dy in 0..2 {
            let yy = base_y + dy;
            if self.world.get_block(x, yy, z) != id {
                continue;
            }
            let s = self.world.get_state(x, yy, z);
            let want = if open {
                s | blocks::DOOR_OPEN
            } else {
                s & !blocks::DOOR_OPEN
            };
            if want != s && self.world.set_block_state(x, yy, z, id, want) {
                changed = true;
            }
        }
        if changed {
            self.relight_at(x, base_y, z);
            self.relight_at(x, base_y + 1, z);
            self.dirty_save = true;
        }
    }

    fn ignite_tnt(&mut self, x: i32, y: i32, z: i32, fuse: f32) {
        if self.world.get_block(x, y, z) == b::TNT {
            self.tnt_fuses.entry((x, y, z)).or_insert(fuse);
        }
    }

    fn tick_tnt(&mut self, dt: f32) {
        if self.tnt_fuses.is_empty() {
            return;
        }
        let mut boom: Vec<(i32, i32, i32)> = Vec::new();
        for (pos, fuse) in self.tnt_fuses.iter_mut() {
            *fuse -= dt;
            if *fuse <= 0.0 {
                boom.push(*pos);
            }
        }
        for pos in boom {
            self.tnt_fuses.remove(&pos);
            if self.world.get_block(pos.0, pos.1, pos.2) == b::TNT {
                self.explode(pos.0, pos.1, pos.2, 4.0);
            }
        }
    }

    fn explode(&mut self, cx: i32, cy: i32, cz: i32, radius: f32) {
        let r = radius.ceil() as i32;
        let mut touched: Vec<ChunkPos> = Vec::new();
        let mut chained: Vec<(i32, i32, i32)> = Vec::new();
        for dy in -r..=r {
            for dz in -r..=r {
                for dx in -r..=r {
                    if (dx * dx + dy * dy + dz * dz) as f32 > radius * radius {
                        continue;
                    }
                    let (x, y, z) = (cx + dx, cy + dy, cz + dz);
                    if y < 0 || y >= CHUNK_H as i32 || !self.world.is_loaded(x, z) {
                        continue;
                    }
                    let id = self.world.get_block(x, y, z);
                    if id == b::AIR || id == b::BEDROCK {
                        continue;
                    }
                    // Another charge in range goes off a moment later.
                    if id == b::TNT && (dx != 0 || dy != 0 || dz != 0) {
                        chained.push((x, y, z));
                        continue;
                    }
                    if self.world.set_block(x, y, z, b::AIR) {
                        let pos = ChunkPos::from_block(x, z);
                        if !touched.contains(&pos) {
                            touched.push(pos);
                        }
                    }
                }
            }
        }
        for (x, y, z) in chained {
            self.ignite_tnt(x, y, z, 1.0);
        }
        for pos in touched {
            if let Some(c) = self.world.chunks.get_mut(&pos) {
                light::relight_chunk(c);
            }
            self.world.mark_dirty(pos.0, pos.1);
        }
        let centre = v3(cx as f32 + 0.5, cy as f32 + 0.5, cz as f32 + 0.5);
        for e in self.entities.iter_mut() {
            let d = e.body.pos.sub(centre).len();
            if d < radius {
                e.damage((radius - d) * 4.0);
            }
        }
        if !self.player.dead {
            let d = self.player.body.pos.sub(centre).len();
            if d < radius {
                self.player.damage((radius - d) * 2.0);
            }
        }
        self.stats.tnt_exploded += 1;
        self.dirty_save = true;
        self.message("Boom");
    }

    /// The screen an interaction asked for, if any. Draining it clears it so a
    /// screen cannot reopen every frame.
    pub fn take_open_ui(&mut self) -> Option<OpenUi> {
        self.open_ui.take()
    }

    pub fn sign_text(&self, x: i32, y: i32, z: i32) -> &str {
        self.signs
            .get(&(x, y, z))
            .map(String::as_str)
            .unwrap_or("")
    }

    pub fn set_sign_text(&mut self, x: i32, y: i32, z: i32, text: String) {
        if self.world.get_block(x, y, z) != b::SIGN {
            return;
        }
        let text: String = text
            .chars()
            .filter(|c| !c.is_control())
            .take(64)
            .collect();
        if text.is_empty() {
            self.signs.remove(&(x, y, z));
        } else {
            self.signs.insert((x, y, z), text);
        }
        self.dirty_save = true;
    }

    fn open_container(&mut self, c: ContainerRef) {
        match c.kind {
            ContainerKind::Chest => {
                self.chests
                    .entry((c.x, c.y, c.z))
                    .or_insert_with(|| Box::new([Stack::EMPTY; CHEST_SLOTS]));
            }
            ContainerKind::Furnace => {
                self.furnaces.entry((c.x, c.y, c.z)).or_default();
            }
            ContainerKind::Dispenser => {
                self.dispensers
                    .entry((c.x, c.y, c.z))
                    .or_insert_with(|| Box::new([Stack::EMPTY; DISPENSER_SLOTS]));
            }
        }
        self.open_ui = Some(OpenUi::Container(c));
    }

    pub fn container_name(&self, c: ContainerRef) -> &'static str {
        match c.kind {
            ContainerKind::Chest => "CHEST",
            ContainerKind::Furnace => "FURNACE",
            ContainerKind::Dispenser => "DISPENSER",
        }
    }

    /// Slots shown by a container screen: 27 for a chest, input/fuel/output for
    /// a furnace.
    pub fn container_slots(&self, c: ContainerRef) -> usize {
        match c.kind {
            ContainerKind::Chest => CHEST_SLOTS,
            ContainerKind::Furnace => 3,
            ContainerKind::Dispenser => DISPENSER_SLOTS,
        }
    }

    pub fn container_slot(&self, c: ContainerRef, index: usize) -> Stack {
        match c.kind {
            ContainerKind::Chest => self
                .chests
                .get(&(c.x, c.y, c.z))
                .and_then(|s| s.get(index).copied())
                .unwrap_or(Stack::EMPTY),
            ContainerKind::Furnace => {
                let Some(f) = self.furnaces.get(&(c.x, c.y, c.z)) else {
                    return Stack::EMPTY;
                };
                match index {
                    0 => f.input,
                    1 => f.fuel,
                    2 => f.output,
                    _ => Stack::EMPTY,
                }
            }
            ContainerKind::Dispenser => self
                .dispensers
                .get(&(c.x, c.y, c.z))
                .and_then(|s| s.get(index).copied())
                .unwrap_or(Stack::EMPTY),
        }
    }

    /// Move a whole container slot into the player's inventory. Returns whether
    /// anything moved.
    pub fn container_take(&mut self, c: ContainerRef, index: usize) -> bool {
        let mut stack = match c.kind {
            ContainerKind::Chest => self
                .chests
                .get_mut(&(c.x, c.y, c.z))
                .and_then(|s| s.get_mut(index))
                .map(|s| std::mem::replace(s, Stack::EMPTY))
                .unwrap_or(Stack::EMPTY),
            ContainerKind::Furnace => {
                let Some(f) = self.furnaces.get_mut(&(c.x, c.y, c.z)) else {
                    return false;
                };
                let slot = match index {
                    0 => &mut f.input,
                    1 => &mut f.fuel,
                    2 => &mut f.output,
                    _ => return false,
                };
                std::mem::replace(slot, Stack::EMPTY)
            }
            ContainerKind::Dispenser => self
                .dispensers
                .get_mut(&(c.x, c.y, c.z))
                .and_then(|s| s.get_mut(index))
                .map(|s| std::mem::replace(s, Stack::EMPTY))
                .unwrap_or(Stack::EMPTY),
        };
        if stack.is_empty() {
            return false;
        }
        let original = stack.count;
        let left = self.inventory.add(stack);
        if left != 0 {
            stack.count = left;
            // The inventory was full: put the rest back rather than deleting it.
            match c.kind {
                ContainerKind::Chest => {
                    if let Some(slots) = self.chests.get_mut(&(c.x, c.y, c.z)) {
                        slots[index] = stack;
                    }
                }
                ContainerKind::Furnace => {
                    if let Some(f) = self.furnaces.get_mut(&(c.x, c.y, c.z)) {
                        match index {
                            0 => f.input = stack,
                            1 => f.fuel = stack,
                            _ => f.output = stack,
                        }
                    }
                }
                ContainerKind::Dispenser => {
                    if let Some(slots) = self.dispensers.get_mut(&(c.x, c.y, c.z)) {
                        if let Some(slot) = slots.get_mut(index) {
                            *slot = stack;
                        }
                    }
                }
            }
        }
        self.dirty_save = true;
        left < original
    }

    /// Put the held hotbar stack into a container. A chest takes anything; a
    /// furnace routes smeltables to the input and fuel to the fuel slot.
    pub fn container_put_held(&mut self, c: ContainerRef) -> bool {
        let mut held = self.inventory.held();
        if held.is_empty() {
            return false;
        }
        let moved = match c.kind {
            ContainerKind::Chest => {
                let Some(slots) = self.chests.get_mut(&(c.x, c.y, c.z)) else {
                    return false;
                };
                let mut moved = false;
                for slot in slots.iter_mut() {
                    if slot.item == held.item && slot.room() > 0 {
                        let n = slot.room().min(held.count);
                        slot.count += n;
                        held.count -= n;
                        moved |= n > 0;
                    }
                    if held.count == 0 {
                        break;
                    }
                }
                if held.count > 0 {
                    for slot in slots.iter_mut() {
                        if slot.is_empty() {
                            *slot = held;
                            held = Stack::EMPTY;
                            moved = true;
                            break;
                        }
                    }
                }
                moved
            }
            ContainerKind::Furnace => {
                let target = if items::smelt(held.item).is_some() { 0 } else { 1 };
                if target == 1 && items::is_fuel(held.item) == 0 {
                    false
                } else if let Some(f) = self.furnaces.get_mut(&(c.x, c.y, c.z)) {
                    let slot = if target == 0 { &mut f.input } else { &mut f.fuel };
                    if slot.is_empty() {
                        *slot = held;
                        held = Stack::EMPTY;
                        true
                    } else if slot.item == held.item && slot.room() > 0 {
                        let n = slot.room().min(held.count);
                        slot.count += n;
                        held.count -= n;
                        n > 0
                    } else {
                        false
                    }
                } else {
                    false
                }
            }
            ContainerKind::Dispenser => {
                let Some(slots) = self.dispensers.get_mut(&(c.x, c.y, c.z)) else {
                    return false;
                };
                let mut moved = false;
                for slot in slots.iter_mut() {
                    if slot.item == held.item && slot.room() > 0 {
                        let n = slot.room().min(held.count);
                        slot.count += n;
                        held.count -= n;
                        moved |= n > 0;
                    }
                    if held.count == 0 {
                        break;
                    }
                }
                if held.count > 0 {
                    for slot in slots.iter_mut() {
                        if slot.is_empty() {
                            *slot = held;
                            held = Stack::EMPTY;
                            moved = true;
                            break;
                        }
                    }
                }
                moved
            }
        };
        if moved {
            self.inventory.slots[self.inventory.selected] = held;
            self.dirty_save = true;
        }
        moved
    }

    fn look_hit(&self) -> Option<RayHit> {
        sim::raycast(&self.world, self.player.eye(), self.player.look_dir(), 5.0)
    }

    /// Spill a broken container into the player's inventory. Losing a chest's
    /// contents to a misclick is the kind of bug a builder never forgives, so
    /// the stacks are handed back rather than dropped into the void.
    fn drop_container(&mut self, x: i32, y: i32, z: i32, block: u16) {
        let mut stacks: Vec<Stack> = Vec::new();
        match block {
            b::CHEST => {
                if let Some(slots) = self.chests.remove(&(x, y, z)) {
                    stacks.extend(slots.iter().copied());
                }
            }
            b::FURNACE | b::FURNACE_LIT => {
                if let Some(f) = self.furnaces.remove(&(x, y, z)) {
                    stacks.extend([f.input, f.fuel, f.output]);
                }
            }
            b::DISPENSER => {
                if let Some(slots) = self.dispensers.remove(&(x, y, z)) {
                    stacks.extend(slots.iter().copied());
                }
            }
            _ => {}
        }
        for s in stacks {
            if !s.is_empty() {
                self.inventory.add(s);
            }
        }
    }

    fn interact_block(&mut self, hit: RayHit) -> bool {
        let id = self.world.get_block(hit.x, hit.y, hit.z);
        match id {
            b::DOOR_WOOD | b::DOOR_IRON => self.toggle_door(hit.x, hit.y, hit.z),
            b::FENCE_GATE => self.toggle_gate(hit.x, hit.y, hit.z),
            b::TRAPDOOR => self.toggle_trapdoor(hit.x, hit.y, hit.z),
            b::STONE_BUTTON | b::WOOD_BUTTON => {
                let state = self.world.get_state(hit.x, hit.y, hit.z);
                let id = self.world.get_block(hit.x, hit.y, hit.z);
                if self
                    .world
                    .set_block_state(hit.x, hit.y, hit.z, id, state ^ blocks::LEVER_ON)
                {
                    self.dirty_save = true;
                    self.update_redstone_at(hit.x, hit.y, hit.z);
                }
                true
            }
            b::BED => self.use_bed(hit.x, hit.y, hit.z),
            b::SIGN => {
                self.open_ui = Some(OpenUi::Sign {
                    x: hit.x,
                    y: hit.y,
                    z: hit.z,
                });
                true
            }
            b::LEVER => self.toggle_lever(hit.x, hit.y, hit.z),
            b::CHEST => {
                self.open_container(ContainerRef {
                    kind: ContainerKind::Chest,
                    x: hit.x,
                    y: hit.y,
                    z: hit.z,
                });
                true
            }
            b::FURNACE | b::FURNACE_LIT => {
                self.open_container(ContainerRef {
                    kind: ContainerKind::Furnace,
                    x: hit.x,
                    y: hit.y,
                    z: hit.z,
                });
                true
            }
            b::DISPENSER => {
                self.open_container(ContainerRef {
                    kind: ContainerKind::Dispenser,
                    x: hit.x,
                    y: hit.y,
                    z: hit.z,
                });
                true
            }
            b::CRAFTING_TABLE => {
                self.open_ui = Some(OpenUi::Crafting);
                true
            }
            b::NOTE_BLOCK => {
                let state = self.world.get_state(hit.x, hit.y, hit.z);
                let next = (state + 1) & 0x1F;
                if self.world.set_block_state(hit.x, hit.y, hit.z, b::NOTE_BLOCK, next) {
                    self.message("Note block pitch changed");
                    self.dirty_save = true;
                }
                true
            }
            b::CAKE => {
                let bites = self.world.get_state(hit.x, hit.y, hit.z) & 0x7;
                if bites < 6 {
                    self.player.hunger = (self.player.hunger + 1.0).min(20.0);
                    let next = bites + 1;
                    if next >= 6 {
                        self.world.set_block(hit.x, hit.y, hit.z, b::AIR);
                        self.relight_at(hit.x, hit.y, hit.z);
                    } else {
                        self.world
                            .set_block_state(hit.x, hit.y, hit.z, b::CAKE, next);
                    }
                    self.message("Ate a slice of cake");
                    self.dirty_save = true;
                }
                true
            }
            b::JUKEBOX => {
                let held = self.inventory.held();
                if held.item == items::RECORD {
                    self.world.set_block_state(
                        hit.x,
                        hit.y,
                        hit.z,
                        b::JUKEBOX,
                        blocks::LEVER_ON,
                    );
                    self.message("Playing a record");
                    self.dirty_save = true;
                } else {
                    self.message("The jukebox has no record");
                }
                true
            }
            _ => false,
        }
    }

    fn toggle_gate(&mut self, x: i32, y: i32, z: i32) -> bool {
        let state = self.world.get_state(x, y, z);
        let changed = self.world.set_block_state(
            x,
            y,
            z,
            b::FENCE_GATE,
            state ^ blocks::GATE_OPEN,
        );
        if changed {
            self.dirty_save = true;
        }
        changed
    }

    fn toggle_trapdoor(&mut self, x: i32, y: i32, z: i32) -> bool {
        let state = self.world.get_state(x, y, z);
        let changed = self.world.set_block_state(
            x,
            y,
            z,
            b::TRAPDOOR,
            state ^ blocks::GATE_OPEN,
        );
        if changed {
            self.dirty_save = true;
        }
        changed
    }

    fn toggle_door(&mut self, x: i32, y: i32, z: i32) -> bool {
        let id = self.world.get_block(x, y, z);
        let state = self.world.get_state(x, y, z);
        let base_y = if state & blocks::DOOR_UPPER != 0 {
            y - 1
        } else {
            y
        };
        let mut changed = false;
        for dy in 0..2 {
            let (yy, other) = (base_y + dy, self.world.get_block(x, base_y + dy, z));
            if other != id {
                continue;
            }
            let s = self.world.get_state(x, yy, z) ^ blocks::DOOR_OPEN;
            changed |= self.world.set_block_state(x, yy, z, id, s);
        }
        if changed {
            self.relight_at(x, base_y, z);
            self.relight_at(x, base_y + 1, z);
            self.dirty_save = true;
        }
        changed
    }

    /// Combine a clicked slab's exposed top or bottom with a matching slab held
    /// in hand. Only the same material combines, as in Beta 1.8.
    fn try_double_slab(&mut self, block: u16, hit: Option<RayHit>) -> bool {
        let Some(h) = hit else { return false };
        if h.ny == 0 || self.world.get_block(h.x, h.y, h.z) != block {
            return false;
        }
        let state = self.world.get_state(h.x, h.y, h.z);
        if state & blocks::SLAB_DOUBLE != 0 {
            return false;
        }
        let full = crate::math::Aabb::new(
            v3(h.x as f32, h.y as f32, h.z as f32),
            v3(h.x as f32 + 1.0, h.y as f32 + 1.0, h.z as f32 + 1.0),
        );
        if full.intersects(self.player.body.aabb()) {
            self.last_place_fail = Some("player");
            return false;
        }
        if !self
            .world
            .set_block_state(h.x, h.y, h.z, block, state | blocks::SLAB_DOUBLE)
        {
            return false;
        }
        self.last_placed = Some((h.x, h.y, h.z, block));
        self.stats.blocks_placed += 1;
        self.relight_at(h.x, h.y, h.z);
        if self.player.mode != GameMode::Creative {
            self.consume_held();
        }
        self.dirty_save = true;
        true
    }

    /// Place a bed as a foot and a head cell. Beta 1.8 beds are two blocks
    /// long, so a failed head placement puts the foot back.
    fn place_bed(&mut self, block: u16, hit: Option<RayHit>) -> bool {
        let (x, y, z) = match hit {
            Some(h) => self.placement_cell(h),
            None => self.place_near_player(),
        };
        let state = self.placement_state(block, hit);
        let dir = (state & blocks::STATE_DIR_MASK) as usize;
        let n = blocks::DIR_NORMALS[dir];
        let (hx, hz) = (x + n[0], z + n[2]);
        if !self.world.is_loaded(hx, hz) {
            self.last_place_fail = Some("unloaded");
            return false;
        }
        if !self.place_block_state(x, y, z, block, state) {
            self.last_place_fail = Some("bed foot");
            return false;
        }
        if !self.place_block_state(hx, y, hz, block, state | blocks::STATE_WALL) {
            self.world.set_block(x, y, z, b::AIR);
            self.relight_at(x, y, z);
            self.last_place_fail = Some("bed head");
            self.stats.use_fail += 1;
            return false;
        }
        if self.player.mode != GameMode::Creative {
            self.consume_held();
        }
        true
    }

    fn use_bed(&mut self, x: i32, y: i32, z: i32) -> bool {
        let state = self.world.get_state(x, y, z);
        let dir = (state & blocks::STATE_DIR_MASK) as usize;
        let n = blocks::DIR_NORMALS[dir];
        let (fx, fz) = if state & blocks::STATE_WALL != 0 {
            (x - n[0], z - n[2])
        } else {
            (x, z)
        };
        self.spawn = v3(fx as f32 + 0.5, y as f32 + 1.0, fz as f32 + 0.5);
        self.message("Spawn point set");
        self.dirty_save = true;
        true
    }

    /// Place a door as a lower and an upper half, sharing facing and hinge.
    fn place_door(&mut self, block: u16, hit: Option<RayHit>) -> bool {
        let (x, y, z) = match hit {
            Some(h) => self.placement_cell(h),
            None => self.place_near_player(),
        };
        if y + 1 >= CHUNK_H as i32 {
            self.last_place_fail = Some("height");
            return false;
        }
        let lower = self.placement_state(block, hit);
        let upper = lower | blocks::DOOR_UPPER;
        if !self.place_block_state(x, y, z, block, lower) {
            self.stats.use_fail += 1;
            return false;
        }
        if !self.place_block_state(x, y + 1, z, block, upper) {
            // No headroom: put the world back the way it was.
            self.world.set_block(x, y, z, b::AIR);
            self.relight_at(x, y, z);
            self.last_place_fail = Some("door headroom");
            self.stats.use_fail += 1;
            return false;
        }
        if self.player.mode != GameMode::Creative {
            self.consume_held();
        }
        true
    }

    /// Queue one cell for a liquid flow update.
    pub fn schedule_fluid(&mut self, x: i32, y: i32, z: i32) {
        if y < 0 || y >= CHUNK_H as i32 || !self.world.is_loaded(x, z) {
            return;
        }
        if self.fluid_queued.insert((x, y, z)) {
            self.fluid_queue.push_back((x, y, z));
        }
    }

    /// Queue a cell and the six cells touching it, which is the neighbourhood a
    /// block edit can change the flow of.
    pub fn schedule_fluids_around(&mut self, x: i32, y: i32, z: i32) {
        self.schedule_fluid(x, y, z);
        for (dx, dy, dz) in [
            (1, 0, 0),
            (-1, 0, 0),
            (0, 1, 0),
            (0, -1, 0),
            (0, 0, 1),
            (0, 0, -1),
        ] {
            self.schedule_fluid(x + dx, y + dy, z + dz);
        }
    }

    pub fn fluid_queue_len(&self) -> usize {
        self.fluid_queue.len()
    }

    /// Apply light and mesh updates for one changed liquid cell.
    fn fluid_cell_changed(
        &mut self,
        x: i32,
        y: i32,
        z: i32,
        relight: bool,
        relit: &mut Vec<ChunkPos>,
    ) {
        let pos = ChunkPos::from_block(x, z);
        let band = 1u32 << (y as usize / SECTION_H);
        if relight && !relit.contains(&pos) {
            if let Some(c) = self.world.chunks.get_mut(&pos) {
                light::relight_chunk(c);
            }
            relit.push(pos);
        }
        self.world.mark_sections(pos.0, pos.1, band);
        let (lx, lz) = (x & 15, z & 15);
        for (dx, dz, edge) in [
            (1, 0, lx == 15),
            (-1, 0, lx == 0),
            (0, 1, lz == 15),
            (0, -1, lz == 0),
        ] {
            if edge {
                self.world.mark_sections(pos.0 + dx, pos.1 + dz, band);
            }
        }
    }

    /// Advance up to [`FLUID_BUDGET`] scheduled liquid cells.
    pub fn tick_fluids(&mut self) {
        if self.fluid_queue.is_empty() {
            return;
        }
        let mut relit: Vec<ChunkPos> = Vec::new();
        for _ in 0..FLUID_BUDGET {
            let Some((x, y, z)) = self.fluid_queue.pop_front() else {
                break;
            };
            self.fluid_queued.remove(&(x, y, z));
            if !self.world.is_loaded(x, z) {
                continue;
            }
            self.fluid_changes.clear();
            if !fluids::update(&mut self.world, x, y, z, &mut self.fluid_changes) {
                continue;
            }
            self.stats.fluid_updates += 1;
            self.dirty_save = true;
            for i in 0..self.fluid_changes.len() {
                let c = self.fluid_changes[i];
                self.fluid_cell_changed(c.x, c.y, c.z, c.relight, &mut relit);
                self.schedule_fluid(c.x, c.y, c.z);
                for (dx, dy, dz) in [
                    (1, 0, 0),
                    (-1, 0, 0),
                    (0, 1, 0),
                    (0, -1, 0),
                    (0, 0, 1),
                    (0, 0, -1),
                ] {
                    self.schedule_fluid(c.x + dx, c.y + dy, c.z + dz);
                }
            }
        }
    }

    /// Advance block entities while a chest or furnace screen is open. The
    /// player and mobs stay paused with the UI, but a furnace has to keep
    /// burning and a lit fuse has to keep running or the screen freezes them.
    pub fn tick_background(&mut self, dt: f32) {
        self.tick_furnaces(dt);
        self.tick_tnt(dt);
        self.tick_fluids();
    }

    /// Returns whether the block was actually placed, so the caller only
    /// consumes the held stack on success. A refused placement used to eat the
    /// block, which made the hotbar count lie.
    /// State byte for a block about to be placed: the way it faces, which half
    /// of the cell it takes, or the axis a log lies along.
    ///
    /// The direction codes match `blocks::DIR_NORMALS`: 0 = +X, 1 = +Z,
    /// 2 = -X, 3 = -Z.
    fn placement_state(&self, block: u16, hit: Option<RayHit>) -> u8 {
        let def = blocks::def(block);
        let face = hit.map(|h| (h.nx, h.ny, h.nz)).unwrap_or((0, 0, 0));
        // Clicking a ceiling puts a slab in the top half and flips stairs.
        let ceiling = face.1 < 0;
        let yaw_dir = {
            let q = (self.player.yaw / std::f32::consts::FRAC_PI_2).round() as i32;
            q.rem_euclid(4) as u8
        };
        // A repeater is a diode, so its direction comes from the player rather
        // than from the face that was clicked.
        if block == b::REPEATER {
            return blocks::make_state(yaw_dir, false, false);
        }
        // A dispenser faces the player who placed it, so its muzzle is the
        // face you can see while building.
        if block == b::DISPENSER {
            return blocks::make_state((yaw_dir + 2) & 3, false, false);
        }
        let face_dir = match face {
            (1, 0, 0) => Some(0u8),
            (0, 0, 1) => Some(1),
            (-1, 0, 0) => Some(2),
            (0, 0, -1) => Some(3),
            _ => None,
        };
        match def.shape {
            Shape::Stairs => blocks::make_state(yaw_dir, ceiling, false),
            Shape::Gate => blocks::make_state(yaw_dir, false, false),
            Shape::Bed => blocks::make_state(yaw_dir, false, false),
            Shape::Button => match face_dir {
                Some(d) => blocks::make_state((d + 2) & 3, false, true),
                None => blocks::make_state(yaw_dir, false, false),
            },
            Shape::Piston => blocks::make_state(yaw_dir, false, false),
            Shape::Painting => match face_dir {
                Some(d) => blocks::make_state((d + 2) & 3, false, true),
                None => blocks::make_state(yaw_dir, false, true),
            },
            Shape::Sign => match face_dir {
                Some(d) => blocks::make_state((d + 2) & 3, false, true),
                None => blocks::make_state((yaw_dir + 2) & 3, false, false),
            },
            Shape::Trapdoor => blocks::make_state(yaw_dir, ceiling, false),
            Shape::SlabLower | Shape::SlabUpper => blocks::make_state(0, ceiling, false),
            // A torch or ladder goes into the cell in front of the clicked
            // wall, so it hangs on that wall's side: the direction is the
            // reverse of the hit normal.
            Shape::Post => match face_dir {
                Some(d) => blocks::make_state((d + 2) & 3, false, true),
                None => 0,
            },
            Shape::WallPlate => match face_dir {
                Some(d) => blocks::make_state((d + 2) & 3, false, false),
                // Clicked a floor or ceiling: face the player instead.
                None => blocks::make_state((yaw_dir + 2) & 3, false, false),
            },
            Shape::Door => {
                // Which side of the doorway the player stands on becomes the
                // hinge. The flipped bit means open on a door, so the hinge
                // has its own bit and a freshly placed door is never open.
                let quarter = self.player.yaw / std::f32::consts::FRAC_PI_2;
                let hinge = quarter - quarter.round() > 0.0;
                blocks::make_state(yaw_dir, false, false)
                    | if hinge { blocks::DOOR_HINGE } else { 0 }
            }
            _ if matches!(block, b::LOG_OAK | b::LOG_SPRUCE | b::LOG_BIRCH) => {
                // A log lies along the axis of the face that was clicked, so
                // putting one on a wall makes a beam instead of a pillar.
                if face.0 != 0 {
                    1
                } else if face.2 != 0 {
                    2
                } else {
                    0
                }
            }
            _ => 0,
        }
    }

    /// Where a block goes when the crosshair is on `hit`.
    ///
    /// Normally that is the cell in front of the face that was hit. That cell can
    /// be unusable — the ray can begin inside a block, which comes back with a
    /// zero normal, or the face can be crowded — and the button then placed
    /// nothing at all. In that case fall back to the nearest free neighbour of
    /// the hit block, so pressing place always puts a block down.
    fn placement_cell(&self, hit: sim::RayHit) -> (i32, i32, i32) {
        let eye = self.player.eye();
        let ec = (floor_i(eye.x), floor_i(eye.y), floor_i(eye.z));
        let (x, y, z) = (hit.x, hit.y, hit.z);
        let face = (x + hit.nx, y + hit.ny, z + hit.nz);
        // The normal case: the cell in front of the face is free, place there.
        // A ray that starts inside a solid reports no normal at all, and then
        // "in front of the face" is the cell the camera is in, which is not a
        // place to put a block: fall through to the neighbours for that case.
        let has_normal = hit.nx != 0 || hit.ny != 0 || hit.nz != 0;
        if has_normal && blocks::is_replaceable(self.world.get_block(face.0, face.1, face.2)) {
            return face;
        }
        let mut best = face;
        let mut best_d = i32::MAX;
        for (cx, cy, cz) in [
            (x + hit.nx, y + hit.ny, z + hit.nz),
            (x, y, z),
            (x, y + 1, z),
            (x - 1, y, z),
            (x + 1, y, z),
            (x, y, z - 1),
            (x, y, z + 1),
        ] {
            if !blocks::is_replaceable(self.world.get_block(cx, cy, cz)) {
                continue;
            }
            // Never hand back a cell the player's body occupies: the caller
            // would refuse it and the press would be swallowed.
            let inside = (cx as f32) < self.player.body.pos.x + self.player.body.width
                && (cx as f32 + 1.0) > self.player.body.pos.x - self.player.body.width
                && (cz as f32) < self.player.body.pos.z + self.player.body.width
                && (cz as f32 + 1.0) > self.player.body.pos.z - self.player.body.width
                && (cy as f32) < self.player.body.pos.y + self.player.body.height
                && (cy as f32 + 1.0) > self.player.body.pos.y;
            if inside {
                continue;
            }
            let d = (cx - ec.0).abs() + (cy - ec.1).abs() + (cz - ec.2).abs();
            if d < best_d {
                best_d = d;
                best = (cx, cy, cz);
            }
        }
        if best_d != i32::MAX {
            return best;
        }
        self.place_near_player()
    }

    /// Nearest free cell beside the player that has something to stand on. This
    /// is what placing at your own feet means, and it is the first thing a
    /// player tries: it must not depend on the ray hitting anything.
    fn place_near_player(&self) -> (i32, i32, i32) {        // Nothing around the hit is free either. Placing beside yourself is the
        // one case that must always work (aim straight down on your own feet):
        // walk out from the player's cell and take the nearest free one.
        let feet = (floor_i(self.player.body.pos.x), floor_i(self.player.body.pos.y), floor_i(self.player.body.pos.z));
        let mut best_any = (feet.0, feet.1, feet.2);
        let mut best_any_d = i32::MAX;
        for dy in 0..2 {
            for dx in -2i32..=2 {
                for dz in -2i32..=2 {
                    let (cx, cy, cz) = (feet.0 + dx, feet.1 + dy, feet.2 + dz);
                    if !blocks::is_replaceable(self.world.get_block(cx, cy, cz)) {
                        continue;
                    }
                    let inside = (cx as f32) < self.player.body.pos.x + self.player.body.width
                        && (cx as f32 + 1.0) > self.player.body.pos.x - self.player.body.width
                        && (cz as f32) < self.player.body.pos.z + self.player.body.width
                        && (cz as f32 + 1.0) > self.player.body.pos.z - self.player.body.width
                        && (cy as f32) < self.player.body.pos.y + self.player.body.height
                        && (cy as f32 + 1.0) > self.player.body.pos.y;
                    if inside {
                        continue;
                    }
                    // Must have something to stand on.
                    if !blocks::def(self.world.get_block(cx, cy - 1, cz)).solid {
                        continue;
                    }
                    let d = dx.abs() + dz.abs() + dy;
                    if d < best_any_d {
                        best_any_d = d;
                        best_any = (cx, cy, cz);
                    }
                }
            }
        }
        best_any
    }

    pub fn place_block(&mut self, x: i32, y: i32, z: i32, block: u16) -> bool {
        self.place_block_state(x, y, z, block, 0)
    }

    /// Place a block with a state byte (facing, slab half, log axis).
    pub fn place_block_state(
        &mut self,
        x: i32,
        y: i32,
        z: i32,
        block: u16,
        state: u8,
    ) -> bool {
        self.last_place_fail = None;
        if !self.world.is_loaded(x, z) {
            self.last_place_fail = Some("unloaded");
            return false;
        }
        if y < 1 || y >= CHUNK_H as i32 {
            self.last_place_fail = Some("height");
            return false;
        }
        let target = self.world.get_block(x, y, z);
        if !blocks::is_replaceable(target) {
            self.last_place_fail = Some("occupied");
            return false;
        }
        if self.paintings.iter().any(|p| p.covers(x, y, z)) {
            self.last_place_fail = Some("painting");
            return false;
        }
        // Do not place inside the player.
        let aabb = self.player.body.aabb();
        let block_aabb = crate::math::Aabb::new(
            v3(x as f32, y as f32, z as f32),
            v3(x as f32 + 1.0, y as f32 + 1.0, z as f32 + 1.0),
        );
        if blocks::def(block).solid && block_aabb.intersects(aabb) {
            self.last_place_fail = Some("player");
            return false;
        }
        if self.world.set_block_state(x, y, z, block, state) {
            self.last_placed = Some((x, y, z, block));
            self.stats.blocks_placed += 1;
            self.relight_at(x, y, z);
            self.schedule_fluids_around(x, y, z);
            self.refresh_rails_around(x, y, z);
            if self.redstone_near(x, y, z) {
                self.update_redstone_at(x, y, z);
            }
            self.dirty_save = true;
            true
        } else {
            self.last_place_fail = Some("same");
            false
        }
    }

    /// Creative palette: put a full stack of `item` in the selected hotbar slot.
    /// Test harness hook: put one stack in a dispenser barrel without opening
    /// the container UI, so a scripted run can prove the redstone trigger.
    pub fn fill_dispenser(&mut self, x: i32, y: i32, z: i32, item: u16, count: u8) {
        let slots = self
            .dispensers
            .entry((x, y, z))
            .or_insert_with(|| Box::new([Stack::EMPTY; DISPENSER_SLOTS]));
        slots[0] = Stack::new(item, count);
        self.dirty_save = true;
    }

    pub fn creative_give(&mut self, item: u16, count: u8) {
        if item == b::AIR {
            return;
        }
        self.inventory.slots[self.inventory.selected] = Stack::new(item, count);
        self.dirty_save = true;
    }

    /// Use the held item: place a block, eat food, or interact.
    /// Use whatever is held at the crosshair, for the touch PLACE button.
        pub fn use_held(&mut self) -> bool {
        self.use_held_edge(true)
    }

    fn use_held_edge(&mut self, pressed: bool) -> bool {
        self.stats.use_calls += 1;
        // A cart is a seat: using while seated steps off, and a cart held in
        // hand is placed on a rail instead of going through block placement.
        let held = self.inventory.held();
        if self.riding.is_some() {
            if pressed {
                self.dismount_cart();
            }
            return true;
        }
        if self.riding_boat.is_some() {
            if pressed {
                self.dismount_boat();
            }
            return true;
        }
        if held.item == items::MINECART {
            return self.use_minecart();
        }
        if held.item == items::BOAT {
            return self.use_boat();
        }
        if !self.player.sneaking && self.mount_nearby_cart() {
            return true;
        }
        if !self.player.sneaking && self.mount_nearby_boat() {
            return true;
        }
        // A door, chest, furnace or crafting table answers a use press even
        // with an empty hand. Sneaking suppresses the interaction, so a block
        // can still be placed against a container's face.
        if !self.player.sneaking {
            if let Some(hit) = self.look_hit() {
                if self.interact_block(hit) {
                    return true;
                }
            }
        }
        if held.is_empty() {
            self.stats.use_fail += 1;
            return false;
        }
        // Buckets act on a whole liquid source rather than placing a block.
        if matches!(
            held.item,
            items::BUCKET | items::WATER_BUCKET | items::LAVA_BUCKET
        ) {
            return self.use_bucket(held.item);
        }
        // Armor equips straight from the hotbar, swapping what was worn back
        // into the selected slot.
        if let Some(ItemKind::Armor { slot, .. }) = items::item_def(held.item).map(|d| d.kind) {
            return self.equip_held_armor(held.item, slot as usize);
        }
        // Eating.
        if let Some((hunger, sat)) = items::is_food(held.item) {
            if self.player.hunger < 20.0 || held.item == items::GOLDEN_APPLE {
                self.consume_held();
                self.player.hunger = (self.player.hunger + hunger as f32).min(20.0);
                self.player.saturation = (self.player.saturation + sat).min(self.player.hunger);
                if held.item == items::GOLDEN_APPLE {
                    self.player.heal(4.0);
                }
                self.message("Ate something");
            }
            return false;
        }
        let block = match items::item_def(held.item).map(|d| d.kind) {
            Some(ItemKind::Block(id)) => id,
            _ => {
                if held.item < b::COUNT {
                    held.item
                } else {
                    return false;
                }
            }
        };
        let eye = self.player.eye();
        let dir = self.player.look_dir();
        let hit = sim::raycast(&self.world, eye, dir, 5.0);
        // A door needs two cells, so it has its own placement path.
        if matches!(block, b::DOOR_WOOD | b::DOOR_IRON) {
            return self.place_door(block, hit);
        }
        if block == b::BED {
            return self.place_bed(block, hit);
        }
        if blocks::is_painting(block) {
            return self.place_painting(block, hit);
        }
        // Clicking the top or bottom of an existing slab combines the two into
        // a full block instead of trying to place into an occupied cell.
        if blocks::is_slab_block(block) && self.try_double_slab(block, hit) {
            return true;
        }
        let (x, y, z) = match hit {
            Some(h) => self.placement_cell(h),
            None => self.place_near_player(),
        };
        let state = self.placement_state(block, hit);
        self.last_target = Some((x, y, z));
        let target = self.world.get_block(x, y, z);
        if blocks::is_replaceable(target) && self.place_block_state(x, y, z, block, state) {
            if self.player.mode != GameMode::Creative {
                self.consume_held();
            }
            true
        } else {
            self.stats.use_fail += 1;
            false
        }
    }

    /// Hang a painting on the clicked wall. The canvas grows to the largest
    /// Beta size that fits: 4x2, 3x2, 2x2, 2x1, 1x2 or 1x1 cells.
    fn place_painting(&mut self, item_block: u16, hit: Option<RayHit>) -> bool {
        let Some(h) = hit else {
            self.stats.use_fail += 1;
            return false;
        };
        if h.ny != 0 {
            self.last_place_fail = Some("painting needs a wall");
            self.stats.use_fail += 1;
            return false;
        }
        // The canvas hangs in the cell in front of the clicked face, on the
        // side that face belongs to: clicked +X means the wall is at +X of the
        // painting cell (state 0), the opposite of the ray's outward normal.
        let dir = if h.nx > 0 {
            2u8
        } else if h.nx < 0 {
            0
        } else if h.nz > 0 {
            3
        } else {
            1
        };
        let (cx, cy, cz) = self.placement_cell(h);
        let wall_n = blocks::DIR_NORMALS[dir as usize];
        let wall = blocks::def(self.world.get_block(cx + wall_n[0], cy, cz + wall_n[2]));
        if !wall.opaque || !wall.solid {
            self.last_place_fail = Some("painting needs a solid wall");
            self.stats.use_fail += 1;
            return false;
        }
        // Big first, then settle for what the wall can hold.
        const SIZES: [(u8, u8); 6] = [(4, 2), (3, 2), (2, 2), (2, 1), (1, 2), (1, 1)];
        for (w, hgt) in SIZES {
            for off in 0..w {
                for down in 0..hgt {
                    let (ax, az) = if dir % 2 == 0 {
                        (cx, cz - off as i32)
                    } else {
                        (cx - off as i32, cz)
                    };
                    let ay = cy - down as i32;
                    if self.painting_fits(ax, ay, az, dir, w, hgt) {
                        let variant = if w >= 3 || (w >= 2 && hgt >= 2) {
                            2
                        } else if w == 2 || hgt == 2 {
                            1
                        } else {
                            0
                        };
                        self.paintings.push(Painting {
                            x: ax,
                            y: ay,
                            z: az,
                            dir,
                            w,
                            h: hgt,
                            variant,
                        });
                        if self.player.mode != GameMode::Creative {
                            self.consume_held();
                        }
                        self.last_placed = Some((ax, ay, az, item_block));
                        self.stats.blocks_placed += 1;
                        self.dirty_save = true;
                        self.message("Painting hung");
                        return true;
                    }
                }
            }
        }
        self.last_place_fail = Some("not enough wall");
        self.stats.use_fail += 1;
        false
    }

    /// Every cell of the canvas must be free, every cell behind it must be
    /// solid wall, and no existing painting may overlap it.
    fn painting_fits(&self, ax: i32, ay: i32, az: i32, dir: u8, w: u8, h: u8) -> bool {
        let n = blocks::DIR_NORMALS[dir as usize];
        for i in 0..w as i32 {
            for j in 0..h as i32 {
                let (x, z) = if dir % 2 == 0 {
                    (ax, az + i)
                } else {
                    (ax + i, az)
                };
                let y = ay + j;
                if y < 1 || y >= CHUNK_H as i32 {
                    return false;
                }
                let cell = self.world.get_block(x, y, z);
                let def = blocks::def(cell);
                if cell != b::AIR && (def.solid || !def.replaceable) {
                    return false;
                }
                let behind = blocks::def(self.world.get_block(x + n[0], y, z + n[2]));
                if !behind.opaque || !behind.solid {
                    return false;
                }
                if self.paintings.iter().any(|p| p.covers(x, y, z)) {
                    return false;
                }
            }
        }
        true
    }

    /// First painting under the crosshair, for the dig action. Paintings have
    /// no collision, so the block ray passes through them and this check has to
    /// come first or the wall behind would break and the canvas would vanish
    /// with it.
    fn painting_hit(&self, eye: Vec3, dir: Vec3, max_dist: f32) -> Option<usize> {
        let mut best: Option<(f32, usize)> = None;
        for (i, p) in self.paintings.iter().enumerate() {
            let n = blocks::DIR_NORMALS[p.dir as usize];
            let nf = v3(n[0] as f32, n[1] as f32, n[2] as f32);
            let denom = dir.dot(nf);
            // Only the painted face is solid to the ray.
            if denom >= -1e-4 {
                continue;
            }
            let plane = match p.dir {
                0 => (p.x + 1) as f32,
                2 => p.x as f32,
                1 => (p.z + 1) as f32,
                _ => p.z as f32,
            };
            let t = (plane - eye.dot(nf)) / denom;
            if t < 0.0 || t > max_dist {
                continue;
            }
            let point = eye.add(dir.mul(t));
            let dy = point.y - p.y as f32;
            let inside = if p.dir % 2 == 0 {
                point.z >= p.z as f32 && point.z <= (p.z + p.w as i32) as f32
            } else {
                point.x >= p.x as f32 && point.x <= (p.x + p.w as i32) as f32
            };
            if inside && dy >= 0.0 && dy <= p.h as f32 {
                if best.map_or(true, |(bt, _)| t < bt) {
                    best = Some((t, i));
                }
            }
        }
        best.map(|(_, i)| i)
    }

    /// Take down every painting that hangs on the broken cell, and any whose
    /// canvas occupied it.
    fn remove_paintings_at(&mut self, x: i32, y: i32, z: i32) -> bool {
        let before = self.paintings.len();
        let n_all = blocks::DIR_NORMALS;
        self.paintings.retain(|p| {
            if p.covers(x, y, z) {
                return false;
            }
            let n = n_all[p.dir as usize];
            for i in 0..p.w as i32 {
                for j in 0..p.h as i32 {
                    let (cx, cz) = if p.dir % 2 == 0 {
                        (p.x, p.z + i)
                    } else {
                        (p.x + i, p.z)
                    };
                    if cx + n[0] == x && p.y + j == y && cz + n[2] == z {
                        return false;
                    }
                }
            }
            true
        });
        let removed = self.paintings.len() != before;
        if removed {
            self.dirty_save = true;
        }
        removed
    }

    fn equip_held_armor(&mut self, item: u16, slot: usize) -> bool {
        if slot >= self.player.armor.len() {
            return false;
        }
        let old = std::mem::replace(&mut self.player.armor[slot], item);
        let current = &mut self.inventory.slots[self.inventory.selected];
        if old == 0 {
            *current = Stack::EMPTY;
        } else {
            *current = Stack::new(old, 1);
        }
        self.message("Armor equipped");
        self.dirty_save = true;
        true
    }

    fn consume_held(&mut self) {
        let slot = &mut self.inventory.slots[self.inventory.selected];
        if slot.count > 0 {
            slot.count -= 1;
            if slot.count == 0 {
                *slot = Stack::EMPTY;
            }
        }
        self.dirty_save = true;
    }

    /// Fill an empty bucket from a liquid source, or pour a filled one out.
    fn use_bucket(&mut self, item: u16) -> bool {
        let eye = self.player.eye();
        let dir = self.player.look_dir();
        if item == items::BUCKET {
            let Some(hit) = sim::raycast_liquid(&self.world, eye, dir, 5.0) else {
                self.stats.use_fail += 1;
                return false;
            };
            let id = self.world.get_block(hit.x, hit.y, hit.z);
            let state = self.world.get_state(hit.x, hit.y, hit.z);
            if !fluids::is_source(id, state) {
                self.message("Only a still source can be picked up");
                self.stats.use_fail += 1;
                return false;
            }
            self.world.set_block(hit.x, hit.y, hit.z, b::AIR);
            self.relight_at(hit.x, hit.y, hit.z);
            self.schedule_fluids_around(hit.x, hit.y, hit.z);
            let filled = if id == b::WATER {
                items::WATER_BUCKET
            } else {
                items::LAVA_BUCKET
            };
            self.inventory.held_mut().item = filled;
            self.dirty_save = true;
            true
        } else {
            let Some(hit) = sim::raycast(&self.world, eye, dir, 5.0) else {
                self.stats.use_fail += 1;
                return false;
            };
            let (x, y, z) = self.placement_cell(hit);
            let target = self.world.get_block(x, y, z);
            if !blocks::is_replaceable(target) || blocks::is_liquid(target) {
                self.stats.use_fail += 1;
                return false;
            }
            let liquid = if item == items::WATER_BUCKET {
                b::WATER
            } else {
                b::LAVA
            };
            if !self.place_block_state(x, y, z, liquid, 0) {
                self.stats.use_fail += 1;
                return false;
            }
            // Creative keeps the filled bucket; survival trades it for an empty
            // one, like the real item.
            if self.player.mode != GameMode::Creative {
                self.inventory.held_mut().item = items::BUCKET;
            }
            self.schedule_fluids_around(x, y, z);
            true
        }
    }

    #[inline]
    fn rail_at(&self, x: i32, y: i32, z: i32) -> bool {
        blocks::is_rail(self.world.get_block(x, y, z))
    }

    /// The rail cell under a cart, if any. Carts sit 1/16 above the rail, so
    /// the cell to test is the one below their feet.
    fn rail_under(&self, pos: Vec3) -> Option<(i32, i32, i32, u16, u8)> {
        let x = pos.x.floor() as i32;
        let z = pos.z.floor() as i32;
        let foot = (pos.y - 0.05).floor() as i32;
        for dy in [0, -1, 1] {
            let id = self.world.get_block(x, foot + dy, z);
            if blocks::is_rail(id) {
                return Some((x, foot + dy, z, id, self.world.get_state(x, foot + dy, z)));
            }
        }
        None
    }

    /// Which way a cart leaves a rail cell when it entered travelling
    /// `incoming`, and how many blocks the next cell rises.
    fn rail_step(&self, shape: u8, incoming: u8) -> (u8, i32) {
        if let Some(d) = blocks::rail_slope_dir(shape) {
            if incoming == d {
                return (d, 1);
            }
            if incoming == (d + 2) & 3 {
                return ((d + 2) & 3, 0);
            }
            return (d, 1);
        }
        match shape & blocks::RAIL_SHAPE_MASK {
            blocks::RAIL_CURVE_SE => ((if incoming == 1 { 0 } else { 1 }), 0),
            blocks::RAIL_CURVE_SW => ((if incoming == 1 { 2 } else { 1 }), 0),
            blocks::RAIL_CURVE_NW => ((if incoming == 3 { 2 } else { 3 }), 0),
            blocks::RAIL_CURVE_NE => ((if incoming == 3 { 0 } else { 3 }), 0),
            _ => {
                let shape = shape & blocks::RAIL_SHAPE_MASK;
                for step in 0..4 {
                    let d = (incoming + step) & 3;
                    if blocks::rail_connects(shape, d) {
                        return (d, 0);
                    }
                }
                (incoming, 0)
            }
        }
    }

    fn cart_at(&self, x: i32, y: i32, z: i32) -> bool {
        self.minecarts.iter().any(|c| {
            (c.pos.x - (x as f32 + 0.5)).abs() < 0.55
                && (c.pos.z - (z as f32 + 0.5)).abs() < 0.55
                && (c.pos.y - (y as f32 + 0.0625)).abs() < 0.64
        })
    }

    fn look_cart(&self) -> Option<usize> {
        let eye = self.player.eye();
        let dir = self.player.look_dir();
        let mut best: Option<(f32, usize)> = None;
        for (i, c) in self.minecarts.iter().enumerate() {
            let to = v3(c.pos.x, c.pos.y + 0.3, c.pos.z).sub(eye);
            let d = to.len();
            if d > 3.0 || d < 0.01 || to.normalized().dot(dir) < 0.92 {
                continue;
            }
            if best.map_or(true, |(bd, _)| d < bd) {
                best = Some((d, i));
            }
        }
        best.map(|(_, i)| i)
    }

    fn mount_nearby_cart(&mut self) -> bool {
        if self.riding.is_some() {
            return false;
        }
        let Some(i) = self.look_cart() else {
            return false;
        };
        if i >= self.minecarts.len() {
            return false;
        }
        let p = self.minecarts[i].pos;
        self.riding = Some(i);
        self.player.body.pos = p;
        self.player.body.vel = Vec3::ZERO;
        self.player.body.on_ground = true;
        self.message("Riding a minecart");
        true
    }

    fn use_minecart(&mut self) -> bool {
        if let Some((x, y, z)) = self.rail_target() {
            if !self.cart_at(x, y, z) {
                let shape = self.world.get_state(x, y, z) & blocks::RAIL_SHAPE_MASK;
                self.minecarts.push(Minecart {
                    pos: v3(x as f32 + 0.5, y as f32 + 0.0625, z as f32 + 0.5),
                    axis: blocks::rail_axis(shape),
                    speed: 0.0,
                    detector: None,
                });
                if self.player.mode != GameMode::Creative {
                    self.consume_held();
                }
                self.message("Minecart placed");
                self.dirty_save = true;
                return true;
            }
        }
        if self.mount_nearby_cart() {
            return true;
        }
        self.message("Put a minecart on a rail");
        self.stats.use_fail += 1;
        false
    }

    /// A rail is a flat block the normal block raycast walks straight through,
    /// so look for one along the aim line and just below it.
    fn rail_target(&self) -> Option<(i32, i32, i32)> {
        let eye = self.player.eye();
        let dir = self.player.look_dir();
        for step in 1..=20 {
            let p = eye.add(dir.mul(step as f32 * 0.2));
            let bx = p.x.floor() as i32;
            let by = p.y.floor() as i32;
            let bz = p.z.floor() as i32;
            if self.rail_at(bx, by, bz) {
                return Some((bx, by, bz));
            }
            if self.rail_at(bx, by - 1, bz) {
                return Some((bx, by - 1, bz));
            }
        }
        None
    }

    fn dismount_cart(&mut self) {
        let Some(i) = self.riding.take() else {
            return;
        };
        if i >= self.minecarts.len() {
            return;
        }
        let p = self.minecarts[i].pos;
        let y = p.y.floor() as i32;
        let mut dest = p;
        for (dx, dz) in [(1.2f32, 0.0f32), (-1.2, 0.0), (0.0, 1.2), (0.0, -1.2)] {
            let x = p.x + dx;
            let z = p.z + dz;
            let bx = x.floor() as i32;
            let bz = z.floor() as i32;
            if !blocks::def(self.world.get_block(bx, y, bz)).solid
                && !blocks::def(self.world.get_block(bx, y + 1, bz)).solid
            {
                dest = v3(x, y as f32, z);
                break;
            }
        }
        self.player.body.pos = dest;
        self.player.body.vel = Vec3::ZERO;
        self.message("Stepped off");
    }

    /// One tick of a ridden cart. The cart follows the rail under it: straight
    /// pieces keep the axis, curves turn it and slopes raise or lower the cart
    /// by a block. A powered rail accelerates it; a detector rail reports it.
    /// Scatter experience as a few small orbs, like Beta's mob drop.
    fn spawn_xp_orbs(&mut self, pos: Vec3, total: u32) {
        let mut left = total;
        let mut n = 0;
        while left > 0 && n < 5 {
            let amount = if left > 3 { left / 3 } else { 1 }.min(left);
            left -= amount;
            n += 1;
            let a = self.rng.next_f32() * std::f32::consts::TAU;
            self.xp_orbs.push(XpOrb {
                pos,
                vel: v3(
                    crate::math::cos(a) * 1.4,
                    2.2 + self.rng.next_f32() * 1.0,
                    crate::math::sin(a) * 1.4,
                ),
                amount: amount.min(u16::MAX as u32) as u16,
                life: 300.0,
            });
        }
    }

    /// Fall, then home in on a player within a few blocks and add the orb's
    /// experience on contact.
    fn tick_xp_orbs(&mut self, dt: f32) {
        let target = self.player.body.pos.add(v3(0.0, 0.8, 0.0));
        let mut gained = 0u32;
        let mut level_up = false;
        let before = self.xp_level();
        self.xp_orbs.retain_mut(|o| {
            o.life -= dt;
            if o.life <= 0.0 {
                return false;
            }
            let to = target.sub(o.pos);
            let d = to.len();
            // Beta orbs fly to a player from several blocks away; 2.6 left a
            // kill's drops stranded whenever the mob died at arm's length.
            if d < 8.0 {
                if d < 0.75 {
                    gained += o.amount as u32;
                    return false;
                }
                let speed = 7.0 * dt;
                o.vel = Vec3::ZERO;
                o.pos = o.pos.add(to.mul(speed / d.max(0.001)));
                return true;
            }
            o.vel.y -= 18.0 * dt;
            let next = o.pos.add(o.vel.mul(dt));
            let bx = next.x.floor() as i32;
            let by = next.y.floor() as i32;
            let bz = next.z.floor() as i32;
            if blocks::def(self.world.get_block(bx, by, bz)).solid {
                // Rest on top of the first solid cell instead of sinking.
                o.pos = v3(next.x, by as f32 + 1.02, next.z);
                o.vel = v3(o.vel.x * 0.5, 0.0, o.vel.z * 0.5);
            } else {
                o.pos = next;
            }
            true
        });
        if gained > 0 {
            self.player.xp = self.player.xp.saturating_add(gained);
            level_up = self.xp_level() > before;
            self.dirty_save = true;
        }
        if level_up {
            self.message("Level up!");
        }
    }

    /// Beta-style levels: each level costs two more points than the last,
    /// starting at seven.
    pub fn xp_level(&self) -> u32 {
        self.xp_progress().0
    }

    /// (level, points into this level, points needed for the next one).
    pub fn xp_progress(&self) -> (u32, u32, u32) {
        let mut level = 0u32;
        let mut rem = self.player.xp;
        loop {
            let need = 7 + 2 * level;
            if rem < need || level > 60 {
                return (level, rem, need);
            }
            rem -= need;
            level += 1;
        }
    }

    fn tick_ride(&mut self, input: &Input) {
        let Some(i) = self.riding else {
            return;
        };
        if i >= self.minecarts.len() {
            self.riding = None;
            return;
        };
        if input.sneak {
            self.dismount_cart();
            return;
        }
        let dt = TICK;
        let pos = self.minecarts[i].pos;
        let Some((rx, ry, rz, rid, rstate)) = self.rail_under(pos) else {
            self.minecarts[i].speed = 0.0;
            self.player.body.pos = pos;
            self.player.body.vel = Vec3::ZERO;
            self.player.body.on_ground = true;
            return;
        };
        let shape = rstate & blocks::RAIL_SHAPE_MASK;
        // Detector rails switch on while the cart is over them and off after it
        // leaves, so a wire beside the track sees a pulse. This runs even when
        // the cart is standing still on the plate.
        let prev_detector = self.minecarts[i].detector;
        let now = if rid == b::DETECTOR_RAIL {
            Some((rx, ry, rz))
        } else {
            None
        };
        self.minecarts[i].detector = now;
        if let Some((dx, dy2, dz)) = now {
            if rstate & blocks::RAIL_POWERED == 0
                && self.world.set_block_state(
                    dx,
                    dy2,
                    dz,
                    b::DETECTOR_RAIL,
                    rstate | blocks::RAIL_POWERED,
                )
            {
                self.dirty_save = true;
                self.update_redstone_at(dx, dy2, dz);
            }
        }
        if let Some((dx, dy2, dz)) = prev_detector {
            if now != Some((dx, dy2, dz)) && self.world.get_block(dx, dy2, dz) == b::DETECTOR_RAIL {
                let s = self.world.get_state(dx, dy2, dz);
                if s & blocks::RAIL_POWERED != 0
                    && self.world.set_block_state(
                        dx,
                        dy2,
                        dz,
                        b::DETECTOR_RAIL,
                        s & !blocks::RAIL_POWERED,
                    )
                {
                    self.dirty_save = true;
                    self.update_redstone_at(dx, dy2, dz);
                }
            }
        }
        let axis_x = blocks::rail_axis(shape) == 0;
        let mut speed = self.minecarts[i].speed;
        let look = self.player.look_dir();
        let wish = if axis_x { look.x } else { look.z };
        if input.forward.abs() > 0.01 && wish.abs() > 0.1 {
            speed += input.forward * wish.signum() * 8.0 * dt;
        } else {
            speed *= 0.985;
        }
        if rid == b::POWERED_RAIL && rstate & blocks::RAIL_POWERED != 0 {
            // A powered rail gets a stopped cart rolling, and keeps a moving
            // one at speed.
            if speed.abs() < 0.4 {
                speed = if wish < 0.0 { -0.4 } else { 0.4 };
            }
            speed += speed.signum() * 6.0 * dt;
        }
        speed = speed.clamp(-8.0, 8.0);
        if speed.abs() < 0.03 {
            speed = 0.0;
        }
        let incoming = if axis_x {
            if speed >= 0.0 { 0 } else { 2 }
        } else if speed >= 0.0 {
            1
        } else {
            3
        };
        let (out, dy) = self.rail_step(shape, incoming);
        let n = blocks::DIR_NORMALS[out as usize];
        let nc = (rx + n[0], ry + dy, rz + n[2]);
        let ahead_ok = blocks::is_rail(self.world.get_block(nc.0, nc.1, nc.2))
            && !blocks::def(self.world.get_block(nc.0, nc.1 + 1, nc.2)).solid
            && !blocks::def(self.world.get_block(nc.0, nc.1 + 2, nc.2)).solid;
        if speed == 0.0 || !ahead_ok {
            self.minecarts[i].speed = 0.0;
            self.player.body.pos = self.minecarts[i].pos;
            self.player.body.vel = Vec3::ZERO;
            self.player.body.on_ground = true;
            return;
        }
        let step = speed.abs() * dt;
        let next_x = pos.x + n[0] as f32 * step;
        let next_z = pos.z + n[2] as f32 * step;
        let crossed = next_x.floor() as i32 == nc.0 && next_z.floor() as i32 == nc.2;
        let y = if crossed {
            nc.1 as f32 + 0.0625
        } else {
            ry as f32 + 0.0625
        };
        let forward = out == 0 || out == 1;
        self.minecarts[i].pos = v3(next_x, y, next_z);
        self.minecarts[i].speed = if forward { speed.abs() } else { -speed.abs() };
        self.minecarts[i].axis = if out == 0 || out == 2 { 0 } else { 1 };
        self.player.body.pos = v3(next_x, y, next_z);
        self.player.body.vel = Vec3::ZERO;
        self.player.body.on_ground = true;
    }

    fn boat_at(&self, x: i32, y: i32, z: i32) -> bool {
        self.boats.iter().any(|b| {
            (b.pos.x - (x as f32 + 0.5)).abs() < 0.7
                && (b.pos.z - (z as f32 + 0.5)).abs() < 0.7
                && (b.pos.y - (y as f32 + 0.9)).abs() < 0.8
        })
    }

    fn look_boat(&self) -> Option<usize> {
        let eye = self.player.eye();
        let dir = self.player.look_dir();
        let mut best: Option<(f32, usize)> = None;
        for (i, boat) in self.boats.iter().enumerate() {
            let to = v3(boat.pos.x, boat.pos.y + 0.2, boat.pos.z).sub(eye);
            let d = to.len();
            if d > 3.0 || d < 0.01 || to.normalized().dot(dir) < 0.92 {
                continue;
            }
            if best.map_or(true, |(bd, _)| d < bd) {
                best = Some((d, i));
            }
        }
        best.map(|(_, i)| i)
    }

    fn mount_nearby_boat(&mut self) -> bool {
        if self.riding_boat.is_some() || self.riding.is_some() {
            return false;
        }
        let Some(i) = self.look_boat() else {
            return false;
        };
        if i >= self.boats.len() {
            return false;
        }
        let p = self.boats[i].pos;
        self.riding_boat = Some(i);
        self.player.body.pos = p;
        self.player.body.vel = Vec3::ZERO;
        self.player.body.on_ground = true;
        self.message("Riding a boat");
        true
    }

    fn use_boat(&mut self) -> bool {
        // Looking at a boat is a mount, even while one is still in hand.  Trying
        // to place first made a slightly-off aim spawn duplicate boats instead
        // of boarding the one under the crosshair.
        if self.mount_nearby_boat() {
            return true;
        }
        let eye = self.player.eye();
        let dir = self.player.look_dir();
        if let Some(hit) = sim::raycast_liquid(&self.world, eye, dir, 5.0) {
            if self.world.get_block(hit.x, hit.y, hit.z) == b::WATER
                && !self.boat_at(hit.x, hit.y, hit.z)
            {
                self.boats.push(Boat {
                    pos: v3(hit.x as f32 + 0.5, hit.y as f32 + 0.9, hit.z as f32 + 0.5),
                    yaw: self.player.yaw,
                });
                if self.player.mode != GameMode::Creative {
                    self.consume_held();
                }
                self.message("Boat placed");
                self.dirty_save = true;
                return true;
            }
        }
        if self.mount_nearby_boat() {
            return true;
        }
        self.message("Put a boat on water");
        self.stats.use_fail += 1;
        false
    }

    fn dismount_boat(&mut self) {
        let Some(i) = self.riding_boat.take() else {
            return;
        };
        if i >= self.boats.len() {
            return;
        }
        let p = self.boats[i].pos;
        let y = p.y.floor() as i32;
        let mut dest = p;
        for (dx, dz) in [(1.2f32, 0.0f32), (-1.2, 0.0), (0.0, 1.2), (0.0, -1.2)] {
            let x = p.x + dx;
            let z = p.z + dz;
            let bx = x.floor() as i32;
            let bz = z.floor() as i32;
            let foot = self.world.get_block(bx, y, bz);
            let head = self.world.get_block(bx, y + 1, bz);
            if !blocks::def(foot).solid && !blocks::def(head).solid {
                dest = v3(x, y as f32, z);
                break;
            }
        }
        self.player.body.pos = dest;
        self.player.body.vel = Vec3::ZERO;
        self.message("Stepped off");
    }

    fn water_surface_at(&self, x: i32, y: i32, z: i32) -> Option<i32> {
        for dy in [0, -1, 1] {
            if self.world.get_block(x, y + dy, z) == b::WATER {
                return Some(y + dy);
            }
        }
        None
    }

    /// One tick of a ridden boat. It only moves while its own cell is water,
    /// and the surface it sits on is looked up every tick so a drained lake
    /// leaves the boat on the bed instead of walking on air.
    fn tick_boat(&mut self, input: &Input) {
        let Some(i) = self.riding_boat else {
            return;
        };
        if i >= self.boats.len() {
            self.riding_boat = None;
            return;
        }
        if input.sneak {
            self.dismount_boat();
            return;
        }
        let pos = self.boats[i].pos;
        let bx = pos.x.floor() as i32;
        let by = pos.y.floor() as i32;
        let bz = pos.z.floor() as i32;
        let yaw = self.player.yaw;
        if let Some(wy) = self.water_surface_at(bx, by, bz) {
            let step = 3.5 * TICK;
            let dx = (crate::math::cos(yaw) * input.forward
                - crate::math::sin(yaw) * input.strafe)
                * step;
            let dz = (crate::math::sin(yaw) * input.forward
                + crate::math::cos(yaw) * input.strafe)
                * step;
            let mut nx = pos.x;
            let mut nz = pos.z;
            let mut ny = wy as f32 + 0.9;
            if let Some(w) = self.water_surface_at(
                (pos.x + dx).floor() as i32,
                by,
                pos.z.floor() as i32,
            ) {
                nx = pos.x + dx;
                ny = w as f32 + 0.9;
            }
            if let Some(w) = self.water_surface_at(
                nx.floor() as i32,
                by,
                (pos.z + dz).floor() as i32,
            ) {
                nz = pos.z + dz;
                ny = w as f32 + 0.9;
            }
            self.boats[i].pos = v3(nx, ny, nz);
            self.boats[i].yaw = yaw;
            self.player.body.pos = v3(nx, ny, nz);
        } else {
            self.player.body.pos = pos;
        }
        self.player.body.vel = Vec3::ZERO;
        self.player.body.on_ground = true;
    }

    /// Left trigger / touch attack on a mob in front of the player. Returns
    /// whether the swing connected, so the caller can skip block breaking.
    pub fn attack_entity(&mut self) -> bool {
        let eye = self.player.eye();
        let dir = self.player.look_dir();
        let mut best: Option<(usize, f32)> = None;
        for (i, e) in self.entities.iter().enumerate() {
            let to = e.body.pos.add(v3(0.0, e.body.height * 0.5, 0.0)).sub(eye);
            let dist = to.len();
            if dist > 3.5 {
                continue;
            }
            let dot = to.normalized().dot(dir);
            if dot > 0.6 && best.map(|(_, d)| dist < d).unwrap_or(true) {
                best = Some((i, dist));
            }
        }
        if let Some((i, _)) = best {
            let held = self.inventory.held();
            let dmg = match items::item_def(held.item).map(|d| d.kind) {
                Some(ItemKind::Tool { attack, .. }) => attack as f32,
                _ => 1.0,
            };
            // Critical hit when falling, like Beta 1.8.
            let crit = !self.player.body.on_ground && self.player.body.vel.y < -1.0;
            let dmg = if crit { dmg * 1.5 } else { dmg };
            let mut killed = false;
            if let Some(e) = self.entities.get_mut(i) {
                e.damage(dmg);
                // Knockback.
                let push = e.body.pos.sub(self.player.body.pos).normalized();
                e.body.vel.x += push.x * 6.0;
                e.body.vel.z += push.z * 6.0;
                e.body.vel.y = 5.0;
                killed = !e.alive;
            }
            if killed {
                self.stats.mobs_killed += 1;
                let death_pos = self.entities[i].body.pos.add(v3(0.0, 0.4, 0.0));
                self.spawn_xp_orbs(death_pos, 3);
                self.message("Killed a mob");
                // Drops go straight to the inventory: there is no item entity
                // layer yet.
                let kind = self.entities[i].kind;
                if let Some(drop) = mob_drop(kind) {
                    self.inventory.add(Stack::new(drop.0, drop.1));
                }
            }
            true
        } else {
            false
        }
    }

    fn despawn_and_spawn(&mut self, dt: f32) {
        let player_pos = self.player.body.pos;
        // Despawn dead, distant or ancient entities.
        self.entities.retain(|e| {
            if !e.alive {
                return false;
            }
            let d = e.body.pos.sub(player_pos).len();
            if d > 64.0 {
                return false;
            }
            if e.is_hostile() && self.daylight > 0.9 && e.age > 30.0 && e.health < e.kind.health() {
                return false;
            }
            true
        });

        self.spawn_timer += dt;
        if self.spawn_timer < 1.5 {
            return;
        }
        self.spawn_timer = 0.0;

        let hostiles = self.entities.iter().filter(|e| e.is_hostile()).count();
        let passives = self.entities.len() - hostiles;
        let night = self.is_night();

        for _ in 0..4 {
            if night && hostiles < self.hostile_cap {
                self.try_spawn(true);
            } else if !night && passives < self.passive_cap {
                self.try_spawn(false);
            }
        }
    }

    fn try_spawn(&mut self, hostile: bool) {
        let angle = self.rng.next_f32() * 6.2831855;
        // Hostiles spawn further out: a zombie that appears 12 blocks away and
        // walks straight at you owns the first thing you see in a new world.
        let dist = if hostile {
            24.0 + self.rng.next_f32() * 16.0
        } else {
            12.0 + self.rng.next_f32() * 16.0
        };
        let x = floor_i(self.player.body.pos.x + crate::math::cos(angle) * dist);
        let z = floor_i(self.player.body.pos.z + crate::math::sin(angle) * dist);
        if !self.world.is_loaded(x, z) {
            return;
        }
        let y = match self.world.spawn_y(x, z) {
            Some(y) => y,
            None => return,
        };
        let sky = self.world.sky_light(x, y, z);
        let block_light = self.world.block_light(x, y, z);
        if hostile {
            // Hostiles need shade: either it is night, or the spot is covered or
            // lit only by torches, which is what Beta 1.8's spawn rules amount to.
            let dark_enough = block_light <= 7 && (sky < 8 || self.is_night());
            // The End is always dark; its ambient floor would fail the shade
            // test and leave the islands empty.
            if !dark_enough && !self.in_end {
                return;
            }
            // Every dimension has its own hostiles. The End has endermen only.
            let kinds: &[MobKind] = if self.in_end {
                &[MobKind::Enderman]
            } else if self.in_nether {
                &[MobKind::ZombiePigman, MobKind::ZombiePigman, MobKind::Ghast]
            } else {
                &[
                    MobKind::Zombie,
                    MobKind::Skeleton,
                    MobKind::Creeper,
                    MobKind::Spider,
                ]
            };
            let kind = kinds[self.rng.below(kinds.len() as u32) as usize];
            let mut e = Entity::new(kind, v3(x as f32 + 0.5, y as f32, z as f32 + 0.5), &mut self.rng);
            e.yaw = self.rng.next_f32() * 6.28;
            e.id = self.next_entity_id;
            self.next_entity_id += 1;
            self.entities.push(e);
        } else {
            // Nothing passive lives in the Nether or the End.
            if self.in_nether || self.in_end {
                return;
            }
            // Passive mobs only spawn on lit grass in daylight.
            if sky < 9 || self.is_night() {
                return;
            }
            let kinds = [MobKind::Pig, MobKind::Sheep, MobKind::Cow, MobKind::Chicken];
            let kind = kinds[self.rng.below(kinds.len() as u32) as usize];
            let id = self.next_entity_id;
            self.next_entity_id += 1;
            let mut e = Entity::new(
                kind,
                v3(x as f32 + 0.5, y as f32, z as f32 + 0.5),
                &mut self.rng,
            );
            e.id = id;
            self.entities.push(e);
        }
    }

    pub fn message(&mut self, text: &'static str) {
        if self.messages.len() < 4 {
            self.messages.push((text, 3.0));
        }
    }

    pub fn respawn(&mut self) {
        self.player.health = self.player.max_health;
        self.player.hunger = 20.0;
        self.player.saturation = 5.0;
        self.player.dead = false;
        self.player.body.vel = Vec3::ZERO;
        // Death in another dimension brings the player home: respawning at the
        // overworld spawn point while still in the End would drop them into the
        // void under the islands.
        if self.in_nether || self.in_end {
            self.park_world();
            if self.in_end {
                self.end = std::mem::replace(
                    &mut self.world,
                    std::mem::replace(&mut self.overworld, World::new(self.seed)),
                );
            } else {
                self.nether = std::mem::replace(
                    &mut self.world,
                    std::mem::replace(&mut self.overworld, World::new(self.seed)),
                );
            }
            self.in_nether = false;
            self.in_end = false;
        }
        let spawn = self.spawn;
        let x = floor_i(spawn.x);
        let z = floor_i(spawn.z);
        self.generate_chunk(ChunkPos::from_block(x, z));
        let y = self.world.spawn_y(x, z).unwrap_or(SEA_LEVEL + 6);
        self.player.body.pos = v3(x as f32 + 0.5, y as f32, z as f32 + 0.5);
        // Clear nearby hostile mobs so the player is not spawn-killed.
        self.entities.retain(|e| !e.is_hostile());
    }

    // ---- saving -----------------------------------------------------------

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"C3DS");
        out.push(9); // format: adds the End, its return point and its chunks
        out.extend_from_slice(&self.seed.to_le_bytes());
        out.extend_from_slice(&self.time_of_day.to_le_bytes());
        out.extend_from_slice(&self.stats.blocks_broken.to_le_bytes());
        out.extend_from_slice(&self.stats.blocks_placed.to_le_bytes());
        out.extend_from_slice(&self.stats.mobs_killed.to_le_bytes());
        // Player
        out.extend_from_slice(&self.player.body.pos.x.to_le_bytes());
        out.extend_from_slice(&self.player.body.pos.y.to_le_bytes());
        out.extend_from_slice(&self.player.body.pos.z.to_le_bytes());
        out.extend_from_slice(&self.player.yaw.to_le_bytes());
        out.extend_from_slice(&self.player.pitch.to_le_bytes());
        out.extend_from_slice(&self.player.health.to_le_bytes());
        out.extend_from_slice(&self.player.hunger.to_le_bytes());
        out.extend_from_slice(&self.player.saturation.to_le_bytes());
        out.extend_from_slice(&self.player.xp.to_le_bytes());
        out.push(if self.player.mode == GameMode::Creative { 1 } else { 0 });
        // Spawn point
        out.extend_from_slice(&self.spawn.x.to_le_bytes());
        out.extend_from_slice(&self.spawn.y.to_le_bytes());
        out.extend_from_slice(&self.spawn.z.to_le_bytes());
        // Inventory
        for s in &self.inventory.slots {
            out.extend_from_slice(&s.item.to_le_bytes());
            out.push(s.count);
            out.extend_from_slice(&s.damage.to_le_bytes());
        }
        out.push(self.inventory.selected as u8);
        // Modified chunks only; the rest regenerate from the seed. Edits to
        // chunks that were unloaded before this save are in `detached` and are
        // written the same way, so walking away from a build does not delete it.
        // The first list is always the overworld, even when the save is made
        // in the Nether, so it loads into the same world on every version.
        let overworld = if self.in_nether || self.in_end {
            &self.overworld
        } else {
            &self.world
        };
        let modified: Vec<(&ChunkPos, &Chunk)> =
            overworld.chunks.iter().filter(|(_, c)| c.modified).collect();
        out.extend_from_slice(&(modified.len() as u32).to_le_bytes());
        for (pos, chunk) in modified {
            let data = chunk.to_bytes();
            out.extend_from_slice(&pos.0.to_le_bytes());
            out.extend_from_slice(&pos.1.to_le_bytes());
            out.extend_from_slice(&(data.len() as u32).to_le_bytes());
            out.extend_from_slice(&data);
        }
        // Containers. Empty ones are not written, so a chest placed and never
        // opened costs nothing in the save.
        let chests: Vec<(&(i32, i32, i32), &Box<[Stack; CHEST_SLOTS]>)> = self
            .chests
            .iter()
            .filter(|(_, s)| s.iter().any(|x| !x.is_empty()))
            .collect();
        out.extend_from_slice(&(chests.len() as u32).to_le_bytes());
        for ((x, y, z), slots) in chests {
            out.extend_from_slice(&x.to_le_bytes());
            out.extend_from_slice(&y.to_le_bytes());
            out.extend_from_slice(&z.to_le_bytes());
            for s in slots.iter() {
                write_stack(&mut out, s);
            }
        }
        let furnaces: Vec<(&(i32, i32, i32), &Furnace)> = self
            .furnaces
            .iter()
            .filter(|(_, f)| !f.input.is_empty() || !f.fuel.is_empty() || !f.output.is_empty())
            .collect();
        out.extend_from_slice(&(furnaces.len() as u32).to_le_bytes());
        for ((x, y, z), f) in furnaces {
            out.extend_from_slice(&x.to_le_bytes());
            out.extend_from_slice(&y.to_le_bytes());
            out.extend_from_slice(&z.to_le_bytes());
            for s in [&f.input, &f.fuel, &f.output] {
                write_stack(&mut out, s);
            }
            out.extend_from_slice(&f.burn.to_le_bytes());
            out.extend_from_slice(&f.burn_max.to_le_bytes());
            out.extend_from_slice(&f.cook.to_le_bytes());
        }
        let dispensers: Vec<(&(i32, i32, i32), &Box<[Stack; DISPENSER_SLOTS]>)> = self
            .dispensers
            .iter()
            .filter(|(_, s)| s.iter().any(|x| !x.is_empty()))
            .collect();
        out.extend_from_slice(&(dispensers.len() as u32).to_le_bytes());
        for ((x, y, z), slots) in dispensers {
            out.extend_from_slice(&x.to_le_bytes());
            out.extend_from_slice(&y.to_le_bytes());
            out.extend_from_slice(&z.to_le_bytes());
            for s in slots.iter() {
                write_stack(&mut out, s);
            }
        }
        let signs: Vec<(&(i32, i32, i32), &String)> = self.signs.iter().collect();
        out.extend_from_slice(&(signs.len() as u32).to_le_bytes());
        for ((x, y, z), text) in signs {
            out.extend_from_slice(&x.to_le_bytes());
            out.extend_from_slice(&y.to_le_bytes());
            out.extend_from_slice(&z.to_le_bytes());
            let bytes = text.as_bytes();
            out.extend_from_slice(&(bytes.len().min(u16::MAX as usize) as u16).to_le_bytes());
            out.extend_from_slice(&bytes[..bytes.len().min(u16::MAX as usize)]);
        }
        for item in self.player.armor {
            out.extend_from_slice(&item.to_le_bytes());
        }
        // Paintings are entities, not blocks, so they need their own list.
        out.extend_from_slice(&(self.paintings.len() as u32).to_le_bytes());
        for p in &self.paintings {
            out.extend_from_slice(&p.x.to_le_bytes());
            out.extend_from_slice(&p.y.to_le_bytes());
            out.extend_from_slice(&p.z.to_le_bytes());
            out.extend_from_slice(&[p.dir, p.w, p.h, p.variant]);
        }
        // Nether state: which world the player is in, where they came from, the
        // Nether's edited chunks and every detached edit tagged by dimension.
        out.push(if self.in_nether { 1 } else { 0 });
        out.extend_from_slice(&self.return_pos.x.to_le_bytes());
        out.extend_from_slice(&self.return_pos.y.to_le_bytes());
        out.extend_from_slice(&self.return_pos.z.to_le_bytes());
        let nether = if self.in_nether {
            &self.world
        } else {
            &self.nether
        };
        let nether_modified: Vec<(&ChunkPos, &Chunk)> =
            nether.chunks.iter().filter(|(_, c)| c.modified).collect();
        out.extend_from_slice(&(nether_modified.len() as u32).to_le_bytes());
        for (pos, chunk) in nether_modified {
            let data = chunk.to_bytes();
            out.extend_from_slice(&pos.0.to_le_bytes());
            out.extend_from_slice(&pos.1.to_le_bytes());
            out.extend_from_slice(&(data.len() as u32).to_le_bytes());
            out.extend_from_slice(&data);
        }
        out.extend_from_slice(&(self.detached_order.len() as u32).to_le_bytes());
        for (dim, pos) in &self.detached_order {
            if let Some(data) = self.detached.get(&(*dim, *pos)) {
                out.push(*dim);
                out.extend_from_slice(&pos.0.to_le_bytes());
                out.extend_from_slice(&pos.1.to_le_bytes());
                out.extend_from_slice(&(data.len() as u32).to_le_bytes());
                out.extend_from_slice(data);
            }
        }
        // End state: the dimension flag, the stronghold return point and the
        // End's edited chunks. Version 8 files end before this block.
        out.push(if self.in_end { 1 } else { 0 });
        out.extend_from_slice(&self.end_return_pos.x.to_le_bytes());
        out.extend_from_slice(&self.end_return_pos.y.to_le_bytes());
        out.extend_from_slice(&self.end_return_pos.z.to_le_bytes());
        let end = if self.in_end { &self.world } else { &self.end };
        let end_modified: Vec<(&ChunkPos, &Chunk)> =
            end.chunks.iter().filter(|(_, c)| c.modified).collect();
        out.extend_from_slice(&(end_modified.len() as u32).to_le_bytes());
        for (pos, chunk) in end_modified {
            let data = chunk.to_bytes();
            out.extend_from_slice(&pos.0.to_le_bytes());
            out.extend_from_slice(&pos.1.to_le_bytes());
            out.extend_from_slice(&(data.len() as u32).to_le_bytes());
            out.extend_from_slice(&data);
        }
        out
    }

    pub fn from_bytes(data: &[u8]) -> Option<Game> {
        if data.len() < 5 || &data[0..4] != b"C3DS" {
            return None;
        }
        let version = data[4];
        let mut o = 5usize;
        let mut take = |n: usize| -> Option<&[u8]> {
            if o + n <= data.len() {
                let s = &data[o..o + n];
                o += n;
                Some(s)
            } else {
                None
            }
        };
        let f32_at = |b: &[u8]| f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        let seed = u64::from_le_bytes(take(8)?.try_into().ok()?);
        let mut game = Game::new(seed);
        game.world.chunks.clear();
        game.entities.clear();
        game.time_of_day = f32_at(take(4)?);
        game.stats.blocks_broken = u32::from_le_bytes(take(4)?.try_into().ok()?);
        game.stats.blocks_placed = u32::from_le_bytes(take(4)?.try_into().ok()?);
        game.stats.mobs_killed = u32::from_le_bytes(take(4)?.try_into().ok()?);
        let px = f32_at(take(4)?);
        let py = f32_at(take(4)?);
        let pz = f32_at(take(4)?);
        game.player.body.pos = v3(px, py, pz);
        game.player.yaw = f32_at(take(4)?);
        game.player.pitch = f32_at(take(4)?);
        game.player.health = f32_at(take(4)?);
        game.player.hunger = f32_at(take(4)?);
        game.player.saturation = f32_at(take(4)?);
        game.player.xp = u32::from_le_bytes(take(4)?.try_into().ok()?);
        let mode = take(1)?[0];
        game.player.mode = if mode == 1 {
            GameMode::Creative
        } else {
            GameMode::Survival
        };
        game.spawn.x = f32_at(take(4)?);
        game.spawn.y = f32_at(take(4)?);
        game.spawn.z = f32_at(take(4)?);
        for i in 0..INVENTORY_SLOTS {
            let item = u16::from_le_bytes(take(2)?.try_into().ok()?);
            let count = take(1)?[0];
            let damage = u16::from_le_bytes(take(2)?.try_into().ok()?);
            game.inventory.slots[i] = Stack {
                item,
                count,
                damage,
            };
        }
        game.inventory.selected =
            (take(1)?[0] as usize).min(crate::items::HOTBAR_SLOTS - 1);

        let n = u32::from_le_bytes(take(4)?.try_into().ok()?) as usize;
        for _ in 0..n {
            let cx = i32::from_le_bytes(take(4)?.try_into().ok()?);
            let cz = i32::from_le_bytes(take(4)?.try_into().ok()?);
            let len = u32::from_le_bytes(take(4)?.try_into().ok()?) as usize;
            let blob = take(len)?;
            if let Some(mut c) = Chunk::from_bytes(cx, cz, blob) {
                c.modified = true;
                game.world.insert_chunk(c);
            }
        }
        if version >= 3 {
            let n = u32::from_le_bytes(take(4)?.try_into().ok()?) as usize;
            for _ in 0..n {
                let x = i32::from_le_bytes(take(4)?.try_into().ok()?);
                let y = i32::from_le_bytes(take(4)?.try_into().ok()?);
                let z = i32::from_le_bytes(take(4)?.try_into().ok()?);
                let mut slots = Box::new([Stack::EMPTY; CHEST_SLOTS]);
                for slot in slots.iter_mut() {
                    let b = take(5)?;
                    *slot = Stack {
                        item: u16::from_le_bytes([b[0], b[1]]),
                        count: b[2],
                        damage: u16::from_le_bytes([b[3], b[4]]),
                    };
                }
                game.chests.insert((x, y, z), slots);
            }
            let n = u32::from_le_bytes(take(4)?.try_into().ok()?) as usize;
            for _ in 0..n {
                let x = i32::from_le_bytes(take(4)?.try_into().ok()?);
                let y = i32::from_le_bytes(take(4)?.try_into().ok()?);
                let z = i32::from_le_bytes(take(4)?.try_into().ok()?);
                let mut read_slot = || -> Option<Stack> {
                    let b = take(5)?;
                    Some(Stack {
                        item: u16::from_le_bytes([b[0], b[1]]),
                        count: b[2],
                        damage: u16::from_le_bytes([b[3], b[4]]),
                    })
                };
                let input = read_slot()?;
                let fuel = read_slot()?;
                let output = read_slot()?;
                let burn = f32_at(take(4)?);
                let burn_max = f32_at(take(4)?);
                let cook = f32_at(take(4)?);
                game.furnaces.insert(
                    (x, y, z),
                    Furnace {
                        input,
                        fuel,
                        output,
                        burn,
                        burn_max,
                        cook,
                    },
                );
            }
        }
        if version >= 6 {
            let n = u32::from_le_bytes(take(4)?.try_into().ok()?) as usize;
            for _ in 0..n {
                let x = i32::from_le_bytes(take(4)?.try_into().ok()?);
                let y = i32::from_le_bytes(take(4)?.try_into().ok()?);
                let z = i32::from_le_bytes(take(4)?.try_into().ok()?);
                let mut slots = Box::new([Stack::EMPTY; DISPENSER_SLOTS]);
                for slot in slots.iter_mut() {
                    let b = take(5)?;
                    *slot = Stack {
                        item: u16::from_le_bytes([b[0], b[1]]),
                        count: b[2],
                        damage: u16::from_le_bytes([b[3], b[4]]),
                    };
                }
                game.dispensers.insert((x, y, z), slots);
            }
        }
        if version >= 4 {
            let n = u32::from_le_bytes(take(4)?.try_into().ok()?) as usize;
            for _ in 0..n {
                let x = i32::from_le_bytes(take(4)?.try_into().ok()?);
                let y = i32::from_le_bytes(take(4)?.try_into().ok()?);
                let z = i32::from_le_bytes(take(4)?.try_into().ok()?);
                let len = u16::from_le_bytes(take(2)?.try_into().ok()?) as usize;
                let text = String::from_utf8_lossy(take(len)?).into_owned();
                game.signs.insert((x, y, z), text);
            }
        }
        if version >= 5 {
            for item in game.player.armor.iter_mut() {
                *item = u16::from_le_bytes(take(2)?.try_into().ok()?);
            }
        }
        if version >= 7 {
            let n = u32::from_le_bytes(take(4)?.try_into().ok()?) as usize;
            for _ in 0..n {
                let x = i32::from_le_bytes(take(4)?.try_into().ok()?);
                let y = i32::from_le_bytes(take(4)?.try_into().ok()?);
                let z = i32::from_le_bytes(take(4)?.try_into().ok()?);
                let b = take(4)?;
                if b[0] < 4 && b[1] > 0 && b[2] > 0 {
                    game.paintings.push(Painting {
                        x,
                        y,
                        z,
                        dir: b[0],
                        w: b[1],
                        h: b[2],
                        variant: b[3].min(2),
                    });
                }
            }
        }
        if version >= 8 {
            let in_nether = take(1)?[0] != 0;
            game.return_pos.x = f32_at(take(4)?);
            game.return_pos.y = f32_at(take(4)?);
            game.return_pos.z = f32_at(take(4)?);
            let n = u32::from_le_bytes(take(4)?.try_into().ok()?) as usize;
            for _ in 0..n {
                let cx = i32::from_le_bytes(take(4)?.try_into().ok()?);
                let cz = i32::from_le_bytes(take(4)?.try_into().ok()?);
                let len = u32::from_le_bytes(take(4)?.try_into().ok()?) as usize;
                let blob = take(len)?;
                if let Some(mut c) = Chunk::from_bytes(cx, cz, blob) {
                    c.modified = true;
                    game.nether.insert_chunk(c);
                }
            }
            let n = u32::from_le_bytes(take(4)?.try_into().ok()?) as usize;
            for _ in 0..n {
                let dim = take(1)?[0];
                let cx = i32::from_le_bytes(take(4)?.try_into().ok()?);
                let cz = i32::from_le_bytes(take(4)?.try_into().ok()?);
                let len = u32::from_le_bytes(take(4)?.try_into().ok()?) as usize;
                let blob = take(len)?;
                // A detached edit is a whole chunk body, so loading it straight
                // into its world keeps the old behaviour: the block is there on
                // the first look, not only after the chunk streams back in.
                if let Some(mut c) = Chunk::from_bytes(cx, cz, blob) {
                    c.modified = true;
                    if dim == 1 {
                        game.nether.insert_chunk(c);
                    } else if dim == 2 {
                        game.end.insert_chunk(c);
                    } else {
                        game.world.insert_chunk(c);
                    }
                }
            }
            game.in_nether = in_nether;
            if in_nether {
                // The file stores the overworld first; the player is in the
                // Nether, so make the Nether the active world again.
                let over = std::mem::replace(
                    &mut game.world,
                    std::mem::replace(&mut game.nether, World::new(game.seed)),
                );
                game.overworld = over;
            }
        }
        if version >= 9 {
            let in_end = take(1)?[0] != 0;
            game.end_return_pos.x = f32_at(take(4)?);
            game.end_return_pos.y = f32_at(take(4)?);
            game.end_return_pos.z = f32_at(take(4)?);
            let n = u32::from_le_bytes(take(4)?.try_into().ok()?) as usize;
            for _ in 0..n {
                let cx = i32::from_le_bytes(take(4)?.try_into().ok()?);
                let cz = i32::from_le_bytes(take(4)?.try_into().ok()?);
                let len = u32::from_le_bytes(take(4)?.try_into().ok()?) as usize;
                let blob = take(len)?;
                if let Some(mut c) = Chunk::from_bytes(cx, cz, blob) {
                    c.modified = true;
                    game.end.insert_chunk(c);
                }
            }
            game.in_end = in_end;
            if in_end {
                // The file stores the overworld first; the player is in the
                // End, so make it the active world again.
                let over = std::mem::replace(
                    &mut game.world,
                    std::mem::replace(&mut game.end, World::new(game.seed)),
                );
                game.overworld = over;
            }
        }
        // The save file holds block data only: both light channels have to be
        // rebuilt for every loaded chunk, or the world comes back pitch black.
        let nether_active = game.in_nether;
        let end_active = game.in_end;
        for (i, world) in [
            &mut game.world,
            &mut game.overworld,
            &mut game.nether,
            &mut game.end,
        ]
        .into_iter()
        .enumerate()
        {
            let ambient = if i == 2 || (i == 0 && nether_active) {
                NETHER_AMBIENT
            } else if i == 3 || (i == 0 && end_active) {
                END_AMBIENT
            } else {
                0
            };
            let loaded: Vec<ChunkPos> = world.chunks.keys().copied().collect();
            for pos in &loaded {
                if let Some(c) = world.chunks.get_mut(pos) {
                    if ambient > 0 {
                        light::relight_chunk_ambient(c, ambient);
                    } else {
                        light::relight_chunk(c);
                    }
                    c.dirty = true;
                    c.dirty_sections = u32::MAX;
                }
            }
        }
        game.update_daylight();
        game.settle_resume_view();
        Some(game)
    }
}

fn write_stack(out: &mut Vec<u8>, s: &Stack) {
    out.extend_from_slice(&s.item.to_le_bytes());
    out.push(s.count);
    out.extend_from_slice(&s.damage.to_le_bytes());
}

fn mob_drop(kind: MobKind) -> Option<(u16, u8)> {
    Some(match kind {
        MobKind::Pig => (items::PORKCHOP, 1),
        MobKind::Cow => (items::RAW_BEEF, 1),
        MobKind::Chicken => (items::RAW_CHICKEN, 1),
        MobKind::Sheep => (items::LEATHER, 1),
        MobKind::Zombie | MobKind::ZombiePigman => (items::ROTTEN_FLESH, 1),
        MobKind::Skeleton => (items::BONE, 1),
        MobKind::Spider => (items::STRING, 1),
        MobKind::Creeper => (items::GUNPOWDER, 1),
        MobKind::Enderman => (items::ENDER_PEARL, 1),
        MobKind::Squid => (items::SLIMEBALL, 1),
        MobKind::Wolf | MobKind::CaveSpider | MobKind::Silverfish | MobKind::Ghast => {
            return None
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_game_has_ground_and_player_on_it() {
        let g = Game::new(1);
        assert!(g.world.loaded_count() >= 9);
        let y = g.player.body.pos.y;
        assert!(y > 40.0 && y < CHUNK_H as f32, "player at y={y}");
        assert!(g.world.get_block(8, (y as i32) - 1, 8) != b::AIR);
    }

    #[test]
    fn a_portal_takes_the_player_into_generated_netherrack() {
        let mut g = Game::new(5);
        let y = g.world.spawn_y(8, 8).expect("spawn");
        for dy in 0..=2 {
            g.world.set_block(8, y + dy, 8, b::PORTAL);
        }
        g.world.set_block(8, y - 1, 8, b::OBSIDIAN);
        g.player.body.pos = v3(8.5, y as f32, 8.5);
        g.tick(&Input::default());
        assert!(g.in_nether, "the portal did not enter the Nether");
        let p = g.player.body.pos;
        assert_eq!(
            g.world.get_block(floor_i(p.x), CHUNK_H as i32 - 1, floor_i(p.z)),
            b::BEDROCK,
            "the Nether arrived without a roof"
        );
        let under = g.world.get_block(floor_i(p.x), floor_i(p.y) - 1, floor_i(p.z));
        assert!(
            matches!(under, b::NETHERRACK | b::SOUL_SAND | b::OBSIDIAN),
            "player arrived over block {under}"
        );
        let sky = g.world.sky_light(floor_i(p.x), floor_i(p.y), floor_i(p.z));
        assert!(sky >= NETHER_AMBIENT, "the Nether is pitch black: sky {sky}");
    }

    #[test]
    fn nether_edits_and_the_return_trip_survive_a_save() {
        let mut g = Game::new(11);
        let sp = g.spawn;
        let (x, z) = (floor_i(sp.x), floor_i(sp.z));
        let y = floor_i(sp.y);
        for dy in 0..=2 {
            g.world.set_block(x, y + dy, z, b::PORTAL);
        }
        g.world.set_block(x, y - 1, z, b::OBSIDIAN);
        g.player.body.pos = v3(x as f32 + 0.5, y as f32, z as f32 + 0.5);
        g.tick(&Input::default());
        assert!(g.in_nether);
        let p = g.player.body.pos;
        let (bx, by, bz) = (floor_i(p.x) + 3, floor_i(p.y), floor_i(p.z));
        g.world.set_block(bx, by, bz, b::GLOWSTONE);
        let mut h = Game::from_bytes(&g.to_bytes()).expect("save did not load");
        assert!(h.in_nether, "the save forgot the Nether");
        assert_eq!(
            h.world.get_block(bx, by, bz),
            b::GLOWSTONE,
            "Nether edit lost in the save"
        );
        // Stand in the return portal at the landing site and come back out.
        let q = h.player.body.pos;
        let mut portal = None;
        for dz in -3..=3 {
            for dx in -3..=3 {
                for dy in 0..=3 {
                    let (x, yy, z) = (floor_i(q.x) + dx, floor_i(q.y) + dy, floor_i(q.z) + dz);
                    if h.world.get_block(x, yy, z) == b::PORTAL {
                        portal = Some((x, yy, z));
                    }
                }
            }
        }
        let (px, py, pz) = portal.expect("no return portal in the Nether");
        h.portal_cooldown = 0.0;
        h.player.body.pos = v3(px as f32 + 0.5, py as f32, pz as f32 + 0.5);
        h.tick(&Input::default());
        assert!(!h.in_nether, "the return portal did not come back");
        let r = h.player.body.pos;
        assert!(
            (r.x - (x as f32 + 0.5)).abs() < 2.5 && (r.z - (z as f32 + 0.5)).abs() < 2.5,
            "returned to {} {}",
            r.x,
            r.z
        );
    }

    #[test]
    fn an_end_portal_takes_the_player_to_floating_end_stone() {
        let mut g = Game::new(7);
        let sp = g.spawn;
        let (x, z) = (floor_i(sp.x), floor_i(sp.z));
        let y = floor_i(sp.y);
        for dz in -1..=1 {
            for dx in -1..=1 {
                g.world.set_block(x + dx, y, z + dz, b::END_PORTAL);
            }
        }
        g.player.body.pos = v3(x as f32 + 0.5, y as f32, z as f32 + 0.5);
        g.tick(&Input::default());
        assert!(g.in_end, "the end portal did not enter the End");
        let p = g.player.body.pos;
        assert!(p.y > 60.0 && p.y < 80.0, "arrived at y={}", p.y);
        assert_eq!(
            g.world.get_block(0, END_TOP, 0),
            b::OBSIDIAN,
            "the arrival platform is missing"
        );
        let sky = g.world.sky_light(floor_i(p.x), floor_i(p.y), floor_i(p.z));
        assert!(sky >= END_AMBIENT, "the End is pitch black: sky {sky}");
        assert_eq!(g.world.get_block(0, 10, 0), b::AIR, "no void under the island");
        // The island is under the platform, not a ground plane at y=0.
        let mut stone = 0;
        for z in 2..14 {
            for x in 2..14 {
                if matches!(
                    g.world.get_block(x, END_TOP, z),
                    b::END_STONE | b::OBSIDIAN
                ) {
                    stone += 1;
                }
            }
        }
        assert!(stone > 100, "only {stone} end stone blocks around the landing");
    }

    #[test]
    fn end_edits_and_the_return_trip_survive_a_save() {
        let mut g = Game::new(13);
        let sp = g.spawn;
        let (x, z) = (floor_i(sp.x), floor_i(sp.z));
        let y = floor_i(sp.y);
        for dz in -1..=1 {
            for dx in -1..=1 {
                g.world.set_block(x + dx, y, z + dz, b::END_PORTAL);
            }
        }
        g.player.body.pos = v3(x as f32 + 0.5, y as f32, z as f32 + 0.5);
        g.tick(&Input::default());
        assert!(g.in_end);
        let p = g.player.body.pos;
        let (bx, by, bz) = (floor_i(p.x) + 3, floor_i(p.y) + 1, floor_i(p.z));
        g.world.set_block(bx, by, bz, b::OBSIDIAN);
        let mut h = Game::from_bytes(&g.to_bytes()).expect("save did not load");
        assert!(h.in_end, "the save forgot the End");
        assert_eq!(
            h.world.get_block(bx, by, bz),
            b::OBSIDIAN,
            "End edit lost in the save"
        );
        // Stand in the exit portal on the arrival platform and come back.
        let q = h.player.body.pos;
        let mut portal = None;
        for dz in -3..=3 {
            for dx in -3..=3 {
                for dy in 0..=3 {
                    let (x, yy, z) = (floor_i(q.x) + dx, floor_i(q.y) + dy, floor_i(q.z) + dz);
                    if h.world.get_block(x, yy, z) == b::END_PORTAL {
                        portal = Some((x, yy, z));
                    }
                }
            }
        }
        let (px, py, pz) = portal.expect("no exit portal in the End");
        h.portal_cooldown = 0.0;
        h.player.body.pos = v3(px as f32 + 0.5, py as f32, pz as f32 + 0.5);
        h.tick(&Input::default());
        assert!(!h.in_end, "the exit portal did not come back");
        let r = h.player.body.pos;
        assert!(
            (r.x - (x as f32 + 0.5)).abs() < 3.5 && (r.z - (z as f32 + 0.5)).abs() < 3.5,
            "returned to {} {}",
            r.x,
            r.z
        );
    }

    #[test]
    fn the_light_follows_the_clock() {
        let mut g = Game::new(1);
        // 13:26 is the middle of the afternoon, not night. An earlier build had
        // the two a half day apart, so this read as night and left the world
        // dark for the whole afternoon.
        g.time_of_day = 13.43 / 24.0;
        g.update_daylight();
        assert!(!g.is_night(), "afternoon read as night: {}", g.daylight);
        assert!(g.daylight > 0.9, "afternoon was dim: {}", g.daylight);
        for hour in [7.2_f32, 9.0, 12.0, 16.0] {
            g.time_of_day = hour / 24.0;
            g.update_daylight();
            assert!(g.daylight > 0.9, "{hour}:00 was dim: {}", g.daylight);
        }
        for hour in [0.5_f32, 3.0, 22.0] {
            g.time_of_day = hour / 24.0;
            g.update_daylight();
            assert!(g.is_night(), "{hour}:00 was not night: {}", g.daylight);
        }
    }

    #[test]
    fn a_save_left_at_night_and_facing_down_resumes_readable() {
        // The save that produced the reported "grey noise" first frame: a clock
        // stopped at midnight and the camera aimed at the ground. Loading it put
        // the player in the dark, staring at near dirt, which reads as a broken
        // renderer rather than as saved state.
        let mut g = Game::new(7);
        g.time_of_day = 0.02; // half past midnight
        g.player.pitch = -1.4; // looking at the block under the player's feet
        g.update_daylight();
        assert!(g.is_night());
        let loaded = Game::from_bytes(&g.to_bytes()).expect("night save reloads");
        assert!(
            !loaded.is_night(),
            "resumed into the dark: daylight {}",
            loaded.daylight
        );
        assert!(
            loaded.player.pitch.abs() <= RESUME_PITCH_LIMIT + 1e-6,
            "resumed staring at the ground: pitch {}",
            loaded.player.pitch
        );

        // A save made in daylight with a gentle camera is left exactly as it was.
        let mut day = Game::new(7);
        day.time_of_day = 0.5;
        day.player.pitch = 0.1;
        day.update_daylight();
        let loaded = Game::from_bytes(&day.to_bytes()).expect("day save reloads");
        assert!(
            (loaded.time_of_day - 0.5).abs() < 1e-4,
            "the day clock moved: {}",
            loaded.time_of_day
        );
        assert!(
            (loaded.player.pitch - 0.1).abs() < 1e-4,
            "a gentle pitch was changed: {}",
            loaded.player.pitch
        );
    }

    #[test]
    fn a_new_world_starts_in_creative_and_in_daylight() {
        let mut g = Game::new(7);
        assert_eq!(g.player.mode, GameMode::Creative);
        assert!(
            g.daylight > 0.9,
            "a new world opens in the dark: {}",
            g.daylight
        );
        assert!(!g.player.dead);
        // Nothing can end a creative session early: damage is ignored outright.
        assert!(!g.player.damage(40.0));
        assert_eq!(g.player.health, 20.0);
        assert!(!g.player.dead);
    }

    #[test]
    fn day_night_cycle() {
        let mut g = Game::new(1);
        g.time_of_day = 0.5; // noon
        g.update_daylight();
        assert!(g.daylight > 0.9);
        assert!(!g.is_night());
        g.time_of_day = 0.02; // half past midnight
        g.update_daylight();
        // Night keeps a readable floor: dark enough to read as night and to let
        // hostiles spawn, bright enough to see the ground and the mobs on it.
        assert!(g.daylight < 0.4, "night {}", g.daylight);
        assert!(g.daylight > 0.25, "night is too dark: {}", g.daylight);
        assert!(g.is_night());
    }

    #[test]
    fn the_player_can_damage_and_kill_a_mob() {
        let mut g = Game::new(1);
        g.player.mode = GameMode::Survival;
        let y = g.world.spawn_y(8, 8).unwrap_or(70) as f32 + 0.1;
        g.player.body.pos = v3(8.0, y, 8.0);
        g.player.body.vel = Vec3::ZERO;
        g.player.yaw = 0.0;
        g.player.pitch = 0.0;
        let mut rng = Rng::new(3);
        let pig = Entity::new(MobKind::Pig, v3(10.0, y, 8.0), &mut rng);
        let hp = pig.health;
        g.entities.push(pig);

        let hit = Input {
            attack: true,
            ..Input::default()
        };
        g.tick(&hit);
        assert!(!g.entities.is_empty(), "pig vanished");
        assert!(
            g.entities[0].health < hp,
            "swing did not damage the pig: {} -> {}",
            hp,
            g.entities[0].health
        );
        // The swing cooldown stops one held button from hitting every tick.
        let after_first = g.entities[0].health;
        g.tick(&hit);
        assert_eq!(g.entities[0].health, after_first, "cooldown not applied");

        // Keep swinging until it dies. Pin the pig in place so this tests the
        // melee path rather than the wander AI.
        for _ in 0..120 {
            if let Some(e) = g.entities.first_mut() {
                e.body.pos = v3(10.0, y, 8.0);
            }
            g.tick(&hit);
            if g.stats.mobs_killed > 0 {
                break;
            }
        }
        assert_eq!(g.stats.mobs_killed, 1, "pig was not killed");
        assert!(g.entities.is_empty(), "dead pig not removed");
        assert!(
            g.inventory.slots.iter().any(|s| s.item == items::PORKCHOP),
            "pig dropped nothing into the inventory"
        );
    }

    #[test]
    fn breaking_a_block_adds_it_to_the_inventory() {
        let mut g = Game::new(1);
        let y = g.player.body.pos.y as i32 - 1;
        let before = g.inventory.add(Stack::new(b::DIRT, 0));
        let _ = before;
        g.break_block(8, y, 8);
        assert_eq!(g.world.get_block(8, y, 8), b::AIR);
        assert_eq!(g.stats.blocks_broken, 1);
        assert!(g.inventory.slots.iter().any(|s| !s.is_empty()));
    }

    #[test]
    fn a_refused_placement_does_not_consume_the_block() {
        let mut g = Game::new(1);
        g.player.mode = GameMode::Survival;
        let y = g.world.spawn_y(8, 8).expect("spawn column");
        g.player.body.pos = v3(8.5, y as f32 + 0.01, 8.5);
        g.player.body.vel = Vec3::ZERO;
        g.inventory.selected = 1;
        g.inventory.slots[1] = Stack::new(b::STONE, 5);
        g.player.yaw = 0.0;
        g.player.pitch = -1.5;
        g.use_held();
        assert_eq!(g.world.get_block(8, y, 8), b::AIR, "placed inside player");
        assert_eq!(
            g.inventory.held().count,
            5,
            "a refused placement consumed a block"
        );
    }

    #[test]
    fn resting_on_a_block_top_is_not_stuck() {
        let mut g = Game::new(1);
        let y = g.world.surface_y(8, 8).expect("surface") as f32 + 1.0;
        // A bisected landing leaves the feet a hair inside the block below; that
        // must not count as embedded, or the player is lifted every frame.
        g.player.body.pos = v3(8.5, y - 1e-4, 8.5);
        g.player.body.vel = Vec3::ZERO;
        g.unstick_player();
        assert!(
            (g.player.body.pos.y - (y - 1e-4)).abs() < 1e-6,
            "lifted a resting player to {}",
            g.player.body.pos.y
        );
    }

    #[test]
    fn respawn_revives_the_dead_and_clears_the_killers() {
        let mut g = Game::new(3);
        let mut rng = Rng::new(9);
        for i in 0..3 {
            g.entities
                .push(Entity::new(MobKind::Zombie, v3(20.0 + i as f32, 70.0, 20.0), &mut rng));
        }
        g.player.health = 0.0;
        g.player.dead = true;
        g.respawn();
        assert!(!g.player.dead, "respawn left the player dead");
        assert_eq!(g.player.health, g.player.max_health);
        assert!(
            !g.entities.iter().any(|e| e.is_hostile()),
            "hostiles survived the respawn and would spawn-kill the player"
        );
        let p = g.player.body.pos;
        assert!(g.body_fits_at(p.x, p.y, p.z), "respawn put the player inside a block");
    }

    #[test]
    fn night_is_dark_but_readable() {
        let mut g = Game::new(7);
        g.time_of_day = 0.85; // 20:24
        g.update_daylight();
        assert!(g.is_night(), "20:24 is not night");
        assert!(
            (0.25..=0.40).contains(&g.daylight),
            "night brightness {} is out of the readable range",
            g.daylight
        );
        let night = light::sky_brightness(15, g.daylight);
        assert!(night >= 60, "open ground at night is {night}/255, too dark");
        g.time_of_day = 0.5;
        g.update_daylight();
        assert_eq!(g.daylight, 1.0, "noon must stay full brightness");
        assert_eq!(light::sky_brightness(15, 1.0), 255);
    }

    #[test]
    fn a_hit_that_does_not_land_does_not_knock_the_player() {
        let mut g = Game::new(1);
        let y = g.world.spawn_y(8, 8).unwrap_or(70) as f32 + 0.1;
        g.player.body.pos = v3(8.0, y, 8.0);
        g.player.body.vel = Vec3::ZERO;
        g.player.mode = GameMode::Creative;
        let mut rng = Rng::new(3);
        let mut zombie = Entity::new(MobKind::Zombie, v3(9.0, y, 8.0), &mut rng);
        zombie.attack_cooldown = 0.0;
        zombie.attack_hit = true;
        g.entities.push(zombie);
        let before = g.player.body.vel;
        g.tick(&Input::default());
        // Gravity still pulls (that is the body falling), but a hit that does
        // not land must not shove the player sideways or bounce them upward.
        assert_eq!(
            (g.player.body.vel.x, g.player.body.vel.z),
            (before.x, before.z),
            "creative player was shoved sideways by a mob"
        );
        assert!(
            g.player.body.vel.y < 0.5,
            "creative player was bounced upward by a mob: {}",
            g.player.body.vel.y
        );
    }

    #[test]
    fn unstick_lifts_a_player_embedded_in_terrain() {
        let mut g = Game::new(1);
        let y = g.world.surface_y(8, 8).expect("surface");
        // Feet half way into the surface block: the old check only looked at
        // the feet block and left the camera inside the hill.
        g.player.body.pos = v3(8.5, y as f32 + 0.5, 8.5);
        g.unstick_player();
        let p = g.player.body.pos;
        assert!(p.y > y as f32, "still stuck at y={}", p.y);
        assert!(
            g.body_fits_at(p.x, p.y, p.z),
            "unstick left the player in another block"
        );
    }

    #[test]
    fn placing_a_block_works_and_is_blocked_inside_the_player() {
        let mut g = Game::new(1);
        let y = g.player.body.pos.y as i32 + 4;
        // Far outside the streamed area: nothing may be placed there.
        g.place_block(4000, y, 4000, b::STONE);
        assert_eq!(g.world.get_block(4000, y, 4000), b::AIR);
        let px = g.player.body.pos.x as i32;
        let py = g.player.body.pos.y as i32;
        let pz = g.player.body.pos.z as i32;
        g.place_block(px, py, pz, b::STONE);
        assert_eq!(g.world.get_block(px, py, pz), b::AIR, "placed inside player");
    }

    #[test]
    fn bow_consumes_an_arrow_and_spawns_a_projectile() {
        let mut g = Game::new(51);
        g.player.mode = GameMode::Survival;
        g.inventory.slots[0] = Stack::new(items::BOW, 1);
        g.inventory.slots[1] = Stack::new(items::ARROW, 3);
        g.inventory.selected = 0;
        let draw = Input {
            use_item: true,
            ..Input::default()
        };
        for _ in 0..20 {
            g.tick(&draw);
        }
        g.tick(&Input::default());
        assert_eq!(g.arrows.len(), 1);
        assert_eq!(g.inventory.slots[1].count, 2);
        assert!(g.arrows[0].vel.len() > 10.0);
    }

    #[test]
    fn armor_equips_and_survives_a_save() {
        let mut g = Game::new(41);
        g.inventory.slots[0] = Stack::new(items::HELMET_IRON, 1);
        g.inventory.selected = 0;
        assert!(g.use_held(), "using an armor item should equip it");
        assert_eq!(g.player.armor[0], items::HELMET_IRON);
        assert!(g.inventory.slots[0].is_empty());
        let loaded = Game::from_bytes(&g.to_bytes()).expect("reload");
        assert_eq!(loaded.player.armor[0], items::HELMET_IRON);
        assert!(loaded.player.armor_points() >= 2);
    }

    #[test]
    fn sign_text_survives_a_save() {
        let mut g = Game::new(17);
        let (x, z) = (8, 8);
        let y = g.world.surface_y(x, z).expect("surface") + 1;
        g.world.set_block(x, y, z, b::SIGN);
        g.set_sign_text(x, y, z, "hello builder".to_string());
        let loaded = Game::from_bytes(&g.to_bytes()).expect("reload");
        assert_eq!(loaded.sign_text(x, y, z), "hello builder");
    }

    #[test]
    fn piston_pushes_a_row_and_sticky_pulls_it_back() {
        let mut g = Game::new(31);
        let y = 20;
        for x in 7..14 {
            g.world.set_block(x, y, 8, b::AIR);
        }
        g.world.set_block(8, y, 8, b::STICKY_PISTON);
        g.world.set_block(9, y, 8, b::STONE);
        g.world.set_block(10, y, 8, b::DIRT);
        g.set_piston_powered(8, y, 8, b::STICKY_PISTON, 0, true);
        assert_eq!(g.world.get_block(9, y, 8), b::AIR);
        assert_eq!(g.world.get_block(10, y, 8), b::STONE);
        assert_eq!(g.world.get_block(11, y, 8), b::DIRT);
        assert_ne!(g.world.get_state(8, y, 8) & blocks::GATE_OPEN, 0);
        let state = g.world.get_state(8, y, 8);
        g.set_piston_powered(8, y, 8, b::STICKY_PISTON, state, false);
        assert_eq!(g.world.get_block(9, y, 8), b::STONE);
        assert_eq!(g.world.get_block(10, y, 8), b::AIR);
        assert_eq!(g.world.get_block(11, y, 8), b::DIRT);
    }

    #[test]
    fn bed_places_two_cells_and_breaks_as_one() {
        let mut g = Game::new(21);
        let (x, z) = (8, 8);
        let y = g.world.surface_y(x, z).expect("surface") + 1;
        g.player.yaw = 0.0;
        g.world.set_block(x, y, z, b::AIR);
        g.world.set_block(x + 1, y, z, b::AIR);
        g.player.mode = GameMode::Creative;
        assert!(g.place_bed(b::BED, Some(RayHit { x, y: y - 1, z, nx: 0, ny: 1, nz: 0 })));
        assert_eq!(g.world.get_block(x, y, z), b::BED);
        assert_eq!(g.world.get_block(x + 1, y, z), b::BED);
        assert_ne!(g.world.get_state(x + 1, y, z) & blocks::STATE_WALL, 0);
        g.break_block(x, y, z);
        assert_eq!(g.world.get_block(x + 1, y, z), b::AIR);
    }

    #[test]
    fn placement_state_faces_the_player_and_the_hit_face() {
        let mut g = Game::new(1);
        g.player.yaw = std::f32::consts::FRAC_PI_2; // looking +Z
        let top = RayHit {
            x: 0,
            y: 64,
            z: 0,
            nx: 0,
            ny: 1,
            nz: 0,
        };
        let stairs = g.placement_state(b::OAK_STAIRS, Some(top));
        assert_eq!(stairs & blocks::STATE_DIR_MASK, 1, "stairs face +Z");
        assert_eq!(stairs & blocks::STATE_FLIP, 0, "upright on a floor");

        let ceiling = RayHit { ny: -1, ..top };
        assert_ne!(
            g.placement_state(b::OAK_STAIRS, Some(ceiling)) & blocks::STATE_FLIP,
            0,
            "stairs under a ceiling flip"
        );
        assert_ne!(
            g.placement_state(b::STONE_SLAB, Some(ceiling)) & blocks::STATE_FLIP,
            0,
            "a slab clicked on the underside goes in the top half"
        );
        assert_eq!(
            g.placement_state(b::STONE_SLAB, Some(top)) & blocks::STATE_FLIP,
            0
        );

        let wall = RayHit {
            nx: -1,
            ny: 0,
            nz: 0,
            ..top
        };
        let torch = g.placement_state(b::TORCH, Some(wall));
        assert_ne!(torch & blocks::STATE_WALL, 0, "wall torch");
        // The torch leans away from the -X wall it was clicked on.
        assert_eq!(torch & blocks::STATE_DIR_MASK, 0, "torch off the -X wall");
        let ladder = g.placement_state(b::LADDER, Some(wall));
        assert_eq!(ladder & blocks::STATE_DIR_MASK, 0, "ladder flush on -X wall");
        assert_eq!(g.placement_state(b::LOG_OAK, Some(wall)), 1, "log along X");
        assert_eq!(g.placement_state(b::LOG_OAK, Some(top)), 0, "upright log");
        // Every yaw quarter gets its own stair facing.
        for (i, dir) in [0u8, 1, 2, 3].iter().enumerate() {
            g.player.yaw = i as f32 * std::f32::consts::FRAC_PI_2;
            assert_eq!(
                g.placement_state(b::OAK_STAIRS, Some(top)) & blocks::STATE_DIR_MASK,
                *dir,
                "yaw quarter {i}"
            );
        }
    }

    #[test]
    fn placed_stair_state_survives_a_save() {
        let mut g = Game::new(9);
        let mut c = Chunk::new(0, 0);
        c.recalc_height();
        g.world.insert_chunk(c);
        let state = blocks::make_state(3, true, false);
        assert!(
            g.place_block_state(3, 20, 3, b::OAK_STAIRS, state),
            "stair placement failed: {:?}",
            g.last_place_fail
        );
        let loaded = Game::from_bytes(&g.to_bytes()).expect("load");
        assert_eq!(loaded.world.get_block(3, 20, 3), b::OAK_STAIRS);
        assert_eq!(loaded.world.get_state(3, 20, 3), state);
    }

    #[test]
    fn loaded_world_is_lit() {
        let g = Game::new(31);
        let bytes = g.to_bytes();
        let l = Game::from_bytes(&bytes).expect("load");
        let p = l.player.body.pos;
        let (x, y, z) = (p.x.floor() as i32, p.y.floor() as i32 + 1, p.z.floor() as i32);
        assert!(
            l.world.sky_light(x, y, z) > 0,
            "sky light at {x},{y},{z} is 0 after loading"
        );
    }

    #[test]
    fn creative_places_the_held_block() {
        let mut g = Game::new(4242);
        g.player.mode = GameMode::Creative;
        let p = g.player.body.pos;
        let (px, pz) = (p.x as i32, p.z as i32);
        // A floor slab out in front, so the ray hits something placeable.
        let fy = p.y as i32 - 1;
        for dx in 1..5 {
            g.world.set_block(px + dx, fy, pz, b::STONE);
        }
        g.player.yaw = 0.0;
        g.player.pitch = -0.9;
        g.creative_give(b::STONE, 64);
        let mut input = Input::default();
        input.use_item = true;
        g.tick(&input);
        assert_eq!(
            g.stats.blocks_placed, 1,
            "creative use should place the held block, target {:?}",
            g.last_target
        );
        assert_eq!(g.last_placed.map(|v| v.3), Some(b::STONE));
        assert_eq!(g.inventory.held().count, 64, "creative must not consume");
    }

    #[test]
    fn a_zero_normal_still_places_next_to_the_hit_block() {
        let mut g = Game::new(11);
        g.player.mode = GameMode::Creative;
        // A ray that starts inside a solid block reports a zero normal, so the
        // cell "in front of the face" is the block itself, which cannot be
        // replaced: placement then did nothing at all on the console. The button
        // has to put the block in a free neighbour instead.
        let p = g.player.body.pos;
        let (x, y, z) = (p.x as i32 + 2, p.y as i32, p.z as i32);
        g.world.set_block(x, y, z, b::STONE);
        let cell = g.placement_cell(sim::RayHit {
            x,
            y,
            z,
            nx: 0,
            ny: 0,
            nz: 0,
        });
        assert_ne!(cell, (x, y, z), "the solid block itself is not a placement cell");
        let id = g.world.get_block(cell.0, cell.1, cell.2);
        assert!(
            blocks::is_replaceable(id),
            "chosen cell {cell:?} already holds block {id}"
        );
        g.creative_give(b::STONE, 8);
        assert!(g.place_block(cell.0, cell.1, cell.2, b::STONE));
        assert_eq!(g.stats.blocks_placed, 1);
    }

    #[test]
    fn creative_breaks_on_contact_and_keeps_hunger() {
        let mut g = Game::new(4242);
        g.player.mode = GameMode::Creative;
        let p = g.player.body.pos;
        let (x, y, z) = (p.x as i32 + 2, p.y as i32 + 1, p.z as i32);
        g.world.set_block(x, y, z, b::STONE);
        let mut input = Input::default();
        input.attack = true;
        g.tick(&input);
        assert_eq!(
            g.world.get_block(x, y, z),
            b::AIR,
            "creative should break a block on the first tick"
        );
        for _ in 0..200 {
            g.tick(&Input::default());
        }
        assert_eq!(g.player.hunger, 20.0, "creative should not starve");
        g.creative_give(b::STONE, 64);
        assert_eq!(g.inventory.held().item, b::STONE);
        assert_eq!(g.inventory.held().count, 64);
    }

    #[test]
    fn save_roundtrip_preserves_state() {
        let mut g = Game::new(99);
        let y = g.player.body.pos.y as i32 - 1;
        g.break_block(8, y, 8);
        g.player.health = 12.5;
        g.inventory.selected = 3;
        g.inventory.slots[3] = Stack::new(b::STONE, 17);
        let bytes = g.to_bytes();
        let l = Game::from_bytes(&bytes).expect("load");
        assert_eq!(l.seed, 99);
        assert!((l.player.health - 12.5).abs() < 0.01);
        assert_eq!(l.inventory.selected, 3);
        assert_eq!(l.inventory.slots[3].count, 17);
        assert_eq!(l.world.get_block(8, y, 8), b::AIR);
        assert_eq!(l.stats.blocks_broken, 1);
    }

    #[test]
    fn chunk_streaming_finds_missing_and_unloads_far() {
        let g = Game::new(1);
        // The spawn area is a 5x5 block of chunks, so a radius-2 disc is already
        // complete but a radius-4 disc still has work to do.
        assert!(g.missing_chunks(ChunkPos(0, 0), 2).is_empty());
        let total = g.missing_chunks(ChunkPos(0, 0), 4).len();
        assert!(total > 0);
        // Nearest-first ordering: the first entry must be adjacent to the centre.
        let first = g.missing_chunks(ChunkPos(0, 0), 4)[0];
        assert!(first.0.abs() <= 3 && first.1.abs() <= 3);
        let mut g2 = g;
        // The spawn area is a 5x5 block of chunks; all of it is far from (50,50).
        let removed = g2.unload_far(ChunkPos(50, 50), 2);
        assert_eq!(removed, 25);
        assert_eq!(g2.world.loaded_count(), 0);
    }

    #[test]
    fn mobs_spawn_at_night() {
        let mut g = Game::new(1234);
        g.time_of_day = 0.85; // 20:24
        g.update_daylight();
        for _ in 0..400 {
            g.tick(&Input::default());
        }
        // Spawning is stochastic, so give it a few seconds of in-game time.
        assert!(!g.entities.is_empty(), "no mobs spawned at night");
        assert!(
            g.entities.iter().any(|e| e.is_hostile()),
            "only passive mobs spawned at night"
        );
    }

    #[test]
    fn sunlight_damages_zombies() {
        let mut g = Game::new(7);
        g.time_of_day = 0.5;
        g.update_daylight();
        let px = g.player.body.pos.x as i32;
        let pz = g.player.body.pos.z as i32;
        let y = g.world.spawn_y(px, pz).expect("spawn column is solid ground");
        let mut e = Entity::new(MobKind::Zombie, v3(px as f32 + 0.5, y as f32, pz as f32 + 0.5), &mut g.rng);
        e.age = 10.0;
        let hp = e.health;
        g.entities.push(e);
        for _ in 0..40 {
            g.tick(&Input::default());
        }
        let hp_now = g
            .entities
            .iter()
            .find(|e| e.kind == MobKind::Zombie)
            .map(|e| e.health);
        assert!(hp_now.map(|h| h < hp).unwrap_or(true), "zombie did not burn");
    }

    #[test]
    fn an_edited_chunk_survives_being_unloaded_and_saved() {
        let mut g = Game::new(1);
        let home = ChunkPos(0, 0);
        g.world.set_block_state(8, 100, 8, b::BRICK_STAIRS, 1);
        assert!(g.unload_far(ChunkPos(400, 400), 2) > 0);
        assert!(g.world.chunk(home).is_none(), "chunk should have unloaded");
        assert_eq!(g.detached_len(), 1, "the edit should be held for the save");
        let bytes = g.to_bytes();
        let back = Game::from_bytes(&bytes).expect("save with a detached chunk loads");
        assert_eq!(back.world.get_block(8, 100, 8), b::BRICK_STAIRS);
        assert_eq!(back.world.get_state(8, 100, 8), 1);
    }

    #[test]
    fn walking_back_to_an_edited_chunk_restores_it_without_a_save() {
        let mut g = Game::new(1);
        g.world.set_block_state(3, 90, 5, b::OAK_STAIRS, 2);
        g.unload_far(ChunkPos(400, 400), 2);
        assert!(g.world.chunk(ChunkPos(0, 0)).is_none());
        g.generate_chunk(ChunkPos(0, 0));
        assert_eq!(g.world.get_block(3, 90, 5), b::OAK_STAIRS);
        assert_eq!(g.world.get_state(3, 90, 5), 2);
        assert_eq!(g.detached_len(), 0);
        assert_eq!(g.reload_count(), 1, "the return should count as a reload");
        assert_eq!(g.reload_events, 1);
    }

    #[test]
    fn the_detached_store_drops_the_oldest_edits_beyond_its_budget() {
        let mut g = Game::new(1);
        // The budget is a property of the store, so fill it directly instead of
        // generating enough terrain to overflow it.
        let blob = vec![0u8; DETACHED_BUDGET / 3 + 1024];
        for i in 0..5 {
            g.detach(0, ChunkPos(i, 0), blob.clone());
        }
        assert!(g.detached_bytes() <= DETACHED_BUDGET);
        assert!(g.detached_len() <= 2, "oldest entries should be evicted");
    }

    fn flat_ground(g: &mut Game) {
        g.world.chunks.clear();
        let mut c = Chunk::new(0, 0);
        for z in 0..16 {
            for x in 0..16 {
                for y in 0..10 {
                    c.set(x, y, z, b::STONE);
                }
            }
        }
        c.recalc_height();
        g.world.insert_chunk(c);
    }

    #[test]
    fn a_liquid_source_spreads_over_the_next_ticks() {
        let mut g = Game::new(1);
        flat_ground(&mut g);
        g.world.set_block(8, 10, 8, b::WATER);
        g.schedule_fluids_around(8, 10, 8);
        for _ in 0..64 {
            g.tick_fluids();
        }
        assert_eq!(g.world.get_block(15, 10, 8), b::WATER);
        assert_eq!(
            blocks::liquid_level(g.world.get_state(15, 10, 8)),
            7,
            "the far end of the stream should be level 7"
        );
        assert!(g.stats.fluid_updates > 0, "flow never ran");
    }

    #[test]
    fn a_flow_level_survives_a_save() {
        let mut g = Game::new(9);
        let mut c = Chunk::new(0, 0);
        c.recalc_height();
        g.world.insert_chunk(c);
        let state = blocks::liquid_state(5, false);
        assert!(g.world.set_block_state(3, 20, 3, b::WATER, state));
        let loaded = Game::from_bytes(&g.to_bytes()).expect("load");
        assert_eq!(loaded.world.get_block(3, 20, 3), b::WATER);
        assert_eq!(loaded.world.get_state(3, 20, 3), state);
    }

    #[test]
    fn a_bucket_fills_from_a_source_and_pours_it_back() {
        let mut g = Game::new(1);
        flat_ground(&mut g);
        g.world.set_block(8, 10, 8, b::WATER);
        g.player.body.pos = v3(8.5, 12.0, 8.5);
        g.player.body.vel = Vec3::ZERO;
        g.player.yaw = 0.0;
        g.player.pitch = -1.55;
        g.inventory.slots[0] = Stack::new(items::BUCKET, 1);
        g.inventory.selected = 0;

        assert!(g.use_held(), "the bucket did not fill");
        assert_eq!(g.inventory.held().item, items::WATER_BUCKET);
        assert_eq!(g.world.get_block(8, 10, 8), b::AIR);

        // Pouring puts a source back where the floor is, and creative keeps the
        // filled bucket so a builder can keep painting water.
        assert!(g.use_held(), "the bucket did not pour");
        assert_eq!(g.world.get_block(8, 10, 8), b::WATER);
        assert_eq!(g.inventory.held().item, items::WATER_BUCKET);

        // Survival trades the filled bucket for the empty one.
        g.player.mode = GameMode::Survival;
        g.player.body.pos = v3(10.5, 12.0, 8.5);
        g.player.pitch = -1.55;
        g.inventory.slots[0] = Stack::new(items::WATER_BUCKET, 1);
        assert!(g.use_held(), "survival pour failed");
        assert_eq!(g.world.get_block(10, 10, 8), b::WATER);
        assert_eq!(g.inventory.held().item, items::BUCKET);
    }

    #[test]
    fn a_door_is_two_blocks_and_swings_open() {
        let mut g = Game::new(1);
        flat_ground(&mut g);
        g.player.body.pos = v3(8.5, 10.0, 8.5);
        g.player.yaw = 0.0;
        let hit = RayHit {
            x: 12,
            y: 9,
            z: 8,
            nx: 0,
            ny: 1,
            nz: 0,
        };
        assert!(g.place_door(b::DOOR_WOOD, Some(hit)), "door did not place");
        assert_eq!(g.world.get_block(12, 10, 8), b::DOOR_WOOD);
        assert_eq!(g.world.get_block(12, 11, 8), b::DOOR_WOOD);
        assert_eq!(g.world.get_state(12, 10, 8) & blocks::DOOR_UPPER, 0);
        assert_ne!(g.world.get_state(12, 11, 8) & blocks::DOOR_UPPER, 0);
        assert_eq!(
            g.world.get_state(12, 10, 8) & blocks::DOOR_OPEN,
            0,
            "a fresh door must not spawn open"
        );
        // Toggling either half swings both.
        assert!(g.toggle_door(12, 10, 8));
        assert_ne!(g.world.get_state(12, 10, 8) & blocks::DOOR_OPEN, 0);
        assert_ne!(g.world.get_state(12, 11, 8) & blocks::DOOR_OPEN, 0);
        // Breaking one half removes the other.
        g.break_block(12, 11, 8);
        assert_eq!(g.world.get_block(12, 10, 8), b::AIR);
    }

    #[test]
    fn a_chest_keeps_its_contents_across_a_save() {
        let mut g = Game::new(1);
        flat_ground(&mut g);
        g.world.set_block(8, 10, 8, b::CHEST);
        let c = ContainerRef {
            kind: ContainerKind::Chest,
            x: 8,
            y: 10,
            z: 8,
        };
        g.open_container(c);
        assert!(matches!(
            g.take_open_ui(),
            Some(OpenUi::Container(ref r)) if *r == c
        ));
        g.inventory.slots[0] = Stack::new(b::STONE, 17);
        g.inventory.selected = 0;
        assert!(g.container_put_held(c));
        assert_eq!(g.container_slot(c, 0).count, 17);

        let loaded = Game::from_bytes(&g.to_bytes()).expect("load");
        assert_eq!(loaded.container_slot(c, 0).item, b::STONE);
        assert_eq!(loaded.container_slot(c, 0).count, 17);

        // Breaking the chest spills the stack back to the player.
        g.break_block(8, 10, 8);
        assert!(g.inventory.count_of(b::STONE) >= 17);
    }

    #[test]
    fn a_furnace_smelts_ore_and_lights_while_it_burns() {
        let mut g = Game::new(1);
        flat_ground(&mut g);
        g.world.set_block(8, 10, 8, b::FURNACE);
        let c = ContainerRef {
            kind: ContainerKind::Furnace,
            x: 8,
            y: 10,
            z: 8,
        };
        g.open_container(c);
        g.inventory.slots[0] = Stack::new(b::IRON_ORE, 2);
        g.inventory.selected = 0;
        assert!(g.container_put_held(c), "ore did not enter the input");
        g.inventory.slots[0] = Stack::new(items::COAL, 1);
        assert!(g.container_put_held(c), "coal did not enter the fuel");
        for _ in 0..220 {
            g.tick_furnaces(0.1);
        }
        assert_eq!(g.container_slot(c, 2).item, items::IRON_INGOT);
        assert_eq!(g.container_slot(c, 2).count, 2);
        assert_eq!(g.world.get_block(8, 10, 8), b::FURNACE_LIT);
        for _ in 0..700 {
            g.tick_furnaces(0.1);
        }
        assert_eq!(g.world.get_block(8, 10, 8), b::FURNACE);
    }

    #[test]
    fn wire_carries_power_from_a_lever_and_fades_with_distance() {
        let mut g = Game::new(1);
        flat_ground(&mut g);
        g.world
            .set_block_state(3, 10, 8, b::LEVER, blocks::LEVER_ON);
        for x in 4..=6 {
            g.world.set_block(x, 10, 8, b::REDSTONE_WIRE);
        }
        g.update_redstone_at(4, 10, 8);
        assert_eq!(blocks::wire_power(g.world.get_state(4, 10, 8)), 15);
        assert_eq!(blocks::wire_power(g.world.get_state(5, 10, 8)), 14);
        assert_eq!(blocks::wire_power(g.world.get_state(6, 10, 8)), 13);
        // Turning the lever off drains the whole run.
        assert!(g.toggle_lever(3, 10, 8));
        for x in 4..=6 {
            assert_eq!(
                blocks::wire_power(g.world.get_state(x, 10, 8)),
                0,
                "wire at {x} stayed powered"
            );
        }
    }

    #[test]
    fn a_repeater_is_a_diode() {
        let mut g = Game::new(1);
        flat_ground(&mut g);
        g.world.set_block_state(4, 10, 8, b::LEVER, blocks::LEVER_ON);
        g.world.set_block(5, 10, 8, b::REDSTONE_WIRE); // back
        // Facing +X: input from the west, output to the east.
        g.world.set_block(6, 10, 8, b::REPEATER);
        g.world.set_block(7, 10, 8, b::REDSTONE_WIRE); // front
        g.update_redstone_at(5, 10, 8);
        assert_eq!(blocks::wire_power(g.world.get_state(7, 10, 8)), 15);
        assert_ne!(
            g.world.get_state(6, 10, 8) & blocks::REPEATER_POWERED,
            0,
            "repeater did not switch on"
        );
        // Now drive the front side only: a diode must not feed its back.
        g.world.set_block(4, 10, 8, b::AIR);
        g.world.set_block_state(8, 10, 8, b::LEVER, blocks::LEVER_ON);
        g.update_redstone_at(7, 10, 8);
        assert_eq!(blocks::wire_power(g.world.get_state(5, 10, 8)), 0);
        assert_eq!(
            g.world.get_state(6, 10, 8) & blocks::REPEATER_POWERED,
            0,
            "a repeater fed from the front should stay off"
        );
    }

    #[test]
    fn powered_wire_opens_a_door_and_ignites_tnt() {
        let mut g = Game::new(1);
        flat_ground(&mut g);
        // Door at x=8, wire at x=7, lever at x=6.
        g.world.set_block(8, 10, 8, b::DOOR_WOOD);
        g.world.set_block(8, 11, 8, b::DOOR_WOOD);
        g.world
            .set_block_state(8, 11, 8, b::DOOR_WOOD, blocks::DOOR_UPPER);
        g.world.set_block(7, 10, 8, b::REDSTONE_WIRE);
        g.world
            .set_block_state(6, 10, 8, b::LEVER, blocks::LEVER_ON);
        g.world.set_block(7, 10, 9, b::TNT);
        let tnt = (7, 10, 9);
        g.update_redstone_at(7, 10, 8);
        assert_ne!(g.world.get_state(8, 10, 8) & blocks::DOOR_OPEN, 0);
        assert_ne!(g.world.get_state(8, 11, 8) & blocks::DOOR_OPEN, 0);
        assert!(g.tnt_fuses.contains_key(&tnt), "TNT did not light");
        // Cutting the lever closes the door again.
        assert!(g.toggle_lever(6, 10, 8));
        assert_eq!(g.world.get_state(8, 10, 8) & blocks::DOOR_OPEN, 0);
        // The fuse burns down and the charge removes itself.
        g.tick_tnt(5.0);
        assert_eq!(g.world.get_block(tnt.0, tnt.1, tnt.2), b::AIR);
        assert_eq!(g.stats.tnt_exploded, 1);
    }

    #[test]
    fn a_minecart_can_be_placed_on_a_rail() {
        let mut g = Game::new(1);
        flat_ground(&mut g);
        for x in 4..=12 {
            g.world.set_block(x, 10, 8, b::RAIL);
        }
        g.player.mode = GameMode::Creative;
        g.player.body.pos = v3(8.5, 11.0, 8.5);
        g.player.yaw = 0.0;
        g.player.pitch = -1.5;
        g.inventory.slots[0] = Stack::new(items::MINECART, 1);
        g.inventory.selected = 0;
        assert!(g.use_held(), "using a minecart on a rail failed");
        assert_eq!(g.minecarts.len(), 1);
        assert!((g.minecarts[0].pos.y - 10.0625).abs() < 0.01);
    }

    #[test]
    fn a_ridden_minecart_rolls_along_its_rail_and_stops_at_the_end() {
        let mut g = Game::new(1);
        flat_ground(&mut g);
        for x in 4..=12 {
            g.world.set_block(x, 10, 8, b::RAIL);
        }
        for x in 4..=12 {
            g.refresh_rails_around(x, 10, 8);
        }
        g.player.mode = GameMode::Creative;
        g.player.yaw = 0.0; // looking east, along the rail
        g.minecarts.push(Minecart {
            pos: v3(6.5, 10.0625, 8.5),
            axis: 0,
            speed: 0.0,
            detector: None,
        });
        g.riding = Some(0);
        let mut input = Input::default();
        input.forward = 1.0;
        for _ in 0..40 {
            g.tick(&input);
        }
        let x = g.minecarts[0].pos.x;
        assert!(x > 8.0, "cart only reached {x}");
        assert!(x < 13.0, "cart left the rail at {x}");
        assert!((g.player.body.pos.x - x).abs() < 0.01, "player left the cart");
        // Sneaking steps off, and the cart stays where it stopped.
        input.sneak = true;
        g.tick(&input);
        assert!(g.riding.is_none());
    }

    #[test]
    fn a_held_boat_mounts_before_it_places_another() {
        let mut g = Game::new(1);
        flat_ground(&mut g);
        g.player.mode = GameMode::Creative;
        g.boats.push(Boat {
            pos: v3(8.5, 10.9, 6.5),
            yaw: 0.0,
        });
        g.player.body.pos = v3(8.5, 11.0, 8.5);
        g.player.yaw = -std::f32::consts::FRAC_PI_2;
        g.player.pitch = -0.65;
        g.inventory.slots[0] = Stack::new(items::BOAT, 1);
        g.inventory.selected = 0;
        assert!(g.use_held(), "using a held boat next to a boat failed");
        assert_eq!(g.riding_boat, Some(0), "held boat placed instead of mounting");
        assert_eq!(g.boats.len(), 1, "a duplicate boat was placed");
    }

    #[test]
    fn a_boat_floats_on_water_and_can_be_ridden() {
        let mut g = Game::new(1);
        flat_ground(&mut g);
        for x in 4..=12 {
            for z in 7..=9 {
                g.world.set_block(x, 10, z, b::WATER);
            }
        }
        g.player.mode = GameMode::Creative;
        g.player.body.pos = v3(8.5, 11.0, 8.5);
        g.player.yaw = 0.0;
        g.player.pitch = -1.2;
        g.inventory.slots[0] = Stack::new(items::BOAT, 1);
        g.inventory.selected = 0;
        assert!(g.use_held(), "using a boat on water failed");
        assert_eq!(g.boats.len(), 1);
        assert!(g.boats[0].pos.y > 10.5, "boat did not settle on the surface");
        g.riding_boat = Some(0);
        let start = g.boats[0].pos.x;
        let mut input = Input::default();
        input.forward = 1.0;
        for _ in 0..20 {
            g.tick(&input);
        }
        assert!(g.boats[0].pos.x > start + 0.5, "boat did not move");
        assert!(
            (g.player.body.pos.x - g.boats[0].pos.x).abs() < 0.01,
            "player left the boat"
        );
        input.sneak = true;
        g.tick(&input);
        assert!(g.riding_boat.is_none());
    }

    #[test]
    fn a_dispenser_fires_on_the_rising_edge_only() {
        let mut g = Game::new(1);
        flat_ground(&mut g);
        let state = blocks::make_state(0, false, false);
        g.world.set_block_state(7, 10, 8, b::DISPENSER, state);
        let mut slots = Box::new([Stack::EMPTY; DISPENSER_SLOTS]);
        slots[0] = Stack::new(items::ARROW, 2);
        g.dispensers.insert((7, 10, 8), slots);
        g.world
            .set_block_state(6, 10, 8, b::LEVER, blocks::LEVER_ON);
        g.update_redstone_at(6, 10, 8);
        assert_eq!(g.arrows.len(), 1, "a powered dispenser did not fire");
        assert_eq!(g.dispensers[&(7, 10, 8)][0].count, 1);
        // The signal stays high: the barrel must not empty itself in one tick.
        g.update_redstone_at(6, 10, 8);
        assert_eq!(g.arrows.len(), 1, "a held signal kept firing");
        // Cycling power fires exactly one more arrow.
        g.world.set_block_state(6, 10, 8, b::LEVER, 0);
        g.update_redstone_at(6, 10, 8);
        g.world
            .set_block_state(6, 10, 8, b::LEVER, blocks::LEVER_ON);
        g.update_redstone_at(6, 10, 8);
        assert_eq!(g.arrows.len(), 2);
        assert!(g.dispensers[&(7, 10, 8)][0].is_empty());
    }

    #[test]
    fn a_dispenser_ejects_items_that_can_be_picked_up() {
        let mut g = Game::new(1);
        flat_ground(&mut g);
        g.world.set_block_state(
            7,
            10,
            8,
            b::DISPENSER,
            blocks::make_state(0, false, false),
        );
        let mut slots = Box::new([Stack::EMPTY; DISPENSER_SLOTS]);
        slots[0] = Stack::new(b::STONE, 3);
        g.dispensers.insert((7, 10, 8), slots);
        g.world
            .set_block_state(6, 10, 8, b::LEVER, blocks::LEVER_ON);
        g.update_redstone_at(6, 10, 8);
        assert_eq!(g.drops.len(), 1, "stone was not ejected");
        g.player.body.pos = v3(8.2, 10.5, 8.5);
        g.tick_drops(0.05);
        assert!(
            g.inventory.count_of(b::STONE) >= 1,
            "an ejected item could not be collected"
        );
    }

    #[test]
    fn rails_turn_into_curves_and_run_into_lines() {
        let mut g = Game::new(1);
        flat_ground(&mut g);
        g.world.set_block(4, 10, 8, b::RAIL);
        g.world.set_block(5, 10, 8, b::RAIL);
        g.world.set_block(5, 10, 9, b::RAIL);
        g.refresh_rails_around(5, 10, 8);
        assert_eq!(
            g.world.get_state(5, 10, 8) & blocks::RAIL_SHAPE_MASK,
            blocks::RAIL_CURVE_SW,
            "a rail joining west and south should curve"
        );
        assert_eq!(
            g.world.get_state(4, 10, 8) & blocks::RAIL_SHAPE_MASK,
            blocks::RAIL_EW,
            "the west arm should run east-west"
        );
    }

    #[test]
    fn a_rail_beside_a_higher_one_becomes_a_slope() {
        let mut g = Game::new(1);
        flat_ground(&mut g);
        g.world.set_block(4, 10, 8, b::RAIL);
        g.world.set_block(5, 11, 8, b::RAIL);
        g.refresh_rails_around(4, 10, 8);
        g.refresh_rails_around(5, 11, 8);
        assert_eq!(
            g.world.get_state(4, 10, 8) & blocks::RAIL_SHAPE_MASK,
            blocks::RAIL_ASC_E,
            "the lower rail should climb east"
        );
    }

    #[test]
    fn a_powered_rail_switches_with_redstone() {
        let mut g = Game::new(1);
        flat_ground(&mut g);
        g.world.set_block(7, 10, 8, b::POWERED_RAIL);
        g.world
            .set_block_state(6, 10, 8, b::LEVER, blocks::LEVER_ON);
        g.update_redstone_at(6, 10, 8);
        assert_ne!(
            g.world.get_state(7, 10, 8) & blocks::RAIL_POWERED,
            0,
            "the lever did not power the rail"
        );
        g.world.set_block_state(6, 10, 8, b::LEVER, 0);
        g.update_redstone_at(6, 10, 8);
        assert_eq!(g.world.get_state(7, 10, 8) & blocks::RAIL_POWERED, 0);
    }

    #[test]
    fn a_cart_climbs_a_rail_slope() {
        let mut g = Game::new(1);
        flat_ground(&mut g);
        for x in 4..=6 {
            g.world.set_block(x, 10, 8, b::RAIL);
        }
        g.world.set_block(7, 11, 8, b::RAIL);
        for x in 4..=7 {
            g.refresh_rails_around(x, if x == 7 { 11 } else { 10 }, 8);
        }
        assert_eq!(
            g.world.get_state(6, 10, 8) & blocks::RAIL_SHAPE_MASK,
            blocks::RAIL_ASC_E
        );
        g.player.mode = GameMode::Creative;
        g.player.yaw = 0.0;
        g.minecarts.push(Minecart {
            pos: v3(4.5, 10.0625, 8.5),
            axis: 0,
            speed: 4.0,
            detector: None,
        });
        g.riding = Some(0);
        for _ in 0..80 {
            g.tick(&Input::default());
        }
        assert!(
            g.minecarts[0].pos.y > 11.0,
            "the cart did not climb the slope: y {}",
            g.minecarts[0].pos.y
        );
    }

    #[test]
    fn a_cart_on_a_detector_rail_powers_the_wire_beside_it() {
        let mut g = Game::new(1);
        flat_ground(&mut g);
        g.world.set_block(7, 10, 8, b::DETECTOR_RAIL);
        g.world.set_block(7, 10, 9, b::REDSTONE_WIRE);
        g.player.mode = GameMode::Creative;
        g.minecarts.push(Minecart {
            pos: v3(7.5, 10.0625, 8.5),
            axis: 0,
            speed: 0.0,
            detector: None,
        });
        g.riding = Some(0);
        g.tick(&Input::default());
        assert_ne!(
            g.world.get_state(7, 10, 8) & blocks::RAIL_POWERED,
            0,
            "the cart did not press the detector rail"
        );
        assert_eq!(
            blocks::wire_power(g.world.get_state(7, 10, 9)),
            15,
            "the detector did not power the wire"
        );
    }

    fn wall(g: &mut Game, x: i32, y0: i32, z0: i32, w: i32, h: i32) {
        for y in y0..y0 + h {
            for z in z0..z0 + w {
                g.world.set_block(x, y, z, b::STONE);
            }
        }
    }

    #[test]
    fn a_painting_grows_to_fit_the_wall() {
        let mut g = Game::new(1);
        flat_ground(&mut g);
        g.player.mode = GameMode::Creative;
        wall(&mut g, 9, 10, 6, 9, 5);
        let hit = RayHit {
            x: 9,
            y: 10,
            z: 8,
            nx: -1,
            ny: 0,
            nz: 0,
        };
        assert!(
            g.place_painting(b::PAINTING_SMALL, Some(hit)),
            "place failed: {:?}",
            g.last_place_fail
        );
        let p = &g.paintings[0];
        assert_eq!((p.x, p.y, p.z), (8, 10, 8));
        assert_eq!(
            (p.dir, p.w, p.h),
            (0, 4, 2),
            "should use the widest canvas"
        );
        assert_eq!(p.variant, 2, "a 4x2 canvas is a large painting");
        assert!(p.covers(8, 11, 11));
        assert!(!p.covers(8, 10, 12), "canvas is four cells wide");
    }

    #[test]
    fn a_painting_settles_for_a_smaller_wall() {
        let mut g = Game::new(1);
        flat_ground(&mut g);
        g.player.mode = GameMode::Creative;
        wall(&mut g, 9, 10, 6, 2, 2);
        let hit = RayHit {
            x: 9,
            y: 10,
            z: 6,
            nx: -1,
            ny: 0,
            nz: 0,
        };
        assert!(g.place_painting(b::PAINTING_SMALL, Some(hit)));
        let p = &g.paintings[0];
        assert_eq!((p.w, p.h), (2, 2));
        assert_eq!(p.variant, 2);
    }

    #[test]
    fn breaking_the_wall_takes_the_painting_down_and_leaves_its_cell_free() {
        let mut g = Game::new(1);
        flat_ground(&mut g);
        g.player.mode = GameMode::Creative;
        wall(&mut g, 9, 10, 6, 6, 3);
        let hit = RayHit {
            x: 9,
            y: 10,
            z: 7,
            nx: -1,
            ny: 0,
            nz: 0,
        };
        assert!(g.place_painting(b::PAINTING_SMALL, Some(hit)));
        assert_eq!(g.paintings.len(), 1);
        assert!(
            !g.place_block_state(8, 10, 7, b::STONE, 0),
            "a block was placed through a painting"
        );
        g.break_block(9, 10, 8);
        assert!(g.paintings.is_empty(), "the painting outlived its wall");
    }

    #[test]
    fn paintings_survive_a_save() {
        let mut g = Game::new(1);
        flat_ground(&mut g);
        g.player.mode = GameMode::Creative;
        wall(&mut g, 9, 10, 6, 6, 3);
        let hit = RayHit {
            x: 9,
            y: 10,
            z: 7,
            nx: -1,
            ny: 0,
            nz: 0,
        };
        assert!(g.place_painting(b::PAINTING_SMALL, Some(hit)));
        let loaded = Game::from_bytes(&g.to_bytes()).expect("reload");
        assert_eq!(loaded.paintings.len(), 1);
        let p = &loaded.paintings[0];
        assert_eq!(
            (p.x, p.y, p.z, p.dir, p.w, p.h, p.variant),
            (8, 10, 7, 0, 4, 2, 2)
        );
    }

    #[test]
    fn a_painting_needs_a_solid_wall_and_free_cells() {
        let mut g = Game::new(1);
        flat_ground(&mut g);
        g.player.mode = GameMode::Creative;
        let hit = RayHit {
            x: 9,
            y: 10,
            z: 8,
            nx: -1,
            ny: 0,
            nz: 0,
        };
        assert!(!g.place_painting(b::PAINTING_SMALL, Some(hit)), "no wall");
        wall(&mut g, 9, 10, 8, 1, 1);
        g.world.set_block(9, 11, 8, b::AIR);
        assert!(g.place_painting(b::PAINTING_SMALL, Some(hit)));
        assert_eq!((g.paintings[0].w, g.paintings[0].h), (1, 1));
        assert!(!g.place_painting(b::PAINTING_SMALL, Some(hit)), "overlap");
    }

    #[test]
    fn experience_orbs_fly_to_the_player_and_level_them_up() {
        let mut g = Game::new(1);
        flat_ground(&mut g);
        g.player.body.pos = v3(8.5, 10.0, 8.5);
        g.spawn_xp_orbs(v3(10.0, 10.5, 8.5), 3);
        assert_eq!(g.xp_orbs.len(), 3);
        for _ in 0..60 {
            g.tick(&Input::default());
        }
        assert_eq!(g.player.xp, 3, "orbs were not collected");
        assert!(g.xp_orbs.is_empty(), "collected orbs were left in the world");
    }

    #[test]
    fn distant_experience_orbs_still_fly_to_the_player() {
        let mut g = Game::new(1);
        flat_ground(&mut g);
        g.player.body.pos = v3(8.5, 10.0, 8.5);
        g.spawn_xp_orbs(v3(14.0, 10.5, 8.5), 3);
        for _ in 0..80 {
            g.tick(&Input::default());
        }
        assert_eq!(g.player.xp, 3, "orbs five blocks away were not collected");
        assert!(g.xp_orbs.is_empty());
    }

    #[test]
    fn experience_levels_grow_two_points_at_a_time() {
        let mut g = Game::new(1);
        assert_eq!(g.xp_progress(), (0, 0, 7));
        g.player.xp = 7;
        assert_eq!(g.xp_progress(), (1, 0, 9));
        g.player.xp = 20;
        assert_eq!(g.xp_progress(), (2, 4, 11));
        assert_eq!(g.xp_level(), 2);
    }

    #[test]
    fn a_bow_fires_stronger_the_longer_it_is_drawn() {
        let mut g = Game::new(1);
        flat_ground(&mut g);
        g.player.mode = GameMode::Survival;
        g.player.body.pos = v3(8.5, 10.0, 8.5);
        g.player.yaw = 0.0;
        g.player.pitch = 0.0;
        g.inventory.slots[0] = Stack::new(items::BOW, 1);
        g.inventory.slots[1] = Stack::new(items::ARROW, 8);
        g.inventory.selected = 0;
        let draw = Input {
            use_item: true,
            ..Input::default()
        };
        for _ in 0..20 {
            g.tick(&draw);
        }
        assert!(g.arrows.is_empty(), "the bow fired while still drawn");
        g.tick(&Input::default());
        assert_eq!(g.arrows.len(), 1, "releasing the bow fired nothing");
        let charged = g.arrows[0].vel.len();
        assert!(charged > 30.0, "a full draw was slow: {charged}");
        assert!(g.arrows[0].damage > 5.0);
        assert_eq!(g.inventory.count_of(items::ARROW), 7);

        // A tap still looses an arrow, but a weak one.
        g.tick(&draw);
        g.tick(&Input::default());
        assert_eq!(g.arrows.len(), 2);
        assert!(
            g.arrows[1].vel.len() < charged,
            "a tap was as strong as a full draw"
        );
    }

    #[test]
    fn a_survival_bow_needs_arrows_but_a_creative_one_does_not() {
        let mut g = Game::new(1);
        flat_ground(&mut g);
        g.player.mode = GameMode::Survival;
        g.player.body.pos = v3(8.5, 10.0, 8.5);
        g.inventory.slots[0] = Stack::new(items::BOW, 1);
        g.inventory.selected = 0;
        let draw = Input {
            use_item: true,
            ..Input::default()
        };
        for _ in 0..5 {
            g.tick(&draw);
        }
        g.tick(&Input::default());
        assert!(g.arrows.is_empty(), "a bow without arrows fired");

        g.player.mode = GameMode::Creative;
        for _ in 0..5 {
            g.tick(&draw);
        }
        g.tick(&Input::default());
        assert_eq!(g.arrows.len(), 1, "a creative bow still demanded arrows");
    }

    #[test]
    fn dispenser_contents_survive_a_save() {
        let mut g = Game::new(1);
        flat_ground(&mut g);
        g.world.set_block_state(
            7,
            10,
            8,
            b::DISPENSER,
            blocks::make_state(2, false, false),
        );
        let mut slots = Box::new([Stack::EMPTY; DISPENSER_SLOTS]);
        slots[4] = Stack::new(items::ARROW, 12);
        g.dispensers.insert((7, 10, 8), slots);
        let loaded = Game::from_bytes(&g.to_bytes()).expect("save reloads");
        assert_eq!(loaded.dispensers[&(7, 10, 8)][4].count, 12);
        assert_eq!(
            loaded.world.get_state(7, 10, 8) & blocks::STATE_DIR_MASK,
            2,
            "the dispenser lost its facing"
        );
    }

    #[test]
    fn holding_use_with_a_sword_blocks() {
        let mut g = Game::new(4242);
        g.player.mode = GameMode::Survival;
        g.inventory.slots[0] = Stack::new(items::SWORD_IRON, 1);
        g.inventory.selected = 0;
        g.tick(&Input {
            use_item: true,
            ..Input::default()
        });
        assert!(g.player.blocking, "a raised sword must block");
        g.tick(&Input::default());
        assert!(!g.player.blocking, "releasing use must lower the sword");
    }
}
