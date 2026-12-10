//! craft3ds: a Minecraft Beta 1.8-equivalent voxel game for the Nintendo 3DS.
//!
//! This file owns the application: service startup, the 20 Hz simulation loop,
//! chunk streaming inside a frame budget, the interface screens, and saving.

mod gfx;
mod ui;

use std::collections::{HashMap, HashSet};

use citro3d_sys as c3d;
use ctru::services::{
    apt::Apt,
    gfx::Gfx as CtruGfx,
    hid::{Hid, KeyPad},
};
use ctru_sys as sys;

use craft_core::math::{v3, Frustum};
use craft_core::blocks;
use craft_core::game::{ContainerKind, ContainerRef, Game, Input, OpenUi, Painting, TICK};
use craft_core::items;
use craft_core::mesh::{self, Vertex};
use craft_core::sim::{self, GameMode, MobKind};
use craft_core::world::{ChunkPos, SECTIONS};

use gfx::{Gfx, SectionBuf};
use ui::{Color, GREEN, PANEL, PANEL_LIGHT, RED, WHITE, YELLOW};

const SAVE_DIR: &str = "sdmc:/3ds/craft3ds";
/// Latched at boot when `nosave.txt` was present. Checking the file only at save
/// time was not enough: a verification emulator left running after the marker
/// was removed (a cleanup step) autosaved its test world over the player's save.
/// Once a process has started in no-save mode it stays in it for its lifetime.
static NO_SAVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
const SAVE_FILE: &str = "sdmc:/3ds/craft3ds/world.bin";
/// Headless load tests must never read or write the player's world: with
/// `altworld.txt` on the card the game uses this scratch file instead.
const ALT_SAVE_FILE: &str = "sdmc:/3ds/craft3ds/world.alt.bin";

fn save_file() -> &'static str {
    if std::path::Path::new("sdmc:/3ds/craft3ds/altworld.txt").exists() {
        ALT_SAVE_FILE
    } else {
        SAVE_FILE
    }
}
/// Transparent section meshes are stored with this offset added to `sy`.
const TRANSPARENT_OFFSET: u8 = 128;
/// Linear-memory budget for the section mesh cache.
///
/// The linear heap is only about 29 MB on this target. Caching every section of
/// the whole 7x7 chunk area used all of it, so a newly streamed section could
/// not be uploaded any more: the ground under the player stopped being drawn
/// while the already-uploaded horizon still showed grass. Keeping the cache
/// inside this budget leaves the rest of the heap to the game and to the next
/// section that needs a buffer.
const SECTION_BUDGET_KB: usize = 18 * 1024;

/// One line of `script.txt`: frame-driven input injection so a hidden emulator
/// run can drive the touch palette and the use action.
#[derive(Clone, Copy)]
enum ScriptCmd {
    Tap { frame: u32, x: f32, y: f32 },
    Aim { frame: u32, yaw: f32, pitch: f32 },
    At { frame: u32, x: f32, y: f32, z: f32 },
    Use { from: u32, to: u32 },
    Walk { from: u32, to: u32 },
    /// Turn the camera for a frame range, the way the D-pad does, so a session
    /// can look around by playing instead of being posed with `aim`.
    Look { from: u32, to: u32, dx: f32, dy: f32 },
    Attack { from: u32, to: u32 },
    Give { frame: u32, item: u16, count: u8 },
    Mode { frame: u32, creative: bool },
    /// Stand next to the nearest mob and look at it, so a scripted fight does
    /// not depend on where the wander AI happens to be.
    Stalk { frame: u32 },
    Save { frame: u32 },
    Shot { frame: u32 },
    /// Append a diagnostic line with the streaming counters: loaded chunks,
    /// unload and reload events, distinct reloaded chunk coordinates, memory and
    /// fails. Proves an unload/reload sweep by events instead of asserting it.
    Diag { frame: u32 },
    /// Dump every distinct chunk coordinate that has been regenerated after an
    /// unload, one per line, so the reload path is evidenced by coordinates.
    ReloadLog { frame: u32 },
    Check { frame: u32, x: i32, y: i32, z: i32 },
    FurnaceState { frame: u32, x: i32, y: i32, z: i32 },
    /// Fill a dispenser's first slot for a redstone test.
    DispenserFill {
        frame: u32,
        x: i32,
        y: i32,
        z: i32,
        item: u16,
        count: u8,
    },
    /// Dump experience, orbs, paintings and dispenser contents, so a scripted
    /// run can prove what the screen is showing.
    ContentDiag { frame: u32 },
    /// Dump boats and the riding flag, so a scripted run can prove a mount and
    /// track the hull across the water instead of inferring it from a picture.
    VehicleDiag { frame: u32 },
    /// Place a block with a state byte directly, so a headless run can show a
    /// shape in every orientation instead of aiming at its faces one by one.
    Set { frame: u32, x: i32, y: i32, z: i32, block: u16, state: u8 },
    /// Print a cell's block id, state byte and name.
    State { frame: u32, x: i32, y: i32, z: i32 },
    /// Dump the topmost block of every column in a rectangle: what the ground
    /// actually is, so a screenshot can be compared with the data instead of
    /// with the assumption that the ground is grass.
    TopMap { frame: u32, x0: i32, z0: i32, w: i32, h: i32 },
    /// Re-mesh one section, expand it the way the uploader does, and compare it
    /// byte for byte with the vertex data actually sitting in the buffer the
    /// draw will read. Separates "the wrong bytes were made or uploaded" from
    /// "the draw reads the wrong memory".
    Verify { frame: u32, cx: i32, cz: i32, sy: i32 },
    /// List, for every section around the player, whether it has blocks, a
    /// mesh and a draw. Tells a missing mesh apart from one painted over.
    SectionMap { frame: u32, radius: i32 },
    Proof { frame: u32 },
    /// Put the player where a new session starts, so a test does not inherit
    /// whatever hillside the last session happened to end on.
    Spawn { frame: u32 },
    /// Jump to a time of day (0.0..1.0), so a session can pass through night and
    /// day without waiting twenty real minutes per cycle.
    Tod { frame: u32, value: f32 },
    Done { frame: u32 },
}

fn load_script() -> Vec<ScriptCmd> {
    let mut out = Vec::new();
    let Ok(text) = std::fs::read_to_string(format!("{SAVE_DIR}/script.txt")) else {
        return out;
    };
    let num = |v: Option<&str>| v.and_then(|v| v.parse::<f32>().ok());
    for line in text.lines() {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let mut it = line.split_whitespace();
        let Some(cmd) = it.next() else { continue };
        let (a, b, c) = (num(it.next()), num(it.next()), num(it.next()));
        match (cmd, a, b, c) {
            ("tap", Some(f), Some(x), Some(y)) => out.push(ScriptCmd::Tap {
                frame: f as u32,
                x,
                y,
            }),
            ("aim", Some(f), Some(yaw), Some(pitch)) => out.push(ScriptCmd::Aim {
                frame: f as u32,
                yaw,
                pitch,
            }),
            ("use", Some(from), Some(to), _) => out.push(ScriptCmd::Use {
                from: from as u32,
                to: to as u32,
            }),
            ("walk", Some(from), Some(to), _) => out.push(ScriptCmd::Walk {
                from: from as u32,
                to: to as u32,
            }),
            ("look", Some(from), Some(to), Some(dx)) => out.push(ScriptCmd::Look {
                from: from as u32,
                to: to as u32,
                dx,
                dy: it.next().and_then(|v| v.parse().ok()).unwrap_or(0.0),
            }),
            ("attack", Some(from), Some(to), _) => out.push(ScriptCmd::Attack {
                from: from as u32,
                to: to as u32,
            }),
            ("give", Some(f), Some(item), Some(count)) => out.push(ScriptCmd::Give {
                frame: f as u32,
                item: item as u16,
                count: count as u8,
            }),
            ("mode", Some(f), Some(m), _) => out.push(ScriptCmd::Mode {
                frame: f as u32,
                creative: m >= 0.5,
            }),
            ("stalk", Some(f), _, _) => out.push(ScriptCmd::Stalk { frame: f as u32 }),
            ("save", Some(f), _, _) => out.push(ScriptCmd::Save { frame: f as u32 }),
            ("shot", Some(f), _, _) => out.push(ScriptCmd::Shot { frame: f as u32 }),
            ("set", Some(f), Some(x), Some(y)) => out.push(ScriptCmd::Set {
                frame: f as u32,
                x: x as i32,
                y: y as i32,
                z: it.next().and_then(|v| v.parse().ok()).unwrap_or(0),
                block: it.next().and_then(|v| v.parse().ok()).unwrap_or(0),
                state: it.next().and_then(|v| v.parse().ok()).unwrap_or(0),
            }),
            ("state", Some(f), Some(x), Some(y)) => out.push(ScriptCmd::State {
                frame: f as u32,
                x: x as i32,
                y: y as i32,
                z: it.next().and_then(|v| v.parse().ok()).unwrap_or(0),
            }),
            ("check", Some(f), Some(x), Some(y)) => out.push(ScriptCmd::Check {
                frame: f as u32,
                x: x as i32,
                y: y as i32,
                z: it.next().and_then(|v| v.parse().ok()).unwrap_or(0),
            }),
            ("fstate", Some(f), Some(x), Some(y)) => out.push(ScriptCmd::FurnaceState {
                frame: f as u32,
                x: x as i32,
                y: y as i32,
                z: it.next().and_then(|v| v.parse().ok()).unwrap_or(0),
            }),
            ("dfill", Some(f), Some(x), Some(y)) => out.push(ScriptCmd::DispenserFill {
                frame: f as u32,
                x: x as i32,
                y: y as i32,
                z: it.next().and_then(|v| v.parse().ok()).unwrap_or(0),
                item: it.next().and_then(|v| v.parse().ok()).unwrap_or(0),
                count: it.next().and_then(|v| v.parse().ok()).unwrap_or(0),
            }),
            ("cdiag", Some(f), _, _) => out.push(ScriptCmd::ContentDiag { frame: f as u32 }),
            ("verify", Some(f), Some(x), Some(z)) => out.push(ScriptCmd::Verify {
                frame: f as u32,
                cx: x as i32,
                cz: z as i32,
                sy: it.next().and_then(|v| v.parse().ok()).unwrap_or(0),
            }),
            ("sectionmap", Some(f), Some(r), _) => out.push(ScriptCmd::SectionMap {
                frame: f as u32,
                radius: r as i32,
            }),
            ("topmap", Some(f), Some(x), Some(z)) => out.push(ScriptCmd::TopMap {
                frame: f as u32,
                x0: x as i32,
                z0: z as i32,
                w: it.next().and_then(|v| v.parse().ok()).unwrap_or(16),
                h: it.next().and_then(|v| v.parse().ok()).unwrap_or(16),
            }),
            ("done", Some(f), _, _) => out.push(ScriptCmd::Done { frame: f as u32 }),
            ("at", Some(f), Some(x), Some(y)) => out.push(ScriptCmd::At {
                frame: f as u32,
                x,
                y,
                z: it.next().and_then(|v| v.parse().ok()).unwrap_or(0.0),
            }),
            ("spawn", Some(f), _, _) => out.push(ScriptCmd::Spawn { frame: f as u32 }),
            ("tod", Some(f), Some(t), _) => out.push(ScriptCmd::Tod {
                frame: f as u32,
                value: t,
            }),
            ("proof", Some(f), _, _) => out.push(ScriptCmd::Proof { frame: f as u32 }),
            ("diag", Some(f), _, _) => out.push(ScriptCmd::Diag { frame: f as u32 }),
            ("reloadlog", Some(f), _, _) => out.push(ScriptCmd::ReloadLog { frame: f as u32 }),
            ("bdiag", Some(f), _, _) => out.push(ScriptCmd::VehicleDiag { frame: f as u32 }),
            _ => {}
        }
    }
    out
}

/// Creative block palette: nine columns of finger-sized cells, five rows a page.
const PALETTE_COLS: usize = 9;
const PALETTE_PER_PAGE: usize = PALETTE_COLS * 5;
const PALETTE_CELL: f32 = 34.0;

fn palette_cell(i: usize) -> (f32, f32) {
    (
        4.0 + (i % PALETTE_COLS) as f32 * PALETTE_CELL,
        // Leave room for the tab row above the grid.
        42.0 + (i / PALETTE_COLS) as f32 * PALETTE_CELL,
    )
}

/// First block index of the last page, so a page always starts on a cell edge.
fn max_palette_scroll(total: usize) -> usize {
    total.saturating_sub(PALETTE_PER_PAGE) / PALETTE_COLS * PALETTE_COLS
}

/// Hit test for the nine-slot hotbar row drawn by the container screens.
fn hotbar_slot_at(x: f32, y: f32, y0: f32) -> Option<usize> {
    let cell = 32.0;
    let x0 = (gfx::BOTTOM_W as f32 - cell * 9.0) * 0.5;
    for i in 0..9 {
        let bx = x0 + i as f32 * cell;
        if x >= bx && x <= bx + 30.0 && y >= y0 && y <= y0 + 30.0 {
            return Some(i);
        }
    }
    None
}

const CREATIVE_TABS: [&str; 5] = ["BLOCKS", "TOOLS", "FOOD", "MATERIALS", "ARMOR"];

static TOOL_ITEMS: &[u16] = &[
    items::PICK_WOOD,
    items::PICK_STONE,
    items::PICK_IRON,
    items::PICK_GOLD,
    items::PICK_DIAMOND,
    items::AXE_WOOD,
    items::AXE_STONE,
    items::AXE_IRON,
    items::AXE_GOLD,
    items::AXE_DIAMOND,
    items::SHOVEL_WOOD,
    items::SHOVEL_STONE,
    items::SHOVEL_IRON,
    items::SHOVEL_DIAMOND,
    items::SHOVEL_GOLD,
    items::SWORD_WOOD,
    items::SWORD_STONE,
    items::SWORD_IRON,
    items::SWORD_GOLD,
    items::SWORD_DIAMOND,
    items::HOE_WOOD,
    items::HOE_STONE,
    items::HOE_IRON,
    items::HOE_GOLD,
    items::HOE_DIAMOND,
    items::SHEARS,
    items::FLINT_STEEL,
    items::BOW,
    items::ARROW,
];

static FOOD_ITEMS: &[u16] = &[
    items::APPLE,
    items::BREAD,
    items::PORKCHOP,
    items::COOKED_PORKCHOP,
    items::RAW_BEEF,
    items::STEAK,
    items::RAW_CHICKEN,
    items::COOKED_CHICKEN,
    items::ROTTEN_FLESH,
    items::MELON_SLICE,
    items::MUSHROOM_STEW,
    items::GOLDEN_APPLE,
    items::COOKIE,
    items::RAW_FISH,
    items::COOKED_FISH,
];

static MATERIAL_ITEMS: &[u16] = &[
    items::STICK,
    items::COAL,
    items::CHARCOAL,
    items::DIAMOND,
    items::IRON_INGOT,
    items::GOLD_INGOT,
    items::REDSTONE,
    items::CLAY_BALL,
    items::BRICK_ITEM,
    items::FLINT,
    items::BUCKET,
    items::WATER_BUCKET,
    items::LAVA_BUCKET,
    items::BONE,
    items::STRING,
    items::FEATHER,
    items::GUNPOWDER,
    items::SLIMEBALL,
    items::ENDER_PEARL,
    items::LEATHER,
    items::WHEAT_ITEM,
    items::SEEDS,
    items::BOWL,
    items::PAPER,
    items::BOOK,
    items::SUGAR,
    items::RECORD,
    items::MINECART,
    items::BOAT,
];

const ARMOR_ITEMS: &[u16] = &[
    items::HELMET_LEATHER, items::CHEST_LEATHER, items::LEGS_LEATHER, items::BOOTS_LEATHER,
    items::HELMET_CHAIN, items::CHEST_CHAIN, items::LEGS_CHAIN, items::BOOTS_CHAIN,
    items::HELMET_IRON, items::CHEST_IRON, items::LEGS_IRON, items::BOOTS_IRON,
    items::HELMET_GOLD, items::CHEST_GOLD, items::LEGS_GOLD, items::BOOTS_GOLD,
    items::HELMET_DIAMOND, items::CHEST_DIAMOND, items::LEGS_DIAMOND, items::BOOTS_DIAMOND,
];

fn creative_len(tab: usize) -> usize {
    match tab {
        0 => blocks::b::COUNT as usize - 1,
        1 => TOOL_ITEMS.len(),
        2 => FOOD_ITEMS.len(),
        3 => MATERIAL_ITEMS.len(),
        _ => ARMOR_ITEMS.len(),
    }
}

fn creative_item(tab: usize, index: usize) -> u16 {
    match tab {
        0 => (index + 1) as u16,
        1 => TOOL_ITEMS[index],
        2 => FOOD_ITEMS[index],
        3 => MATERIAL_ITEMS[index],
        _ => ARMOR_ITEMS[index],
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Screen {
    /// Title screen: continue the loaded world or start a new one.
    Menu,
    Play,
    Craft,
    /// Block palette shown in place of crafting in creative mode.
    Creative,
    Chest,
    Furnace,
    /// Nine-slot dispenser barrel.
    Dispenser,
    /// Text entry for a placed sign.
    Sign,
    Pause,
}

struct App {
    game: Game,
    gfx: Gfx,
    /// GPU buffers, keyed by (chunk x, chunk z, section y). Transparent meshes
    /// use `sy + TRANSPARENT_OFFSET`.
    sections: HashMap<(i32, i32, u8), SectionBuf>,
    /// Sections of dirty chunks still waiting to be rebuilt, so a chunk that
    /// does not fit in one frame's budget resumes where it stopped.
    pending: HashSet<(i32, i32, u8)>,
    /// Section keys drawn by the last frame, so memory pressure can evict
    /// buffers that are not on screen.
    drawn: HashSet<(i32, i32, u8)>,
    /// Frames left of a dig or place press started from a bottom-screen button.
    /// The shoulder buttons do the same thing on hardware; the touch buttons are
    /// what a player without a working R trigger can actually reach.
    touch_dig: u32,
    touch_place: u32,
    /// Chunk revision whose sections are already queued in `pending`.
    screen: Screen,
    /// New World asks for a second tap, so a stray touch cannot replace the
    /// loaded world and let autosave overwrite its save.
    menu_confirm: bool,
    radius: i32,
    craft_scroll: usize,
    craft_rows: Vec<ui::RecipeRow>,
    creative_scroll: usize,
    creative_tab: usize,
    /// Container whose screen is open, if any.
    container: Option<ContainerRef>,
    /// Sign being edited and its working text.
    sign_pos: Option<(i32, i32, i32)>,
    sign_text: String,
    last_time: u64,
    tick_accum: f32,
    fps: f32,
    show_debug: bool,
    autosave: f32,
    /// Set when the touch screen was released, so a tap fires once.
    touch_latch: bool,
    /// A place/use press waiting for the next game tick to pick it up.
    use_press: bool,
    /// Last touch the HID layer reported, recorded in the proof so a real
    /// emulator click can be told apart from the game ignoring it.
    last_touch: Option<(u32, f32, f32)>,
    keys: KeyPad,
    /// Raw circle-pad reading and the movement it produced, recorded so a drift
    /// with nothing pressed can be attributed to the pad or to the physics.
    pad_raw: (i16, i16),
    in_fwd: f32,
    in_str: f32,
    diag_timer: u32,
    gen_ms: u64,
    mesh_ms: u64,
    /// Frame phase timings, so a slow frame can be attributed instead of guessed.
    tick_ms: u64,
    draw_ms: u64,
    frame_ms: u64,
    rebuilds: u32,
    upload_fail: u32,
    /// Sections that could not be uploaded in any frame so far. A count that
    /// climbs is a linear-memory hole, not a meshing bug.
    fails_total: u32,
    /// Chunks marked dirty this frame, and sections waiting for a mesh: a
    /// queue that never drains shows up here as a steady count and a permanent
    /// mesh cost, with no block ever edited.
    dirty_marks: u32,
    dirty_marks_base: u32,
    test_mode: bool,
    /// Draw only the layout probe: corner markers at known coordinates.
    probe_mode: bool,
    /// Dump the LCD framebuffers to the SD card at a few fixed frames. Selected
    /// by creating `capture.txt`; lets a headless emulator run be inspected.
    capture: bool,
    /// Hold forward on the circle pad. Selected by creating `walk.txt`, so a
    /// headless capture can prove that input actually moves the player.
    walk: bool,
    /// Look input to add this frame, from a scripted `look` range.
    script_look: (f32, f32),
    frames: u32,
    /// Seconds since boot, for the double-tap detector (creative flight).
    clock: f32,
    jump_tap: f32,
    script: Vec<ScriptCmd>,
    script_use: bool,
    script_walk: bool,
    script_attack: bool,
    script_use_frames: u32,
    /// A dump that read the undrawn LCD buffer, to try again next frame.
    retry_dump: Option<u32>,
    dump_retries: u8,
}

impl App {
    fn new() -> App {
        // Latch the no-save decision before any world is loaded, so deleting the
        // marker later cannot re-enable autosaves within this process.
        NO_SAVE.store(
            std::fs::metadata(format!("{SAVE_DIR}/nosave.txt")).is_ok(),
            std::sync::atomic::Ordering::Relaxed,
        );
        let seed = unsafe { (sys::osGetTime() as u64) ^ 0x5DEECE66D };
        // A hidden check can boot a world by its seed instead of the save, so a
        // run can happen in the player's world without touching their save.
        // Pair it with `nosave.txt`, which `save_game` honours.
        let seed_override = std::fs::read_to_string(format!("{SAVE_DIR}/seed.txt"))
            .ok()
            .and_then(|s| s.trim().parse::<u64>().ok());
        let mut game = match seed_override {
            Some(s) => Game::new(s),
            None => load_game().unwrap_or_else(|| Game::new(seed)),
        };
        if game.player.dead {
            // A world saved at the moment of death must not load into a corpse:
            // the player would spawn unable to mine or place, with no obvious
            // way back into the game.
            game.respawn();
        }
        // `creative.txt` starts a session in creative mode with the block palette
        // open, mirroring the capture/walk markers used for headless checks.
        let creative_start = std::fs::metadata(format!("{SAVE_DIR}/creative.txt")).is_ok();
        if creative_start {
            game.player.mode = GameMode::Creative;
            game.player.flying = true;
        }
        // Survival is not shippable yet: there is no way to earn gear, and dying
        // only ends the session. Every world, including saves written by an
        // earlier build, opens in creative so nothing can kill the player.
        game.player.mode = GameMode::Creative;
        let mode = std::fs::read_to_string("sdmc:/3ds/craft3ds/mode.txt")
            .map(|s| s.trim().to_ascii_lowercase())
            .unwrap_or_default();
        let test_mode = mode == "tri";
        let probe_mode = mode == "probe";
        let capture = std::fs::metadata(format!("{SAVE_DIR}/capture.txt")).is_ok();
        let walk = std::fs::metadata(format!("{SAVE_DIR}/walk.txt")).is_ok();
        // A headless run must start in Play: a title screen would eat its first
        // taps. It asks for that with `skipmenu.txt`. A script, seed or capture
        // file used to suppress the title too, but leftover harness files on a
        // player's card made the menu look missing, so they no longer do.
        let skip_title = std::fs::metadata(format!("{SAVE_DIR}/skipmenu.txt")).is_ok();
        let start_screen = if !skip_title {
            Screen::Menu
        } else if creative_start {
            Screen::Creative
        } else {
            Screen::Play
        };
        let gfx = Gfx::new(test_mode);
        diag(&format!(
            "boot seed {} linear_kb {} {}",
            game.seed,
            unsafe { sys::linearSpaceFree() } / 1024,
            gfx.info
        ));
        App {
            gfx,
            game,
            sections: HashMap::new(),
            pending: HashSet::new(),
            drawn: HashSet::new(),
            touch_dig: 0,
            touch_place: 0,
            screen: start_screen,
            menu_confirm: false,
            radius: 3,
            craft_scroll: 0,
            craft_rows: Vec::new(),
            creative_scroll: 0,
            creative_tab: 0,
            container: None,
            sign_pos: None,
            sign_text: String::new(),
            last_time: gfx::ticks(),
            tick_accum: 0.0,
            fps: 0.0,
            show_debug: false,
            autosave: 0.0,
            touch_latch: false,
            use_press: false,
            last_touch: None,
            pad_raw: (0, 0),
            in_fwd: 0.0,
            in_str: 0.0,
            keys: KeyPad::empty(),
            diag_timer: 0,
            gen_ms: 0,
            mesh_ms: 0,
            tick_ms: 0,
            draw_ms: 0,
            frame_ms: 0,
            rebuilds: 0,
            upload_fail: 0,
            fails_total: 0,
            dirty_marks: 0,
            dirty_marks_base: 0,
            test_mode,
            probe_mode,
            capture,
            walk,
            frames: 0,
            clock: 0.0,
            jump_tap: -10.0,
            script: load_script(),
            script_use: false,
            script_walk: false,
            script_look: (0.0, 0.0),
            script_attack: false,
            script_use_frames: 0,
            retry_dump: None,
            dump_retries: 0,
        }
    }

    fn frame(&mut self, hid: &mut Hid) {
        self.frames = self.frames.wrapping_add(1);
        let now = gfx::ticks();
        let dt_us = gfx::ticks_to_us(now.saturating_sub(self.last_time));
        self.last_time = now;
        let dt = (dt_us as f32 / 1_000_000.0).min(0.1);
        self.clock += dt;
        if dt > 0.0 {
            self.fps = self.fps * 0.9 + (1.0 / dt) * 0.1;
        }

        let keys = hid.keys_held();
        let down = hid.keys_down();
        self.keys = keys;

        // Beta creative: double-tapping jump toggles flight, so the same mode can
        // walk on the ground or fly.
        if down.contains(KeyPad::A) && self.game.player.mode == GameMode::Creative {
            if self.clock - self.jump_tap < 0.32 {
                self.game.player.flying = !self.game.player.flying;
                self.game
                    .message(if self.game.player.flying { "Flying" } else { "Walking" });
                self.jump_tap = -10.0;
            } else {
                self.jump_tap = self.clock;
            }
        }

        if down.contains(KeyPad::START) {
            // START resumes, opens the pause menu, or starts the game from the
            // title. On the title it must not drop into an empty pause menu.
            self.screen = match self.screen {
                Screen::Menu | Screen::Pause => Screen::Play,
                _ => Screen::Pause,
            };
        }
        if down.contains(KeyPad::SELECT) {
            // Survival is not playable yet, so the mode switch only exists for a
            // session started with `survival.txt` (the test harness). A player
            // cannot drop into a mode where they can die by pressing a button;
            // scripts still reach survival through the `mode` command.
            let allowed = std::fs::metadata(format!("{SAVE_DIR}/survival.txt")).is_ok();
            if self.game.player.mode == GameMode::Creative {
                // Pick-block: copy the block under the crosshair into the
                // selected slot, like the creative palette does.
                let hit = sim::raycast(
                    &self.game.world,
                    self.game.player.eye(),
                    self.game.player.look_dir(),
                    5.0,
                );
                if let Some(h) = hit {
                    let id = self.game.world.get_block(h.x, h.y, h.z);
                    if id != blocks::b::AIR {
                        self.game
                            .creative_give(id, items::max_stack(id).max(1));
                        self.game.message("Picked block");
                    }
                }
            } else if allowed {
                let mode = if self.game.player.mode == GameMode::Creative {
                    GameMode::Survival
                } else {
                    GameMode::Creative
                };
                self.game.player.mode = mode;
                self.game.player.flying = mode == GameMode::Creative;
                self.game.message(match mode {
                    GameMode::Creative => "Creative mode",
                    GameMode::Survival => "Survival mode",
                });
            }
        }
        if down.contains(KeyPad::Y) {
            self.show_debug = !self.show_debug;
        }
        // The inventory is on a button as well as the bottom screen's
        // Items/Craft button: the palette is the one screen reached by replaying
        // Minecraft's inventory key, and X was the only pad button with nothing
        // on it. Pressing it again closes the screen it opened.
        if down.contains(KeyPad::X) {
            match self.screen {
                Screen::Play => self.open_inventory(),
                Screen::Creative | Screen::Craft => self.screen = Screen::Play,
                Screen::Chest | Screen::Furnace | Screen::Dispenser => self.close_container(),
                Screen::Sign => self.finish_sign(),
                Screen::Pause | Screen::Menu => {}
            }
        }

        // Scripted input: taps, aims and one-shot actions fire on their frame;
        // `use`, `walk` and `attack` hold an input across a frame range.
        self.script_use = false;
        self.script_walk = false;
        self.script_attack = false;
        self.script_look = (0.0, 0.0);
        for i in 0..self.script.len() {
            match self.script[i] {
                ScriptCmd::Tap { frame, x, y } if frame == self.frames => {
                    self.handle_touch(x, y);
                }
                ScriptCmd::Aim { frame, yaw, pitch } if frame == self.frames => {
                    self.game.player.yaw = yaw;
                    self.game.player.pitch = pitch;
                }
                ScriptCmd::Spawn { frame } if frame == self.frames => {
                    self.game.respawn();
                }
                ScriptCmd::Tod { frame, value } if frame == self.frames => {
                    self.game.time_of_day = value.rem_euclid(1.0);
                    self.game.update_daylight();
                }
                ScriptCmd::At { frame, x, y, z } if frame == self.frames => {
                    let body = &mut self.game.player.body;
                    body.pos = v3(x, y, z);
                    body.vel = v3(0.0, 0.0, 0.0);
                }
                ScriptCmd::Look { from, to, dx, dy } if self.frames >= from && self.frames <= to => {
                    self.script_look.0 += dx;
                    self.script_look.1 += dy;
                }
                ScriptCmd::Use { from, to } if self.frames >= from && self.frames <= to => {
                    self.script_use = true;
                    self.script_use_frames += 1;
                }
                ScriptCmd::Walk { from, to } if self.frames >= from && self.frames <= to => {
                    self.script_walk = true;
                }
                ScriptCmd::Attack { from, to } if self.frames >= from && self.frames <= to => {
                    self.script_attack = true;
                }
                ScriptCmd::Give { frame, item, count } if frame == self.frames => {
                    self.game.creative_give(item, count);
                }
                ScriptCmd::Mode { frame, creative } if frame == self.frames => {
                    self.game.player.mode = if creative {
                        GameMode::Creative
                    } else {
                        GameMode::Survival
                    };
                    self.game.player.flying = creative;
                }
                ScriptCmd::Stalk { frame } if frame == self.frames => {
                    let at = self.game.player.body.pos;
                    let mut best: Option<([f32; 3], f32)> = None;
                    for e in &self.game.entities {
                        if !e.alive {
                            continue;
                        }
                        let d = e.body.pos.sub(at).len();
                        if best.map(|(_, bd)| d < bd).unwrap_or(true) {
                            best = Some(([e.body.pos.x, e.body.pos.y, e.body.pos.z], d));
                        }
                    }
                    if let Some((pos, _)) = best {
                        self.game.player.body.pos = v3(pos[0] + 2.2, pos[1], pos[2]);
                        self.game.player.body.vel = v3(0.0, 0.0, 0.0);
                        let target = v3(pos[0], pos[1] + 0.9, pos[2]);
                        let eye = self.game.player.eye();
                        let d = target.sub(eye);
                        let h = (d.x * d.x + d.z * d.z).sqrt();
                        self.game.player.yaw = d.z.atan2(d.x);
                        self.game.player.pitch = d.y.atan2(h);
                    }
                }
                ScriptCmd::Save { frame } if frame == self.frames => {
                    save_game(&self.game);
                    self.game.dirty_save = false;
                    self.game.message("World saved");
                }
                _ => {}
            }
        }

        if keys.contains(KeyPad::TOUCH) {
            let (tx, ty) = hid.touch_position();
            self.last_touch = Some((self.frames, tx as f32, ty as f32));
            if !self.touch_latch {
                self.touch_latch = true;
                self.handle_touch(tx as f32, ty as f32);
            }
        } else {
            self.touch_latch = false;
        }

        // A tap can begin and end between two HID scans, and a frame can run no
        // game tick at all, so a press edge is latched until a tick picks it up.
        // Without this a quick tap of place is dropped and building feels like
        // it only answers every other press.
        let use_edge = if self.game.player.mode == GameMode::Creative {
            down.contains(KeyPad::B)
        } else {
            down.contains(KeyPad::R) && !keys.contains(KeyPad::DPAD_DOWN)
        };
        if self.screen == Screen::Play && use_edge {
            self.use_press = true;
        }

        let phase = gfx::ticks();
        if self.screen == Screen::Play {
            let input = self.read_input(hid, keys);
            self.tick_accum += dt;
            let mut steps = 0;
            while self.tick_accum >= TICK && steps < 4 {
                // The latched tap rides on the first tick that runs; after that
                // only a key still held keeps using.
                let mut tick_input = input;
                if self.use_press {
                    tick_input.use_item = true;
                    self.use_press = false;
                }
                self.game.tick(&tick_input);
                self.tick_accum -= TICK;
                steps += 1;
            }
            if steps == 4 {
                self.tick_accum = 0.0;
            }
        } else {
            self.game.time_of_day =
                (self.game.time_of_day + dt / (craft_core::game::DAY_TICKS * TICK)).fract();
            self.game.update_daylight();
            // Keep furnaces and fuses alive behind a container or crafting
            // screen; the player and mobs stay paused with the UI. The pause
            // menu itself still freezes everything.
            if matches!(
                self.screen,
                Screen::Chest | Screen::Furnace | Screen::Dispenser | Screen::Craft
            ) {
                self.game.tick_background(dt);
            }
        }

        // An interaction may have asked for a screen (a chest, a furnace or a
        // crafting table). Open it on the frame the use press landed, not on the
        // next one.
        if self.screen == Screen::Play {
            if let Some(ui) = self.game.take_open_ui() {
                match ui {
                    OpenUi::Crafting => {
                        self.craft_rows = ui::recipe_rows(&self.game.inventory);
                        self.craft_scroll = 0;
                        self.screen = Screen::Craft;
                    }
                    OpenUi::Container(c) => {
                        self.container = Some(c);
                        self.screen = match c.kind {
                            ContainerKind::Chest => Screen::Chest,
                            ContainerKind::Furnace => Screen::Furnace,
                            ContainerKind::Dispenser => Screen::Dispenser,
                        };
                    }
                    OpenUi::Sign { x, y, z } => {
                        self.sign_pos = Some((x, y, z));
                        self.sign_text = self.game.sign_text(x, y, z).to_string();
                        self.screen = Screen::Sign;
                    }
                }
            }
        }

        for i in 0..self.script.len() {
            match self.script[i] {
                ScriptCmd::Proof { frame } if frame == self.frames => self.write_proof(),
                ScriptCmd::Diag { frame } if frame == self.frames => {
                    let line = self.diag_line();
                    self.proof_append(&line);
                }
                ScriptCmd::VehicleDiag { frame } if frame == self.frames => {
                    for (i, b) in self.game.boats.iter().enumerate() {
                        self.proof_append(&format!(
                            "boat {i} {:.2} {:.2} {:.2} yaw {:.2}\n",
                            b.pos.x, b.pos.y, b.pos.z, b.yaw
                        ));
                    }
                    for (i, c) in self.game.minecarts.iter().enumerate() {
                        self.proof_append(&format!(
                            "cart {i} {:.2} {:.2} {:.2} axis {} speed {:.2}\n",
                            c.pos.x, c.pos.y, c.pos.z, c.axis, c.speed
                        ));
                    }
                    self.proof_append(&format!(
                        "riding {} boat {} count {}\n",
                        self.game.riding.is_some(),
                        self.game.riding_boat.is_some(),
                        self.game.boats.len()
                    ));
                }
                ScriptCmd::ReloadLog { frame } if frame == self.frames => {
                    let coords = self.game.reloaded_coords();
                    let mut out = String::new();
                    for p in &coords {
                        out.push_str(&format!("reload {} {}\n", p.0, p.1));
                    }
                    out.push_str(&format!("reload_total {}\n", coords.len()));
                    self.proof_append(&out);
                }
                ScriptCmd::Check { frame, x, y, z } if frame == self.frames => {
                    let id = self.game.world.get_block(x, y, z);
                    self.proof_append(&format!("check {x} {y} {z} {id}\n"));
                }
                ScriptCmd::DispenserFill {
                    frame,
                    x,
                    y,
                    z,
                    item,
                    count,
                } if frame == self.frames => {
                    self.game.fill_dispenser(x, y, z, item, count);
                    self.proof_append(&format!(
                        "dfill {x} {y} {z} {item} {count}\n"
                    ));
                }
                ScriptCmd::ContentDiag { frame } if frame == self.frames => {
                    let (level, into, need) = self.game.xp_progress();
                    let mut out = format!(
                        "xp {} level {} into {} need {} orbs {} paintings {} arrows {}\n",
                        self.game.player.xp,
                        level,
                        into,
                        need,
                        self.game.xp_orbs.len(),
                        self.game.paintings.len(),
                        self.game.arrows.len()
                    );
                    for (i, o) in self.game.xp_orbs.iter().enumerate() {
                        out.push_str(&format!(
                            "orb {i} {:.2} {:.2} {:.2} amount {}\n",
                            o.pos.x, o.pos.y, o.pos.z, o.amount
                        ));
                    }
                    for (i, p) in self.game.paintings.iter().enumerate() {
                        out.push_str(&format!(
                            "painting {i} {} {} {} dir {} w {} h {} variant {}\n",
                            p.x, p.y, p.z, p.dir, p.w, p.h, p.variant
                        ));
                    }
                    for ((x, y, z), slots) in &self.game.dispensers {
                        if let Some(s) = slots.iter().find(|s| !s.is_empty()) {
                            out.push_str(&format!(
                                "dispenser {x} {y} {z} item {} count {}\n",
                                s.item, s.count
                            ));
                        }
                    }
                    for (i, a) in self.game.arrows.iter().enumerate() {
                        out.push_str(&format!(
                            "arrow {i} {:.2} {:.2} {:.2} vel {:.1}\n",
                            a.pos.x, a.pos.y, a.pos.z, a.vel.len()
                        ));
                    }
                    self.proof_append(&out);
                }
                ScriptCmd::FurnaceState { frame, x, y, z } if frame == self.frames => {
                    if let Some(f) = self.game.furnaces.get(&(x, y, z)) {
                        self.proof_append(&format!(
                            "fstate {x} {y} {z} burn {:.2} max {:.2} cook {:.2} in {}x{} fuel {}x{} out {}x{}\n",
                            f.burn, f.burn_max, f.cook,
                            f.input.item, f.input.count, f.fuel.item, f.fuel.count,
                            f.output.item, f.output.count
                        ));
                    } else {
                        self.proof_append(&format!("fstate {x} {y} {z} missing\n"));
                    }
                }
                ScriptCmd::Set {
                    frame,
                    x,
                    y,
                    z,
                    block,
                    state,
                } if frame == self.frames => {
                    self.game.world.set_block_state(x, y, z, block, state);
                    // Removing a support used to leave the old shadow behind,
                    // which made a clean test platform look like missing ground.
                    if block == 0 {
                        self.game.relight_block(x, y, z);
                    }
                    // A scripted edit is a player-like edit: let liquids beside
                    // it react, otherwise a source placed by the harness never
                    // starts flowing. Build-only stone edits would otherwise
                    // queue thousands of dry cells and slow the run down.
                    let mut wet = blocks::is_liquid(block);
                    for (dx, dy, dz) in [(1, 0, 0), (-1, 0, 0), (0, 1, 0), (0, -1, 0), (0, 0, 1), (0, 0, -1)] {
                        if blocks::is_liquid(self.game.world.get_block(x + dx, y + dy, z + dz)) {
                            wet = true;
                        }
                    }
                    if wet {
                        self.game.schedule_fluids_around(x, y, z);
                    }
                }
                ScriptCmd::State { frame, x, y, z } if frame == self.frames => {
                    let id = self.game.world.get_block(x, y, z);
                    let state = self.game.world.get_state(x, y, z);
                    let name = craft_core::blocks::def(id).name;
                    self.proof_append(&format!("state {x} {y} {z} {id} {state} {name}\n"));
                }
                ScriptCmd::TopMap { frame, x0, z0, w, h } if frame == self.frames => {
                    let mut out = String::new();
                    for z in z0..z0 + h {
                        for x in x0..x0 + w {
                            let mut col = String::new();
                            for y in (0..craft_core::world::CHUNK_H as i32).rev() {
                                let id = self.game.world.get_block(x, y, z);
                                if id != 0 {
                                    let sky = self.game.world.sky_light(x, y + 1, z);
                                    let name = craft_core::blocks::def(id).name;
                                    col = format!("top {x} {z} {y} {id} {sky} {name}\n");
                                    break;
                                }
                            }
                            out.push_str(&col);
                        }
                    }
                    self.proof_append(&out);
                }
                ScriptCmd::Verify { frame, cx, cz, sy } if frame == self.frames => {
                    let report = self.verify_section(cx, cz, sy);
                    self.proof_append(&report);
                }
                ScriptCmd::SectionMap { frame, radius } if frame == self.frames => {
                    let report = self.section_map(radius);
                    self.proof_append(&report);
                }
                ScriptCmd::Done { frame } if frame == self.frames => {
                    self.proof_append(&format!("done {frame}\n"));
                }
                _ => {}
            }
        }

        self.tick_ms = gfx::ticks_to_us(gfx::ticks().saturating_sub(phase)) / 1000;
        if !self.test_mode && self.screen != Screen::Menu {
            self.stream();
        }
        let draw_start = gfx::ticks();
        self.render();
        self.draw_ms = gfx::ticks_to_us(gfx::ticks().saturating_sub(draw_start)) / 1000;
        self.frame_ms = dt_us / 1000;
        let mut want_dump = self.capture && matches!(self.frames, 60 | 180 | 360);
        // `shot` dumps any scripted frame, which is how a play session is
        // captured where the action happened instead of at three fixed frames.
        for i in 0..self.script.len() {
            if let ScriptCmd::Shot { frame } = self.script[i] {
                if frame == self.frames {
                    want_dump = true;
                }
            }
        }
        // The display transfer rotates through two LCD buffers, and
        // `gfxGetFramebuffer` can hand back the one that was never drawn (a flat
        // clear colour). Retry on the next frame, which reads the other buffer.
        if let Some(frame) = self.retry_dump.take() {
            std::thread::sleep(std::time::Duration::from_millis(20));
            if dump_frame(frame) && self.dump_retries < 3 {
                self.dump_retries += 1;
                self.retry_dump = Some(frame);
            }
        }
        if want_dump {
            std::thread::sleep(std::time::Duration::from_millis(20));
            self.dump_retries = 0;
            if dump_frame(self.frames) {
                self.retry_dump = Some(self.frames);
            }
        }

        self.diag_timer += 1;
        if self.diag_timer >= 30 {
            self.diag_timer = 0;
            let st = &self.gfx.stats;
            let p = self.game.player.body.pos;
            let eye = self.game.player.eye();
            let d = self.game.player.look_dir();
            let (bx, by, bz) = (p.x as i32, p.y as i32, p.z as i32);
            let mut column = String::new();
            for y in (by - 3)..=(by + 4) {
                column.push_str(&format!(
                    "{}:{}, ",
                    y,
                    self.game.world.get_block(bx, y, bz)
                ));
            }
            let hit = sim::raycast(&self.game.world, eye, d, 6.0)
                .map(|h| format!("{:.2}", (h.x as f32 - eye.x) * d.x + (h.y as f32 - eye.y) * d.y + (h.z as f32 - eye.z) * d.z))
                .unwrap_or_else(|| "none".to_string());
            let mut stats_line = format!(
                "fps {} sections {} drawn {} tris {} linear_kb {} sec_kb {} chunks {} dirty {} gen_ms {} mesh_ms {} tick_ms {} draw_ms {} frame_ms {} rebuilds {} fail {} fails {} use {} {} {} bk {} pl {} | pos {:.1} {:.1} {:.1} eye {:?} dir {:.2} {:.2} {:.2} sky {} light {} ground {} nether {} end {} seed {} col {} hit {} hp {:.0} dead {} pad {} {} in {:.2} {:.2} vel {:.2} {:.2} {:.2} | {}",
                self.fps as i32,
                self.sections.len(),
                st.sections,
                st.triangles,
                unsafe { sys::linearSpaceFree() } / 1024,
                self.sections.values().map(|b| b.bytes()).sum::<usize>() / 1024,
                self.game.world.loaded_count(),
                self.game.world.chunks.values().filter(|c| c.dirty).count(),
                self.gen_ms,
                self.mesh_ms,
                self.tick_ms,
                self.draw_ms,
                self.frame_ms,
                self.rebuilds,
                self.upload_fail,
                self.fails_total,
                self.game.stats.use_frames,
                self.game.stats.use_calls,
                self.game.stats.use_fail,
                self.game.stats.blocks_broken,
                self.game.stats.blocks_placed,
                p.x,
                p.y,
                p.z,
                self.game
                    .world
                    .get_block(eye.x as i32, eye.y as i32, eye.z as i32),
                d.x,
                d.y,
                d.z,
                self.game.daylight as i32,
                self.game.world.sky_light(p.x as i32, p.y as i32 + 1, p.z as i32),
                self.game.player.on_ground,
                self.game.in_nether,
                self.game.in_end,
                self.game.seed,
                column,
                hit,
                self.game.player.health,
                self.game.player.dead,
                self.pad_raw.0,
                self.pad_raw.1,
                self.in_fwd,
                self.in_str,
                self.game.player.body.vel.x,
                self.game.player.body.vel.y,
                self.game.player.body.vel.z,
                self.gfx.info,
            );
            // Which sections still want a mesh, and which chunks keep asking:
            // a queue that never drains shows up here as a steady count and a
            // permanent mesh cost, with no block ever edited.
            // Sections still waiting for a mesh, and chunks marked dirty this
            // frame: a queue that never drains shows up here as a steady count
            // and a permanent mesh cost, with no block ever edited.
            stats_line.push_str(&format!(
                " pend {} marks {}",
                self.pending.len(),
                self.dirty_marks
            ));
            // Entities as kind@position: a mob drawn on top of the camera is
            // the difference between "a squid is right here" and "the renderer
            // is drawing something that is not in the world".
            let mut by_dist: Vec<(f32, String)> = self
                .game
                .entities
                .iter()
                .map(|e| {
                    let p = e.body.pos;
                    let q = self.game.player.body.pos;
                    let d = (p.x - q.x).powi(2) + (p.y - q.y).powi(2) + (p.z - q.z).powi(2);
                    (d, format!("{:?}@{:.1},{:.1},{:.1}", e.kind, p.x, p.y, p.z))
                })
                .collect();
            by_dist.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
            let ents: Vec<String> = by_dist.into_iter().take(3).map(|v| v.1).collect();
            stats_line.push_str(&format!(" ents [{}]", ents.join(" ")));
            stats_line.push_str(&format!(
                " | proj verts {} drawn {} w3 {:.3} {:.3} {:.3} {:.3}",
                st.proj_verts, st.proj_drawn,
                self.gfx.pv_dbg()[3], self.gfx.pv_dbg()[7], self.gfx.pv_dbg()[11], self.gfx.pv_dbg()[15]
            ));
            diag(&stats_line);

            let (mut fw, mut fh) = (0u16, 0u16);
            unsafe {
                sys::gfxGetFramebuffer(sys::GFX_TOP, sys::GFX_LEFT, &mut fw, &mut fh);
            }
            // Frame format probe: which pixel format the LCD actually uses, and
            // the real framebuffer dimensions citro3d must be told about.
            let probe = format!(
                "fmt_top {} fmt_bot {} fb {}x{} frame_ok {} target_ok {} draws {}",
                unsafe { sys::gfxGetScreenFormat(sys::GFX_TOP) },
                unsafe { sys::gfxGetScreenFormat(sys::GFX_BOTTOM) },
                fw,
                fh,
                self.gfx.stats.frame_ok,
                self.gfx.stats.target_ok,
                self.gfx.stats.draws
            );
            let _ = std::fs::write(format!("{SAVE_DIR}/fmt.txt"), probe);
        }

        self.autosave += dt;
        if self.autosave > 60.0 {
            self.autosave = 0.0;
            if self.game.dirty_save {
                save_game(&self.game);
                self.game.dirty_save = false;
            }
        }
    }

    /// The fields that make chunk streaming observable: how many chunks are
    /// loaded right now, how many unloads and reloads this session has done,
    /// how many distinct chunk coordinates came back after an unload, and the
    /// memory the retention store uses.
    fn diag_line(&self) -> String {
        let p = self.game.player.body.pos;
        let e = self.game.player.eye();
        let eye_block = self.game.world.get_block(e.x as i32, e.y as i32, e.z as i32);
        let dim = if self.game.in_end {
            "end"
        } else if self.game.in_nether {
            "nether"
        } else {
            "over"
        };
        format!(
            "diag frame {} dim {} eye_block {} pos {:.2} {:.2} {:.2} chunks {} unloads {} reloads {} rlcoords {} detached {} detached_kb {} fails {} fails_total {} pend {} rebuilds {} mesh_ms {} cache_n {} cap_kb {} linear_kb {} sec_kb {}\n",
            self.frames,
            dim,
            eye_block,
            p.x,
            p.y,
            p.z,
            self.game.world.loaded_count(),
            self.game.unload_events,
            self.game.reload_events,
            self.game.reload_count(),
            self.game.detached_len(),
            self.game.detached_bytes() / 1024,
            self.upload_fail,
            self.fails_total,
            self.pending.len(),
            self.rebuilds,
            self.mesh_ms,
            self.sections.len(),
            SECTION_BUDGET_KB,
            unsafe { sys::linearSpaceFree() } / 1024,
            self.sections.values().map(|b| b.bytes()).sum::<usize>() / 1024,
        )
    }

    fn proof_append(&self, line: &str) {
        use std::io::Write;
        let _ = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(format!("{SAVE_DIR}/proof.txt"))
            .map(|mut f| {
                let _ = f.write_all(line.as_bytes());
            });
    }

    fn nearest_entity(&self) -> Option<&craft_core::sim::Entity> {
        let p = self.game.player.body.pos;
        self.game
            .entities
            .iter()
            .filter(|e| e.alive)
            .min_by(|a, b| {
                let da = a.body.pos.sub(p).len();
                let db = b.body.pos.sub(p).len();
                da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
            })
    }

    /// Record what a headless run must prove, appending to `proof.txt`.
    fn write_proof(&self) {
        let held = self.game.inventory.held();
        let p = self.game.player.body.pos;
        let screen = match self.screen {
            Screen::Menu => "menu",
            Screen::Play => "play",
            Screen::Craft => "craft",
            Screen::Creative => "palette",
            Screen::Chest => "chest",
            Screen::Furnace => "furnace",
            Screen::Dispenser => "dispenser",
            Screen::Sign => "sign",
            Screen::Pause => "pause",
        };
        let mut line = format!(
            "frame {} ticks {} screen {} slot {} item {} count {} scroll {} broken {} placed {}",
            self.frames,
            self.game.stats.ticks,
            screen,
            self.game.inventory.selected,
            held.item,
            held.count,
            self.creative_scroll,
            self.game.stats.blocks_broken,
            self.game.stats.blocks_placed,
        );
        line.push_str(&format!(
            " use_frames {} aim {:.2} {:.2} pos {:.2} {:.2} {:.2} hp {:.1} ground {}",
            self.script_use_frames,
            self.game.player.yaw,
            self.game.player.pitch,
            p.x,
            p.y,
            p.z,
            self.game.player.health,
            self.game.player.on_ground,
        ));
        // A dropped UI draw leaves the HUD missing, so every proof records it.
        line.push_str(&format!(" ui_drops {}", self.gfx.stats.dropped));
        match self.last_touch {
            Some((f, x, y)) => line.push_str(&format!(" touch {f} {x:.0} {y:.0}")),
            None => line.push_str(" touch -"),
        }
        line.push_str(&format!(" mode {}", match self.game.player.mode {
            GameMode::Creative => "creative",
            GameMode::Survival => "survival",
        }));
        line.push_str(&format!(" inv"));
        for (i, s) in self.game.inventory.slots.iter().enumerate() {
            if !s.is_empty() {
                line.push_str(&format!(" {}:{}x{}", i, s.item, s.count));
            }
        }
        line.push_str(&format!(
            " mobs {} killed {} steps {} tod {:.4}",
            self.game.entities.len(),
            self.game.stats.mobs_killed,
            self.game.stats.mob_steps,
            self.game.time_of_day
        ));
        if let Some(e) = self.nearest_entity() {
            line.push_str(&format!(
                " nearest {} {:.1} {:.1} {:.1} hp {:.1}/{:.1}",
                e.kind.name(),
                e.body.pos.x,
                e.body.pos.y,
                e.body.pos.z,
                e.health,
                e.kind.health()
            ));
        }
        if let Some(e) = self.game.entities.iter().filter(|e| e.alive).min_by_key(|e| e.id) {
            line.push_str(&format!(
                " track {} {} {:.1} {:.1} {:.1} hp {:.1}/{:.1}",
                e.id,
                e.kind.name(),
                e.body.pos.x,
                e.body.pos.y,
                e.body.pos.z,
                e.health,
                e.kind.health()
            ));
        }
        if let Some((x, y, z, id)) = self.game.last_placed {
            line.push_str(&format!(" placed_at {x} {y} {z} {id}"));
        }
        if let Some((x, y, z)) = self.game.last_target {
            // The id and its light go in too: a capture can then be checked
            // against what the crosshair is actually pointing at, instead of
            // against a guess about what the ground is made of.
            let id = self.game.world.get_block(x, y, z);
            let name = craft_core::blocks::def(id).name;
            let sky = self.game.world.sky_light(x, y + 1, z);
            line.push_str(&format!(" target {x} {y} {z} {id} {name} {sky}"));
        }
        if let Some(why) = self.game.last_place_fail {
            line.push_str(&format!(" place_fail {why}"));
        }
        if let Some((x, y, z, id)) = self.game.last_broken {
            line.push_str(&format!(" broken_at {x} {y} {z} {id}"));
        }
        // What the body is standing on and what it is breathing: the only way to
        // tell from a log whether the camera is inside water.
        let body = self.game.player.body.pos;
        let feet = self.game.world.get_block(
            body.x.floor() as i32,
            (body.y - 0.1).floor() as i32,
            body.z.floor() as i32,
        );
        let eye = self.game.player.eye();
        let eye_id = self.game.world.get_block(
            eye.x.floor() as i32,
            eye.y.floor() as i32,
            eye.z.floor() as i32,
        );
        // How far the sky is above the eye: 0 means nothing within 40 blocks.
        // This is what separates "a tree really is over your head" from "leaves
        // are being drawn where there is no block at all".
        let mut overhead = 0u32;
        for dy in 1..=40 {
            let id = self.game.world.get_block(
                eye.x.floor() as i32,
                eye.y.floor() as i32 + dy,
                eye.z.floor() as i32,
            );
            if id != craft_core::blocks::b::AIR {
                overhead = dy as u32;
                break;
            }
        }
        line.push_str(&format!(
            " feet {} eye {} overhead {}",
            craft_core::blocks::def(feet).name,
            craft_core::blocks::def(eye_id).name,
            overhead
        ));
        line.push('\n');
        self.proof_append(&line);
    }

    fn read_input(&mut self, hid: &Hid, keys: KeyPad) -> Input {
        let (mut cx, mut cy) = hid.circlepad_position();
        if self.walk {
            cx = 0;
            cy = -156;
        }
        let norm = |v: i16| -> f32 {
            let f = v as f32 / 156.0;
            if f.abs() < 0.18 {
                0.0
            } else {
                f.clamp(-1.0, 1.0)
            }
        };
        self.touch_dig = self.touch_dig.saturating_sub(1);
        self.touch_place = self.touch_place.saturating_sub(1);
        self.pad_raw = (cx, cy);
        let mut input = Input {
            forward: -norm(cy),
            strafe: norm(cx),
            jump: keys.contains(KeyPad::A),
            sneak: keys.contains(KeyPad::R) && keys.contains(KeyPad::DPAD_DOWN),
            attack: keys.contains(KeyPad::L),
            use_item: keys.contains(KeyPad::R) && !keys.contains(KeyPad::DPAD_DOWN),
            look_dx: 0.0,
            look_dy: 0.0,
        };
        // The D-pad turns the camera; on an old 3DS without a second stick this
        // is the only way to look around while moving.
        let look = 0.05;
        if keys.contains(KeyPad::DPAD_LEFT) {
            input.look_dx -= look;
        }
        if keys.contains(KeyPad::DPAD_RIGHT) {
            input.look_dx += look;
        }
        if keys.contains(KeyPad::DPAD_UP) {
            input.look_dy += look * 0.75;
        }
        if keys.contains(KeyPad::DPAD_DOWN) && !keys.contains(KeyPad::R) {
            input.look_dy -= look * 0.75;
        }
        self.game.player.sprinting = keys.contains(KeyPad::B);
        if self.game.player.mode == GameMode::Creative {
            // B places blocks in creative rather than sprinting.
            self.game.player.sprinting = false;
            input.use_item = keys.contains(KeyPad::B);
        }
        input.use_item |= self.script_use;
        input.attack |= self.script_attack;
        // Scripted turning is the same channel the D-pad uses, so a scripted
        // session reaches a view by playing rather than by being posed there.
        input.look_dx += self.script_look.0;
        input.look_dy += self.script_look.1;
        if self.script_walk {
            // Hold forward only: a verification walk has to prove that stairs
            // and slabs step up by themselves, without a hidden jump.
            input.forward = 1.0;
        }
        self.in_fwd = input.forward;
        self.in_str = input.strafe;
        input
    }

    /// Generate missing chunks, nearest first, inside a time budget.
    fn stream(&mut self) {
        let center = self.player_chunk();
        let started = gfx::ticks();
        for pos in self.game.missing_chunks(center, self.radius) {
            if gfx::ticks_to_us(gfx::ticks() - started) > 6000 {
                break;
            }
            self.game.generate_chunk(pos);
        }
        self.gen_ms = gfx::ticks_to_us(gfx::ticks().saturating_sub(started)) / 1000;
        self.game.unload_far(center, self.radius);
        self.game.unstick_player();
        // Drop GPU buffers for chunks that are gone. `retain` would drop the
        // `SectionBuf` without returning its linear memory, so collect first.
        let dead: Vec<(i32, i32, u8)> = {
            let world = &self.game.world;
            self.sections
                .keys()
                .filter(|(cx, cz, _)| !world.chunks.contains_key(&ChunkPos(*cx, *cz)))
                .copied()
                .collect()
        };
        for key in dead {
            if let Some(buf) = self.sections.remove(&key) {
                self.gfx.free_section(buf);
            }
            self.pending.remove(&(key.0, key.1, key.2 % TRANSPARENT_OFFSET));
        }
        // A pending entry can exist for a section that never got a buffer, so
        // the dead-buffer sweep above does not see it. Drop those too when the
        // chunk is gone; otherwise the queue grows with every streamed chunk
        // and spends its frame budget sorting coordinates that cannot draw.
        let live: HashSet<(i32, i32)> =
            self.game.world.chunks.keys().map(|p| (p.0, p.1)).collect();
        self.pending.retain(|&(cx, cz, _)| live.contains(&(cx, cz)));
    }

    fn player_chunk(&self) -> ChunkPos {
        let p = self.game.player.body.pos;
        ChunkPos::from_block(p.x.floor() as i32, p.z.floor() as i32)
    }

    /// Remesh dirty chunks, nearest first, inside a time budget.
    ///
    /// The unit of work is one 16^3 section, not one chunk: a whole chunk takes
    /// far longer than a frame's budget, so treating it as the unit made every
    /// frame overshoot by the length of a chunk build. Sections that are left
    /// over stay in `pending` and are picked up next frame, so a chunk that
    /// cannot finish in one frame still makes progress.
    /// Compare a section's re-meshed vertices against the bytes in the buffer
    /// its draw reads. Positions and texture coordinates are compared exactly;
    /// the baked colour is compared loosely because daylight moves between the
    /// upload and this check.
    fn verify_section(&self, cx: i32, cz: i32, sy: i32) -> String {
        let mut out = String::new();
        let pos = ChunkPos(cx, cz);
        let (opaque, _) =
            mesh::build_section(&self.game.world, pos, sy as usize, self.game.daylight);
        let expanded: Vec<mesh::Vertex> = if opaque.indices.is_empty() {
            opaque.verts.clone()
        } else {
            opaque
                .indices
                .iter()
                .map(|&i| opaque.verts[i as usize])
                .collect()
        };
        out.push_str(&format!(
            "verify {cx} {cz} {sy} remesh_verts {} remesh_idx {} expanded {}\n",
            opaque.verts.len(),
            opaque.indices.len(),
            expanded.len()
        ));
        let key = (cx, cz, sy as u8);
        let Some(buf) = self.sections.get(&key) else {
            out.push_str("verify: no uploaded buffer for this section\n");
            return out;
        };
        out.push_str(&format!(
            "verify stored icount {} stride 24 pos_off 8 uv_off 20 col_off 28\n",
            buf.icount
        ));
        let n = expanded.len().min(buf.icount);
        let mut bad_pos = 0usize;
        let mut bad_uv = 0usize;
        let mut worst_col = 0i32;
        let mut first = String::new();
        unsafe {
            let base = buf.pos as *const mesh::Vertex;
            for i in 0..n {
                let got = std::ptr::read(base.add(i));
                let want = expanded[i];
                let dp = got.pos != want.pos;
                let du = got.uv != want.uv;
                if dp {
                    bad_pos += 1;
                }
                if du {
                    bad_uv += 1;
                }
                for c in 0..3 {
                    worst_col = worst_col.max((got.col[c] as i32 - want.col[c] as i32).abs());
                }
                if (dp || du) && first.is_empty() {
                    first = format!(
                        "verify first mismatch at {i}: got pos {:?} uv {:?} want pos {:?} uv {:?}",
                        got.pos, got.uv, want.pos, want.uv
                    );
                }
            }
            out.push_str(&format!(
                "verify compared {n} bad_pos {bad_pos} bad_uv {bad_uv} worst_col {worst_col} icount_minus_expanded {}\n",
                buf.icount as i64 - expanded.len() as i64
            ));
            if !first.is_empty() {
                out.push_str(&first);
                out.push('\n');
                // Which section's mesh *is* in this buffer, if any? An exact
                // match names the aliasing: two sections handed the same
                // memory, which is the only way foreign geometry gets drawn.
                let head = n.min(24);
                if head > 0 {
                    let mut hit = String::from("verify no other section matches those bytes");
                    for (&(ox, oz, osy), _) in self.sections.iter().take(80) {
                        if (ox, oz, osy as u8) == key {
                            continue;
                        }
                        let (o, _) = mesh::build_section(
                            &self.game.world,
                            ChunkPos(ox, oz),
                            osy as usize,
                            self.game.daylight,
                        );
                        let other: Vec<mesh::Vertex> = if o.indices.is_empty() {
                            o.verts.clone()
                        } else {
                            o.indices.iter().map(|&i| o.verts[i as usize]).collect()
                        };
                        if other.len() < head {
                            continue;
                        }
                        let same = (0..head).all(|i| {
                            let got = std::ptr::read(base.add(i));
                            got.pos == other[i].pos && got.uv == other[i].uv
                        });
                        if same {
                            hit = format!("verify bytes belong to section {ox} {oz} {osy}");
                            break;
                        }
                    }
                    out.push_str(&hit);
                    out.push('\n');
                }
            }
        }
        out
    }

    /// Keep the section mesh cache inside its linear-memory budget.
    ///
    /// The trimming rule lives in `craft_core::cache` so a host test can pin
    /// it: evict only sections that were not drawn, are outside the view and
    /// are farther than the uploader's rebuild radius, farthest first. That is
    /// what keeps the surface under the player from being the geometry dropped
    /// when the linear heap runs out.
    fn trim_section_cache(&mut self, frustum: &Frustum) {
        let budget = SECTION_BUDGET_KB * 1024;
        let eye = self.game.player.body.pos;
        let entries: Vec<craft_core::cache::CacheSection> = self
            .sections
            .iter()
            .map(|(&key, buf)| {
                let origin = [
                    (key.0 * 16) as f32,
                    ((key.2 % TRANSPARENT_OFFSET) as i32 * 16) as f32,
                    (key.1 * 16) as f32,
                ];
                craft_core::cache::CacheSection {
                    key,
                    bytes: buf.bytes(),
                    origin,
                    drawn: self.drawn.contains(&key),
                }
            })
            .collect();
        for key in craft_core::cache::sections_to_evict(
            &entries,
            budget,
            [eye.x, eye.y, eye.z],
            frustum,
        ) {
            if let Some(buf) = self.sections.remove(&key) {
                self.gfx.free_section(buf);
                self.game
                    .world
                    .mark_sections(key.0, key.1, 1u32 << (key.2 % TRANSPARENT_OFFSET));
            }
        }
    }

    /// One line per section around the player: how many solid blocks it holds,
    /// the vertex count of the uploaded opaque and transparent meshes, and
    /// whether the last frame drew it. A section with blocks but no vertices is
    /// a meshing or upload hole; one with vertices that was not drawn is culled
    /// or painted over.
    fn section_map(&self, radius: i32) -> String {
        let c = self.player_chunk();
        let mut out = String::new();
        for dz in -radius..=radius {
            for dx in -radius..=radius {
                let (cx, cz) = (c.0 + dx, c.1 + dz);
                for sy in 0..SECTIONS {
                    let mut solid = 0u32;
                    for y in 0..16 {
                        for z in 0..16 {
                            for x in 0..16 {
                                if self.game.world.get_block(
                                    cx * 16 + x,
                                    sy as i32 * 16 + y,
                                    cz * 16 + z,
                                ) != 0
                                {
                                    solid += 1;
                                }
                            }
                        }
                    }
                    let key = (cx, cz, sy as u8);
                    let opaque = self.sections.get(&key).map(|b| b.icount).unwrap_or(0);
                    let clear = self
                        .sections
                        .get(&(cx, cz, sy as u8 + TRANSPARENT_OFFSET))
                        .map(|b| b.icount)
                        .unwrap_or(0);
                    let drawn = self.drawn.contains(&key)
                        || self
                            .drawn
                            .contains(&(cx, cz, sy as u8 + TRANSPARENT_OFFSET));
                    out.push_str(&format!(
                        "smap {cx} {cz} {sy} solid {solid} opaque {opaque} clear {clear} drawn {}\n",
                        drawn as u8
                    ));
                }
            }
        }
        out
    }

    fn upload_dirty_meshes(&mut self, frustum: &Frustum) {
        let started = gfx::ticks();
        self.rebuilds = 0;
        self.upload_fail = 0;
        let marks = craft_core::world::dirty_marks();
        self.dirty_marks = marks.wrapping_sub(self.dirty_marks_base);
        self.dirty_marks_base = marks;
        let mut rebuilds = 0u32;
        let mut fails = 0u32;

        let elapsed_us = || gfx::ticks_to_us(gfx::ticks().saturating_sub(started));
        let center = self.player_chunk();

        // Queue the sections the chunk itself says are stale. Queueing every
        // section of a dirty chunk once per revision sent eight meshes to the
        // queue for one placed block, and a run of placements never drained it.
        for (p, c) in self.game.world.chunks.iter_mut() {
            let bits = c.dirty_sections;
            if bits == 0 {
                continue;
            }
            c.dirty_sections = 0;
            c.dirty = false;
            for sy in 0..SECTIONS {
                if bits & (1u32 << sy) != 0 {
                    self.pending.insert((p.0, p.1, sy as u8));
                }
            }
        }

        let mut tasks: Vec<(i32, i32, i32, u8)> = self
            .pending
            .iter()
            .map(|&(cx, cz, sy)| {
                (
                    (cx - center.0).abs() + (cz - center.1).abs(),
                    cx,
                    cz,
                    sy,
                )
            })
            .collect();
        // Nearest chunk first, and inside a chunk from the top down: when the
        // heap cannot hold everything, the surface the player stands on has to
        // be meshed before the cave sections underneath it, or the near ground
        // is the geometry that goes missing.
        tasks.sort_unstable_by_key(|&(dist, cx, cz, sy)| (dist, cx, cz, 255 - sy));

        let daylight = self.game.daylight;
        for (_, cx, cz, sy) in tasks {
            if elapsed_us() > 12000 {
                break;
            }
            let pos = ChunkPos(cx, cz);
            // Mesh what the camera can see, plus the ring right around the
            // player. A section outside the view that was evicted from the
            // cache must stay unmeshed until it is needed: rebuilding it every
            // frame spent the whole frame budget on geometry nobody can see,
            // and once the cache is full that is every frame.
            let origin = [
                (cx * 16) as f32,
                (sy as i32 * 16) as f32,
                (cz * 16) as f32,
            ];
            let eye = self.game.player.body.pos;
            let dx = origin[0] + 8.0 - eye.x;
            let dy = origin[1] + 8.0 - eye.y;
            let dz = origin[2] + 8.0 - eye.z;
            let near_player = dx * dx + dy * dy + dz * dz < 24.0 * 24.0;
            if !near_player
                && !frustum.intersects_box(
                    origin,
                    [origin[0] + 16.0, origin[1] + 16.0, origin[2] + 16.0],
                )
            {
                continue;
            }
            let (opaque, clear) = mesh::build_section(&self.game.world, pos, sy as usize, daylight);
            let mut complete = true;
            for (offset, data) in [(0u8, &opaque), (TRANSPARENT_OFFSET, &clear)] {
                let key = (cx, cz, sy + offset);
                if data.is_empty() {
                    if let Some(old) = self.sections.remove(&key) {
                        self.gfx.free_section(old);
                    }
                    continue;
                }
                match gfx::upload_mesh(&mut self.gfx, &data.verts, &data.indices, data.liquid) {
                    Some(buf) => {
                        rebuilds += 1;
                        if let Some(old) = self.sections.insert(key, buf) {
                            self.gfx.free_section(old);
                        }
                    }
                    None => {
                        // Free the recycled buffers and try once more; if it still
                        // does not fit, give up on this section for this revision
                        // rather than rebuilding and failing it every frame, which
                        // costs a whole section build per frame.
                        self.gfx.compact_pools();
                        match gfx::upload_mesh(&mut self.gfx, &data.verts, &data.indices, data.liquid) {
                            Some(buf) => {
                                rebuilds += 1;
                                if let Some(old) = self.sections.insert(key, buf) {
                                    self.gfx.free_section(old);
                                }
                            }
                            None => {
                                // Still no room: drop cached sections that are not
                                // on screen, farthest first, and retry. One
                                // eviction is not always enough: buffers come in
                                // power-of-two classes, so the block that was
                                // freed can be smaller than the one this mesh
                                // needs, and a single-eviction retry then failed
                                // every frame and left a see-through hole where
                                // that ground should be.
                                let eye = self.game.player.body.pos;
                                let mut stored = false;
                                for _ in 0..8 {
                                    let victim = self
                                        .sections
                                        .keys()
                                        .filter(|k| !self.drawn.contains(*k))
                                        .max_by_key(|k| {
                                            let dx = (k.0 * 16) as f32 + 8.0 - eye.x;
                                            let dz = (k.1 * 16) as f32 + 8.0 - eye.z;
                                            ((dx * dx + dz * dz) * 4.0) as i64
                                        })
                                        .copied();
                                    let Some(v) = victim else { break };
                                    if let Some(old) = self.sections.remove(&v) {
                                        self.gfx.free_section(old);
                                    }
                                    self.game.world.mark_sections(
                                        v.0,
                                        v.1,
                                        1u32 << (v.2 % TRANSPARENT_OFFSET),
                                    );
                                    if let Some(buf) =
                                        gfx::upload_mesh(&mut self.gfx, &data.verts, &data.indices, data.liquid)
                                    {
                                        rebuilds += 1;
                                        if let Some(old) = self.sections.insert(key, buf) {
                                            self.gfx.free_section(old);
                                        }
                                        stored = true;
                                        break;
                                    }
                                }
                                if !stored {
                                    complete = false;
                                    fails += 1;
                                }
                            }
                        }
                    }
                }
            }
            if complete {
                self.pending.remove(&(cx, cz, sy));
            }
        }

        self.mesh_ms = elapsed_us() / 1000;
        self.rebuilds = rebuilds;
        self.upload_fail = fails;
        self.fails_total = self.fails_total.wrapping_add(fails);
        self.trim_section_cache(frustum);
    }

    fn render(&mut self) {
        // `drawn` still holds last frame's set: upload_dirty_meshes uses it to
        // avoid evicting a section that is on screen. It is cleared just before
        // this frame's list is built.
        if self.probe_mode {
            if !self.gfx.begin_frame(0x000000ff, 0x000000ff) {
                return;
            }
            self.gfx.force_viewport(gfx::TOP_H as u32, gfx::TOP_W as u32);
            self.gfx
                .layout_probe(gfx::TOP_W as f32, gfx::TOP_H as f32, [255, 255, 255, 255]);
            self.gfx.draw_on_bottom();
            self.gfx
                .force_viewport(gfx::BOTTOM_H as u32, gfx::BOTTOM_W as u32);
            self.gfx
                .layout_probe(gfx::BOTTOM_W as f32, gfx::BOTTOM_H as f32, [0, 128, 0, 255]);
            self.gfx.end_frame();
            return;
        }
        if self.test_mode {
            // Isolation mode: clear, then draw the minimal triangle.
            if !self.gfx.begin_frame(0x202020ff, 0x202020ff) {
                return;
            }
            self.gfx.minimal_triangle();
            self.gfx.end_frame();
            return;
        }
        if self.screen == Screen::Menu {
            self.render_menu();
            return;
        }
        let eye = self.game.player.eye();
        let dir = self.game.player.look_dir();
        // A submerged eye is surrounded by water, so the frame clears to the
        // water colour and the fog closes in to it. Without this the lake is
        // simply not in the picture and the shore reads as a dry cut-away of
        // the terrain, exactly as if the player had fallen under the world.
        let submerged =
            craft_core::sim::liquid_at_point(&self.game.world, eye.x, eye.y, eye.z).is_some();
        let sky = if submerged {
            self.water_color()
        } else {
            self.sky_color()
        };
        if !self.gfx.begin_frame(sky, 0x0a0a10ff) {
            return;
        }
        let fov = 70.0f32.to_radians();
        let aspect = gfx::TOP_W as f32 / gfx::TOP_H as f32;
        let far = self.radius as f32 * 16.0 + 24.0;
        let frustum = Frustum::new(eye, dir, fov, aspect, 0.05, far);
        // Only now is the GPU done with the previous frame: C3D_FrameBegin with
        // SYNCDRAW waits for it. Uploading and recycling section buffers before
        // that point rewrote vertex memory the GPU was still drawing from, which
        // is why whole quads appeared in another section's place — a patch of
        // tree trunk lying on grass, or a slab of the wrong atlas tile.
        self.upload_dirty_meshes(&frustum);

        // Keep the near plane fixed. Hanging it on "is the eye in water" made the
        // whole projection flip between two values while swimming at the
        // surface, and the scene jumped every time it did.
        // Column-major matrices for the world pass; draw_section projects with
        // these on the CPU.
        let wview = look_at([eye.x, eye.y, eye.z], [dir.x, dir.y, dir.z], [0.0, 1.0, 0.0]);
        let wproj = perspective(fov, aspect, 0.05, far);
        let wpv = mat4_mul(&wproj, &wview);
        self.gfx.world_begin(&wpv, [eye.x, eye.y, eye.z], [dir.x, dir.y, dir.z]);
        // Cull whole sections against the real view volume. This is what the
        // removed "anything far below the camera is hidden" shortcut was trying
        // to save, without ever dropping something that could be seen.

        self.drawn.clear();
        // Opaque pass: near to far so early depth rejection helps.
        let mut opaque: Vec<((i32, i32, u8), [f32; 3], f32)> = Vec::with_capacity(256);
        for (&(cx, cz, sy), _) in self.sections.iter() {
            if sy >= TRANSPARENT_OFFSET {
                continue;
            }
            let origin = [
                (cx * 16) as f32,
                (sy as i32 * 16) as f32,
                (cz * 16) as f32,
            ];
            let (dx, dy, dz) = (
                origin[0] + 8.0 - eye.x,
                origin[1] + 8.0 - eye.y,
                origin[2] + 8.0 - eye.z,
            );
            let dist2 = dx * dx + dy * dy + dz * dz;
            if dist2 > (far + 20.0) * (far + 20.0) {
                continue;
            }
            // Every section in range goes through the depth buffer. An earlier
            // version skipped sections well below the camera as "hidden by the
            // surface", which tore holes in every hill, cliff and dug-out pit:
            // the surface only hides them when the ground is flat.
            if !frustum.intersects_box(
                origin,
                [origin[0] + 16.0, origin[1] + 16.0, origin[2] + 16.0],
            ) {
                continue;
            }
            opaque.push(((cx, cz, sy), origin, dist2));
        }
        // Far to near: with CPU projection every fragment sits at the same
        // depth, so the near section has to be drawn last to win.
        opaque.sort_unstable_by(|a, b| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal));
        self.gfx.terrain_pass_begin();
        for (key, origin, _) in &opaque {
            if let Some(buf) = self.sections.get(key) {
                self.drawn.insert(*key);
                self.gfx.draw_section(buf, *origin, false);
            }
        }

        // Transparent pass: far to near, depth writes off.
        let mut clear: Vec<((i32, i32, u8), [f32; 3], f32)> = Vec::new();
        for (&(cx, cz, sy), _) in self.sections.iter() {
            if sy < TRANSPARENT_OFFSET {
                continue;
            }
            let origin = [
                (cx * 16) as f32,
                ((sy - TRANSPARENT_OFFSET) as i32 * 16) as f32,
                (cz * 16) as f32,
            ];
            let (dx, dy, dz) = (
                origin[0] + 8.0 - eye.x,
                origin[1] + 8.0 - eye.y,
                origin[2] + 8.0 - eye.z,
            );
            // Cutout plants are only worth drawing near the camera: a distant
            // section's cross quads cost hundreds of vertices to cover a few
            // pixels. Liquid sections are not plants: culling them by distance
            // is what left every lake showing its bare stone bed, because the
            // water surface of a lake you can see is almost always further than
            // 24 blocks away.
            let liquid = self
                .sections
                .get(&(cx, cz, sy))
                .is_some_and(|b| b.liquid);
            if !liquid && dx * dx + dy * dy + dz * dz > 24.0 * 24.0 {
                continue;
            }
            if !frustum.intersects_box(
                origin,
                [origin[0] + 16.0, origin[1] + 16.0, origin[2] + 16.0],
            ) {
                continue;
            }
            clear.push(((cx, cz, sy), origin, dx * dx + dy * dy + dz * dz));
        }
        clear.sort_unstable_by(|a, b| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal));
        // This pass is liquids (drawn solid) and plants, both drawn with
        // back-face culling (see draw_section), so a camera inside water no
        // longer gets the faces of its own water block over the whole screen.
        // That is why the pass is no longer dropped while submerged: dropping
        // it hid every lake and left the shore looking like a cross-section of
        // the world.
        // Both halves of this pass are drawn solid, so plants and liquids can
        // be separated: the terrain program and its state are then set up once
        // for all the plants and once for all the liquids, instead of per
        // section, where none of it varies.
        self.gfx.terrain_pass_begin();
        for (key, origin, _) in &clear {
            if let Some(buf) = self.sections.get(key) {
                if !buf.liquid {
                    self.drawn.insert(*key);
                    self.gfx.draw_section_gpu(buf, *origin, true);
                }
            }
        }
        // Liquids go through the terrain shader, the only path whose depth is
        // the one the land around them was drawn with. Their own pass makes them
        // translucent and stops them writing depth, so the bed and the shoreline
        // stay visible through the surface.
        self.gfx.terrain_liquid_pass_begin();
        for (key, origin, _) in &clear {
            if let Some(buf) = self.sections.get(key) {
                if buf.liquid {
                    self.drawn.insert(*key);
                    self.gfx.draw_section_gpu(buf, *origin, true);
                }
            }
        }

        // Entities and the block highlight: projected on the CPU, like the
        // terrain, because the flat program has no z coordinate of its own.
        self.draw_entities();
        self.draw_highlight();

        // Blue tint over the whole view while the eye is under water. The
        // clear colour and fog already turn the distance blue, but nearby
        // ground fills most of the screen and barely fogs, so without this the
        // player can be swimming and still see what looks like dry terrain.
        if submerged {
            self.draw_water_tint();
        }

        // Horizon haze, drawn over the world but under the interface.
        if !submerged {
            self.draw_horizon_haze(far, [dir.x, dir.y, dir.z]);
        }

        // Top screen interface.
        let mut top = ui::Painter::new();
        self.build_top_hud(&mut top);
        self.draw_painter_top(&top);


        // Bottom screen interface.
        self.gfx.draw_on_bottom();
        let mut bottom = ui::Painter::new();
        match self.screen {
            Screen::Menu => self.build_bottom_menu(&mut bottom),
            Screen::Play => self.build_bottom_play(&mut bottom),
            Screen::Craft => self.build_bottom_craft(&mut bottom),
            Screen::Creative => self.build_bottom_creative(&mut bottom),
            Screen::Chest => self.build_bottom_chest(&mut bottom),
            Screen::Furnace => self.build_bottom_furnace(&mut bottom),
            Screen::Dispenser => self.build_bottom_dispenser(&mut bottom),
            Screen::Sign => self.build_bottom_sign(&mut bottom),
            Screen::Pause => self.build_bottom_pause(&mut bottom),
        }
        self.draw_painter_bottom(&bottom);

        self.gfx.end_frame();
    }

    /// citro3d takes clear colours as 0xRRGGBBAA.
    fn sky_color(&self) -> u32 {
        let [r, g, b] = self.sky_rgb();
        ((r as u32) << 24) | ((g as u32) << 16) | ((b as u32) << 8) | 0xFF
    }

    /// Colour of the water a submerged eye is looking through.
    fn water_rgb(&self) -> [u8; 3] {
        let d = self.game.daylight.clamp(0.0, 1.0);
        let lift = 0.25;
        let r = (0x33 as f32 * (d + lift)) as u32;
        let g = (0x55 as f32 * (d + lift)) as u32;
        let b = (0xcc as f32 * (d + lift)) as u32;
        [r.min(255) as u8, g.min(255) as u8, b.min(255) as u8]
    }

    /// Haze across the horizon, drawn over the world as a stack of fading
    /// strips in the sky colour. The terrain stops at the draw distance and
    /// used to end on a straight line against the sky; sky-coloured haze that
    /// is opaque at the horizon and fades out below it covers that cut and
    /// reads as distance. It is screen-space because the cut has no depth of
    /// its own to sort with the world, and each strip is a constant-colour
    /// draw because the interface pass ignores per-vertex colour.
    fn draw_horizon_haze(&mut self, far: f32, dir: [f32; 3]) {
        let w = gfx::TOP_W as f32;
        let h = gfx::TOP_H as f32;
        let fov = 70.0f32.to_radians();
        // Screen row of the true horizon for this view pitch.
        let half = h * 0.5;
        let scale = half / (fov * 0.5).tan();
        let horizon = half + dir[1].clamp(-1.0, 1.0).asin().tan() * scale;
        // How far below the horizon the far edge of the ground sits: that is
        // where the world runs out.
        let feet = self.game.player.body.pos.y;
        let eye_h = (self.game.player.eye().y - feet).max(0.5);
        let drop = scale * ((eye_h + 5.0) / far.max(8.0));
        let y0 = horizon - 3.0;
        let y1 = (horizon + drop.max(8.0)).min(h);
        if y1 <= 1.0 || y0 >= h {
            return;
        }
        let y0 = y0.max(0.0);
        let sky = self.sky_rgb();
        let m = ortho(w, h);
        // Eight strips from fully sky at the top to clear at the bottom.
        let strips = 8.0f32;
        let step = (y1 - y0) / strips;
        for k in 0..8u32 {
            let a = 255u32.saturating_sub(k * 255 / 7);
            let (ta, ba) = (y0 + k as f32 * step, y0 + (k + 1) as f32 * step);
            let q = [
                gfx::FlatVertex::new(0.0, ta, 0.0, 0.0, [0, 0, 0, 0]),
                gfx::FlatVertex::new(w, ta, 0.0, 0.0, [0, 0, 0, 0]),
                gfx::FlatVertex::new(w, ba, 0.0, 0.0, [0, 0, 0, 0]),
                gfx::FlatVertex::new(0.0, ba, 0.0, 0.0, [0, 0, 0, 0]),
            ];
            let mut verts: Vec<gfx::FlatVertex> = Vec::with_capacity(6);
            for i in [0usize, 1, 2, 0, 2, 3] {
                verts.push(q[i]);
            }
            self.gfx.flat_plain_begin_const(&m, [sky[0], sky[1], sky[2], a as u8]);
            // Depth-tested, not painted over the frame: the strips sit on the
            // far plane (the ortho's z row lands on depth 1, the cleared
            // value), so they blend into the sky at the terrain's edge and any
            // ground in front of them hides them. Drawn with the always-pass
            // test they tinted whatever stood at the horizon, which is the
            // blue band that covered the ground when looking slightly down.
            self.gfx.draw_flat(&verts, 0, true);
        }
    }

    fn water_color(&self) -> u32 {
        let [r, g, b] = self.water_rgb();
        ((r as u32) << 24) | ((g as u32) << 16) | ((b as u32) << 8) | 0xFF
    }

    fn sky_rgb(&self) -> [u8; 3] {
        if self.game.in_end {
            // The End has no sun: a fixed dark violet void, so the pale islands
            // stand out at any time of day.
            return [0x0c, 0x07, 0x1a];
        }
        if self.game.in_nether {
            // No sky under the bedrock roof: the clear colour is the dim red
            // haze of a lava-lit cavern, not the overworld daylight blue.
            let d = 0.45 + 0.55 * self.game.daylight.clamp(0.0, 1.0);
            return [
                (0x30 as f32 * d) as u8,
                (0x0a as f32 * d) as u8,
                (0x08 as f32 * d) as u8,
            ];
        }
        let d = self.game.daylight.clamp(0.0, 1.0);
        let lift = 0.12;
        let r = (0x38 as f32 * (d + lift)) as u32;
        let g = (0x6c as f32 * (d + lift)) as u32;
        let b = (0xc8 as f32 * (d + lift * 1.4)) as u32;
        [r.min(255) as u8, g.min(255) as u8, b.min(255) as u8]
    }

    /// Draw every mob as three projected boxes, each with its own depth so the
    /// sections in front of it keep winning the depth test.
    fn draw_entities(&mut self) {
        let eye = self.game.player.eye();
        let mut list: Vec<([f32; 3], f32, f32, MobKind, bool)> = Vec::new();
        for e in &self.game.entities {
            if e.alive {
                let p = e.body.pos;
                list.push((
                    [p.x, p.y, p.z],
                    e.body.width.max(0.2),
                    e.body.height.max(0.2),
                    e.kind,
                    e.hurt_time > 0.0,
                ));
            }
        }
        // Far to near, so a mob drawn later is the one nearer the camera.
        list.sort_unstable_by(|a, b| {
            let d = |v: &([f32; 3], f32, f32, MobKind, bool)| {
                let (dx, dy, dz) = (v.0[0] - eye.x, v.0[1] - eye.y, v.0[2] - eye.z);
                dx * dx + dy * dy + dz * dz
            };
            d(b).partial_cmp(&d(a)).unwrap_or(std::cmp::Ordering::Equal)
        });
        // One terrain-format batch for every mob: the same vertex layout and
        // the same program as the land, so the depth buffer decides what hides
        // what and a mob behind a hill is genuinely behind it.
        let mut verts: Vec<Vertex> = Vec::with_capacity(list.len() * 108);
        for (pos, w, h, kind, hurt) in list {
            let (body, head, legs) = mob_colours(kind);
            let body = if hurt { [255, 130, 130, 255] } else { body };
            let head = if hurt { [255, 150, 150, 255] } else { head };
            let (x, y, z) = (pos[0], pos[1], pos[2]);
            let hw = w * 0.6;
            push_box_verts(
                &mut verts,
                [x - w * 0.45, y, z - w * 0.28],
                [x + w * 0.45, y + h * 0.42, z + w * 0.28],
                legs,
            );
            push_box_verts(
                &mut verts,
                [x - w * 0.5, y + h * 0.40, z - w * 0.3],
                [x + w * 0.5, y + h * 0.78, z + w * 0.3],
                body,
            );
            push_box_verts(
                &mut verts,
                [x - hw, y + h * 0.78, z - hw],
                [x + hw, y + h, z + hw],
                head,
            );
        }
        // Minecarts are boxes too, but a squat open one rather than a golem.
        for cart in &self.game.minecarts {
            let p = cart.pos;
            push_box_verts(
                &mut verts,
                [p.x - 0.42, p.y + 0.02, p.z - 0.32],
                [p.x + 0.42, p.y + 0.32, p.z + 0.32],
                [85, 85, 92, 255],
            );
            push_box_verts(
                &mut verts,
                [p.x - 0.48, p.y + 0.32, p.z - 0.38],
                [p.x + 0.48, p.y + 0.58, p.z + 0.38],
                [135, 135, 142, 255],
            );
        }
        // Arrows: a short dark streak, enough to see a shot in flight.
        for arrow in &self.game.arrows {
            let p = arrow.pos;
            push_box_verts(
                &mut verts,
                [p.x - 0.04, p.y - 0.04, p.z - 0.04],
                [p.x + 0.04, p.y + 0.04, p.z + 0.04],
                [60, 45, 25, 255],
            );
        }
        // Experience orbs: a small bright cube that bobs above the ground.
        for orb in &self.game.xp_orbs {
            let p = orb.pos;
            let bob = (gfx::ticks() as f32 * 0.0000002).sin() * 0.05;
            push_box_verts(
                &mut verts,
                [p.x - 0.08, p.y - 0.08 + bob, p.z - 0.08],
                [p.x + 0.08, p.y + 0.08 + bob, p.z + 0.08],
                [150, 255, 90, 255],
            );
        }
        // Items lying in the world: a small bobbing cube. Dispensers eject
        // these, so a fired stack has to be visible before it is collected.
        for drop in &self.game.drops {
            let p = drop.pos;
            let bob = (gfx::ticks() as f32 * 0.0000001).sin() * 0.03;
            push_box_verts(
                &mut verts,
                [p.x - 0.12, p.y - 0.12 + bob, p.z - 0.12],
                [p.x + 0.12, p.y + 0.12 + bob, p.z + 0.12],
                [225, 200, 130, 255],
            );
        }
        // Paintings: one textured quad pinned to the wall face.
        for painting in &self.game.paintings {
            push_painting_verts(&mut verts, painting);
        }
        // Boats: a low wooden hull with a lighter rim.
        for boat in &self.game.boats {
            let p = boat.pos;
            push_box_verts(
                &mut verts,
                [p.x - 0.45, p.y - 0.28, p.z - 0.28],
                [p.x + 0.45, p.y - 0.02, p.z + 0.28],
                [115, 80, 45, 255],
            );
            push_box_verts(
                &mut verts,
                [p.x - 0.5, p.y - 0.02, p.z - 0.32],
                [p.x + 0.5, p.y + 0.12, p.z + 0.32],
                [165, 120, 75, 255],
            );
        }
        self.gfx.draw_terrain_verts(&verts, [0.0, 0.0, 0.0], false);
    }

    /// The aimed block's outline, projected like the terrain rather than handed
    /// to the shader as a world position.
    fn draw_highlight(&mut self) {
        let eye = self.game.player.eye();
        let dir = self.game.player.look_dir();
        let Some(hit) = sim::raycast(&self.game.world, eye, dir, 5.0) else {
            return;
        };
        let (x, y, z) = (hit.x as f32, hit.y as f32, hit.z as f32);
        let e = 0.004;
        // An outline, not a filled box: the box covered the block you were
        // aiming at in a dark slab pinned to the middle of the screen, which
        // read as a rendering fault rather than as a selection.
        let (lo, hi) = (
            [x - e, y - e, z - e],
            [x + 1.0 + e, y + 1.0 + e, z + 1.0 + e],
        );
        let corners = [
            [lo[0], lo[1], lo[2]],
            [hi[0], lo[1], lo[2]],
            [hi[0], lo[1], hi[2]],
            [lo[0], lo[1], hi[2]],
            [lo[0], hi[1], lo[2]],
            [hi[0], hi[1], lo[2]],
            [hi[0], hi[1], hi[2]],
            [lo[0], hi[1], hi[2]],
        ];
        const EDGES: [(usize, usize); 12] = [
            (0, 1), (1, 2), (2, 3), (3, 0),
            (4, 5), (5, 6), (6, 7), (7, 4),
            (0, 4), (1, 5), (2, 6), (3, 7),
        ];
        // A thin box per edge, in the same vertex format as the land: the
        // outline then takes part in the depth test and disappears behind the
        // hillside it is drawn into, instead of floating over the world.
        let mut verts: Vec<Vertex> = Vec::with_capacity(EDGES.len() * 36);
        for (a, b) in EDGES {
            push_edge_box(&mut verts, corners[a], corners[b], 0.012, [0, 0, 0, 255]);
        }
        self.gfx.draw_terrain_verts(&verts, [0.0, 0.0, 0.0], false);
    }

    fn build_top_hud(&self, p: &mut ui::Painter) {
        let keys = self.keys;
        let cx = gfx::TOP_W as f32 * 0.5;
        let cy = gfx::TOP_H as f32 * 0.5;
        p.solid(cx - 6.0, cy - 0.5, 12.0, 1.0, [255, 255, 255, 190]);
        p.solid(cx - 0.5, cy - 6.0, 1.0, 12.0, [255, 255, 255, 190]);
        // Bow draw indicator: a bar that fills while the string is pulled.
        if self.game.bow_drawing {
            p.solid(cx - 30.0, cy + 14.0, 60.0, 3.0, PANEL);
            p.solid(
                cx - 30.0,
                cy + 14.0,
                60.0 * self.game.bow_draw,
                3.0,
                YELLOW,
            );
        }

        // Hotbar.
        let slot = 22.0;
        let total = slot * 9.0;
        let x0 = (gfx::TOP_W as f32 - total) * 0.5;
        let y0 = gfx::TOP_H as f32 - slot - 2.0;
        // Experience bar and level, sitting on top of the hotbar.
        let (level, into, need) = self.game.xp_progress();
        let bar_h = 4.0;
        p.solid(x0, y0 - bar_h - 3.0, total, bar_h, PANEL);
        if need > 0 {
            p.solid(
                x0 + 1.0,
                y0 - bar_h - 2.0,
                (total - 2.0) * (into as f32 / need as f32),
                bar_h - 2.0,
                GREEN,
            );
        }
        if level > 0 {
            p.text(
                &format!("{}", level),
                x0 + total * 0.5 - 3.0,
                y0 - bar_h - 13.0,
                1.0,
                [180, 255, 120, 255],
            );
        }
        for i in 0..9 {
            let x = x0 + i as f32 * slot;
            let sel = i == self.game.inventory.selected;
            p.solid(
                x,
                y0,
                slot - 2.0,
                slot - 2.0,
                if sel { [128, 128, 142, 255] } else { PANEL },
            );
            p.frame_rect(
                x,
                y0,
                slot - 2.0,
                slot - 2.0,
                if sel { 2.0 } else { 1.0 },
                if sel { WHITE } else { [95, 95, 115, 200] },
            );
            let s = &self.game.inventory.slots[i];
            if !s.is_empty() {
                p.icon(s.item, x + 3.0, y0 + 3.0, slot - 9.0, WHITE);
                if s.count > 1 {
                    p.text_shadow(
                        &format!("{}", s.count),
                        x + slot - 13.0,
                        y0 + slot - 13.0,
                        1.0,
                        WHITE,
                    );
                }
            }
        }

        // Hearts on the left, hunger on the right. Creative has neither.
        let row_y = y0 - 11.0;
        let survival = self.game.player.mode != GameMode::Creative;
        for i in 0..10 {
            if !survival {
                break;
            }
            let x = x0 + i as f32 * 8.0;
            let filled = self.game.player.health > (i as f32) * 2.0;
            p.solid(x, row_y, 7.0, 7.0, if filled { RED } else { [50, 28, 28, 190] });
        }
        for i in 0..10 {
            if !survival {
                break;
            }
            let x = x0 + total - (i as f32 + 1.0) * 8.0;
            let filled = self.game.player.hunger > (i as f32) * 2.0;
            p.solid(x, row_y, 7.0, 7.0, if filled { YELLOW } else { [52, 46, 26, 190] });
        }

        // Messages, newest last.
        let mut my = 6.0;
        // A sign's text is shown while it is under the crosshair. The board
        // itself is textured wood; keeping the words in this readable overlay
        // avoids a tiny 3D font pass while still making the sign useful.
        if let Some(hit) = sim::raycast(
            &self.game.world,
            self.game.player.eye(),
            self.game.player.look_dir(),
            5.0,
        ) {
            if self.game.world.get_block(hit.x, hit.y, hit.z) == blocks::b::SIGN {
                let text = self.game.sign_text(hit.x, hit.y, hit.z);
                if !text.is_empty() {
                    let box_w = 210.0;
                    let bx = (gfx::TOP_W as f32 - box_w) * 0.5;
                    p.solid(bx, 34.0, box_w, 50.0, [20, 20, 25, 210]);
                    p.frame_rect(bx, 34.0, box_w, 50.0, 1.0, [190, 190, 190, 220]);
                    let mut line = String::new();
                    let mut row = 0;
                    for ch in text.chars().chain(std::iter::once('\n')) {
                        if ch == '\n' || line.chars().count() >= 30 {
                            p.text(&line, bx + 6.0, 40.0 + row as f32 * 11.0, 0.9, WHITE);
                            line.clear();
                            row += 1;
                            if row >= 4 || ch == '\n' {
                                if ch == '\n' { break; }
                                break;
                            }
                            if ch == '\n' { continue; }
                        }
                        if ch != '\n' {
                            line.push(ch);
                        }
                    }
                }
            }
        }

        for (msg, _) in self.game.messages.iter() {
            p.text_shadow(msg, 6.0, my, 1.0, WHITE);
            my += 10.0;
        }

        if self.game.player.dead {
            p.solid(0.0, 92.0, gfx::TOP_W as f32, 44.0, [0, 0, 0, 190]);
            p.text_shadow("YOU DIED", 158.0, 100.0, 2.0, RED);
            p.text_shadow("TAP THE LOWER SCREEN TO RESPAWN", 62.0, 122.0, 1.0, WHITE);
        }

        if self.show_debug {
            let st = &self.gfx.stats;
            p.text_shadow(
                &format!(
                    "{} FPS  DRAWS {}  TRIS {}  MEM {}K",
                    self.fps as i32,
                    st.draws,
                    st.triangles,
                    unsafe { sys::linearSpaceFree() } / 1024
                ),
                4.0,
                4.0,
                1.0,
                GREEN,
            );
            let pp = &self.game.player.body.pos;
            let (bx, by, bz) = (
                pp.x.floor() as i32,
                pp.y.floor() as i32,
                pp.z.floor() as i32,
            );
            p.text_shadow(
                &format!(
                    "XYZ {} {} {}  SKY {}  CHUNKS {}  D{}  {}",
                    bx,
                    by,
                    bz,
                    self.game.world.sky_light(bx, by + 1, bz),
                    self.game.world.loaded_count(),
                    self.radius,
                    if keys.contains(KeyPad::R) { "R" } else { " " }
                ),
                4.0,
                14.0,
                1.0,
                GREEN,
            );
        }
    }

    fn build_bottom_play(&self, p: &mut ui::Painter) {
        let w = gfx::BOTTOM_W as f32;
        // Dying used to freeze the game with no way back except tapping a screen
        // that gave no hint it did anything. Say what happened and how to go on.
        if self.game.player.dead {
            let h = gfx::BOTTOM_H as f32;
            p.solid(0.0, 0.0, w, h, [60, 0, 0, 255]);
            p.text("YOU DIED", w * 0.5 - 36.0, h * 0.34, 2.0, [255, 230, 230, 255]);
            p.text(
                "Tap anywhere to respawn",
                w * 0.5 - 60.0,
                h * 0.34 + 26.0,
                1.0,
                [255, 200, 200, 255],
            );
            return;
        }
        p.solid(0.0, 0.0, w, 18.0, PANEL);
        p.text("CRAFT3DS", 6.0, 5.0, 1.0, WHITE);
        // The held item, spelled out. The hotbar's selected-slot tint is nearly
        // invisible against this panel shade, so this line is what shows a slot
        // switch at a glance.
        let held = self.game.inventory.held();
        let held_text = if held.is_empty() {
            "EMPTY".to_string()
        } else if self.game.player.blocking {
            format!("BLOCKING {}", ui::label(held.item))
        } else {
            format!("{} {}", ui::label(held.item), held.count)
        };
        p.text(&held_text, 70.0, 5.0, 1.0, [200, 200, 210, 255]);
        // `time_of_day` is a 0..1 fraction of a day, not ticks: dividing it by
        // 1000 (as an earlier version did) pinned the clock at 00:00 forever.
        let hours = self.game.time_of_day * 24.0;
        let (hh, mm) = ((hours as i32) % 24, (hours.fract() * 60.0) as i32);
        p.text(
            &format!(
                "{}  {:02}:{:02}",
                if self.game.is_night() { "NIGHT" } else { "DAY" },
                hh,
                mm
            ),
            w - 78.0,
            5.0,
            1.0,
            YELLOW,
        );

        // Nine item buttons, three columns wide so they are finger-sized.
        let bw = (w - 20.0) / 3.0;
        let bh = 40.0;
        for i in 0..9 {
            let col = (i % 3) as f32;
            let row = (i / 3) as f32;
            let x = 5.0 + col * (bw + 5.0);
            let y = 24.0 + row * (bh + 4.0);
            let sel = i == self.game.inventory.selected;
            // The selected slot has to be obvious at a glance on a 2DS screen:
            // a light fill alone disappears against the panel.
            p.solid(x, y, bw, bh, if sel { [128, 128, 142, 255] } else { PANEL });
            p.frame_rect(
                x,
                y,
                bw,
                bh,
                if sel { 2.0 } else { 1.0 },
                if sel { WHITE } else { [85, 85, 100, 200] },
            );
            let s = &self.game.inventory.slots[i];
            if !s.is_empty() {
                p.icon(s.item, x + 4.0, y + 7.0, 22.0, WHITE);
                p.text(&format!("{}", s.count), x + 30.0, y + 7.0, 1.0, WHITE);
                p.text(&ui::label(s.item), x + 4.0, y + 30.0, 1.0, [195, 195, 205, 255]);
            }
        }

        let y = 24.0 + 3.0 * (bh + 4.0) + 4.0;
        let half = (w - 20.0) / 2.0;
        p.solid(5.0, y, half, 24.0, PANEL_LIGHT);
        let tools_label = if self.game.player.mode == GameMode::Creative {
            "BLOCKS"
        } else {
            "CRAFTING"
        };
        p.text(
            tools_label,
            5.0 + half * 0.5 - 3.0 * tools_label.len() as f32,
            y + 8.0,
            1.0,
            WHITE,
        );
        p.solid(15.0 + half, y, half, 24.0, PANEL_LIGHT);
        p.text("SAVE", 15.0 + half + half * 0.5 - 12.0, y + 8.0, 1.0, WHITE);

        // The bottom row: draw distance, dig, place, pause. Dig and place are the
        // same actions as L and R, reachable with a finger so a player never has
        // to hold a shoulder button to build.
        let y2 = y + 30.0;
        let quarter = (w - 20.0) / 4.0;
        let labels = [
            format!("DIST {}", self.radius),
            "DIG".to_string(),
            "PLACE".to_string(),
            "PAUSE".to_string(),
        ];
        for (i, label) in labels.iter().enumerate() {
            let bx = 5.0 + i as f32 * (quarter + 3.0);
            let lit = (i == 1 && self.touch_dig > 0) || (i == 2 && self.touch_place > 0);
            p.solid(bx, y2, quarter, 24.0, if lit { WHITE } else { PANEL_LIGHT });
            p.text(
                label,
                bx + quarter * 0.5 - 3.0 * label.len() as f32,
                y2 + 8.0,
                1.0,
                WHITE,
            );
        }

        p.text(
            &format!(
                "{} MOBS   SEED {}",
                self.game.entities.len(),
                self.game.seed as u32
            ),
            6.0,
            gfx::BOTTOM_H as f32 - 11.0,
            1.0,
            [165, 165, 185, 255],
        );
    }

    fn build_bottom_craft(&self, p: &mut ui::Painter) {
        let w = gfx::BOTTOM_W as f32;
        p.solid(0.0, 0.0, w, 18.0, PANEL);
        p.text("CRAFTING", 6.0, 5.0, 1.0, WHITE);
        p.solid(w - 50.0, 2.0, 46.0, 14.0, PANEL_LIGHT);
        p.text("BACK", w - 42.0, 5.0, 1.0, WHITE);

        let per_page = 6;
        let max_scroll = self.craft_rows.len().saturating_sub(per_page);
        let scroll = self.craft_scroll.min(max_scroll);
        for (i, row) in self.craft_rows.iter().enumerate().skip(scroll).take(per_page) {
            let ry = 22.0 + (i - scroll) as f32 * 33.0;
            let dim = if row.craftable { WHITE } else { [110, 110, 125, 255] };
            p.solid(4.0, ry, w - 12.0, 30.0, if row.craftable { PANEL_LIGHT } else { PANEL });
            p.icon(row.result, 8.0, ry + 3.0, 24.0, dim);
            p.text(&ui::label(row.result), 38.0, ry + 4.0, 1.0, dim);
            p.text(&self.requirements(row.index), 38.0, ry + 15.0, 1.0, [175, 175, 190, 255]);
            p.text(&format!("x{}", row.count), w - 34.0, ry + 10.0, 1.0, dim);
        }
        let hint = if max_scroll > 0 && scroll < max_scroll {
            "TAP HERE FOR MORE"
        } else {
            "TAP A RECIPE TO CRAFT IT"
        };
        p.text(hint, 8.0, gfx::BOTTOM_H as f32 - 11.0, 1.0, [165, 165, 185, 255]);
    }

    fn build_bottom_creative(&self, p: &mut ui::Painter) {
        let w = gfx::BOTTOM_W as f32;
        p.solid(0.0, 0.0, w, 18.0, PANEL);
        p.text("CREATIVE ITEMS", 5.0, 5.0, 1.0, WHITE);
        p.solid(w - 50.0, 2.0, 46.0, 14.0, PANEL_LIGHT);
        p.text("BACK", w - 42.0, 5.0, 1.0, WHITE);

        // A tab per family, so blocks are not mixed with tools or food.
        let tab_w = w / CREATIVE_TABS.len() as f32;
        for (i, label) in CREATIVE_TABS.iter().enumerate() {
            let x = i as f32 * tab_w;
            p.solid(
                x + 2.0,
                20.0,
                tab_w - 4.0,
                16.0,
                if i == self.creative_tab {
                    PANEL_LIGHT
                } else {
                    PANEL
                },
            );
            p.text(label, x + 6.0, 24.0, 1.0, WHITE);
        }

        let total = creative_len(self.creative_tab);
        let scroll = self.creative_scroll.min(max_palette_scroll(total));
        let held = self.game.inventory.held();
        for i in 0..PALETTE_PER_PAGE {
            let idx = scroll + i;
            if idx >= total {
                break;
            }
            let id = creative_item(self.creative_tab, idx);
            let (x, y) = palette_cell(i);
            let sel = id == held.item;
            p.solid(x, y, 32.0, 32.0, if sel { PANEL_LIGHT } else { PANEL });
            p.frame_rect(
                x,
                y,
                32.0,
                32.0,
                1.0,
                if sel { WHITE } else { [85, 85, 100, 200] },
            );
            p.icon(id, x + 4.0, y + 4.0, 24.0, WHITE);
        }
        let hint = if scroll + PALETTE_PER_PAGE < total {
            "TAP HERE FOR MORE"
        } else {
            "TAP AN ITEM TO PUT IT IN THE SELECTED SLOT"
        };
        p.text(
            hint,
            6.0,
            gfx::BOTTOM_H as f32 - 11.0,
            1.0,
            [165, 165, 185, 255],
        );
    }

    fn build_bottom_sign(&self, p: &mut ui::Painter) {
        let w = gfx::BOTTOM_W as f32;
        p.solid(0.0, 0.0, w, 18.0, PANEL);
        p.text("SIGN TEXT", 6.0, 5.0, 1.0, WHITE);
        p.solid(5.0, 20.0, w - 10.0, 30.0, PANEL_LIGHT);
        // Two lines of the sign's text, with the caret at the end.
        for line in 0..2 {
            let start = line * 30;
            let end = (start + 30).min(self.sign_text.len());
            if start < self.sign_text.len() {
                let text = &self.sign_text[start..end];
                p.text(text, 9.0, 24.0 + line as f32 * 11.0, 0.9, WHITE);
            }
        }
        let caret_x = 9.0 + (self.sign_text.len().min(60) % 30) as f32 * 5.4;
        let caret_y = 24.0 + (self.sign_text.len().min(60) / 30) as f32 * 11.0;
        p.solid(caret_x, caret_y, 2.0, 9.0, YELLOW);
        const ROWS: [&str; 4] = ["ABCDEFGHIJ", "KLMNOPQRST", "UVWXYZ0123", "456789 ._-"];
        for (row, chars) in ROWS.iter().enumerate() {
            for (col, ch) in chars.chars().enumerate() {
                let x = 5.0 + col as f32 * 31.0;
                let y = 56.0 + row as f32 * 30.0;
                p.solid(x, y, 28.0, 26.0, PANEL);
                p.text(&ch.to_string(), x + 10.0, y + 8.0, 1.0, WHITE);
            }
        }
        p.solid(5.0, 180.0, 120.0, 30.0, PANEL_LIGHT);
        p.text("SPACE", 38.0, 190.0, 1.0, WHITE);
        p.solid(130.0, 180.0, 70.0, 30.0, PANEL_LIGHT);
        p.text("DEL", 148.0, 190.0, 1.0, WHITE);
        p.solid(w - 110.0, 180.0, 105.0, 30.0, [80, 120, 80, 230]);
        p.text("DONE", w - 88.0, 190.0, 1.0, WHITE);
        p.text(
            "TAP LETTERS, THEN DONE",
            6.0,
            gfx::BOTTOM_H as f32 - 11.0,
            1.0,
            [165, 165, 185, 255],
        );
    }

    fn build_bottom_chest(&self, p: &mut ui::Painter) {
        let w = gfx::BOTTOM_W as f32;
        p.solid(0.0, 0.0, w, 18.0, PANEL);
        p.text("CHEST", 6.0, 5.0, 1.0, WHITE);
        p.solid(w - 50.0, 2.0, 46.0, 14.0, PANEL_LIGHT);
        p.text("BACK", w - 42.0, 5.0, 1.0, WHITE);
        let Some(c) = self.container else {
            return;
        };
        let cell = 32.0;
        let x0 = (w - cell * 9.0) * 0.5;
        for i in 0..self.game.container_slots(c) {
            let x = x0 + (i % 9) as f32 * cell;
            let y = 22.0 + (i / 9) as f32 * cell;
            p.solid(x, y, 30.0, 30.0, PANEL);
            p.frame_rect(x, y, 30.0, 30.0, 1.0, [85, 85, 100, 200]);
            let s = self.game.container_slot(c, i);
            if !s.is_empty() {
                p.icon(s.item, x + 3.0, y + 3.0, 24.0, WHITE);
                if s.count > 1 {
                    p.text(&format!("{}", s.count), x + 17.0, y + 20.0, 1.0, WHITE);
                }
            }
        }
        let hy = 136.0;
        for i in 0..9 {
            let x = x0 + i as f32 * cell;
            p.solid(x, hy, 30.0, 30.0, PANEL_LIGHT);
            if i == self.game.inventory.selected {
                p.frame_rect(x, hy, 30.0, 30.0, 1.0, WHITE);
            }
            let s = self.game.inventory.slots[i];
            if !s.is_empty() {
                p.icon(s.item, x + 3.0, hy + 3.0, 24.0, WHITE);
                if s.count > 1 {
                    p.text(&format!("{}", s.count), x + 17.0, hy + 20.0, 1.0, WHITE);
                }
            }
        }
        p.text(
            "TAP CHEST TO TAKE / HOTBAR TO PUT",
            8.0,
            gfx::BOTTOM_H as f32 - 10.0,
            1.0,
            [165, 165, 185, 255],
        );
    }

    fn build_bottom_dispenser(&self, p: &mut ui::Painter) {
        let w = gfx::BOTTOM_W as f32;
        p.solid(0.0, 0.0, w, 18.0, PANEL);
        p.text("DISPENSER", 6.0, 5.0, 1.0, WHITE);
        p.solid(w - 50.0, 2.0, 46.0, 14.0, PANEL_LIGHT);
        p.text("BACK", w - 42.0, 5.0, 1.0, WHITE);
        let Some(c) = self.container else {
            return;
        };
        let cell = 32.0;
        let x0 = (w - cell * 9.0) * 0.5;
        for i in 0..self.game.container_slots(c) {
            let x = x0 + (i % 9) as f32 * cell;
            let y = 22.0 + (i / 9) as f32 * cell;
            p.solid(x, y, 30.0, 30.0, PANEL);
            p.frame_rect(x, y, 30.0, 30.0, 1.0, [85, 85, 100, 200]);
            let s = self.game.container_slot(c, i);
            if !s.is_empty() {
                p.icon(s.item, x + 3.0, y + 3.0, 24.0, WHITE);
                if s.count > 1 {
                    p.text(&format!("{}", s.count), x + 17.0, y + 20.0, 1.0, WHITE);
                }
            }
        }
        let hy = 136.0;
        for i in 0..9 {
            let x = x0 + i as f32 * cell;
            p.solid(x, hy, 30.0, 30.0, PANEL_LIGHT);
            if i == self.game.inventory.selected {
                p.frame_rect(x, hy, 30.0, 30.0, 1.0, WHITE);
            }
            let s = self.game.inventory.slots[i];
            if !s.is_empty() {
                p.icon(s.item, x + 3.0, hy + 3.0, 24.0, WHITE);
                if s.count > 1 {
                    p.text(&format!("{}", s.count), x + 17.0, hy + 20.0, 1.0, WHITE);
                }
            }
        }
        p.text(
            "TAP A SLOT TO TAKE / HOTBAR TO LOAD",
            8.0,
            gfx::BOTTOM_H as f32 - 10.0,
            1.0,
            [165, 165, 185, 255],
        );
    }

    fn build_bottom_furnace(&self, p: &mut ui::Painter) {
        let w = gfx::BOTTOM_W as f32;
        p.solid(0.0, 0.0, w, 18.0, PANEL);
        p.text("FURNACE", 6.0, 5.0, 1.0, WHITE);
        p.solid(w - 50.0, 2.0, 46.0, 14.0, PANEL_LIGHT);
        p.text("BACK", w - 42.0, 5.0, 1.0, WHITE);
        let Some(c) = self.container else {
            return;
        };
        let slots = [(40.0f32, 26.0f32), (40.0, 82.0), (214.0, 54.0)];
        let names = ["IN", "FUEL", "OUT"];
        for (i, (x, y)) in slots.iter().enumerate() {
            p.solid(*x, *y, 44.0, 44.0, PANEL);
            p.frame_rect(*x, *y, 44.0, 44.0, 1.0, [85, 85, 100, 200]);
            let s = self.game.container_slot(c, i);
            if !s.is_empty() {
                p.icon(s.item, x + 5.0, y + 5.0, 34.0, WHITE);
                if s.count > 1 {
                    p.text(&format!("{}", s.count), x + 27.0, y + 32.0, 1.0, WHITE);
                }
            }
            p.text(names[i], x + 4.0, y + 47.0, 1.0, [180, 180, 200, 255]);
        }
        if let Some(f) = self.game.furnaces.get(&(c.x, c.y, c.z)) {
            p.text("SMELTING", 100.0, 28.0, 1.0, [180, 180, 200, 255]);
            p.solid(100.0, 40.0, 90.0, 8.0, PANEL);
            let cook = (f.cook / 10.0).clamp(0.0, 1.0);
            p.solid(100.0, 40.0, 90.0 * cook, 8.0, YELLOW);
            p.text("BURN", 100.0, 78.0, 1.0, [180, 180, 200, 255]);
            p.solid(100.0, 90.0, 90.0, 8.0, PANEL);
            let burn = if f.burn_max > 0.0 {
                (f.burn / f.burn_max).clamp(0.0, 1.0)
            } else {
                0.0
            };
            p.solid(100.0, 90.0, 90.0 * burn, 8.0, RED);
        }
        let cell = 32.0;
        let x0 = (w - cell * 9.0) * 0.5;
        let hy = 158.0;
        for i in 0..9 {
            let x = x0 + i as f32 * cell;
            p.solid(x, hy, 30.0, 30.0, PANEL_LIGHT);
            if i == self.game.inventory.selected {
                p.frame_rect(x, hy, 30.0, 30.0, 1.0, WHITE);
            }
            let s = self.game.inventory.slots[i];
            if !s.is_empty() {
                p.icon(s.item, x + 3.0, hy + 3.0, 24.0, WHITE);
                if s.count > 1 {
                    p.text(&format!("{}", s.count), x + 17.0, hy + 20.0, 1.0, WHITE);
                }
            }
        }
        p.text(
            "TAP A SLOT TO TAKE / HOTBAR TO LOAD",
            8.0,
            gfx::BOTTOM_H as f32 - 10.0,
            1.0,
            [165, 165, 185, 255],
        );
    }

    fn requirements(&self, index: usize) -> String {
        let mut out = String::new();
        if index < items::SHAPED.len() {
            let r = &items::SHAPED[index];
            let (_, need) = items::can_craft(&self.game.inventory, r);
            for (item, n) in need.iter().take(3) {
                out.push_str(&format!("{} {}  ", ui::label(*item), n));
            }
        } else {
            let r = &items::SHAPELESS[index - items::SHAPED.len()];
            for item in r.ingredients.iter().take(3) {
                out.push_str(&format!("{}  ", ui::label(*item)));
            }
        }
        out
    }

    fn build_bottom_pause(&self, p: &mut ui::Painter) {
        let w = gfx::BOTTOM_W as f32;
        p.text("PAUSED", w * 0.5 - 21.0, 26.0, 2.0, WHITE);
        let bw = w - 40.0;
        for (i, label) in ["RESUME", "SAVE WORLD", "QUIT TO TITLE"].iter().enumerate() {
            let y = 78.0 + i as f32 * 42.0;
            p.solid(20.0, y, bw, 34.0, PANEL_LIGHT);
            p.text(label, 20.0 + bw * 0.5 - label.len() as f32 * 3.0, y + 13.0, 1.0, WHITE);
        }
        p.text(
            &format!("SEED {}   TX {}   RX {}", self.game.seed as u32, 0, 0),
            20.0,
            gfx::BOTTOM_H as f32 - 12.0,
            1.0,
            [160, 160, 180, 255],
        );
    }

    /// Full-screen translucent blue drawn over the world, not the interface:
    /// the top HUD is painted after it and stays at its own colours.
    fn draw_water_tint(&mut self) {
        let m = ortho(gfx::TOP_W as f32, gfx::TOP_H as f32);
        let w = gfx::TOP_W as f32;
        let h = gfx::TOP_H as f32;
        // The colour comes from the combiner constant: this build's flat pass
        // never delivers the vertex colour to the TEV, so REPLACE of the
        // primary colour paints white. Alpha blending (and so the 0x60 alpha
        // here) is already set by the pass begin.
        let p = |x: f32, y: f32| gfx::FlatVertex::new(x, y, 0.0, 0.0, [255, 255, 255, 255]);
        let verts = [
            p(0.0, 0.0),
            p(w, 0.0),
            p(w, h),
            p(0.0, 0.0),
            p(w, h),
            p(0.0, h),
        ];
        self.gfx.flat_plain_begin_const(&m, [0x28, 0x5a, 0xb4, 0x60]);
        self.gfx.draw_flat(&verts, 0, false);
    }

    fn draw_painter_top(&mut self, p: &ui::Painter) {
        let m = ortho(gfx::TOP_W as f32, gfx::TOP_H as f32);
        // Fills are textured with a white texel and modulated by the vertex
        // colour (see ui::solid_uv), so one pass covers fills, icons and text.
        self.gfx.flat_begin(&m);
        self.gfx.draw_flat(&p.verts, 0, false);
        self.gfx.draw_flat(&p.tex_verts, 0, false);
        self.gfx.draw_flat(&p.font_verts, 1, false);
    }

    fn draw_painter_bottom(&mut self, p: &ui::Painter) {
        let m = gfx::ui_ortho_bottom(gfx::BOTTOM_W as f32, gfx::BOTTOM_H as f32);
        self.gfx.flat_begin(&m);
        self.gfx.draw_flat(&p.verts, 0, false);
        self.gfx.draw_flat(&p.tex_verts, 0, false);
        self.gfx.draw_flat(&p.font_verts, 1, false);
    }

    /// Open the screen the bottom screen's Items/Craft button leads to: the
    /// creative palette in creative mode, the crafting list otherwise. The touch
    /// button and the X key both come through here so the two cannot drift.
    fn open_inventory(&mut self) {
        if self.game.player.mode == GameMode::Creative {
            self.creative_scroll = 0;
            self.screen = Screen::Creative;
        } else {
            self.craft_rows = ui::recipe_rows(&self.game.inventory);
            self.craft_scroll = 0;
            self.screen = Screen::Craft;
        }
    }

    fn close_container(&mut self) {
        self.container = None;
        self.screen = Screen::Play;
    }

    fn finish_sign(&mut self) {
        if let Some((x, y, z)) = self.sign_pos.take() {
            self.game.set_sign_text(x, y, z, self.sign_text.clone());
        }
        self.screen = Screen::Play;
    }

    /// Start a fresh world. Only the confirmed New World tap reaches here: an
    /// accidental tap must not replace a world the player is still using.
    fn new_world(&mut self) {
        let seed = unsafe { (sys::osGetTime() as u64) ^ 0x5DEECE66D };
        self.game = Game::new(seed);
        self.game.player.mode = GameMode::Creative;
        self.game.player.flying = true;
        self.sections.clear();
        self.pending.clear();
        self.drawn.clear();
        self.container = None;
        self.sign_pos = None;
        self.creative_tab = 0;
        self.creative_scroll = 0;
        self.autosave = 0.0;
        self.game.message("New world");
        self.screen = Screen::Play;
    }

    /// Title screen. The world pass is skipped: the title has its own layout,
    /// and a chunk stream behind it would only slow the menu down.
    fn render_menu(&mut self) {
        if !self.gfx.begin_frame(0x2b4a78ff, 0x11131aff) {
            return;
        }
        let mut top = ui::Painter::new();
        self.build_menu_top(&mut top);
        self.draw_painter_top(&top);
        self.gfx.draw_on_bottom();
        let mut bottom = ui::Painter::new();
        self.build_bottom_menu(&mut bottom);
        self.draw_painter_bottom(&bottom);
        self.gfx.end_frame();
    }

    fn build_menu_top(&self, p: &mut ui::Painter) {
        let w = gfx::TOP_W as f32;
        let h = gfx::TOP_H as f32;
        // Sun and a block horizon: the title reads as this game, not as a plain
        // text page. The icons are the atlas art the world itself uses.
        p.solid(w - 86.0, 20.0, 46.0, 46.0, [255, 236, 146, 255]);
        p.solid(0.0, h - 62.0, w, 22.0, [96, 168, 68, 255]);
        p.solid(0.0, h - 40.0, w, 40.0, [124, 88, 56, 255]);
        for (i, id) in [
            blocks::b::GRASS,
            blocks::b::STONE,
            blocks::b::PLANKS_OAK,
            blocks::b::COBBLESTONE,
        ]
        .iter()
        .enumerate()
        {
            p.icon(*id, 96.0 + i as f32 * 52.0, h - 92.0, 44.0, WHITE);
        }
        let title = "CRAFT3DS";
        let scale = 2.5;
        p.text_shadow(
            title,
            (w - p.text_width(title, scale)) * 0.5,
            54.0,
            scale,
            WHITE,
        );
        let sub = "BETA 1.8  -  BUILD, MINE, EXPLORE";
        p.text(
            sub,
            (w - p.text_width(sub, 1.0)) * 0.5,
            90.0,
            1.0,
            [198, 212, 232, 255],
        );
        let mode = "CREATIVE SANDBOX";
        p.text(
            mode,
            (w - p.text_width(mode, 1.0)) * 0.5,
            106.0,
            1.0,
            YELLOW,
        );
    }

    fn build_bottom_menu(&self, p: &mut ui::Painter) {
        let w = gfx::BOTTOM_W as f32;
        let h = gfx::BOTTOM_H as f32;
        p.solid(0.0, 0.0, w, h, [20, 23, 32, 255]);
        p.text("MAIN MENU", 12.0, 12.0, 1.0, [165, 165, 185, 255]);

        let bw = w - 56.0;
        let bx = 28.0;
        p.solid(bx, 56.0, bw, 48.0, [86, 140, 82, 235]);
        p.frame_rect(bx, 56.0, bw, 48.0, 2.0, WHITE);
        let label = "CONTINUE";
        p.text(
            label,
            bx + (bw - p.text_width(label, 1.5)) * 0.5,
            72.0,
            1.5,
            WHITE,
        );

        let confirm = if self.menu_confirm {
            [150, 70, 60, 235]
        } else {
            PANEL_LIGHT
        };
        p.solid(bx, 118.0, bw, 42.0, confirm);
        p.frame_rect(bx, 118.0, bw, 42.0, 1.0, [120, 120, 140, 230]);
        let label = if self.menu_confirm {
            "TAP AGAIN TO CONFIRM"
        } else {
            "NEW WORLD"
        };
        p.text(
            label,
            bx + (bw - p.text_width(label, 1.0)) * 0.5,
            132.0,
            1.0,
            WHITE,
        );

        p.text(
            "CONTINUE RETURNS TO THE LOADED WORLD",
            12.0,
            182.0,
            1.0,
            [150, 150, 170, 255],
        );
        p.text(
            &format!(
                "SEED {}   {} MOBS",
                self.game.seed as u32,
                self.game.entities.len()
            ),
            12.0,
            198.0,
            1.0,
            [150, 150, 170, 255],
        );
        p.text(
            "START BUTTON ALSO CONTINUES",
            12.0,
            220.0,
            1.0,
            [120, 120, 140, 255],
        );
    }

    fn handle_touch(&mut self, x: f32, y: f32) {
        let w = gfx::BOTTOM_W as f32;
        match self.screen {
            Screen::Menu => {
                let bw = w - 56.0;
                if x >= 28.0 && x <= 28.0 + bw {
                    if y >= 56.0 && y <= 104.0 {
                        self.menu_confirm = false;
                        self.screen = Screen::Play;
                    } else if y >= 118.0 && y <= 160.0 {
                        if self.menu_confirm {
                            self.menu_confirm = false;
                            self.new_world();
                        } else {
                            self.menu_confirm = true;
                        }
                    }
                }
            }
            Screen::Play => {
                if self.game.player.dead {
                    self.game.respawn();
                    return;
                }
                let bw = (w - 20.0) / 3.0;
                let bh = 40.0;
                for i in 0..9 {
                    let bx = 5.0 + (i % 3) as f32 * (bw + 5.0);
                    let by = 24.0 + (i / 3) as f32 * (bh + 4.0);
                    if x >= bx && x <= bx + bw && y >= by && y <= by + bh {
                        self.game.inventory.selected = i;
                        return;
                    }
                }
                let row = 24.0 + 3.0 * (bh + 4.0) + 4.0;
                let half = (w - 20.0) / 2.0;
                if y >= row && y <= row + 24.0 {
                    if x < 10.0 + half {
                        self.open_inventory();
                    } else {
                        save_game(&self.game);
                        self.game.dirty_save = false;
                        self.game.message("World saved");
                    }
                    return;
                }
                if y >= row + 30.0 && y <= row + 54.0 {
                    let quarter = (w - 20.0) / 4.0;
                    let mut which = 0;
                    for i in 0..4 {
                        let bx = 5.0 + i as f32 * (quarter + 3.0);
                        if x >= bx && x <= bx + quarter {
                            which = i;
                        }
                    }
                    match which {
                        0 => {
                            self.radius = match self.radius {
                                4 => 6,
                                6 => 8,
                                _ => 4,
                            };
                            self.game.message("Draw distance changed");
                        }
                        1 => {
                            // A tap is one full swing: enough progress for a
                            // survival break, and instant in creative mode.
                            self.touch_dig = 8;
                            for _ in 0..30 {
                                self.game.update_breaking(0.05);
                            }
                        }
                        2 => {
                            self.touch_place = 8;
                            self.game.use_held();
                        }
                        _ => self.screen = Screen::Pause,
                    }
                }
            }
            Screen::Craft => {
                if x >= w - 52.0 && y <= 18.0 {
                    self.screen = Screen::Play;
                    return;
                }
                let per_page = 6;
                let max_scroll = self.craft_rows.len().saturating_sub(per_page);
                let scroll = self.craft_scroll.min(max_scroll);
                for (i, row) in self.craft_rows.iter().enumerate().skip(scroll).take(per_page) {
                    let ry = 22.0 + (i - scroll) as f32 * 33.0;
                    if y >= ry && y <= ry + 30.0 && x >= 4.0 {
                        let index = row.index;
                        let craftable = row.craftable;
                        if craftable && items::craft_recipe(&mut self.game.inventory, index) {
                            self.game.message("Crafted");
                            self.game.dirty_save = true;
                        }
                        self.craft_rows = ui::recipe_rows(&self.game.inventory);
                        return;
                    }
                }
                if y > gfx::BOTTOM_H as f32 - 22.0 {
                    self.craft_scroll = if scroll < max_scroll { scroll + per_page } else { 0 };
                }
            }
            Screen::Creative => {
                if x >= w - 52.0 && y <= 18.0 {
                    self.screen = Screen::Play;
                    return;
                }
                if y >= 19.0 && y < 38.0 {
                    let tab = (x / (w / CREATIVE_TABS.len() as f32)).floor().max(0.0) as usize;
                    let tab = tab.min(CREATIVE_TABS.len() - 1);
                    if tab != self.creative_tab {
                        self.creative_tab = tab;
                        self.creative_scroll = 0;
                    }
                    return;
                }
                let total = creative_len(self.creative_tab);
                let scroll = self.creative_scroll.min(max_palette_scroll(total));
                for i in 0..PALETTE_PER_PAGE {
                    let idx = scroll + i;
                    if idx >= total {
                        break;
                    }
                    let (bx, by) = palette_cell(i);
                    if x >= bx && x <= bx + 32.0 && y >= by && y <= by + 32.0 {
                        let id = creative_item(self.creative_tab, idx);
                        self.game
                            .creative_give(id, items::max_stack(id).max(1));
                        return;
                    }
                }
                if y > gfx::BOTTOM_H as f32 - 22.0 {
                    let max_scroll = max_palette_scroll(total);
                    self.creative_scroll = if scroll < max_scroll {
                        scroll + PALETTE_PER_PAGE
                    } else {
                        0
                    };
                }
            }
            Screen::Chest => {
                if x >= w - 52.0 && y <= 18.0 {
                    self.close_container();
                    return;
                }
                let Some(c) = self.container else {
                    return;
                };
                let cell = 32.0;
                let x0 = (w - cell * 9.0) * 0.5;
                for i in 0..self.game.container_slots(c) {
                    let bx = x0 + (i % 9) as f32 * cell;
                    let by = 22.0 + (i / 9) as f32 * cell;
                    if x >= bx && x <= bx + 30.0 && y >= by && y <= by + 30.0 {
                        self.game.container_take(c, i);
                        return;
                    }
                }
                if let Some(i) = hotbar_slot_at(x, y, 136.0) {
                    self.game.inventory.selected = i;
                    self.game.container_put_held(c);
                }
            }
            Screen::Sign => {
                if y >= 180.0 {
                    if x >= w - 112.0 {
                        self.finish_sign();
                    } else if x >= 130.0 {
                        self.sign_text.pop();
                    } else if x >= 5.0 {
                        if self.sign_text.len() < 64 {
                            self.sign_text.push(' ');
                        }
                    }
                    return;
                }
                if y >= 56.0 && y < 174.0 {
                    const ROWS: [&str; 4] = ["ABCDEFGHIJ", "KLMNOPQRST", "UVWXYZ0123", "456789 ._-"];
                    let row = ((y - 56.0) / 30.0) as usize;
                    let col = ((x - 5.0) / 31.0) as usize;
                    if row < ROWS.len() && col < 10 {
                        if let Some(ch) = ROWS[row].chars().nth(col) {
                            if self.sign_text.len() < 64 {
                                self.sign_text.push(ch);
                            }
                        }
                    }
                }
            }
            Screen::Dispenser => {
                if x >= w - 52.0 && y <= 18.0 {
                    self.close_container();
                    return;
                }
                let Some(c) = self.container else {
                    return;
                };
                let cell = 32.0;
                let x0 = (w - cell * 9.0) * 0.5;
                for i in 0..self.game.container_slots(c) {
                    let bx = x0 + (i % 9) as f32 * cell;
                    let by = 22.0 + (i / 9) as f32 * cell;
                    if x >= bx && x <= bx + 30.0 && y >= by && y <= by + 30.0 {
                        self.game.container_take(c, i);
                        return;
                    }
                }
                if let Some(i) = hotbar_slot_at(x, y, 136.0) {
                    self.game.inventory.selected = i;
                    self.game.container_put_held(c);
                }
            }
            Screen::Furnace => {
                if x >= w - 52.0 && y <= 18.0 {
                    self.close_container();
                    return;
                }
                let Some(c) = self.container else {
                    return;
                };
                let slots = [(40.0f32, 26.0f32), (40.0, 82.0), (214.0, 54.0)];
                for (i, (bx, by)) in slots.iter().enumerate() {
                    if x >= *bx && x <= *bx + 44.0 && y >= *by && y <= *by + 44.0 {
                        self.game.container_take(c, i);
                        return;
                    }
                }
                if let Some(i) = hotbar_slot_at(x, y, 158.0) {
                    self.game.inventory.selected = i;
                    self.game.container_put_held(c);
                }
            }
            Screen::Pause => {
                let bw = w - 40.0;
                for i in 0..3 {
                    let by = 78.0 + i as f32 * 42.0;
                    if x >= 20.0 && x <= 20.0 + bw && y >= by && y <= by + 34.0 {
                        match i {
                            0 => self.screen = Screen::Play,
                            1 => {
                                save_game(&self.game);
                                self.game.dirty_save = false;
                                self.screen = Screen::Play;
                                self.game.message("World saved");
                            }
                            _ => {
                                save_game(&self.game);
                                self.game.dirty_save = false;
                                self.menu_confirm = false;
                                self.screen = Screen::Menu;
                            }
                        }
                        return;
                    }
                }
            }
        }
    }
}

fn mob_colours(kind: MobKind) -> (Color, Color, Color) {
    match kind {
        MobKind::Pig => ([240, 160, 160, 255], [245, 175, 175, 255], [230, 140, 140, 255]),
        MobKind::Sheep => ([238, 238, 232, 255], [242, 236, 224, 255], [225, 220, 210, 255]),
        MobKind::Cow => ([60, 48, 40, 255], [70, 56, 46, 255], [235, 235, 230, 255]),
        MobKind::Chicken => ([240, 240, 240, 255], [250, 250, 250, 255], [240, 190, 60, 255]),
        MobKind::Squid => ([60, 70, 110, 255], [70, 80, 125, 255], [90, 100, 140, 255]),
        MobKind::Wolf => ([200, 200, 200, 255], [215, 215, 215, 255], [180, 180, 180, 255]),
        MobKind::Zombie => ([60, 120, 80, 255], [90, 150, 100, 255], [50, 90, 140, 255]),
        MobKind::Skeleton => ([200, 200, 200, 255], [220, 220, 215, 255], [190, 190, 190, 255]),
        MobKind::Creeper => ([80, 190, 80, 255], [90, 205, 90, 255], [70, 170, 70, 255]),
        MobKind::Spider | MobKind::CaveSpider => {
            ([50, 40, 40, 255], [70, 55, 55, 255], [45, 35, 35, 255])
        }
        MobKind::Silverfish => ([110, 112, 118, 255], [125, 128, 134, 255], [100, 102, 108, 255]),
        MobKind::Enderman => ([25, 22, 30, 255], [35, 30, 40, 255], [25, 22, 30, 255]),
        MobKind::ZombiePigman => ([160, 130, 130, 255], [180, 145, 140, 255], [90, 120, 90, 255]),
        MobKind::Ghast => ([235, 235, 235, 255], [245, 245, 245, 255], [220, 220, 220, 255]),
    }
}

/// Six faces of an axis-aligned box, flat shaded so edges stay readable.
/// Push one world-space box as projected screen-space triangles. Returns false
/// (and leaves nothing to draw) when a corner is behind the near plane, which
/// is what previously turned a mob into a screen-wide smear.
/// One screen-space line: both ends are projected, and the quad is built by
/// offsetting perpendicular to the segment on screen, so it keeps a constant
/// visible width whatever the angle.
/// Push one axis-aligned box as terrain-format triangles. The face brightness
/// factors keep a flat colour reading as a box rather than a silhouette.
fn push_box_verts(out: &mut Vec<Vertex>, min: [f32; 3], max: [f32; 3], color: Color) {
    let faces: [([[f32; 3]; 4], f32); 6] = [
        (
            [
                [max[0], min[1], max[2]],
                [max[0], min[1], min[2]],
                [max[0], max[1], min[2]],
                [max[0], max[1], max[2]],
            ],
            0.86,
        ),
        (
            [
                [min[0], min[1], min[2]],
                [min[0], min[1], max[2]],
                [min[0], max[1], max[2]],
                [min[0], max[1], min[2]],
            ],
            1.0,
        ),
        (
            [
                [min[0], max[1], max[2]],
                [max[0], max[1], max[2]],
                [max[0], max[1], min[2]],
                [min[0], max[1], min[2]],
            ],
            0.75,
        ),
        (
            [
                [min[0], min[1], min[2]],
                [max[0], min[1], min[2]],
                [max[0], min[1], max[2]],
                [min[0], min[1], max[2]],
            ],
            0.62,
        ),
        (
            [
                [min[0], min[1], max[2]],
                [max[0], min[1], max[2]],
                [max[0], max[1], max[2]],
                [min[0], max[1], max[2]],
            ],
            0.92,
        ),
        (
            [
                [max[0], min[1], min[2]],
                [min[0], min[1], min[2]],
                [min[0], max[1], min[2]],
                [max[0], max[1], min[2]],
            ],
            0.7,
        ),
    ];
    // One texel for every face, and a white one: the colour is carried by the
    // vertex and the texture stage multiplies whatever it samples.
    let wt = craft_core::blocks::tile::WOOL_WHITE as u32;
    let uv = [
        ((wt % 16) * 16 + 8) as f32 / 255.0,
        1.0 - (((wt / 16) * 16 + 8) as f32 / 255.0),
    ];
    for (quad, f) in faces {
        let col: Color = [
            (color[0] as f32 * f) as u8,
            (color[1] as f32 * f) as u8,
            (color[2] as f32 * f) as u8,
            color[3],
        ];
        for k in [0usize, 1, 2, 0, 2, 3] {
            out.push(Vertex {
                pos: quad[k],
                uv,
                col,
            });
        }
    }
}

/// Push one painting as a textured quad. The picture faces out of the wall, so
/// only the outward side is ever seen; both windings are emitted anyway because
/// a wall can be broken next to it and nothing should ever cull it away.
fn push_painting_verts(out: &mut Vec<Vertex>, p: &Painting) {
    let id = match p.variant {
        0 => blocks::b::PAINTING_SMALL,
        1 => blocks::b::PAINTING_MEDIUM,
        _ => blocks::b::PAINTING_LARGE,
    };
    let tile = blocks::def(id).tex[0];
    let tx = (tile % 16) as f32 * 16.0;
    let ty = (tile / 16) as f32 * 16.0;
    let u0 = tx / 255.0;
    let u1 = (tx + 15.0) / 255.0;
    let v_top = (255.0 - ty) / 255.0;
    let v_bottom = (255.0 - ty - 15.0) / 255.0;
    let near = if p.dir % 2 == 0 {
        p.z as f32
    } else {
        p.x as f32
    };
    let far = if p.dir % 2 == 0 {
        (p.z + p.w as i32) as f32
    } else {
        (p.x + p.w as i32) as f32
    };
    // Texture-space left of the viewer is not the same side for each facing.
    let flip = p.dir == 2 || p.dir == 3;
    let (left, right) = if flip { (far, near) } else { (near, far) };
    let e = 0.015;
    let plane = match p.dir {
        0 => (p.x + 1) as f32 - e,
        2 => p.x as f32 + e,
        1 => (p.z + 1) as f32 - e,
        _ => p.z as f32 + e,
    };
    let y0 = p.y as f32;
    let y1 = (p.y + p.h as i32) as f32;
    let corner = |a: f32, y: f32| -> [f32; 3] {
        if p.dir % 2 == 0 {
            [plane, y, a]
        } else {
            [a, y, plane]
        }
    };
    let v = [
        (corner(left, y0), [u0, v_bottom]),
        (corner(right, y0), [u1, v_bottom]),
        (corner(right, y1), [u1, v_top]),
        (corner(left, y1), [u0, v_top]),
    ];
    let col = [255, 255, 255, 255];
    for k in [0usize, 1, 2, 0, 2, 3] {
        out.push(Vertex {
            pos: v[k].0,
            uv: v[k].1,
            col,
        });
    }
    for k in [2usize, 1, 0, 3, 2, 0] {
        out.push(Vertex {
            pos: v[k].0,
            uv: v[k].1,
            col,
        });
    }
}

/// Push one block-outline edge as a thin box, so the outline is real geometry
/// and takes part in the depth test instead of floating over the world.
fn push_edge_box(out: &mut Vec<Vertex>, a: [f32; 3], b: [f32; 3], r: f32, color: Color) {
    push_box_verts(
        out,
        [
            a[0].min(b[0]) - r,
            a[1].min(b[1]) - r,
            a[2].min(b[2]) - r,
        ],
        [
            a[0].max(b[0]) + r,
            a[1].max(b[1]) + r,
            a[2].max(b[2]) + r,
        ],
        color,
    );
}

fn save_game(game: &Game) {
    // Verification runs must never overwrite the player's world. Both the boot
    // latch and a live marker block the write; the latch is what keeps a run
    // that outlives its marker from saving.
    if NO_SAVE.load(std::sync::atomic::Ordering::Relaxed)
        || std::path::Path::new("sdmc:/3ds/craft3ds/nosave.txt").exists()
    {
        return;
    }
    let data = game.to_bytes();
    if let Err(e) = std::fs::create_dir_all(SAVE_DIR) {
        println!("save: cannot create directory: {e}");
        return;
    }
    // Write a temporary file first so a crash mid-write cannot corrupt the
    // previous save.
    let file = save_file();
    let tmp = format!("{file}.tmp");
    if let Err(e) = std::fs::write(&tmp, &data) {
        println!("save: write failed: {e}");
        return;
    }
    if std::fs::rename(&tmp, file).is_err() {
        let _ = std::fs::copy(&tmp, file);
    }
    println!("save: {} bytes", data.len());
}

fn load_game() -> Option<Game> {
    match std::fs::read(save_file()) {
        Ok(data) => {
            println!("load: {} bytes", data.len());
            let mut game = Game::from_bytes(&data)?;
            // The save carries modified chunks only; the ground under the
            // player is generated on demand. Build the block of chunks around
            // them now, so a body saved inside a hillside is lifted out before
            // the first frame instead of after it.
            let p = game.player.body.pos;
            let center = ChunkPos::from_block(p.x.floor() as i32, p.z.floor() as i32);
            for dz in -1..=1 {
                for dx in -1..=1 {
                    game.generate_chunk(ChunkPos(center.0 + dx, center.1 + dz));
                }
            }
            game.unstick_player();
            Some(game)
        }
        Err(_) => None,
    }
}

/// Screen-space projection with the origin at the top left, matching how the
/// interface code lays itself out.
fn ortho(w: f32, h: f32) -> c3d::C3D_Mtx {
    gfx::ui_ortho(w, h)
}

/// Dump both screens for `frame`. Returns true when a dump came back as one flat
/// colour (the undrawn LCD buffer), so the caller can try again next frame.
fn dump_frame(frame: u32) -> bool {
    let top = dump_screen(sys::GFX_TOP, &format!("{SAVE_DIR}/top{frame}.raw"));
    let bot = dump_screen(sys::GFX_BOTTOM, &format!("{SAVE_DIR}/bot{frame}.raw"));
    top || bot
}

/// Write one LCD framebuffer to the SD card as `u16 width, u16 height, u8
/// format, pixels`, in the LCD's native BGR order and rotated exactly as the
/// display scans it out. `tools/raw2png.py` transposes it back. Returns true if
/// the picture is a single flat colour, which means this was the buffer the
/// display transfer had not filled yet.
fn dump_screen(screen: u8, path: &str) -> bool {
    unsafe {
        let mut w = 0u16;
        let mut h = 0u16;
        let fb = sys::gfxGetFramebuffer(screen, sys::GFX_LEFT, &mut w, &mut h);
        let fmt = sys::gfxGetScreenFormat(screen);
        if fb.is_null() || fmt != sys::GSP_BGR8_OES {
            return true;
        }
        let len = w as usize * h as usize * 3;
        let data = std::slice::from_raw_parts(fb as *const u8, len);
        let first = data[0];
        let flat = data.iter().step_by(1013).all(|b| *b == first);
        let mut out = Vec::with_capacity(len + 5);
        out.extend_from_slice(&w.to_le_bytes());
        out.extend_from_slice(&h.to_le_bytes());
        out.push(fmt as u8);
        out.extend_from_slice(data);
        let _ = std::fs::write(path, out);
        flat
    }
}

/// Overwrite the diagnostic line on the SD card. Emulator or console, this is
/// the only channel that survives without a terminal.
fn diag(line: &str) {
    let _ = std::fs::create_dir_all(SAVE_DIR);
    let _ = std::fs::write(format!("{SAVE_DIR}/stats.txt"), line);
}

/// Record how far startup got. On a console there is no terminal to read, so
/// the last stage marker left on the SD card is the only clue after a hang.
fn stage(tag: &str) {
    let _ = std::fs::create_dir_all(SAVE_DIR);
    let _ = std::fs::write(format!("{SAVE_DIR}/stage.txt"), tag);
    println!("stage: {tag}");
}

/// Write panics to the SD card. Without this, a panic during start-up closes the
/// application and leaves nothing to look at.
fn install_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let mut msg = String::new();
        if let Some(l) = info.location() {
            msg.push_str(&format!("{}:{}:{}\n", l.file(), l.line(), l.column()));
        }
        if let Some(s) = info.payload().downcast_ref::<&str>() {
            msg.push_str(s);
        } else if let Some(s) = info.payload().downcast_ref::<String>() {
            msg.push_str(s);
        }
        let _ = std::fs::create_dir_all(SAVE_DIR);
        let _ = std::fs::write(format!("{SAVE_DIR}/panic.txt"), &msg);
        previous(info);
    }));
}

fn main() {
    install_panic_hook();
    stage("boot");
    let apt = Apt::new().expect("APT service");
    let mut hid = Hid::new().expect("HID service");
    // libctru's gfx service must be up before citro3d touches the GPU.
    let _ctru_gfx = CtruGfx::new().expect("GFX service");
    stage("services");

    let mut app = App::new();
    stage("app");
    let mut frames = 0u32;
    while apt.main_loop() {
        hid.scan_input();
        app.frame(&mut hid);
        frames += 1;
        if frames == 1 {
            stage("frame1");
        } else if frames == 120 {
            stage("frame120");
        }
    }
    stage("loop-end");
}

/// Column-major perspective projection (right-handed, camera looks down -z).
fn perspective(fov_y: f32, aspect: f32, near: f32, far: f32) -> [f32; 16] {
    let f = 1.0 / (fov_y * 0.5).tan();
    let mut m = [0.0f32; 16];
    m[0] = f / aspect;
    m[5] = f;
    m[10] = (far + near) / (near - far);
    m[14] = (2.0 * far * near) / (near - far);
    m[11] = -1.0;
    m
}

/// Column-major view matrix looking from `eye` along `dir`.
fn look_at(eye: [f32; 3], dir: [f32; 3], up: [f32; 3]) -> [f32; 16] {
    let norm = |v: [f32; 3]| {
        let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(1e-6);
        [v[0] / l, v[1] / l, v[2] / l]
    };
    let f = norm(dir);
    let sv = norm([
        f[1] * up[2] - f[2] * up[1],
        f[2] * up[0] - f[0] * up[2],
        f[0] * up[1] - f[1] * up[0],
    ]);
    let u = [
        sv[1] * f[2] - sv[2] * f[1],
        sv[2] * f[0] - sv[0] * f[2],
        sv[0] * f[1] - sv[1] * f[0],
    ];
    let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let mut m = [0.0f32; 16];
    m[0] = sv[0];
    m[1] = u[0];
    m[2] = -f[0];
    m[4] = sv[1];
    m[5] = u[1];
    m[6] = -f[1];
    m[8] = sv[2];
    m[9] = u[2];
    m[10] = -f[2];
    m[12] = -dot(sv, eye);
    m[13] = -dot(u, eye);
    m[14] = dot(f, eye);
    m[15] = 1.0;
    m
}

/// Column-major matrix product a * b.
fn mat4_mul(a: &[f32; 16], b: &[f32; 16]) -> [f32; 16] {
    let mut out = [0.0f32; 16];
    for c in 0..4usize {
        for r in 0..4usize {
            let mut acc = 0.0;
            for k in 0..4usize {
                acc += a[k * 4 + r] * b[c * 4 + k];
            }
            out[c * 4 + r] = acc;
        }
    }
    out
}
