//! Block and tile registry.
//!
//! Block ids and texture-tile slots are both produced by numbering macros from
//! a single ordered list, so `craft_core` and the asset baker can never disagree
//! about which tile belongs to which block face.
//!
//! The block set covers Minecraft Beta 1.8's building blocks, ores, plants,
//! liquids and utility blocks. Where Beta 1.8 used metadata for variants (wood
//! types, wool colours, slab halves) this port uses distinct ids instead: it is
//! the same information, in a form that keeps the mesh and save code simple.

#![allow(clippy::needless_range_loop)]

/// Texture tile ids. `TILE_NAMES[i]` is the file stem the asset baker looks for
/// and the procedural fallback it generates when no resource pack is supplied.
macro_rules! tiles {
    ( $( $id:ident => $name:literal ),* $(,)? ) => {
        pub mod tile {
            tiles!(@ids 0u8; $( $id ),*);
        }
        pub static TILE_NAMES: &[&str] = &[ $( $name ),* ];
    };
    (@ids $n:expr; $first:ident $(, $rest:ident )* ) => {
        pub const $first: u8 = $n;
        tiles!(@ids $n + 1u8; $( $rest ),*);
    };
    (@ids $n:expr;) => {
        pub const COUNT: u8 = $n;
    };
}

tiles! {
    STONE => "stone",
    COBBLESTONE => "cobblestone",
    DIRT => "dirt",
    GRASS_TOP => "grass_top",
    GRASS_SIDE => "grass_side",
    SAND => "sand",
    GRAVEL => "gravel",
    GOLD_ORE => "gold_ore",
    IRON_ORE => "iron_ore",
    COAL_ORE => "coal_ore",
    DIAMOND_ORE => "diamond_ore",
    REDSTONE_ORE => "redstone_ore",
    LAPIS_ORE => "lapis_ore",
    LOG_OAK => "log_oak",
    LOG_OAK_TOP => "log_oak_top",
    LOG_SPRUCE => "log_spruce",
    LOG_SPRUCE_TOP => "log_spruce_top",
    LOG_BIRCH => "log_birch",
    LOG_BIRCH_TOP => "log_birch_top",
    LEAVES_OAK => "leaves_oak",
    LEAVES_SPRUCE => "leaves_spruce",
    LEAVES_BIRCH => "leaves_birch",
    GLASS => "glass",
    LAPIS_BLOCK => "lapis_block",
    SANDSTONE_TOP => "sandstone_top",
    SANDSTONE_SIDE => "sandstone_side",
    SANDSTONE_BOTTOM => "sandstone_bottom",
    WOOL_WHITE => "wool_white",
    WOOL_ORANGE => "wool_orange",
    WOOL_MAGENTA => "wool_magenta",
    WOOL_LIGHT_BLUE => "wool_light_blue",
    WOOL_YELLOW => "wool_yellow",
    WOOL_LIME => "wool_lime",
    WOOL_PINK => "wool_pink",
    WOOL_GRAY => "wool_gray",
    WOOL_LIGHT_GRAY => "wool_light_gray",
    WOOL_CYAN => "wool_cyan",
    WOOL_PURPLE => "wool_purple",
    WOOL_BLUE => "wool_blue",
    WOOL_BROWN => "wool_brown",
    WOOL_GREEN => "wool_green",
    WOOL_RED => "wool_red",
    WOOL_BLACK => "wool_black",
    DANDELION => "dandelion",
    ROSE => "rose",
    BROWN_MUSHROOM => "brown_mushroom",
    RED_MUSHROOM => "red_mushroom",
    GOLD_BLOCK => "gold_block",
    IRON_BLOCK => "iron_block",
    DIAMOND_BLOCK => "diamond_block",
    BRICK => "brick",
    TNT_TOP => "tnt_top",
    TNT_SIDE => "tnt_side",
    TNT_BOTTOM => "tnt_bottom",
    BOOKSHELF => "bookshelf",
    MOSSY_COBBLESTONE => "mossy_cobblestone",
    OBSIDIAN => "obsidian",
    TORCH => "torch",
    FIRE => "fire",
    MOB_SPAWNER => "mob_spawner",
    CHEST_TOP => "chest_top",
    CHEST_SIDE => "chest_side",
    CHEST_FRONT => "chest_front",
    REDSTONE_WIRE => "redstone_wire",
    CRAFTING_TABLE_TOP => "crafting_table_top",
    CRAFTING_TABLE_SIDE => "crafting_table_side",
    CRAFTING_TABLE_FRONT => "crafting_table_front",
    WHEAT => "wheat",
    FARMLAND => "farmland",
    FURNACE_TOP => "furnace_top",
    FURNACE_SIDE => "furnace_side",
    FURNACE_FRONT => "furnace_front",
    FURNACE_FRONT_LIT => "furnace_front_lit",
    LADDER => "ladder",
    RAIL => "rail",
    LEVER => "lever",
    REDSTONE_TORCH => "redstone_torch",
    SNOW => "snow",
    ICE => "ice",
    CACTUS_TOP => "cactus_top",
    CACTUS_SIDE => "cactus_side",
    CACTUS_BOTTOM => "cactus_bottom",
    CLAY => "clay",
    SUGAR_CANE => "sugar_cane",
    JUKEBOX_TOP => "jukebox_top",
    JUKEBOX_SIDE => "jukebox_side",
    SIGN => "sign",
    TRAPDOOR => "trapdoor",
    BED => "bed",
    NOTE_BLOCK => "note_block",
    PAINTING_SMALL => "painting_small",
    PAINTING_MEDIUM => "painting_medium",
    PAINTING_LARGE => "painting_large",
    FENCE => "fence",
    PUMPKIN_TOP => "pumpkin_top",
    PUMPKIN_SIDE => "pumpkin_side",
    PUMPKIN_FACE => "pumpkin_face",
    NETHERRACK => "netherrack",
    SOUL_SAND => "soul_sand",
    GLOWSTONE => "glowstone",
    PORTAL => "portal",
    CAKE_TOP => "cake_top",
    CAKE_SIDE => "cake_side",
    REPEATER => "repeater",
    STONE_BRICKS => "stone_bricks",
    MOSSY_STONE_BRICKS => "mossy_stone_bricks",
    CRACKED_STONE_BRICKS => "cracked_stone_bricks",
    MELON_TOP => "melon_top",
    MELON_SIDE => "melon_side",
    VINE => "vine",
    IRON_BARS => "iron_bars",
    GLASS_PANE => "glass_pane",
    MUSHROOM_BLOCK_SKIN => "mushroom_block_skin",
    MUSHROOM_BLOCK_INSIDE => "mushroom_block_inside",
    TALL_GRASS => "tall_grass",
    DEAD_BUSH => "dead_bush",
    SAPLING_OAK => "sapling_oak",
    SAPLING_SPRUCE => "sapling_spruce",
    SAPLING_BIRCH => "sapling_birch",
    DOOR_WOOD_UPPER => "door_wood_upper",
    DOOR_WOOD_LOWER => "door_wood_lower",
    DOOR_IRON_UPPER => "door_iron_upper",
    DOOR_IRON_LOWER => "door_iron_lower",
    PLANKS_OAK => "planks_oak",
    PLANKS_SPRUCE => "planks_spruce",
    PLANKS_BIRCH => "planks_birch",
    BEDROCK => "bedrock",
    WATER => "water",
    LAVA => "lava",
    SNOW_GRASS_SIDE => "snow_grass_side",
    DISPENSER_FRONT => "dispenser_front",
    DISPENSER_SIDE => "dispenser_side",
    DISPENSER_TOP => "dispenser_top",
    RAIL_POWERED => "rail_powered",
    RAIL_DETECTOR => "rail_detector",
    END_STONE => "end_stone",
    END_PORTAL => "end_portal",
}

/// Item icons live in the same atlas, after the block tiles.
macro_rules! itemtiles {
    ( $( $id:ident => $name:literal ),* $(,)? ) => {
        pub mod ic {
            itemtiles!(@ids 0u8; $( $id ),*);
        }
        pub static ICON_NAMES: &[&str] = &[ $( $name ),* ];
    };
    (@ids $n:expr; $first:ident $(, $rest:ident )* ) => {
        pub const $first: u8 = $n;
        itemtiles!(@ids $n + 1u8; $( $rest ),*);
    };
    (@ids $n:expr;) => {
        pub const COUNT: u8 = $n;
    };
}

// Icon tile ids are relative to `tile::COUNT`.
itemtiles! {
    STICK => "item_stick",
    COAL => "item_coal",
    CHARCOAL => "item_charcoal",
    DIAMOND => "item_diamond",
    IRON_INGOT => "item_iron_ingot",
    GOLD_INGOT => "item_gold_ingot",
    REDSTONE => "item_redstone",
    CLAY_BALL => "item_clay_ball",
    BRICK_ITEM => "item_brick",
    FLINT => "item_flint",
    BOW => "item_bow",
    ARROW => "item_arrow",
    SWORD_WOOD => "item_sword_wood",
    SWORD_STONE => "item_sword_stone",
    SWORD_IRON => "item_sword_iron",
    SWORD_GOLD => "item_sword_gold",
    SWORD_DIAMOND => "item_sword_diamond",
    PICK_WOOD => "item_pick_wood",
    PICK_STONE => "item_pick_stone",
    PICK_IRON => "item_pick_iron",
    PICK_GOLD => "item_pick_gold",
    PICK_DIAMOND => "item_pick_diamond",
    AXE_WOOD => "item_axe_wood",
    AXE_STONE => "item_axe_stone",
    AXE_IRON => "item_axe_iron",
    SHOVEL_WOOD => "item_shovel_wood",
    SHOVEL_STONE => "item_shovel_stone",
    SHOVEL_IRON => "item_shovel_iron",
    SHOVEL_DIAMOND => "item_shovel_diamond",
    HOE_WOOD => "item_hoe_wood",
    HOE_STONE => "item_hoe_stone",
    HOE_IRON => "item_hoe_iron",
    APPLE => "item_apple",
    BREAD => "item_bread",
    PORKCHOP => "item_porkchop",
    COOKED_PORKCHOP => "item_cooked_porkchop",
    RAW_BEEF => "item_raw_beef",
    STEAK => "item_steak",
    RAW_CHICKEN => "item_raw_chicken",
    COOKED_CHICKEN => "item_cooked_chicken",
    ROTTEN_FLESH => "item_rotten_flesh",
    MELON_SLICE => "item_melon_slice",
    MUSHROOM_STEW => "item_mushroom_stew",
    GOLDEN_APPLE => "item_golden_apple",
    WHEAT_ITEM => "item_wheat",
    SEEDS => "item_seeds",
    BUCKET => "item_bucket",
    BONE => "item_bone",
    STRING => "item_string",
    FEATHER => "item_feather",
    GUNPOWDER => "item_gunpowder",
    SLIMEBALL => "item_slimeball",
    ENDER_PEARL => "item_ender_pearl",
    LEATHER => "item_leather",
    WATER_BUCKET => "item_water_bucket",
    LAVA_BUCKET => "item_lava_bucket",
    MINECART => "item_minecart",
    BOAT => "item_boat",
    COOKIE => "item_cookie",
    RAW_FISH => "item_raw_fish",
    COOKED_FISH => "item_cooked_fish",
    BOWL => "item_bowl",
    PAPER => "item_paper",
    BOOK => "item_book",
    SUGAR => "item_sugar",
    SHEARS => "item_shears",
    FLINT_STEEL => "item_flint_steel",
    HELMET_LEATHER => "item_helmet_leather",
    CHEST_LEATHER => "item_chest_leather",
    LEGS_LEATHER => "item_legs_leather",
    BOOTS_LEATHER => "item_boots_leather",
    HELMET_CHAIN => "item_helmet_chain",
    CHEST_CHAIN => "item_chest_chain",
    LEGS_CHAIN => "item_legs_chain",
    BOOTS_CHAIN => "item_boots_chain",
    HELMET_IRON => "item_helmet_iron",
    CHEST_IRON => "item_chest_iron",
    LEGS_IRON => "item_legs_iron",
    BOOTS_IRON => "item_boots_iron",
    HELMET_GOLD => "item_helmet_gold",
    CHEST_GOLD => "item_chest_gold",
    LEGS_GOLD => "item_legs_gold",
    BOOTS_GOLD => "item_boots_gold",
    HELMET_DIAMOND => "item_helmet_diamond",
    CHEST_DIAMOND => "item_chest_diamond",
    LEGS_DIAMOND => "item_legs_diamond",
    BOOTS_DIAMOND => "item_boots_diamond",
    RECORD => "item_record",
}

/// A cuboid in sixteenths of a block, used for collision and for rendering
/// non-cube blocks.
#[derive(Clone, Copy, Debug)]
pub struct UBox {
    pub min: [u8; 3],
    pub max: [u8; 3],
}

const fn ub(min: [u8; 3], max: [u8; 3]) -> UBox {
    UBox { min, max }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Shape {
    /// Full cube.
    Cube,
    /// Two crossed quads (flowers, saplings, crops, tall grass).
    Cross,
    /// Lower half of a block.
    SlabLower,
    /// Upper half of a block.
    SlabUpper,
    /// Flowing/still liquid, rendered at 14/16 height.
    Liquid,
    /// Small post (torches, levers).
    Post,
    /// Thin centre pane (glass panes, iron bars).
    Pane,
    /// Fence: centre post plus two rails.
    Fence,
    /// Fence gate: a panel that swings open around one side.
    Gate,
    /// Trapdoor: a hinged panel in the floor or ceiling.
    Trapdoor,
    /// Sign: a standing post or a board hung on a wall.
    Sign,
    /// Bed: a low two-cell mattress.
    Bed,
    /// Pressure plate: a one-sixteenth-high pad.
    Plate,
    /// Button: a small panel on a floor or wall.
    Button,
    /// Piston body, optionally extended towards its facing.
    Piston,
    /// Painting: a flat picture hanging on a wall.
    Painting,
    /// Cake: a flat block whose height drops with each slice.
    Cake,
    /// Door: flat panel against one side.
    Door,
    /// Ladder/vine: flat panel flush with a wall.
    WallPlate,
    /// Cactus: full cube inset by one sixteenth.
    Inset,
    /// Stairs: a half slab with a step on the side it rises towards.
    Stairs,
    /// Flat plate lying on the floor (redstone wire).
    Flat,
    /// A rail: flat, sloped or curved, drawn along its state's shape.
    Rail,
}

// ---------------------------------------------------------------------------
// Block state
// ---------------------------------------------------------------------------
//
// Every block carries one state byte next to its id (see `Chunk`). Only the
// shapes that can face somewhere use it; the rest ignore it.
//
//   bits 0..1  direction: 0 = +X, 1 = +Z, 2 = -X, 3 = -Z
//   bit 2      flipped: upper slab, upside-down stairs
//   bit 3      wall: a torch/lever on a wall rather than on the floor

pub const STATE_DIR_MASK: u8 = 0b11;
pub const STATE_FLIP: u8 = 0b0100;
pub const STATE_WALL: u8 = 0b1000;
// Liquids store their flow level in bits 4..6 and a falling flag in bit 7.
// Level 0 is a source; 1..=7 are flowing water, 1..=3 flowing lava.
pub const STATE_LEVEL_SHIFT: u8 = 4;
pub const STATE_LEVEL_MASK: u8 = 0b0111_0000;
pub const STATE_FALLING: u8 = 0b1000_0000;

// Slabs reuse the state byte to remember a double slab. Bit 7 is otherwise
// only used by flowing liquids, and a slab is never a liquid, so the same bit
// can mean "full block" on the slab shapes.
pub const SLAB_DOUBLE: u8 = 0b1000_0000;

// Door states reuse the same byte but mean different things on a door:
// bit 2 open, bit 3 upper half, bit 4 hinge side. No other block reads those
// bits as anything else, because a state only means something to the shape
// that consumes it.
pub const DOOR_OPEN: u8 = 0b0100;
pub const DOOR_UPPER: u8 = 0b1000;
pub const DOOR_HINGE: u8 = 0b0001_0000;

// A fence gate uses bit 7 for its swung-open state, like a door's open bit.
pub const GATE_OPEN: u8 = 0b1000_0000;

// Redstone components use the same byte for their own purposes: wire bits
// 4..7 carry power 0..15, a lever bit 4 is on, and a repeater bit 4 is powered
// with its delay in bits 5..6.
pub const LEVER_ON: u8 = 0b0001_0000;

// Rails keep their ten shape variants in bits 0..3. Bit 4 means powered for a
// powered rail and occupied by a cart for a detector rail; no rail is ever a
// wire, so that bit never means 15-step power here.
pub const RAIL_SHAPE_MASK: u8 = 0b0000_1111;
pub const RAIL_POWERED: u8 = 0b0001_0000;
pub const RAIL_NS: u8 = 0;
pub const RAIL_EW: u8 = 1;
pub const RAIL_ASC_E: u8 = 2;
pub const RAIL_ASC_W: u8 = 3;
pub const RAIL_ASC_S: u8 = 4;
pub const RAIL_ASC_N: u8 = 5;
pub const RAIL_CURVE_SE: u8 = 6;
pub const RAIL_CURVE_SW: u8 = 7;
pub const RAIL_CURVE_NW: u8 = 8;
pub const RAIL_CURVE_NE: u8 = 9;

/// Whether a rail of `shape` leads out towards horizontal direction `dir`
/// (0 = +X, 1 = +Z, 2 = -X, 3 = -Z).
pub fn rail_connects(shape: u8, dir: u8) -> bool {
    match shape & RAIL_SHAPE_MASK {
        RAIL_NS => dir == 1 || dir == 3,
        RAIL_EW => dir == 0 || dir == 2,
        RAIL_ASC_E | RAIL_ASC_W => dir == 0 || dir == 2,
        RAIL_ASC_S | RAIL_ASC_N => dir == 1 || dir == 3,
        RAIL_CURVE_SE => dir == 1 || dir == 0,
        RAIL_CURVE_SW => dir == 1 || dir == 2,
        RAIL_CURVE_NW => dir == 3 || dir == 2,
        RAIL_CURVE_NE => dir == 3 || dir == 0,
        _ => false,
    }
}

/// Which side a slope rises towards, for the four ascending shapes.
pub fn rail_slope_dir(shape: u8) -> Option<u8> {
    match shape & RAIL_SHAPE_MASK {
        RAIL_ASC_E => Some(0),
        RAIL_ASC_S => Some(1),
        RAIL_ASC_W => Some(2),
        RAIL_ASC_N => Some(3),
        _ => None,
    }
}

/// Shape that climbs towards `dir`.
pub const fn rail_slope_shape(dir: u8) -> u8 {
    match dir & 3 {
        0 => RAIL_ASC_E,
        1 => RAIL_ASC_S,
        2 => RAIL_ASC_W,
        _ => RAIL_ASC_N,
    }
}

/// Axis a straight piece runs along: 0 = X, 1 = Z.
pub fn rail_axis(shape: u8) -> u8 {
    match shape & RAIL_SHAPE_MASK {
        RAIL_EW | RAIL_ASC_E | RAIL_ASC_W => 0,
        _ => 1,
    }
}

/// Pick the shape that joins the given same-level neighbours.
///
/// Straight pieces win over curves when both opposite sides connect, which is
/// what keeps a crossing of two rail lines from turning into two bends.
pub fn rail_shape_from_connections(conn: [bool; 4]) -> u8 {
    let (e, s, w, n) = (conn[0], conn[1], conn[2], conn[3]);
    if n && s {
        return RAIL_NS;
    }
    if e && w {
        return RAIL_EW;
    }
    if e && s {
        return RAIL_CURVE_SE;
    }
    if s && w {
        return RAIL_CURVE_SW;
    }
    if w && n {
        return RAIL_CURVE_NW;
    }
    if n && e {
        return RAIL_CURVE_NE;
    }
    if e || w {
        return RAIL_EW;
    }
    RAIL_NS
}
pub const REPEATER_POWERED: u8 = 0b0001_0000;
pub const REPEATER_DELAY_SHIFT: u8 = 5;
pub const REPEATER_DELAY_MASK: u8 = 0b0110_0000;

#[inline]
pub fn wire_power(state: u8) -> u8 {
    state >> 4
}

#[inline]
pub fn wire_state(power: u8) -> u8 {
    (power & 15) << 4
}

/// Horizontal normals for the four direction codes.
pub const DIR_NORMALS: [[i32; 3]; 4] = [[1, 0, 0], [0, 0, 1], [-1, 0, 0], [0, 0, -1]];

pub const fn make_state(dir: u8, flip: bool, wall: bool) -> u8 {
    (dir & STATE_DIR_MASK)
        | if flip { STATE_FLIP } else { 0 }
        | if wall { STATE_WALL } else { 0 }
}

/// State byte for a liquid at `level` (0 = source) that is or is not falling.
pub const fn liquid_state(level: u8, falling: bool) -> u8 {
    ((level & 7) << STATE_LEVEL_SHIFT) | if falling { STATE_FALLING } else { 0 }
}

#[inline]
pub fn liquid_level(state: u8) -> u8 {
    (state & STATE_LEVEL_MASK) >> STATE_LEVEL_SHIFT
}

#[inline]
pub fn liquid_falling(state: u8) -> bool {
    state & STATE_FALLING != 0
}

/// Top surface of a liquid in sixteenths of a block.
///
/// Beta 1.8 draws a source one ninth below the block top and each flowing step
/// a ninth lower, so a stream visibly steps down towards the sea.
pub fn liquid_height(state: u8) -> u8 {
    if liquid_falling(state) {
        return 16;
    }
    let h = 16.0 * (1.0 - (liquid_level(state) as f32 + 1.0) / 9.0);
    (h.round() as u8).clamp(1, 16)
}

const FULL: &[UBox] = &[ub([0, 0, 0], [16, 16, 16])];
const LOWER: &[UBox] = &[ub([0, 0, 0], [16, 8, 16])];
const UPPER: &[UBox] = &[ub([0, 8, 0], [16, 16, 16])];
const POST: &[UBox] = &[ub([6, 0, 6], [10, 10, 10])];
const PANE: &[UBox] = &[ub([7, 0, 0], [9, 16, 16])];
const FENCE: &[UBox] = &[ub([6, 0, 6], [10, 24, 10])];
const GATE_CLOSED_X: &[UBox] = &[ub([0, 0, 6], [16, 16, 10])];
const GATE_CLOSED_Z: &[UBox] = &[ub([6, 0, 0], [10, 16, 16])];
const GATE_OPEN_X: &[UBox] = &[
    ub([0, 0, 6], [2, 16, 10]),
    ub([14, 0, 6], [16, 16, 10]),
];
const GATE_OPEN_Z: &[UBox] = &[
    ub([6, 0, 0], [10, 16, 2]),
    ub([6, 0, 14], [10, 16, 16]),
];
const TRAP_BOTTOM: &[UBox] = &[ub([0, 0, 0], [16, 3, 16])];
const TRAP_TOP: &[UBox] = &[ub([0, 13, 0], [16, 16, 16])];
const SIGN_POST: &[UBox] = &[ub([7, 0, 7], [9, 10, 9]), ub([1, 10, 7], [15, 16, 9])];
const BED: &[UBox] = &[ub([0, 0, 0], [16, 9, 16])];
const CAKE_BITES: [[UBox; 1]; 7] = [
    [ub([1, 0, 1], [15, 8, 15])],
    [ub([1, 0, 1], [15, 7, 15])],
    [ub([1, 0, 1], [15, 6, 15])],
    [ub([1, 0, 1], [15, 5, 15])],
    [ub([1, 0, 1], [15, 4, 15])],
    [ub([1, 0, 1], [15, 3, 15])],
    [ub([1, 0, 1], [15, 2, 15])],
];
const CAKE_BITES_MASK: u8 = 0b111;
const PLATE: &[UBox] = &[ub([1, 0, 1], [15, 1, 15])];
const BUTTON_FLOOR: &[UBox] = &[ub([5, 0, 5], [11, 2, 11])];
const PAINTING_FLAT: [[UBox; 1]; 4] = [
    [ub([15, 1, 1], [16, 15, 15])],
    [ub([1, 1, 15], [15, 15, 16])],
    [ub([0, 1, 1], [1, 15, 15])],
    [ub([1, 1, 0], [15, 15, 1])],
];
const PISTON_BODY: &[UBox] = &[ub([0, 0, 0], [16, 16, 16])];
const PISTON_EXTENDED: &[UBox] = &[ub([0, 0, 0], [16, 16, 16])];
const BUTTON_WALL: [[UBox; 1]; 4] = [
    [ub([14, 4, 5], [16, 12, 11])],
    [ub([5, 4, 14], [11, 12, 16])],
    [ub([0, 4, 5], [2, 12, 11])],
    [ub([5, 4, 0], [11, 12, 2])],
];
const SIGN_WALL: [[UBox; 1]; 4] = [
    [ub([14, 8, 0], [16, 16, 16])],
    [ub([0, 8, 14], [16, 16, 16])],
    [ub([0, 8, 0], [2, 16, 16])],
    [ub([0, 8, 0], [16, 16, 2])],
];
const TRAP_OPEN: [[UBox; 1]; 4] = [
    [ub([0, 0, 0], [3, 16, 16])],
    [ub([0, 0, 13], [16, 16, 16])],
    [ub([13, 0, 0], [16, 16, 16])],
    [ub([0, 0, 0], [16, 16, 3])],
];
const INSET: &[UBox] = &[ub([1, 0, 1], [15, 16, 15])];
const FLAT: &[UBox] = &[ub([0, 0, 0], [16, 1, 16])];
const NONE: &[UBox] = &[];

/// Flat panel against one side, for each direction.
const DOOR_DIR: [[UBox; 1]; 4] = [
    [ub([13, 0, 0], [16, 16, 16])],
    [ub([0, 0, 13], [16, 16, 16])],
    [ub([0, 0, 0], [3, 16, 16])],
    [ub([0, 0, 0], [16, 16, 3])],
];

/// Open door: the panel has swung a quarter turn, so it lies along the side of
/// the cell next to the wall it was closed against.
const DOOR_OPEN_DIR: [[UBox; 1]; 4] = [
    [ub([0, 0, 13], [16, 16, 16])],
    [ub([13, 0, 0], [16, 16, 16])],
    [ub([0, 0, 0], [16, 16, 3])],
    [ub([0, 0, 0], [3, 16, 16])],
];

/// Panel flush with the wall it hangs on, for each direction.
const PLATE_DIR: [[UBox; 1]; 4] = [
    [ub([15, 0, 0], [16, 16, 16])],
    [ub([0, 0, 15], [16, 16, 16])],
    [ub([0, 0, 0], [1, 16, 16])],
    [ub([0, 0, 0], [16, 16, 1])],
];

/// Wall torch collision, for each direction.
// Two coarse boxes keep the foot near the wall and cover the leaning flame.
// The mesher draws the visible torch as one smooth sheared cuboid, so these
// boxes define collision only and must stay stable for the player's footing.
const TORCH_WALL: [[UBox; 2]; 4] = [
    [ub([11, 3, 6], [15, 8, 10]), ub([7, 8, 6], [11, 13, 10])],
    [ub([6, 3, 11], [10, 8, 15]), ub([6, 8, 7], [10, 13, 11])],
    [ub([1, 3, 6], [5, 8, 10]), ub([5, 8, 6], [9, 13, 10])],
    [ub([6, 3, 1], [10, 8, 5]), ub([6, 8, 5], [10, 13, 9])],
];

/// Stairs: [flipped][direction], each a bottom half plus the rising step.
const STAIRS: [[[UBox; 2]; 4]; 2] = [
    [
        [ub([0, 0, 0], [16, 8, 16]), ub([8, 8, 0], [16, 16, 16])],
        [ub([0, 0, 0], [16, 8, 16]), ub([0, 8, 8], [16, 16, 16])],
        [ub([0, 0, 0], [16, 8, 16]), ub([0, 8, 0], [8, 16, 16])],
        [ub([0, 0, 0], [16, 8, 16]), ub([0, 8, 0], [16, 16, 8])],
    ],
    [
        [ub([0, 8, 0], [16, 16, 16]), ub([8, 0, 0], [16, 8, 16])],
        [ub([0, 8, 0], [16, 16, 16]), ub([0, 0, 8], [16, 8, 16])],
        [ub([0, 8, 0], [16, 16, 16]), ub([0, 0, 0], [8, 8, 16])],
        [ub([0, 8, 0], [16, 16, 16]), ub([0, 0, 0], [16, 8, 8])],
    ],
];

impl Shape {
    /// Collision boxes in block-local units of 1/16, for the default state.
    pub fn boxes(self) -> &'static [UBox] {
        self.boxes_state(0)
    }

    /// Collision and render boxes for one block state.
    ///
    /// Physics and the mesher both go through here, so a block can never
    /// collide as one shape and draw as another.
    pub fn boxes_state(self, state: u8) -> &'static [UBox] {
        let dir = (state & STATE_DIR_MASK) as usize;
        let flipped = state & STATE_FLIP != 0;
        match self {
            Shape::Cube => FULL,
            Shape::Liquid | Shape::Cross => NONE,
            Shape::SlabLower | Shape::SlabUpper => {
                if state & SLAB_DOUBLE != 0 {
                    return FULL;
                }
                // The state wins over the block id, so one slab block covers both
                // halves and old `stone_slab_top` columns still read correctly.
                let upper = (self == Shape::SlabUpper) != flipped;
                if upper {
                    UPPER
                } else {
                    LOWER
                }
            }
            Shape::Stairs => &STAIRS[flipped as usize][dir],
            Shape::Post => {
                if state & STATE_WALL != 0 {
                    &TORCH_WALL[dir]
                } else {
                    POST
                }
            }
            Shape::Pane => PANE,
            Shape::Fence => FENCE,
            Shape::Bed => BED,
            Shape::Cake => &CAKE_BITES[(state & CAKE_BITES_MASK) as usize],
            Shape::Plate => PLATE,
            Shape::Painting => &PAINTING_FLAT[dir],
            Shape::Piston => {
                if state & GATE_OPEN != 0 {
                    PISTON_EXTENDED
                } else {
                    PISTON_BODY
                }
            }
            Shape::Button => {
                if state & STATE_WALL != 0 {
                    &BUTTON_WALL[dir]
                } else {
                    BUTTON_FLOOR
                }
            }
            Shape::Sign => {
                if state & STATE_WALL != 0 {
                    &SIGN_WALL[dir]
                } else {
                    SIGN_POST
                }
            }
            Shape::Trapdoor => {
                if state & GATE_OPEN != 0 {
                    &TRAP_OPEN[dir]
                } else if state & STATE_FLIP != 0 {
                    TRAP_TOP
                } else {
                    TRAP_BOTTOM
                }
            }
            Shape::Gate => {
                let along_x = dir % 2 == 0;
                if state & GATE_OPEN != 0 {
                    if along_x { GATE_OPEN_X } else { GATE_OPEN_Z }
                } else if along_x {
                    GATE_CLOSED_X
                } else {
                    GATE_CLOSED_Z
                }
            }
            Shape::Door => {
                if state & DOOR_OPEN != 0 {
                    &DOOR_OPEN_DIR[dir]
                } else {
                    &DOOR_DIR[dir]
                }
            }
            Shape::WallPlate => &PLATE_DIR[dir],
            Shape::Inset => INSET,
            Shape::Flat => FLAT,
            // A rail is walked over, not stood on: its collision is the same
            // thin plate it always had, while the mesher draws the real shape.
            Shape::Rail => FLAT,
        }
    }

    pub fn is_cube(self) -> bool {
        matches!(self, Shape::Cube)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    None,
    Pickaxe,
    Axe,
    Shovel,
    Shears,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Drop {
    /// Drops itself.
    SelfBlock,
    /// Drops nothing (leaves without shears, glass, etc.).
    Nothing,
    /// Drops a specific block.
    Block(u16),
    /// Drops a specific item id (see `items`).
    Item(u16),
    /// Drops itself, or `Item` when broken with shears.
    SelfOrShears(u16),
}

pub struct BlockDef {
    pub name: &'static str,
    /// Tile per face: +X, -X, +Y (top), -Y (bottom), +Z, -Z.
    pub tex: [u8; 6],
    pub shape: Shape,
    /// Blocks movement.
    pub solid: bool,
    /// Fully blocks light and hides neighbouring faces.
    pub opaque: bool,
    /// Light emitted, 0..=15.
    pub light: u8,
    /// Light lost passing through, 1..=15 (1 for air-like).
    pub filter: u8,
    /// Alpha-tested rather than blended.
    pub cutout: bool,
    /// Can be replaced by placing a block into it.
    pub replaceable: bool,
    pub liquid: bool,
    /// Seconds to break bare-handed (0 = instant).
    pub hardness: f32,
    pub tool: Tool,
    pub drop: Drop,
}

const fn tex_all(t: u8) -> [u8; 6] {
    [t, t, t, t, t, t]
}

const fn tex_tsb(top: u8, side: u8, bottom: u8) -> [u8; 6] {
    [side, side, top, bottom, side, side]
}

const fn tex_tb(top: u8, bottom: u8, side: u8) -> [u8; 6] {
    [side, side, top, bottom, side, side]
}

/// Simple block with uniform texture.
const fn simple(name: &'static str, t: u8) -> BlockDef {
    BlockDef {
        name,
        tex: tex_all(t),
        shape: Shape::Cube,
        solid: true,
        opaque: true,
        light: 0,
        filter: 15,
        cutout: false,
        replaceable: false,
        liquid: false,
        hardness: 1.0,
        tool: Tool::None,
        drop: Drop::SelfBlock,
    }
}

/// Block ids are numbered from the same list as `BLOCKS`; `b::COUNT` is the
/// number of blocks.
macro_rules! blocks {
    ( $( $id:ident { $($field:tt)* } ),* $(,)? ) => {
        pub mod b {
            blocks!(@ids 0u16; $( $id ),*);
        }
        pub static BLOCKS: &[BlockDef] = &[ $( BlockDef { $($field)* } ),* ];
    };
    (@ids $n:expr; $first:ident $(, $rest:ident )* ) => {
        pub const $first: u16 = $n;
        blocks!(@ids $n + 1u16; $( $rest ),*);
    };
    (@ids $n:expr;) => {
        pub const COUNT: u16 = $n;
    };
}

blocks! {
    AIR { name: "air", tex: tex_all(0), shape: Shape::Cube, solid: false, opaque: false, light: 0, filter: 1, cutout: false, replaceable: true, liquid: false, hardness: 0.0, tool: Tool::None, drop: Drop::Nothing },
    STONE { name: "stone", tex: tex_all(tile::STONE), shape: Shape::Cube, solid: true, opaque: true, light: 0, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: 1.5, tool: Tool::Pickaxe, drop: Drop::Block(b::COBBLESTONE) },
    GRASS { name: "grass", tex: tex_tsb(tile::GRASS_TOP, tile::GRASS_SIDE, tile::DIRT), shape: Shape::Cube, solid: true, opaque: true, light: 0, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: 0.6, tool: Tool::Shovel, drop: Drop::Block(b::DIRT) },
    DIRT { name: "dirt", tex: tex_all(tile::DIRT), shape: Shape::Cube, solid: true, opaque: true, light: 0, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: 0.5, tool: Tool::Shovel, drop: Drop::SelfBlock },
    COBBLESTONE { name: "cobblestone", tex: tex_all(tile::COBBLESTONE), shape: Shape::Cube, solid: true, opaque: true, light: 0, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: 2.0, tool: Tool::Pickaxe, drop: Drop::SelfBlock },
    PLANKS_OAK { name: "planks_oak", tex: tex_all(tile::PLANKS_OAK), shape: Shape::Cube, solid: true, opaque: true, light: 0, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: 2.0, tool: Tool::Axe, drop: Drop::SelfBlock },
    PLANKS_SPRUCE { name: "planks_spruce", tex: tex_all(tile::PLANKS_SPRUCE), shape: Shape::Cube, solid: true, opaque: true, light: 0, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: 2.0, tool: Tool::Axe, drop: Drop::SelfBlock },
    PLANKS_BIRCH { name: "planks_birch", tex: tex_all(tile::PLANKS_BIRCH), shape: Shape::Cube, solid: true, opaque: true, light: 0, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: 2.0, tool: Tool::Axe, drop: Drop::SelfBlock },
    BEDROCK { name: "bedrock", tex: tex_all(tile::BEDROCK), shape: Shape::Cube, solid: true, opaque: true, light: 0, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: -1.0, tool: Tool::None, drop: Drop::Nothing },
    WATER { name: "water", tex: tex_all(tile::WATER), shape: Shape::Liquid, solid: false, opaque: false, light: 0, filter: 2, cutout: false, replaceable: true, liquid: true, hardness: -1.0, tool: Tool::None, drop: Drop::Nothing },
    LAVA { name: "lava", tex: tex_all(tile::LAVA), shape: Shape::Liquid, solid: false, opaque: false, light: 15, filter: 1, cutout: false, replaceable: true, liquid: true, hardness: -1.0, tool: Tool::None, drop: Drop::Nothing },
    SAND { name: "sand", tex: tex_all(tile::SAND), shape: Shape::Cube, solid: true, opaque: true, light: 0, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: 0.5, tool: Tool::Shovel, drop: Drop::SelfBlock },
    GRAVEL { name: "gravel", tex: tex_all(tile::GRAVEL), shape: Shape::Cube, solid: true, opaque: true, light: 0, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: 0.6, tool: Tool::Shovel, drop: Drop::SelfBlock },
    GOLD_ORE { name: "gold_ore", tex: tex_all(tile::GOLD_ORE), shape: Shape::Cube, solid: true, opaque: true, light: 0, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: 3.0, tool: Tool::Pickaxe, drop: Drop::SelfBlock },
    IRON_ORE { name: "iron_ore", tex: tex_all(tile::IRON_ORE), shape: Shape::Cube, solid: true, opaque: true, light: 0, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: 3.0, tool: Tool::Pickaxe, drop: Drop::SelfBlock },
    COAL_ORE { name: "coal_ore", tex: tex_all(tile::COAL_ORE), shape: Shape::Cube, solid: true, opaque: true, light: 0, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: 3.0, tool: Tool::Pickaxe, drop: Drop::SelfBlock },
    LOG_OAK { name: "log_oak", tex: tex_tsb(tile::LOG_OAK_TOP, tile::LOG_OAK, tile::LOG_OAK_TOP), shape: Shape::Cube, solid: true, opaque: true, light: 0, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: 2.0, tool: Tool::Axe, drop: Drop::SelfBlock },
    LOG_SPRUCE { name: "log_spruce", tex: tex_tsb(tile::LOG_SPRUCE_TOP, tile::LOG_SPRUCE, tile::LOG_SPRUCE_TOP), shape: Shape::Cube, solid: true, opaque: true, light: 0, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: 2.0, tool: Tool::Axe, drop: Drop::SelfBlock },
    LOG_BIRCH { name: "log_birch", tex: tex_tsb(tile::LOG_BIRCH_TOP, tile::LOG_BIRCH, tile::LOG_BIRCH_TOP), shape: Shape::Cube, solid: true, opaque: true, light: 0, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: 2.0, tool: Tool::Axe, drop: Drop::SelfBlock },
    LEAVES_OAK { name: "leaves_oak", tex: tex_all(tile::LEAVES_OAK), shape: Shape::Cube, solid: true, opaque: false, light: 0, filter: 2, cutout: true, replaceable: false, liquid: false, hardness: 0.2, tool: Tool::Shears, drop: Drop::SelfOrShears(crate::items::SAPLING_OAK_ITEM) },
    LEAVES_SPRUCE { name: "leaves_spruce", tex: tex_all(tile::LEAVES_SPRUCE), shape: Shape::Cube, solid: true, opaque: false, light: 0, filter: 2, cutout: true, replaceable: false, liquid: false, hardness: 0.2, tool: Tool::Shears, drop: Drop::SelfOrShears(crate::items::SAPLING_SPRUCE_ITEM) },
    LEAVES_BIRCH { name: "leaves_birch", tex: tex_all(tile::LEAVES_BIRCH), shape: Shape::Cube, solid: true, opaque: false, light: 0, filter: 2, cutout: true, replaceable: false, liquid: false, hardness: 0.2, tool: Tool::Shears, drop: Drop::SelfOrShears(crate::items::SAPLING_BIRCH_ITEM) },
    GLASS { name: "glass", tex: tex_all(tile::GLASS), shape: Shape::Cube, solid: true, opaque: false, light: 0, filter: 1, cutout: true, replaceable: false, liquid: false, hardness: 0.3, tool: Tool::None, drop: Drop::Nothing },
    LAPIS_ORE { name: "lapis_ore", tex: tex_all(tile::LAPIS_ORE), shape: Shape::Cube, solid: true, opaque: true, light: 0, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: 3.0, tool: Tool::Pickaxe, drop: Drop::SelfBlock },
    LAPIS_BLOCK { name: "lapis_block", tex: tex_all(tile::LAPIS_BLOCK), shape: Shape::Cube, solid: true, opaque: true, light: 0, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: 3.0, tool: Tool::Pickaxe, drop: Drop::SelfBlock },
    SANDSTONE { name: "sandstone", tex: tex_tsb(tile::SANDSTONE_TOP, tile::SANDSTONE_SIDE, tile::SANDSTONE_BOTTOM), shape: Shape::Cube, solid: true, opaque: true, light: 0, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: 0.8, tool: Tool::Pickaxe, drop: Drop::SelfBlock },
    WOOL_WHITE { name: "wool_white", tex: tex_all(tile::WOOL_WHITE), shape: Shape::Cube, solid: true, opaque: true, light: 0, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: 0.8, tool: Tool::Shears, drop: Drop::SelfBlock },
    WOOL_ORANGE { name: "wool_orange", tex: tex_all(tile::WOOL_ORANGE), shape: Shape::Cube, solid: true, opaque: true, light: 0, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: 0.8, tool: Tool::Shears, drop: Drop::SelfBlock },
    WOOL_MAGENTA { name: "wool_magenta", tex: tex_all(tile::WOOL_MAGENTA), shape: Shape::Cube, solid: true, opaque: true, light: 0, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: 0.8, tool: Tool::Shears, drop: Drop::SelfBlock },
    WOOL_LIGHT_BLUE { name: "wool_light_blue", tex: tex_all(tile::WOOL_LIGHT_BLUE), shape: Shape::Cube, solid: true, opaque: true, light: 0, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: 0.8, tool: Tool::Shears, drop: Drop::SelfBlock },
    WOOL_YELLOW { name: "wool_yellow", tex: tex_all(tile::WOOL_YELLOW), shape: Shape::Cube, solid: true, opaque: true, light: 0, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: 0.8, tool: Tool::Shears, drop: Drop::SelfBlock },
    WOOL_LIME { name: "wool_lime", tex: tex_all(tile::WOOL_LIME), shape: Shape::Cube, solid: true, opaque: true, light: 0, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: 0.8, tool: Tool::Shears, drop: Drop::SelfBlock },
    WOOL_PINK { name: "wool_pink", tex: tex_all(tile::WOOL_PINK), shape: Shape::Cube, solid: true, opaque: true, light: 0, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: 0.8, tool: Tool::Shears, drop: Drop::SelfBlock },
    WOOL_GRAY { name: "wool_gray", tex: tex_all(tile::WOOL_GRAY), shape: Shape::Cube, solid: true, opaque: true, light: 0, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: 0.8, tool: Tool::Shears, drop: Drop::SelfBlock },
    WOOL_LIGHT_GRAY { name: "wool_light_gray", tex: tex_all(tile::WOOL_LIGHT_GRAY), shape: Shape::Cube, solid: true, opaque: true, light: 0, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: 0.8, tool: Tool::Shears, drop: Drop::SelfBlock },
    WOOL_CYAN { name: "wool_cyan", tex: tex_all(tile::WOOL_CYAN), shape: Shape::Cube, solid: true, opaque: true, light: 0, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: 0.8, tool: Tool::Shears, drop: Drop::SelfBlock },
    WOOL_PURPLE { name: "wool_purple", tex: tex_all(tile::WOOL_PURPLE), shape: Shape::Cube, solid: true, opaque: true, light: 0, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: 0.8, tool: Tool::Shears, drop: Drop::SelfBlock },
    WOOL_BLUE { name: "wool_blue", tex: tex_all(tile::WOOL_BLUE), shape: Shape::Cube, solid: true, opaque: true, light: 0, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: 0.8, tool: Tool::Shears, drop: Drop::SelfBlock },
    WOOL_BROWN { name: "wool_brown", tex: tex_all(tile::WOOL_BROWN), shape: Shape::Cube, solid: true, opaque: true, light: 0, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: 0.8, tool: Tool::Shears, drop: Drop::SelfBlock },
    WOOL_GREEN { name: "wool_green", tex: tex_all(tile::WOOL_GREEN), shape: Shape::Cube, solid: true, opaque: true, light: 0, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: 0.8, tool: Tool::Shears, drop: Drop::SelfBlock },
    WOOL_RED { name: "wool_red", tex: tex_all(tile::WOOL_RED), shape: Shape::Cube, solid: true, opaque: true, light: 0, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: 0.8, tool: Tool::Shears, drop: Drop::SelfBlock },
    WOOL_BLACK { name: "wool_black", tex: tex_all(tile::WOOL_BLACK), shape: Shape::Cube, solid: true, opaque: true, light: 0, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: 0.8, tool: Tool::Shears, drop: Drop::SelfBlock },
    DANDELION { name: "dandelion", tex: tex_all(tile::DANDELION), shape: Shape::Cross, solid: false, opaque: false, light: 0, filter: 1, cutout: true, replaceable: true, liquid: false, hardness: 0.0, tool: Tool::None, drop: Drop::SelfBlock },
    ROSE { name: "rose", tex: tex_all(tile::ROSE), shape: Shape::Cross, solid: false, opaque: false, light: 0, filter: 1, cutout: true, replaceable: true, liquid: false, hardness: 0.0, tool: Tool::None, drop: Drop::SelfBlock },
    BROWN_MUSHROOM { name: "brown_mushroom", tex: tex_all(tile::BROWN_MUSHROOM), shape: Shape::Cross, solid: false, opaque: false, light: 1, filter: 1, cutout: true, replaceable: true, liquid: false, hardness: 0.0, tool: Tool::None, drop: Drop::SelfBlock },
    RED_MUSHROOM { name: "red_mushroom", tex: tex_all(tile::RED_MUSHROOM), shape: Shape::Cross, solid: false, opaque: false, light: 0, filter: 1, cutout: true, replaceable: true, liquid: false, hardness: 0.0, tool: Tool::None, drop: Drop::SelfBlock },
    GOLD_BLOCK { name: "gold_block", tex: tex_all(tile::GOLD_BLOCK), shape: Shape::Cube, solid: true, opaque: true, light: 0, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: 3.0, tool: Tool::Pickaxe, drop: Drop::SelfBlock },
    IRON_BLOCK { name: "iron_block", tex: tex_all(tile::IRON_BLOCK), shape: Shape::Cube, solid: true, opaque: true, light: 0, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: 5.0, tool: Tool::Pickaxe, drop: Drop::SelfBlock },
    DIAMOND_BLOCK { name: "diamond_block", tex: tex_all(tile::DIAMOND_BLOCK), shape: Shape::Cube, solid: true, opaque: true, light: 0, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: 5.0, tool: Tool::Pickaxe, drop: Drop::SelfBlock },
    DIAMOND_ORE { name: "diamond_ore", tex: tex_all(tile::DIAMOND_ORE), shape: Shape::Cube, solid: true, opaque: true, light: 0, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: 3.0, tool: Tool::Pickaxe, drop: Drop::Item(crate::items::DIAMOND) },
    REDSTONE_ORE { name: "redstone_ore", tex: tex_all(tile::REDSTONE_ORE), shape: Shape::Cube, solid: true, opaque: true, light: 0, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: 3.0, tool: Tool::Pickaxe, drop: Drop::Item(crate::items::REDSTONE) },
    STONE_SLAB { name: "cobblestone_slab", tex: tex_all(tile::COBBLESTONE), shape: Shape::SlabLower, solid: true, opaque: false, light: 0, filter: 1, cutout: false, replaceable: false, liquid: false, hardness: 2.0, tool: Tool::Pickaxe, drop: Drop::SelfBlock },
    // Legacy alias from the first save format: old worlds keep their top-half
    // columns, but new placements use the state bit on the lower-slab id.
    STONE_SLAB_TOP { name: "stone_slab_top", tex: tex_all(tile::COBBLESTONE), shape: Shape::SlabUpper, solid: true, opaque: false, light: 0, filter: 1, cutout: false, replaceable: false, liquid: false, hardness: 2.0, tool: Tool::Pickaxe, drop: Drop::Block(b::STONE_SLAB) },
    BRICK { name: "brick", tex: tex_all(tile::BRICK), shape: Shape::Cube, solid: true, opaque: true, light: 0, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: 2.0, tool: Tool::Pickaxe, drop: Drop::SelfBlock },
    TNT { name: "tnt", tex: tex_tsb(tile::TNT_TOP, tile::TNT_SIDE, tile::TNT_BOTTOM), shape: Shape::Cube, solid: true, opaque: true, light: 0, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: 0.0, tool: Tool::None, drop: Drop::SelfBlock },
    BOOKSHELF { name: "bookshelf", tex: tex_tsb(tile::PLANKS_OAK, tile::BOOKSHELF, tile::PLANKS_OAK), shape: Shape::Cube, solid: true, opaque: true, light: 0, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: 1.5, tool: Tool::Axe, drop: Drop::SelfBlock },
    MOSSY_COBBLESTONE { name: "mossy_cobblestone", tex: tex_all(tile::MOSSY_COBBLESTONE), shape: Shape::Cube, solid: true, opaque: true, light: 0, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: 2.0, tool: Tool::Pickaxe, drop: Drop::SelfBlock },
    OBSIDIAN { name: "obsidian", tex: tex_all(tile::OBSIDIAN), shape: Shape::Cube, solid: true, opaque: true, light: 0, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: 10.0, tool: Tool::Pickaxe, drop: Drop::SelfBlock },
    TORCH { name: "torch", tex: tex_all(tile::TORCH), shape: Shape::Post, solid: false, opaque: false, light: 14, filter: 1, cutout: true, replaceable: false, liquid: false, hardness: 0.0, tool: Tool::None, drop: Drop::SelfBlock },
    FIRE { name: "fire", tex: tex_all(tile::FIRE), shape: Shape::Cross, solid: false, opaque: false, light: 15, filter: 1, cutout: true, replaceable: true, liquid: false, hardness: 0.0, tool: Tool::None, drop: Drop::Nothing },
    MOB_SPAWNER { name: "mob_spawner", tex: tex_all(tile::MOB_SPAWNER), shape: Shape::Cube, solid: true, opaque: false, light: 0, filter: 1, cutout: true, replaceable: false, liquid: false, hardness: 5.0, tool: Tool::Pickaxe, drop: Drop::Nothing },
    CHEST { name: "chest", tex: [tile::CHEST_SIDE, tile::CHEST_SIDE, tile::CHEST_TOP, tile::CHEST_TOP, tile::CHEST_FRONT, tile::CHEST_SIDE], shape: Shape::Cube, solid: true, opaque: false, light: 0, filter: 1, cutout: false, replaceable: false, liquid: false, hardness: 2.5, tool: Tool::Axe, drop: Drop::SelfBlock },
    REDSTONE_WIRE { name: "redstone_wire", tex: tex_all(tile::REDSTONE_WIRE), shape: Shape::Flat, solid: false, opaque: false, light: 0, filter: 1, cutout: true, replaceable: true, liquid: false, hardness: 0.0, tool: Tool::None, drop: Drop::Item(crate::items::REDSTONE) },
    CRAFTING_TABLE { name: "crafting_table", tex: [tile::CRAFTING_TABLE_SIDE, tile::CRAFTING_TABLE_FRONT, tile::CRAFTING_TABLE_TOP, tile::PLANKS_OAK, tile::CRAFTING_TABLE_SIDE, tile::CRAFTING_TABLE_FRONT], shape: Shape::Cube, solid: true, opaque: true, light: 0, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: 2.5, tool: Tool::Axe, drop: Drop::SelfBlock },
    WHEAT { name: "wheat", tex: tex_all(tile::WHEAT), shape: Shape::Cross, solid: false, opaque: false, light: 0, filter: 1, cutout: true, replaceable: false, liquid: false, hardness: 0.0, tool: Tool::None, drop: Drop::Item(crate::items::SEEDS) },
    FARMLAND { name: "farmland", tex: tex_tsb(tile::FARMLAND, tile::DIRT, tile::DIRT), shape: Shape::Cube, solid: true, opaque: true, light: 0, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: 0.6, tool: Tool::Shovel, drop: Drop::Block(b::DIRT) },
    FURNACE { name: "furnace", tex: [tile::FURNACE_SIDE, tile::FURNACE_SIDE, tile::FURNACE_TOP, tile::FURNACE_TOP, tile::FURNACE_FRONT, tile::FURNACE_SIDE], shape: Shape::Cube, solid: true, opaque: true, light: 0, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: 3.5, tool: Tool::Pickaxe, drop: Drop::SelfBlock },
    FURNACE_LIT { name: "furnace_lit", tex: [tile::FURNACE_SIDE, tile::FURNACE_SIDE, tile::FURNACE_TOP, tile::FURNACE_TOP, tile::FURNACE_FRONT_LIT, tile::FURNACE_SIDE], shape: Shape::Cube, solid: true, opaque: true, light: 13, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: 3.5, tool: Tool::Pickaxe, drop: Drop::Block(b::FURNACE) },
    LADDER { name: "ladder", tex: tex_all(tile::LADDER), shape: Shape::WallPlate, solid: false, opaque: false, light: 0, filter: 1, cutout: true, replaceable: false, liquid: false, hardness: 0.4, tool: Tool::Axe, drop: Drop::SelfBlock },
    RAIL { name: "rail", tex: tex_all(tile::RAIL), shape: Shape::Rail, solid: false, opaque: false, light: 0, filter: 1, cutout: true, replaceable: true, liquid: false, hardness: 0.7, tool: Tool::Pickaxe, drop: Drop::SelfBlock },
    LEVER { name: "lever", tex: tex_all(tile::LEVER), shape: Shape::Post, solid: false, opaque: false, light: 0, filter: 1, cutout: true, replaceable: false, liquid: false, hardness: 0.5, tool: Tool::None, drop: Drop::SelfBlock },
    REDSTONE_TORCH { name: "redstone_torch", tex: tex_all(tile::REDSTONE_TORCH), shape: Shape::Post, solid: false, opaque: false, light: 7, filter: 1, cutout: true, replaceable: false, liquid: false, hardness: 0.0, tool: Tool::None, drop: Drop::Item(crate::items::REDSTONE) },
    SNOW_LAYER { name: "snow_layer", tex: tex_all(tile::SNOW), shape: Shape::SlabLower, solid: true, opaque: false, light: 0, filter: 1, cutout: false, replaceable: true, liquid: false, hardness: 0.1, tool: Tool::Shovel, drop: Drop::Nothing },
    SNOW_BLOCK { name: "snow_block", tex: tex_all(tile::SNOW), shape: Shape::Cube, solid: true, opaque: true, light: 0, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: 0.2, tool: Tool::Shovel, drop: Drop::Nothing },
    ICE { name: "ice", tex: tex_all(tile::ICE), shape: Shape::Cube, solid: true, opaque: false, light: 0, filter: 1, cutout: false, replaceable: false, liquid: false, hardness: 0.5, tool: Tool::Pickaxe, drop: Drop::Nothing },
    CACTUS { name: "cactus", tex: tex_tsb(tile::CACTUS_TOP, tile::CACTUS_SIDE, tile::CACTUS_BOTTOM), shape: Shape::Inset, solid: true, opaque: true, light: 0, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: 0.4, tool: Tool::None, drop: Drop::SelfBlock },
    CLAY { name: "clay", tex: tex_all(tile::CLAY), shape: Shape::Cube, solid: true, opaque: true, light: 0, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: 0.6, tool: Tool::Shovel, drop: Drop::SelfBlock },
    SUGAR_CANE { name: "sugar_cane", tex: tex_all(tile::SUGAR_CANE), shape: Shape::Cross, solid: false, opaque: false, light: 0, filter: 1, cutout: true, replaceable: false, liquid: false, hardness: 0.0, tool: Tool::None, drop: Drop::SelfBlock },
    JUKEBOX { name: "jukebox", tex: tex_tsb(tile::JUKEBOX_TOP, tile::JUKEBOX_SIDE, tile::PLANKS_OAK), shape: Shape::Cube, solid: true, opaque: true, light: 0, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: 2.0, tool: Tool::Axe, drop: Drop::SelfBlock },
    FENCE_OAK { name: "fence_oak", tex: tex_all(tile::FENCE), shape: Shape::Fence, solid: true, opaque: false, light: 0, filter: 1, cutout: true, replaceable: false, liquid: false, hardness: 2.0, tool: Tool::Axe, drop: Drop::SelfBlock },
    PUMPKIN { name: "pumpkin", tex: [tile::PUMPKIN_SIDE, tile::PUMPKIN_SIDE, tile::PUMPKIN_TOP, tile::PUMPKIN_TOP, tile::PUMPKIN_FACE, tile::PUMPKIN_SIDE], shape: Shape::Cube, solid: true, opaque: true, light: 0, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: 1.0, tool: Tool::Axe, drop: Drop::SelfBlock },
    NETHERRACK { name: "netherrack", tex: tex_all(tile::NETHERRACK), shape: Shape::Cube, solid: true, opaque: true, light: 0, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: 0.4, tool: Tool::Pickaxe, drop: Drop::SelfBlock },
    SOUL_SAND { name: "soul_sand", tex: tex_all(tile::SOUL_SAND), shape: Shape::Cube, solid: true, opaque: true, light: 0, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: 0.5, tool: Tool::Shovel, drop: Drop::SelfBlock },
    GLOWSTONE { name: "glowstone", tex: tex_all(tile::GLOWSTONE), shape: Shape::Cube, solid: true, opaque: true, light: 15, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: 0.3, tool: Tool::None, drop: Drop::SelfBlock },
    PORTAL { name: "portal", tex: tex_all(tile::PORTAL), shape: Shape::Cube, solid: false, opaque: false, light: 11, filter: 1, cutout: false, replaceable: false, liquid: false, hardness: -1.0, tool: Tool::None, drop: Drop::Nothing },
    JACK_O_LANTERN { name: "jack_o_lantern", tex: [tile::PUMPKIN_SIDE, tile::PUMPKIN_SIDE, tile::PUMPKIN_TOP, tile::PUMPKIN_TOP, tile::PUMPKIN_FACE, tile::PUMPKIN_SIDE], shape: Shape::Cube, solid: true, opaque: true, light: 15, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: 1.0, tool: Tool::Axe, drop: Drop::SelfBlock },
    CAKE { name: "cake", tex: tex_tsb(tile::CAKE_TOP, tile::CAKE_SIDE, tile::CAKE_SIDE), shape: Shape::Cake, solid: true, opaque: false, light: 0, filter: 1, cutout: false, replaceable: false, liquid: false, hardness: 0.5, tool: Tool::None, drop: Drop::Nothing },
    REPEATER { name: "repeater", tex: tex_all(tile::REPEATER), shape: Shape::SlabLower, solid: true, opaque: false, light: 0, filter: 1, cutout: false, replaceable: false, liquid: false, hardness: 0.0, tool: Tool::None, drop: Drop::SelfBlock },
    STONE_BRICKS { name: "stone_bricks", tex: tex_all(tile::STONE_BRICKS), shape: Shape::Cube, solid: true, opaque: true, light: 0, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: 1.5, tool: Tool::Pickaxe, drop: Drop::SelfBlock },
    MOSSY_STONE_BRICKS { name: "mossy_stone_bricks", tex: tex_all(tile::MOSSY_STONE_BRICKS), shape: Shape::Cube, solid: true, opaque: true, light: 0, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: 1.5, tool: Tool::Pickaxe, drop: Drop::SelfBlock },
    CRACKED_STONE_BRICKS { name: "cracked_stone_bricks", tex: tex_all(tile::CRACKED_STONE_BRICKS), shape: Shape::Cube, solid: true, opaque: true, light: 0, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: 1.5, tool: Tool::Pickaxe, drop: Drop::SelfBlock },
    MELON { name: "melon", tex: tex_tsb(tile::MELON_TOP, tile::MELON_SIDE, tile::MELON_TOP), shape: Shape::Cube, solid: true, opaque: true, light: 0, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: 1.0, tool: Tool::Axe, drop: Drop::Item(crate::items::MELON_SLICE) },
    VINE { name: "vine", tex: tex_all(tile::VINE), shape: Shape::WallPlate, solid: false, opaque: false, light: 0, filter: 1, cutout: true, replaceable: true, liquid: false, hardness: 0.2, tool: Tool::Shears, drop: Drop::Nothing },
    IRON_BARS { name: "iron_bars", tex: tex_all(tile::IRON_BARS), shape: Shape::Pane, solid: true, opaque: false, light: 0, filter: 1, cutout: true, replaceable: false, liquid: false, hardness: 5.0, tool: Tool::Pickaxe, drop: Drop::SelfBlock },
    GLASS_PANE { name: "glass_pane", tex: tex_all(tile::GLASS_PANE), shape: Shape::Pane, solid: true, opaque: false, light: 0, filter: 1, cutout: true, replaceable: false, liquid: false, hardness: 0.3, tool: Tool::None, drop: Drop::Nothing },
    FENCE_GATE { name: "fence_gate", tex: tex_all(tile::FENCE), shape: Shape::Gate, solid: true, opaque: false, light: 0, filter: 1, cutout: true, replaceable: false, liquid: false, hardness: 2.0, tool: Tool::Axe, drop: Drop::SelfBlock },
    HUGE_MUSHROOM_BROWN { name: "huge_mushroom_brown", tex: tex_tsb(tile::MUSHROOM_BLOCK_SKIN, tile::MUSHROOM_BLOCK_SKIN, tile::MUSHROOM_BLOCK_INSIDE), shape: Shape::Cube, solid: true, opaque: true, light: 0, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: 0.2, tool: Tool::Axe, drop: Drop::SelfBlock },
    HUGE_MUSHROOM_RED { name: "huge_mushroom_red", tex: tex_tsb(tile::MUSHROOM_BLOCK_SKIN, tile::MUSHROOM_BLOCK_SKIN, tile::MUSHROOM_BLOCK_INSIDE), shape: Shape::Cube, solid: true, opaque: true, light: 0, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: 0.2, tool: Tool::Axe, drop: Drop::SelfBlock },
    TALL_GRASS { name: "tall_grass", tex: tex_all(tile::TALL_GRASS), shape: Shape::Cross, solid: false, opaque: false, light: 0, filter: 1, cutout: true, replaceable: true, liquid: false, hardness: 0.0, tool: Tool::None, drop: Drop::Nothing },
    DEAD_BUSH { name: "dead_bush", tex: tex_all(tile::DEAD_BUSH), shape: Shape::Cross, solid: false, opaque: false, light: 0, filter: 1, cutout: true, replaceable: true, liquid: false, hardness: 0.0, tool: Tool::None, drop: Drop::Nothing },
    SAPLING_OAK { name: "sapling_oak", tex: tex_all(tile::SAPLING_OAK), shape: Shape::Cross, solid: false, opaque: false, light: 0, filter: 1, cutout: true, replaceable: true, liquid: false, hardness: 0.0, tool: Tool::None, drop: Drop::SelfBlock },
    SAPLING_SPRUCE { name: "sapling_spruce", tex: tex_all(tile::SAPLING_SPRUCE), shape: Shape::Cross, solid: false, opaque: false, light: 0, filter: 1, cutout: true, replaceable: true, liquid: false, hardness: 0.0, tool: Tool::None, drop: Drop::SelfBlock },
    SAPLING_BIRCH { name: "sapling_birch", tex: tex_all(tile::SAPLING_BIRCH), shape: Shape::Cross, solid: false, opaque: false, light: 0, filter: 1, cutout: true, replaceable: true, liquid: false, hardness: 0.0, tool: Tool::None, drop: Drop::SelfBlock },
    DOOR_WOOD { name: "door_wood", tex: [tile::DOOR_WOOD_LOWER, tile::DOOR_WOOD_LOWER, tile::DOOR_WOOD_UPPER, tile::DOOR_WOOD_LOWER, tile::DOOR_WOOD_UPPER, tile::DOOR_WOOD_LOWER], shape: Shape::Door, solid: true, opaque: false, light: 0, filter: 1, cutout: true, replaceable: false, liquid: false, hardness: 1.5, tool: Tool::Axe, drop: Drop::SelfBlock },
    DOOR_IRON { name: "door_iron", tex: [tile::DOOR_IRON_LOWER, tile::DOOR_IRON_LOWER, tile::DOOR_IRON_UPPER, tile::DOOR_IRON_LOWER, tile::DOOR_IRON_UPPER, tile::DOOR_IRON_LOWER], shape: Shape::Door, solid: true, opaque: false, light: 0, filter: 1, cutout: true, replaceable: false, liquid: false, hardness: 3.0, tool: Tool::Pickaxe, drop: Drop::SelfBlock },
    COBBLESTONE_STAIRS { name: "cobblestone_stairs", tex: tex_all(tile::COBBLESTONE), shape: Shape::Stairs, solid: true, opaque: false, light: 0, filter: 1, cutout: false, replaceable: false, liquid: false, hardness: 2.0, tool: Tool::Pickaxe, drop: Drop::SelfBlock },
    OAK_STAIRS { name: "oak_stairs", tex: tex_all(tile::PLANKS_OAK), shape: Shape::Stairs, solid: true, opaque: false, light: 0, filter: 1, cutout: false, replaceable: false, liquid: false, hardness: 2.0, tool: Tool::Axe, drop: Drop::SelfBlock },
    BRICK_STAIRS { name: "brick_stairs", tex: tex_all(tile::BRICK), shape: Shape::Stairs, solid: true, opaque: false, light: 0, filter: 1, cutout: false, replaceable: false, liquid: false, hardness: 2.0, tool: Tool::Pickaxe, drop: Drop::SelfBlock },
    STONE_BRICK_STAIRS { name: "stone_brick_stairs", tex: tex_all(tile::STONE_BRICKS), shape: Shape::Stairs, solid: true, opaque: false, light: 0, filter: 1, cutout: false, replaceable: false, liquid: false, hardness: 1.5, tool: Tool::Pickaxe, drop: Drop::SelfBlock },
    WOOD_SLAB { name: "wood_slab", tex: tex_all(tile::PLANKS_OAK), shape: Shape::SlabLower, solid: true, opaque: false, light: 0, filter: 1, cutout: false, replaceable: false, liquid: false, hardness: 2.0, tool: Tool::Axe, drop: Drop::SelfBlock },
    SANDSTONE_SLAB { name: "sandstone_slab", tex: tex_tsb(tile::SANDSTONE_TOP, tile::SANDSTONE_SIDE, tile::SANDSTONE_BOTTOM), shape: Shape::SlabLower, solid: true, opaque: false, light: 0, filter: 1, cutout: false, replaceable: false, liquid: false, hardness: 0.8, tool: Tool::Pickaxe, drop: Drop::SelfBlock },
    BRICK_SLAB { name: "brick_slab", tex: tex_all(tile::BRICK), shape: Shape::SlabLower, solid: true, opaque: false, light: 0, filter: 1, cutout: false, replaceable: false, liquid: false, hardness: 2.0, tool: Tool::Pickaxe, drop: Drop::SelfBlock },
    STONE_BRICK_SLAB { name: "stone_brick_slab", tex: tex_all(tile::STONE_BRICKS), shape: Shape::SlabLower, solid: true, opaque: false, light: 0, filter: 1, cutout: false, replaceable: false, liquid: false, hardness: 1.5, tool: Tool::Pickaxe, drop: Drop::SelfBlock },
    TRAPDOOR { name: "trapdoor", tex: tex_all(tile::TRAPDOOR), shape: Shape::Trapdoor, solid: true, opaque: false, light: 0, filter: 1, cutout: true, replaceable: false, liquid: false, hardness: 3.0, tool: Tool::Axe, drop: Drop::SelfBlock },
    BED { name: "bed", tex: tex_all(tile::BED), shape: Shape::Bed, solid: true, opaque: false, light: 0, filter: 1, cutout: false, replaceable: false, liquid: false, hardness: 0.2, tool: Tool::None, drop: Drop::SelfBlock },
    STONE_PRESSURE_PLATE { name: "stone_pressure_plate", tex: tex_all(tile::STONE), shape: Shape::Plate, solid: true, opaque: false, light: 0, filter: 1, cutout: false, replaceable: false, liquid: false, hardness: 0.5, tool: Tool::Pickaxe, drop: Drop::SelfBlock },
    WOOD_PRESSURE_PLATE { name: "wood_pressure_plate", tex: tex_all(tile::PLANKS_OAK), shape: Shape::Plate, solid: true, opaque: false, light: 0, filter: 1, cutout: false, replaceable: false, liquid: false, hardness: 0.5, tool: Tool::Axe, drop: Drop::SelfBlock },
    STONE_BUTTON { name: "stone_button", tex: tex_all(tile::STONE), shape: Shape::Button, solid: false, opaque: false, light: 0, filter: 1, cutout: false, replaceable: false, liquid: false, hardness: 0.5, tool: Tool::Pickaxe, drop: Drop::SelfBlock },
    WOOD_BUTTON { name: "wood_button", tex: tex_all(tile::PLANKS_OAK), shape: Shape::Button, solid: false, opaque: false, light: 0, filter: 1, cutout: false, replaceable: false, liquid: false, hardness: 0.5, tool: Tool::Axe, drop: Drop::SelfBlock },
    PISTON { name: "piston", tex: tex_tsb(tile::PLANKS_OAK, tile::COBBLESTONE, tile::PLANKS_OAK), shape: Shape::Piston, solid: true, opaque: true, light: 0, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: 1.5, tool: Tool::Pickaxe, drop: Drop::SelfBlock },
    STICKY_PISTON { name: "sticky_piston", tex: tex_tsb(tile::PLANKS_OAK, tile::WOOL_GREEN, tile::PLANKS_OAK), shape: Shape::Piston, solid: true, opaque: true, light: 0, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: 1.5, tool: Tool::Pickaxe, drop: Drop::SelfBlock },
    PAINTING_SMALL { name: "painting_small", tex: tex_all(tile::PAINTING_SMALL), shape: Shape::Painting, solid: false, opaque: false, light: 0, filter: 1, cutout: true, replaceable: false, liquid: false, hardness: 0.1, tool: Tool::None, drop: Drop::SelfBlock },
    PAINTING_MEDIUM { name: "painting_medium", tex: tex_all(tile::PAINTING_MEDIUM), shape: Shape::Painting, solid: false, opaque: false, light: 0, filter: 1, cutout: true, replaceable: false, liquid: false, hardness: 0.1, tool: Tool::None, drop: Drop::SelfBlock },
    PAINTING_LARGE { name: "painting_large", tex: tex_all(tile::PAINTING_LARGE), shape: Shape::Painting, solid: false, opaque: false, light: 0, filter: 1, cutout: true, replaceable: false, liquid: false, hardness: 0.1, tool: Tool::None, drop: Drop::SelfBlock },
    NOTE_BLOCK { name: "note_block", tex: tex_all(tile::NOTE_BLOCK), shape: Shape::Cube, solid: true, opaque: true, light: 0, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: 0.8, tool: Tool::Axe, drop: Drop::SelfBlock },
    SIGN { name: "sign", tex: tex_all(tile::SIGN), shape: Shape::Sign, solid: true, opaque: false, light: 0, filter: 1, cutout: true, replaceable: false, liquid: false, hardness: 1.0, tool: Tool::Axe, drop: Drop::SelfBlock },
    DISPENSER { name: "dispenser", tex: [tile::DISPENSER_SIDE, tile::DISPENSER_SIDE, tile::DISPENSER_TOP, tile::DISPENSER_TOP, tile::DISPENSER_FRONT, tile::DISPENSER_SIDE], shape: Shape::Cube, solid: true, opaque: true, light: 0, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: 3.5, tool: Tool::Pickaxe, drop: Drop::SelfBlock },
    POWERED_RAIL { name: "powered_rail", tex: tex_all(tile::RAIL_POWERED), shape: Shape::Rail, solid: false, opaque: false, light: 0, filter: 1, cutout: true, replaceable: true, liquid: false, hardness: 0.7, tool: Tool::Pickaxe, drop: Drop::SelfBlock },
    DETECTOR_RAIL { name: "detector_rail", tex: tex_all(tile::RAIL_DETECTOR), shape: Shape::Rail, solid: false, opaque: false, light: 0, filter: 1, cutout: true, replaceable: true, liquid: false, hardness: 0.7, tool: Tool::Pickaxe, drop: Drop::SelfBlock },
    END_STONE { name: "end_stone", tex: tex_all(tile::END_STONE), shape: Shape::Cube, solid: true, opaque: true, light: 0, filter: 15, cutout: false, replaceable: false, liquid: false, hardness: 3.0, tool: Tool::Pickaxe, drop: Drop::SelfBlock },
    END_PORTAL { name: "end_portal", tex: tex_all(tile::END_PORTAL), shape: Shape::Cube, solid: false, opaque: false, light: 15, filter: 1, cutout: false, replaceable: false, liquid: false, hardness: -1.0, tool: Tool::None, drop: Drop::Nothing },
}

/// Any block a minecart can roll on.
pub fn is_rail(id: u16) -> bool {
    matches!(id, b::RAIL | b::POWERED_RAIL | b::DETECTOR_RAIL)
}

/// Slab blocks whose state bit 7 means they have been combined into a full
/// block. Snow layers, cake and repeaters also use the lower-slab shape but are
/// not in this family.
#[inline]
/// Paintings, in their three sizes.
pub fn is_painting(id: u16) -> bool {
    matches!(
        id,
        b::PAINTING_SMALL | b::PAINTING_MEDIUM | b::PAINTING_LARGE
    )
}

pub fn is_slab_block(id: u16) -> bool {
    matches!(
        id,
        b::STONE_SLAB
            | b::STONE_SLAB_TOP
            | b::WOOD_SLAB
            | b::SANDSTONE_SLAB
            | b::BRICK_SLAB
            | b::STONE_BRICK_SLAB
    )
}

/// Texture tile for one face of a block, honouring its state.
///
/// Only logs care today: the axis decides which faces show the end grain, so a
/// log placed on its side looks like a log instead of a pillar with bark ends.
/// Log states hold an axis, not a direction: 0 = Y, 1 = X, 2 = Z.
pub fn texture(id: u16, state: u8, face: usize) -> u8 {
    let d = def(id);
    if id == b::DISPENSER {
        // The barrel faces the way it was placed; a dispenser that always spat
        // out of its south face looked broken when built into a wall.
        let dir = (state & STATE_DIR_MASK) as usize;
        let front = [FACE_EAST, FACE_SOUTH, FACE_WEST, FACE_NORTH][dir];
        return if face == front {
            d.tex[FACE_SOUTH]
        } else if face == FACE_UP || face == FACE_DOWN {
            d.tex[face]
        } else {
            d.tex[FACE_EAST]
        };
    } else if matches!(id, b::DOOR_WOOD | b::DOOR_IRON) {
        // A two-block door shows its lower texture on the lower half and its
        // windowed upper texture on the top half, whichever cell is meshed.
        return if state & DOOR_UPPER != 0 {
            d.tex[FACE_UP]
        } else {
            d.tex[FACE_EAST]
        };
    }
    if matches!(id, b::LOG_OAK | b::LOG_SPRUCE | b::LOG_BIRCH) {
        let axis = (state & STATE_DIR_MASK) as usize;
        let end = d.tex[FACE_UP];
        let side = d.tex[FACE_EAST];
        let shows_end = match axis {
            1 => face == FACE_EAST || face == FACE_WEST,
            2 => face == FACE_SOUTH || face == FACE_NORTH,
            _ => face == FACE_UP || face == FACE_DOWN,
        };
        return if shows_end { end } else { side };
    }
    d.tex[face]
}

/// Face indices used everywhere: +X, -X, +Y, -Y, +Z, -Z.
pub const FACE_EAST: usize = 0;
pub const FACE_WEST: usize = 1;
pub const FACE_UP: usize = 2;
pub const FACE_DOWN: usize = 3;
pub const FACE_SOUTH: usize = 4;
pub const FACE_NORTH: usize = 5;

pub const FACE_NORMALS: [[i32; 3]; 6] = [
    [1, 0, 0],
    [-1, 0, 0],
    [0, 1, 0],
    [0, -1, 0],
    [0, 0, 1],
    [0, 0, -1],
];

#[inline]
pub fn def(id: u16) -> &'static BlockDef {
    let idx = id as usize;
    if idx < BLOCKS.len() {
        &BLOCKS[idx]
    } else {
        &BLOCKS[0]
    }
}

#[inline]
pub fn is_air(id: u16) -> bool {
    id == b::AIR
}

#[inline]
pub fn is_opaque(id: u16) -> bool {
    def(id).opaque
}

#[inline]
pub fn is_solid(id: u16) -> bool {
    def(id).solid
}

#[inline]
pub fn light_emission(id: u16) -> u8 {
    def(id).light
}

#[inline]
pub fn light_filter(id: u16) -> u8 {
    def(id).filter
}

#[inline]
pub fn is_liquid(id: u16) -> bool {
    def(id).liquid
}

#[inline]
pub fn is_replaceable(id: u16) -> bool {
    def(id).replaceable
}

/// Whether a face between `self_id` and `neighbour` should be drawn.
///
/// Leaves and glass deliberately do not cull against the same block, which is
/// what makes their cutout look right in Beta 1.8.
#[inline]
pub fn face_visible(self_id: u16, neighbour: u16) -> bool {
    if self_id == neighbour && def(self_id).cutout {
        return true;
    }
    if is_opaque(neighbour) {
        return false;
    }
    // Liquids hide their faces against other liquids of the same kind.
    if def(self_id).liquid && def(neighbour).liquid {
        return false;
    }
    true
}

#[cfg(test)]
mod tests {
    #[test]
    fn stair_boxes_follow_the_direction() {
        let up_east = Shape::Stairs.boxes_state(make_state(0, false, false));
        assert_eq!(up_east.len(), 2);
        // The step sits on the +X half, the rest is the bottom slab.
        assert_eq!(up_east[1].min[0], 8);
        let up_west = Shape::Stairs.boxes_state(make_state(2, false, false));
        assert_eq!(up_west[1].max[0], 8);
        // Upside down puts the step under the ceiling slab.
        let flipped = Shape::Stairs.boxes_state(make_state(0, true, false));
        assert_eq!(flipped[1].max[1], 8);
        assert_eq!(flipped[0].min[1], 8);
    }

    #[test]
    fn slab_state_picks_the_half() {
        assert_eq!(Shape::SlabLower.boxes_state(0)[0].max[1], 8);
        assert_eq!(Shape::SlabLower.boxes_state(STATE_FLIP)[0].min[1], 8);
        // The old top-slab block still reads as the upper half.
        assert_eq!(Shape::SlabUpper.boxes_state(0)[0].min[1], 8);
        // Combining two slabs fills the cell, for collision and rendering.
        let full = Shape::SlabLower.boxes_state(SLAB_DOUBLE);
        assert_eq!(full.len(), 1);
        assert_eq!(full[0].min[1], 0);
        assert_eq!(full[0].max[1], 16);
    }

    #[test]
    fn released_gate_has_a_clear_centre() {
        let closed = Shape::Gate.boxes_state(0);
        let open = Shape::Gate.boxes_state(GATE_OPEN);
        assert_eq!(closed.len(), 1);
        assert_eq!(open.len(), 2);
        assert!(open[0].max[0] <= 2 && open[1].min[0] >= 14);
    }

    #[test]
    fn trapdoor_opens_from_floor_and_ceiling() {
        assert_eq!(Shape::Trapdoor.boxes_state(0)[0].max[1], 3);
        assert_eq!(Shape::Trapdoor.boxes_state(STATE_FLIP)[0].min[1], 13);
        let open = Shape::Trapdoor.boxes_state(GATE_OPEN);
        assert_eq!(open[0].min[1], 0);
        assert_eq!(open[0].max[1], 16);
    }

    #[test]
    fn wall_torch_leans_out_of_its_wall() {
        let east = Shape::Post.boxes_state(make_state(0, false, true));
        assert!(east[0].min[0] >= 10, "the foot stays near the east wall");
        assert!(
            east[1].min[0] < east[0].min[0],
            "the tip leans out of the east wall"
        );
        let floor = Shape::Post.boxes_state(0);
        assert_eq!(floor[0].min[0], 6);
    }

    #[test]
    fn log_texture_follows_the_axis() {
        let upright = def(b::LOG_OAK);
        assert_eq!(texture(b::LOG_OAK, 0, FACE_UP), upright.tex[FACE_UP]);
        assert_eq!(texture(b::LOG_OAK, 0, FACE_EAST), upright.tex[FACE_EAST]);
        // Laid along X, the end grain moves to the east and west faces.
        assert_eq!(texture(b::LOG_OAK, 1, FACE_EAST), upright.tex[FACE_UP]);
        assert_eq!(texture(b::LOG_OAK, 1, FACE_UP), upright.tex[FACE_EAST]);
    }

    use super::*;

    #[test]
    fn ids_match_table_order() {
        assert_eq!(BLOCKS.len(), b::COUNT as usize);
        assert_eq!(BLOCKS[b::AIR as usize].name, "air");
        assert_eq!(BLOCKS[b::STONE as usize].name, "stone");
        assert_eq!(BLOCKS[b::GRASS as usize].name, "grass");
        assert_eq!(BLOCKS[b::WATER as usize].name, "water");
        assert_eq!(BLOCKS[b::COBBLESTONE as usize].name, "cobblestone");
        assert_eq!(BLOCKS[b::BEDROCK as usize].name, "bedrock");
        assert_eq!(BLOCKS[b::DOOR_IRON as usize].name, "door_iron");
        // Every id must be in range.
        for (i, blk) in BLOCKS.iter().enumerate() {
            assert_eq!(i as u16, blk_id_of(blk.name), "id mismatch for {}", blk.name);
        }
    }

    fn blk_id_of(name: &str) -> u16 {
        BLOCKS.iter().position(|b| b.name == name).unwrap() as u16
    }

    #[test]
    fn tile_ids_are_dense() {
        assert_eq!(TILE_NAMES.len(), tile::COUNT as usize);
        assert_eq!(ICON_NAMES.len(), ic::COUNT as usize);
        // The atlas is 16x16 tiles; block tiles plus icon tiles must fit.
        assert!(
            tile::COUNT as usize + ic::COUNT as usize <= 256,
            "atlas overflow: {} + {} tiles",
            tile::COUNT,
            ic::COUNT
        );
    }

    #[test]
    fn every_texture_slot_is_named() {
        for blk in BLOCKS {
            for t in blk.tex {
                // Tile 0 is a valid "missing" placeholder.
                assert!(
                    (t as usize) < TILE_NAMES.len(),
                    "block {} references tile {}",
                    blk.name,
                    t
                );
            }
        }
    }

    #[test]
    fn opaque_blocks_hide_neighbour_faces() {
        assert!(!face_visible(b::STONE, b::DIRT));
        assert!(face_visible(b::STONE, b::AIR));
        assert!(face_visible(b::LEAVES_OAK, b::LEAVES_OAK));
        assert!(!face_visible(b::WATER, b::WATER));
        assert!(face_visible(b::WATER, b::AIR));
    }

    #[test]
    fn shapes_have_sane_collision() {
        assert!(Shape::Cross.boxes().is_empty());
        assert!(Shape::Liquid.boxes().is_empty());
        assert_eq!(Shape::Cube.boxes().len(), 1);
        assert_eq!(Shape::SlabLower.boxes()[0].max[1], 8);
        assert_eq!(Shape::SlabUpper.boxes()[0].min[1], 8);
    }

    #[test]
    fn rail_shapes_connect_the_sides_they_draw() {
        assert!(rail_connects(RAIL_NS, 1) && rail_connects(RAIL_NS, 3));
        assert!(!rail_connects(RAIL_NS, 0));
        assert!(rail_connects(RAIL_EW, 0) && rail_connects(RAIL_EW, 2));
        assert!(rail_connects(RAIL_CURVE_SE, 0) && rail_connects(RAIL_CURVE_SE, 1));
        assert!(!rail_connects(RAIL_CURVE_SE, 2));
        assert_eq!(rail_slope_dir(RAIL_ASC_E), Some(0));
        assert_eq!(rail_slope_dir(RAIL_ASC_N), Some(3));
        assert_eq!(rail_slope_dir(RAIL_NS), None);
        assert_eq!(rail_axis(RAIL_EW), 0);
        assert_eq!(rail_axis(RAIL_CURVE_SE), 1);
    }

    #[test]
    fn rail_shape_picks_straights_before_curves() {
        assert_eq!(
            rail_shape_from_connections([false, false, false, false]),
            RAIL_NS
        );
        assert_eq!(
            rail_shape_from_connections([true, false, true, false]),
            RAIL_EW
        );
        assert_eq!(
            rail_shape_from_connections([true, true, false, false]),
            RAIL_CURVE_SE
        );
        assert_eq!(
            rail_shape_from_connections([true, true, true, true]),
            RAIL_NS
        );
    }
}
