//! Items, stacks, inventory, crafting and smelting.
//!
//! Block ids double as item ids (`0..blocks::b::COUNT`); standalone items
//! start at [`FIRST_ITEM`]. That keeps "block vs item" questions cheap: the
//! hotbar stores item ids and `ItemKind::Block` decides what gets placed.

use crate::blocks::{self, b, tile, Tool};

pub const FIRST_ITEM: u16 = 1000;

pub const STICK: u16 = FIRST_ITEM;
pub const COAL: u16 = FIRST_ITEM + 1;
pub const CHARCOAL: u16 = FIRST_ITEM + 2;
pub const DIAMOND: u16 = FIRST_ITEM + 3;
pub const IRON_INGOT: u16 = FIRST_ITEM + 4;
pub const GOLD_INGOT: u16 = FIRST_ITEM + 5;
pub const REDSTONE: u16 = FIRST_ITEM + 6;
pub const CLAY_BALL: u16 = FIRST_ITEM + 7;
pub const BRICK_ITEM: u16 = FIRST_ITEM + 8;
pub const FLINT: u16 = FIRST_ITEM + 9;
pub const BOW: u16 = FIRST_ITEM + 10;
pub const ARROW: u16 = FIRST_ITEM + 11;
pub const SWORD_WOOD: u16 = FIRST_ITEM + 12;
pub const SWORD_STONE: u16 = FIRST_ITEM + 13;
pub const SWORD_IRON: u16 = FIRST_ITEM + 14;
pub const SWORD_GOLD: u16 = FIRST_ITEM + 15;
pub const SWORD_DIAMOND: u16 = FIRST_ITEM + 16;
pub const PICK_WOOD: u16 = FIRST_ITEM + 17;
pub const PICK_STONE: u16 = FIRST_ITEM + 18;
pub const PICK_IRON: u16 = FIRST_ITEM + 19;
pub const PICK_GOLD: u16 = FIRST_ITEM + 20;
pub const PICK_DIAMOND: u16 = FIRST_ITEM + 21;
pub const AXE_WOOD: u16 = FIRST_ITEM + 22;
pub const AXE_STONE: u16 = FIRST_ITEM + 23;
pub const AXE_IRON: u16 = FIRST_ITEM + 24;
pub const SHOVEL_WOOD: u16 = FIRST_ITEM + 25;
pub const SHOVEL_STONE: u16 = FIRST_ITEM + 26;
pub const SHOVEL_IRON: u16 = FIRST_ITEM + 27;
pub const SHOVEL_DIAMOND: u16 = FIRST_ITEM + 28;
pub const HOE_WOOD: u16 = FIRST_ITEM + 29;
pub const HOE_STONE: u16 = FIRST_ITEM + 30;
pub const HOE_IRON: u16 = FIRST_ITEM + 31;
pub const APPLE: u16 = FIRST_ITEM + 32;
pub const BREAD: u16 = FIRST_ITEM + 33;
pub const PORKCHOP: u16 = FIRST_ITEM + 34;
pub const COOKED_PORKCHOP: u16 = FIRST_ITEM + 35;
pub const RAW_BEEF: u16 = FIRST_ITEM + 36;
pub const STEAK: u16 = FIRST_ITEM + 37;
pub const RAW_CHICKEN: u16 = FIRST_ITEM + 38;
pub const COOKED_CHICKEN: u16 = FIRST_ITEM + 39;
pub const ROTTEN_FLESH: u16 = FIRST_ITEM + 40;
pub const MELON_SLICE: u16 = FIRST_ITEM + 41;
pub const MUSHROOM_STEW: u16 = FIRST_ITEM + 42;
pub const GOLDEN_APPLE: u16 = FIRST_ITEM + 43;
pub const WHEAT_ITEM: u16 = FIRST_ITEM + 44;
pub const SEEDS: u16 = FIRST_ITEM + 45;
pub const BUCKET: u16 = FIRST_ITEM + 46;
pub const BONE: u16 = FIRST_ITEM + 47;
pub const STRING: u16 = FIRST_ITEM + 48;
pub const FEATHER: u16 = FIRST_ITEM + 49;
pub const GUNPOWDER: u16 = FIRST_ITEM + 50;
pub const SLIMEBALL: u16 = FIRST_ITEM + 51;
pub const ENDER_PEARL: u16 = FIRST_ITEM + 52;
pub const LEATHER: u16 = FIRST_ITEM + 53;
pub const WATER_BUCKET: u16 = FIRST_ITEM + 54;
pub const LAVA_BUCKET: u16 = FIRST_ITEM + 55;
pub const MINECART: u16 = FIRST_ITEM + 56;
pub const BOAT: u16 = FIRST_ITEM + 57;
pub const COOKIE: u16 = FIRST_ITEM + 58;
pub const RAW_FISH: u16 = FIRST_ITEM + 59;
pub const COOKED_FISH: u16 = FIRST_ITEM + 60;
pub const BOWL: u16 = FIRST_ITEM + 61;
pub const PAPER: u16 = FIRST_ITEM + 62;
pub const BOOK: u16 = FIRST_ITEM + 63;
pub const SUGAR: u16 = FIRST_ITEM + 64;
pub const SHEARS: u16 = FIRST_ITEM + 65;
pub const FLINT_STEEL: u16 = FIRST_ITEM + 66;
pub const HELMET_LEATHER: u16 = FIRST_ITEM + 67;
pub const CHEST_LEATHER: u16 = FIRST_ITEM + 68;
pub const LEGS_LEATHER: u16 = FIRST_ITEM + 69;
pub const BOOTS_LEATHER: u16 = FIRST_ITEM + 70;
pub const HELMET_CHAIN: u16 = FIRST_ITEM + 71;
pub const CHEST_CHAIN: u16 = FIRST_ITEM + 72;
pub const LEGS_CHAIN: u16 = FIRST_ITEM + 73;
pub const BOOTS_CHAIN: u16 = FIRST_ITEM + 74;
pub const HELMET_IRON: u16 = FIRST_ITEM + 75;
pub const CHEST_IRON: u16 = FIRST_ITEM + 76;
pub const LEGS_IRON: u16 = FIRST_ITEM + 77;
pub const BOOTS_IRON: u16 = FIRST_ITEM + 78;
pub const HELMET_GOLD: u16 = FIRST_ITEM + 79;
pub const CHEST_GOLD: u16 = FIRST_ITEM + 80;
pub const LEGS_GOLD: u16 = FIRST_ITEM + 81;
pub const BOOTS_GOLD: u16 = FIRST_ITEM + 82;
pub const HELMET_DIAMOND: u16 = FIRST_ITEM + 83;
pub const CHEST_DIAMOND: u16 = FIRST_ITEM + 84;
pub const LEGS_DIAMOND: u16 = FIRST_ITEM + 85;
pub const BOOTS_DIAMOND: u16 = FIRST_ITEM + 86;
pub const AXE_GOLD: u16 = FIRST_ITEM + 87;
pub const AXE_DIAMOND: u16 = FIRST_ITEM + 88;
pub const SHOVEL_GOLD: u16 = FIRST_ITEM + 89;
pub const HOE_GOLD: u16 = FIRST_ITEM + 90;
pub const HOE_DIAMOND: u16 = FIRST_ITEM + 91;
pub const RECORD: u16 = FIRST_ITEM + 92;

// Drops referenced from the block table.
pub const SAPLING_OAK_ITEM: u16 = b::SAPLING_OAK;
pub const SAPLING_SPRUCE_ITEM: u16 = b::SAPLING_SPRUCE;
pub const SAPLING_BIRCH_ITEM: u16 = b::SAPLING_BIRCH;

pub const LAST_ITEM: u16 = RECORD;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum ItemKind {
    Block(u16),
    Tool {
        tool: Tool,
        tier: u8,
        durability: u16,
        attack: u8,
    },
    Food {
        hunger: u8,
        saturation: f32,
    },
    /// Equippable armor. `slot` is 0 helmet, 1 chest, 2 legs, 3 boots.
    Armor {
        slot: u8,
        points: u8,
        durability: u16,
    },
    Material,
}

pub struct ItemDef {
    pub name: &'static str,
    /// Icon tile, relative to `blocks::tile::COUNT`.
    pub icon: u8,
    pub max_stack: u8,
    pub kind: ItemKind,
    /// Fuel value in ticks of furnace burn time (0 = not a fuel).
    pub fuel: u16,
}

const fn material(name: &'static str, icon: u8) -> ItemDef {
    ItemDef {
        name,
        icon,
        max_stack: 64,
        kind: ItemKind::Material,
        fuel: 0,
    }
}

const fn tool(name: &'static str, icon: u8, tool: Tool, tier: u8, dur: u16, atk: u8) -> ItemDef {
    ItemDef {
        name,
        icon,
        max_stack: 1,
        kind: ItemKind::Tool {
            tool,
            tier,
            durability: dur,
            attack: atk,
        },
        fuel: 0,
    }
}

const fn armor(name: &'static str, icon: u8, slot: u8, points: u8, dur: u16) -> ItemDef {
    ItemDef {
        name,
        icon,
        max_stack: 1,
        kind: ItemKind::Armor {
            slot,
            points,
            durability: dur,
        },
        fuel: 0,
    }
}

const fn food(name: &'static str, icon: u8, hunger: u8, sat: f32) -> ItemDef {
    ItemDef {
        name,
        icon,
        max_stack: 64,
        kind: ItemKind::Food {
            hunger,
            saturation: sat,
        },
        fuel: 0,
    }
}

/// Item table, indexed by `item - FIRST_ITEM`.
pub static ITEMS: &[ItemDef] = &[
    material("stick", crate::blocks::ic::STICK),
    ItemDef {
        name: "coal",
        icon: crate::blocks::ic::COAL,
        max_stack: 64,
        kind: ItemKind::Material,
        fuel: 1600,
    },
    ItemDef {
        name: "charcoal",
        icon: crate::blocks::ic::CHARCOAL,
        max_stack: 64,
        kind: ItemKind::Material,
        fuel: 1600,
    },
    material("diamond", crate::blocks::ic::DIAMOND),
    material("iron_ingot", crate::blocks::ic::IRON_INGOT),
    material("gold_ingot", crate::blocks::ic::GOLD_INGOT),
    material("redstone", crate::blocks::ic::REDSTONE),
    material("clay_ball", crate::blocks::ic::CLAY_BALL),
    material("brick", crate::blocks::ic::BRICK_ITEM),
    material("flint", crate::blocks::ic::FLINT),
    ItemDef {
        name: "bow",
        icon: crate::blocks::ic::BOW,
        max_stack: 1,
        kind: ItemKind::Tool {
            tool: Tool::None,
            tier: 0,
            durability: 384,
            attack: 1,
        },
        fuel: 0,
    },
    material("arrow", crate::blocks::ic::ARROW),
    tool("sword_wood", crate::blocks::ic::SWORD_WOOD, Tool::None, 1, 60, 4),
    tool(
        "sword_stone",
        crate::blocks::ic::SWORD_STONE,
        Tool::None,
        2,
        132,
        5,
    ),
    tool(
        "sword_iron",
        crate::blocks::ic::SWORD_IRON,
        Tool::None,
        3,
        251,
        6,
    ),
    tool(
        "sword_gold",
        crate::blocks::ic::SWORD_GOLD,
        Tool::None,
        2,
        33,
        4,
    ),
    tool(
        "sword_diamond",
        crate::blocks::ic::SWORD_DIAMOND,
        Tool::None,
        4,
        1562,
        7,
    ),
    tool(
        "pick_wood",
        crate::blocks::ic::PICK_WOOD,
        Tool::Pickaxe,
        1,
        60,
        2,
    ),
    tool(
        "pick_stone",
        crate::blocks::ic::PICK_STONE,
        Tool::Pickaxe,
        2,
        132,
        3,
    ),
    tool(
        "pick_iron",
        crate::blocks::ic::PICK_IRON,
        Tool::Pickaxe,
        3,
        251,
        4,
    ),
    tool(
        "pick_gold",
        crate::blocks::ic::PICK_GOLD,
        Tool::Pickaxe,
        2,
        33,
        2,
    ),
    tool(
        "pick_diamond",
        crate::blocks::ic::PICK_DIAMOND,
        Tool::Pickaxe,
        4,
        1562,
        5,
    ),
    tool("axe_wood", crate::blocks::ic::AXE_WOOD, Tool::Axe, 1, 60, 3),
    tool("axe_stone", crate::blocks::ic::AXE_STONE, Tool::Axe, 2, 132, 4),
    tool("axe_iron", crate::blocks::ic::AXE_IRON, Tool::Axe, 3, 251, 5),
    tool(
        "shovel_wood",
        crate::blocks::ic::SHOVEL_WOOD,
        Tool::Shovel,
        1,
        60,
        2,
    ),
    tool(
        "shovel_stone",
        crate::blocks::ic::SHOVEL_STONE,
        Tool::Shovel,
        2,
        132,
        3,
    ),
    tool(
        "shovel_iron",
        crate::blocks::ic::SHOVEL_IRON,
        Tool::Shovel,
        3,
        251,
        4,
    ),
    tool(
        "shovel_diamond",
        crate::blocks::ic::SHOVEL_DIAMOND,
        Tool::Shovel,
        4,
        1562,
        5,
    ),
    tool("hoe_wood", crate::blocks::ic::HOE_WOOD, Tool::None, 1, 60, 1),
    tool("hoe_stone", crate::blocks::ic::HOE_STONE, Tool::None, 2, 132, 1),
    tool("hoe_iron", crate::blocks::ic::HOE_IRON, Tool::None, 3, 251, 1),
    food("apple", crate::blocks::ic::APPLE, 4, 2.4),
    food("bread", crate::blocks::ic::BREAD, 5, 6.0),
    food("porkchop", crate::blocks::ic::PORKCHOP, 3, 1.8),
    food("cooked_porkchop", crate::blocks::ic::COOKED_PORKCHOP, 8, 12.8),
    food("raw_beef", crate::blocks::ic::RAW_BEEF, 3, 1.8),
    food("steak", crate::blocks::ic::STEAK, 8, 12.8),
    food("raw_chicken", crate::blocks::ic::RAW_CHICKEN, 2, 1.2),
    food("cooked_chicken", crate::blocks::ic::COOKED_CHICKEN, 6, 7.2),
    food("rotten_flesh", crate::blocks::ic::ROTTEN_FLESH, 4, 0.8),
    food("melon_slice", crate::blocks::ic::MELON_SLICE, 2, 1.2),
    ItemDef {
        name: "mushroom_stew",
        icon: crate::blocks::ic::MUSHROOM_STEW,
        max_stack: 1,
        kind: ItemKind::Food {
            hunger: 6,
            saturation: 7.2,
        },
        fuel: 0,
    },
    food("golden_apple", crate::blocks::ic::GOLDEN_APPLE, 4, 9.6),
    material("wheat", crate::blocks::ic::WHEAT_ITEM),
    material("seeds", crate::blocks::ic::SEEDS),
    ItemDef {
        name: "bucket",
        icon: crate::blocks::ic::BUCKET,
        max_stack: 1,
        kind: ItemKind::Material,
        fuel: 0,
    },
    material("bone", crate::blocks::ic::BONE),
    material("string", crate::blocks::ic::STRING),
    material("feather", crate::blocks::ic::FEATHER),
    material("gunpowder", crate::blocks::ic::GUNPOWDER),
    material("slimeball", crate::blocks::ic::SLIMEBALL),
    material("ender_pearl", crate::blocks::ic::ENDER_PEARL),
    material("leather", crate::blocks::ic::LEATHER),
    ItemDef {
        name: "water_bucket",
        icon: crate::blocks::ic::WATER_BUCKET,
        max_stack: 1,
        kind: ItemKind::Material,
        fuel: 0,
    },
    ItemDef {
        name: "lava_bucket",
        icon: crate::blocks::ic::LAVA_BUCKET,
        max_stack: 1,
        kind: ItemKind::Material,
        fuel: 0,
    },
    ItemDef {
        name: "minecart",
        icon: crate::blocks::ic::MINECART,
        max_stack: 1,
        kind: ItemKind::Material,
        fuel: 0,
    },
    ItemDef {
        name: "boat",
        icon: crate::blocks::ic::BOAT,
        max_stack: 1,
        kind: ItemKind::Material,
        fuel: 0,
    },
    food("cookie", crate::blocks::ic::COOKIE, 2, 0.4),
    food("raw_fish", crate::blocks::ic::RAW_FISH, 2, 0.4),
    food("cooked_fish", crate::blocks::ic::COOKED_FISH, 5, 6.0),
    ItemDef { name: "bowl", icon: crate::blocks::ic::BOWL, max_stack: 1, kind: ItemKind::Material, fuel: 0 },
    material("paper", crate::blocks::ic::PAPER),
    material("book", crate::blocks::ic::BOOK),
    material("sugar", crate::blocks::ic::SUGAR),
    tool("shears", crate::blocks::ic::SHEARS, Tool::Shears, 0, 238, 1),
    ItemDef { name: "flint_and_steel", icon: crate::blocks::ic::FLINT_STEEL, max_stack: 1, kind: ItemKind::Tool { tool: Tool::None, tier: 0, durability: 64, attack: 1 }, fuel: 0 },
    armor("leather_helmet", crate::blocks::ic::HELMET_LEATHER, 0, 1, 55),
    armor("leather_chestplate", crate::blocks::ic::CHEST_LEATHER, 1, 3, 80),
    armor("leather_leggings", crate::blocks::ic::LEGS_LEATHER, 2, 2, 75),
    armor("leather_boots", crate::blocks::ic::BOOTS_LEATHER, 3, 1, 65),
    armor("chain_helmet", crate::blocks::ic::HELMET_CHAIN, 0, 2, 165),
    armor("chain_chestplate", crate::blocks::ic::CHEST_CHAIN, 1, 5, 240),
    armor("chain_leggings", crate::blocks::ic::LEGS_CHAIN, 2, 4, 225),
    armor("chain_boots", crate::blocks::ic::BOOTS_CHAIN, 3, 1, 195),
    armor("iron_helmet", crate::blocks::ic::HELMET_IRON, 0, 2, 165),
    armor("iron_chestplate", crate::blocks::ic::CHEST_IRON, 1, 6, 240),
    armor("iron_leggings", crate::blocks::ic::LEGS_IRON, 2, 5, 225),
    armor("iron_boots", crate::blocks::ic::BOOTS_IRON, 3, 2, 195),
    armor("gold_helmet", crate::blocks::ic::HELMET_GOLD, 0, 2, 77),
    armor("gold_chestplate", crate::blocks::ic::CHEST_GOLD, 1, 5, 112),
    armor("gold_leggings", crate::blocks::ic::LEGS_GOLD, 2, 3, 105),
    armor("gold_boots", crate::blocks::ic::BOOTS_GOLD, 3, 1, 91),
    armor("diamond_helmet", crate::blocks::ic::HELMET_DIAMOND, 0, 3, 363),
    armor("diamond_chestplate", crate::blocks::ic::CHEST_DIAMOND, 1, 8, 528),
    armor("diamond_leggings", crate::blocks::ic::LEGS_DIAMOND, 2, 6, 495),
    armor("diamond_boots", crate::blocks::ic::BOOTS_DIAMOND, 3, 3, 429),
    tool("axe_gold", crate::blocks::ic::AXE_WOOD, Tool::Axe, 2, 33, 3),
    tool("axe_diamond", crate::blocks::ic::AXE_WOOD, Tool::Axe, 4, 1562, 6),
    tool("shovel_gold", crate::blocks::ic::SHOVEL_WOOD, Tool::Shovel, 2, 33, 2),
    tool("hoe_gold", crate::blocks::ic::HOE_WOOD, Tool::None, 2, 33, 1),
    tool("hoe_diamond", crate::blocks::ic::HOE_WOOD, Tool::None, 4, 1562, 1),
    material("record", crate::blocks::ic::RECORD),
];

pub fn item_def(id: u16) -> Option<&'static ItemDef> {
    if id >= FIRST_ITEM && id <= LAST_ITEM {
        Some(&ITEMS[(id - FIRST_ITEM) as usize])
    } else {
        None
    }
}

/// Display name of any item id (block or item).
pub fn name_of(id: u16) -> &'static str {
    if id < b::COUNT {
        blocks::def(id).name
    } else if let Some(d) = item_def(id) {
        d.name
    } else {
        "unknown"
    }
}

/// Icon tile index in the atlas for an item id.
pub fn icon_of(id: u16) -> u8 {
    if id < b::COUNT {
        // Blocks use their side texture, which reads better at 16x16.
        let d = blocks::def(id);
        d.tex[blocks::FACE_EAST]
    } else if let Some(d) = item_def(id) {
        tile::COUNT + d.icon
    } else {
        0
    }
}

/// Swords are the one tool that blocks when used, like Beta 1.8.
pub fn is_sword(id: u16) -> bool {
    matches!(
        id,
        SWORD_WOOD | SWORD_STONE | SWORD_IRON | SWORD_GOLD | SWORD_DIAMOND
    )
}

pub fn max_stack(id: u16) -> u8 {
    if id < b::COUNT {
        if id == b::AIR {
            0
        } else {
            64
        }
    } else {
        item_def(id).map(|d| d.max_stack).unwrap_or(64)
    }
}

pub fn is_food(id: u16) -> Option<(u8, f32)> {
    match item_def(id)?.kind {
        ItemKind::Food { hunger, saturation } => Some((hunger, saturation)),
        _ => None,
    }
}

pub fn is_fuel(id: u16) -> u16 {
    if id == b::COAL_ORE {
        return 1600;
    }
    if id == b::PLANKS_OAK || id == b::PLANKS_SPRUCE || id == b::PLANKS_BIRCH {
        return 300;
    }
    if id == b::LOG_OAK || id == b::LOG_SPRUCE || id == b::LOG_BIRCH {
        return 300;
    }
    if id == STICK {
        return 100;
    }
    item_def(id).map(|d| d.fuel).unwrap_or(0)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Stack {
    pub item: u16,
    pub count: u8,
    pub damage: u16,
}

impl Stack {
    pub const EMPTY: Stack = Stack {
        item: 0,
        count: 0,
        damage: 0,
    };

    pub fn new(item: u16, count: u8) -> Stack {
        Stack {
            item,
            count,
            damage: 0,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.item == 0 || self.count == 0
    }

    pub fn room(&self) -> u8 {
        max_stack(self.item).saturating_sub(self.count)
    }

    /// Merge `other` into `self`; returns the leftover count.
    pub fn merge(&mut self, other: &mut Stack) -> u8 {
        if self.is_empty() {
            *self = *other;
            other.count = 0;
            return 0;
        }
        if self.item != other.item {
            return other.count;
        }
        let room = self.room();
        let moved = room.min(other.count);
        self.count += moved;
        other.count -= moved;
        if other.count == 0 {
            *other = Stack::EMPTY;
        }
        other.count
    }

    pub fn take(&mut self, n: u8) -> Stack {
        let n = n.min(self.count);
        let out = Stack {
            item: self.item,
            count: n,
            damage: self.damage,
        };
        self.count -= n;
        if self.count == 0 {
            *self = Stack::EMPTY;
        }
        out
    }
}

pub const HOTBAR_SLOTS: usize = 9;
pub const INVENTORY_SLOTS: usize = 36;

#[derive(Clone)]
pub struct Inventory {
    pub slots: [Stack; INVENTORY_SLOTS],
    /// Currently selected hotbar index, 0..9.
    pub selected: usize,
}

impl Default for Inventory {
    fn default() -> Self {
        Inventory {
            slots: [Stack::EMPTY; INVENTORY_SLOTS],
            selected: 0,
        }
    }
}

impl Inventory {
    pub fn held(&self) -> Stack {
        self.slots[self.selected]
    }

    pub fn held_mut(&mut self) -> &mut Stack {
        &mut self.slots[self.selected]
    }

    /// Insert items, returning how many did not fit.
    pub fn add(&mut self, mut stack: Stack) -> u8 {
        if stack.is_empty() {
            return 0;
        }
        // Fill existing stacks first.
        for i in 0..INVENTORY_SLOTS {
            if self.slots[i].item == stack.item && self.slots[i].room() > 0 {
                stack.merge(&mut self.slots[i]);
                if stack.is_empty() {
                    return 0;
                }
            }
        }
        // Then empty slots, hotbar first so pickups are reachable.
        for i in 0..INVENTORY_SLOTS {
            if self.slots[i].is_empty() {
                let n = stack.count.min(max_stack(stack.item));
                self.slots[i] = Stack {
                    item: stack.item,
                    count: n,
                    damage: stack.damage,
                };
                stack.count -= n;
                if stack.count == 0 {
                    return 0;
                }
            }
        }
        stack.count
    }

    pub fn count_of(&self, item: u16) -> u32 {
        self.slots
            .iter()
            .filter(|s| s.item == item)
            .map(|s| s.count as u32)
            .sum()
    }

    /// Remove `n` of `item`, returning how many were actually removed.
    pub fn remove(&mut self, item: u16, n: u8) -> u8 {
        let mut left = n;
        for i in 0..INVENTORY_SLOTS {
            if self.slots[i].item == item && left > 0 {
                let taken = left.min(self.slots[i].count);
                self.slots[i].count -= taken;
                left -= taken;
                if self.slots[i].count == 0 {
                    self.slots[i] = Stack::EMPTY;
                }
            }
        }
        n - left
    }

    pub fn damage_held(&mut self, amount: u16) -> bool {
        let skip = match item_def(self.slots[self.selected].item) {
            Some(d) => !matches!(d.kind, ItemKind::Tool { .. }),
            None => true,
        };
        if skip {
            return false;
        }
        let s = &mut self.slots[self.selected];
        s.damage = s.damage.saturating_add(amount);
        let max = match item_def(s.item) {
            Some(ItemDef {
                kind: ItemKind::Tool { durability, .. },
                ..
            }) => *durability,
            _ => 0,
        };
        if s.damage >= max {
            *s = Stack::EMPTY;
            true
        } else {
            false
        }
    }
}

// ---------------------------------------------------------------------------
// Crafting
// ---------------------------------------------------------------------------

pub struct ShapedRecipe {
    /// 3 rows of 3 cells; 0 = must be empty.
    pub pattern: [[u16; 3]; 3],
    /// Bounding box of the pattern, so recipes can be placed anywhere in the grid.
    pub w: u8,
    pub h: u8,
    pub result: Stack,
}

pub struct ShapelessRecipe {
    pub ingredients: &'static [u16],
    pub result: Stack,
}

const S: u16 = STICK;

/// Shaped recipes. Patterns are written top-left aligned in a 3x3 grid; they are
/// matched at any offset, like the real crafting table.
pub static SHAPED: &[ShapedRecipe] = &[
    // Planks from logs
    ShapedRecipe { pattern: [[b::LOG_OAK, 0, 0], [0, 0, 0], [0, 0, 0]], w: 1, h: 1, result: Stack { item: b::PLANKS_OAK, count: 4, damage: 0 } },
    ShapedRecipe { pattern: [[b::LOG_SPRUCE, 0, 0], [0, 0, 0], [0, 0, 0]], w: 1, h: 1, result: Stack { item: b::PLANKS_SPRUCE, count: 4, damage: 0 } },
    ShapedRecipe { pattern: [[b::LOG_BIRCH, 0, 0], [0, 0, 0], [0, 0, 0]], w: 1, h: 1, result: Stack { item: b::PLANKS_BIRCH, count: 4, damage: 0 } },
    // Sticks
    ShapedRecipe { pattern: [[b::PLANKS_OAK, 0, 0], [b::PLANKS_OAK, 0, 0], [0, 0, 0]], w: 1, h: 2, result: Stack { item: S, count: 4, damage: 0 } },
    ShapedRecipe { pattern: [[b::PLANKS_SPRUCE, 0, 0], [b::PLANKS_SPRUCE, 0, 0], [0, 0, 0]], w: 1, h: 2, result: Stack { item: S, count: 4, damage: 0 } },
    ShapedRecipe { pattern: [[b::PLANKS_BIRCH, 0, 0], [b::PLANKS_BIRCH, 0, 0], [0, 0, 0]], w: 1, h: 2, result: Stack { item: S, count: 4, damage: 0 } },
    // Crafting table, furnace, chest
    ShapedRecipe { pattern: [[b::PLANKS_OAK, b::PLANKS_OAK, 0], [b::PLANKS_OAK, b::PLANKS_OAK, 0], [0, 0, 0]], w: 2, h: 2, result: Stack { item: b::CRAFTING_TABLE, count: 1, damage: 0 } },
    ShapedRecipe { pattern: [[b::COBBLESTONE, b::COBBLESTONE, b::COBBLESTONE], [b::COBBLESTONE, 0, b::COBBLESTONE], [b::COBBLESTONE, b::COBBLESTONE, b::COBBLESTONE]], w: 3, h: 3, result: Stack { item: b::FURNACE, count: 1, damage: 0 } },
    ShapedRecipe { pattern: [[b::PLANKS_OAK, b::PLANKS_OAK, b::PLANKS_OAK], [b::PLANKS_OAK, 0, b::PLANKS_OAK], [b::PLANKS_OAK, b::PLANKS_OAK, b::PLANKS_OAK]], w: 3, h: 3, result: Stack { item: b::CHEST, count: 1, damage: 0 } },
    // Torches
    ShapedRecipe { pattern: [[COAL, 0, 0], [S, 0, 0], [0, 0, 0]], w: 1, h: 2, result: Stack { item: b::TORCH, count: 4, damage: 0 } },
    ShapedRecipe { pattern: [[CHARCOAL, 0, 0], [S, 0, 0], [0, 0, 0]], w: 1, h: 2, result: Stack { item: b::TORCH, count: 4, damage: 0 } },
    // Tools: wooden
    ShapedRecipe { pattern: [[b::PLANKS_OAK, b::PLANKS_OAK, b::PLANKS_OAK], [0, S, 0], [0, S, 0]], w: 3, h: 3, result: Stack { item: PICK_WOOD, count: 1, damage: 0 } },
    ShapedRecipe { pattern: [[b::PLANKS_OAK, b::PLANKS_OAK, 0], [b::PLANKS_OAK, S, 0], [0, S, 0]], w: 2, h: 3, result: Stack { item: AXE_WOOD, count: 1, damage: 0 } },
    ShapedRecipe { pattern: [[b::PLANKS_OAK, 0, 0], [S, 0, 0], [S, 0, 0]], w: 1, h: 3, result: Stack { item: SHOVEL_WOOD, count: 1, damage: 0 } },
    ShapedRecipe { pattern: [[b::PLANKS_OAK, b::PLANKS_OAK, 0], [0, S, 0], [0, S, 0]], w: 2, h: 3, result: Stack { item: HOE_WOOD, count: 1, damage: 0 } },
    ShapedRecipe { pattern: [[b::PLANKS_OAK, 0, 0], [b::PLANKS_OAK, 0, 0], [S, 0, 0]], w: 1, h: 3, result: Stack { item: SWORD_WOOD, count: 1, damage: 0 } },
    // Tools: stone
    ShapedRecipe { pattern: [[b::COBBLESTONE, b::COBBLESTONE, b::COBBLESTONE], [0, S, 0], [0, S, 0]], w: 3, h: 3, result: Stack { item: PICK_STONE, count: 1, damage: 0 } },
    ShapedRecipe { pattern: [[b::COBBLESTONE, b::COBBLESTONE, 0], [b::COBBLESTONE, S, 0], [0, S, 0]], w: 2, h: 3, result: Stack { item: AXE_STONE, count: 1, damage: 0 } },
    ShapedRecipe { pattern: [[b::COBBLESTONE, 0, 0], [S, 0, 0], [S, 0, 0]], w: 1, h: 3, result: Stack { item: SHOVEL_STONE, count: 1, damage: 0 } },
    ShapedRecipe { pattern: [[b::COBBLESTONE, b::COBBLESTONE, 0], [0, S, 0], [0, S, 0]], w: 2, h: 3, result: Stack { item: HOE_STONE, count: 1, damage: 0 } },
    ShapedRecipe { pattern: [[b::COBBLESTONE, 0, 0], [b::COBBLESTONE, 0, 0], [S, 0, 0]], w: 1, h: 3, result: Stack { item: SWORD_STONE, count: 1, damage: 0 } },
    // Tools: iron
    ShapedRecipe { pattern: [[IRON_INGOT, IRON_INGOT, IRON_INGOT], [0, S, 0], [0, S, 0]], w: 3, h: 3, result: Stack { item: PICK_IRON, count: 1, damage: 0 } },
    ShapedRecipe { pattern: [[IRON_INGOT, IRON_INGOT, 0], [IRON_INGOT, S, 0], [0, S, 0]], w: 2, h: 3, result: Stack { item: AXE_IRON, count: 1, damage: 0 } },
    ShapedRecipe { pattern: [[IRON_INGOT, 0, 0], [S, 0, 0], [S, 0, 0]], w: 1, h: 3, result: Stack { item: SHOVEL_IRON, count: 1, damage: 0 } },
    ShapedRecipe { pattern: [[IRON_INGOT, IRON_INGOT, 0], [0, S, 0], [0, S, 0]], w: 2, h: 3, result: Stack { item: HOE_IRON, count: 1, damage: 0 } },
    ShapedRecipe { pattern: [[IRON_INGOT, 0, 0], [IRON_INGOT, 0, 0], [S, 0, 0]], w: 1, h: 3, result: Stack { item: SWORD_IRON, count: 1, damage: 0 } },
    // Tools: diamond
    ShapedRecipe { pattern: [[DIAMOND, DIAMOND, DIAMOND], [0, S, 0], [0, S, 0]], w: 3, h: 3, result: Stack { item: PICK_DIAMOND, count: 1, damage: 0 } },
    ShapedRecipe { pattern: [[DIAMOND, 0, 0], [DIAMOND, 0, 0], [S, 0, 0]], w: 1, h: 3, result: Stack { item: SWORD_DIAMOND, count: 1, damage: 0 } },
    ShapedRecipe { pattern: [[DIAMOND, 0, 0], [S, 0, 0], [S, 0, 0]], w: 1, h: 3, result: Stack { item: SHOVEL_DIAMOND, count: 1, damage: 0 } },
    // Missing gold and diamond tool tiers
    ShapedRecipe { pattern: [[GOLD_INGOT, GOLD_INGOT, 0], [GOLD_INGOT, S, 0], [0, S, 0]], w: 2, h: 3, result: Stack { item: AXE_GOLD, count: 1, damage: 0 } },
    ShapedRecipe { pattern: [[DIAMOND, DIAMOND, 0], [DIAMOND, S, 0], [0, S, 0]], w: 2, h: 3, result: Stack { item: AXE_DIAMOND, count: 1, damage: 0 } },
    ShapedRecipe { pattern: [[GOLD_INGOT, 0, 0], [S, 0, 0], [S, 0, 0]], w: 1, h: 3, result: Stack { item: SHOVEL_GOLD, count: 1, damage: 0 } },
    ShapedRecipe { pattern: [[GOLD_INGOT, GOLD_INGOT, 0], [0, S, 0], [0, S, 0]], w: 2, h: 3, result: Stack { item: HOE_GOLD, count: 1, damage: 0 } },
    ShapedRecipe { pattern: [[DIAMOND, DIAMOND, 0], [0, S, 0], [0, S, 0]], w: 2, h: 3, result: Stack { item: HOE_DIAMOND, count: 1, damage: 0 } },
    ShapedRecipe { pattern: [[GOLD_INGOT, GOLD_INGOT, GOLD_INGOT], [0, S, 0], [0, S, 0]], w: 3, h: 3, result: Stack { item: PICK_GOLD, count: 1, damage: 0 } },
    ShapedRecipe { pattern: [[GOLD_INGOT, 0, 0], [GOLD_INGOT, 0, 0], [S, 0, 0]], w: 1, h: 3, result: Stack { item: SWORD_GOLD, count: 1, damage: 0 } },
    // Armor: leather, chain, iron, gold and diamond
    ShapedRecipe { pattern: [[LEATHER, LEATHER, LEATHER], [LEATHER, 0, LEATHER], [0, 0, 0]], w: 3, h: 2, result: Stack { item: HELMET_LEATHER, count: 1, damage: 0 } },
    ShapedRecipe { pattern: [[LEATHER, 0, LEATHER], [LEATHER, LEATHER, LEATHER], [LEATHER, LEATHER, LEATHER]], w: 3, h: 3, result: Stack { item: CHEST_LEATHER, count: 1, damage: 0 } },
    ShapedRecipe { pattern: [[LEATHER, LEATHER, LEATHER], [LEATHER, 0, LEATHER], [LEATHER, 0, LEATHER]], w: 3, h: 3, result: Stack { item: LEGS_LEATHER, count: 1, damage: 0 } },
    ShapedRecipe { pattern: [[LEATHER, 0, LEATHER], [LEATHER, 0, LEATHER], [0, 0, 0]], w: 3, h: 2, result: Stack { item: BOOTS_LEATHER, count: 1, damage: 0 } },
    ShapedRecipe { pattern: [[IRON_INGOT, IRON_INGOT, IRON_INGOT], [IRON_INGOT, 0, IRON_INGOT], [0, 0, 0]], w: 3, h: 2, result: Stack { item: HELMET_CHAIN, count: 1, damage: 0 } },
    ShapedRecipe { pattern: [[IRON_INGOT, 0, IRON_INGOT], [IRON_INGOT, IRON_INGOT, IRON_INGOT], [IRON_INGOT, IRON_INGOT, IRON_INGOT]], w: 3, h: 3, result: Stack { item: CHEST_CHAIN, count: 1, damage: 0 } },
    ShapedRecipe { pattern: [[IRON_INGOT, IRON_INGOT, IRON_INGOT], [IRON_INGOT, 0, IRON_INGOT], [IRON_INGOT, 0, IRON_INGOT]], w: 3, h: 3, result: Stack { item: LEGS_CHAIN, count: 1, damage: 0 } },
    ShapedRecipe { pattern: [[IRON_INGOT, 0, IRON_INGOT], [IRON_INGOT, 0, IRON_INGOT], [0, 0, 0]], w: 3, h: 2, result: Stack { item: BOOTS_CHAIN, count: 1, damage: 0 } },
    ShapedRecipe { pattern: [[IRON_INGOT, IRON_INGOT, IRON_INGOT], [IRON_INGOT, 0, IRON_INGOT], [0, 0, 0]], w: 3, h: 2, result: Stack { item: HELMET_IRON, count: 1, damage: 0 } },
    ShapedRecipe { pattern: [[IRON_INGOT, 0, IRON_INGOT], [IRON_INGOT, IRON_INGOT, IRON_INGOT], [IRON_INGOT, IRON_INGOT, IRON_INGOT]], w: 3, h: 3, result: Stack { item: CHEST_IRON, count: 1, damage: 0 } },
    ShapedRecipe { pattern: [[IRON_INGOT, IRON_INGOT, IRON_INGOT], [IRON_INGOT, 0, IRON_INGOT], [IRON_INGOT, 0, IRON_INGOT]], w: 3, h: 3, result: Stack { item: LEGS_IRON, count: 1, damage: 0 } },
    ShapedRecipe { pattern: [[IRON_INGOT, 0, IRON_INGOT], [IRON_INGOT, 0, IRON_INGOT], [0, 0, 0]], w: 3, h: 2, result: Stack { item: BOOTS_IRON, count: 1, damage: 0 } },
    ShapedRecipe { pattern: [[GOLD_INGOT, GOLD_INGOT, GOLD_INGOT], [GOLD_INGOT, 0, GOLD_INGOT], [0, 0, 0]], w: 3, h: 2, result: Stack { item: HELMET_GOLD, count: 1, damage: 0 } },
    ShapedRecipe { pattern: [[GOLD_INGOT, 0, GOLD_INGOT], [GOLD_INGOT, GOLD_INGOT, GOLD_INGOT], [GOLD_INGOT, GOLD_INGOT, GOLD_INGOT]], w: 3, h: 3, result: Stack { item: CHEST_GOLD, count: 1, damage: 0 } },
    ShapedRecipe { pattern: [[GOLD_INGOT, GOLD_INGOT, GOLD_INGOT], [GOLD_INGOT, 0, GOLD_INGOT], [GOLD_INGOT, 0, GOLD_INGOT]], w: 3, h: 3, result: Stack { item: LEGS_GOLD, count: 1, damage: 0 } },
    ShapedRecipe { pattern: [[GOLD_INGOT, 0, GOLD_INGOT], [GOLD_INGOT, 0, GOLD_INGOT], [0, 0, 0]], w: 3, h: 2, result: Stack { item: BOOTS_GOLD, count: 1, damage: 0 } },
    ShapedRecipe { pattern: [[DIAMOND, DIAMOND, DIAMOND], [DIAMOND, 0, DIAMOND], [0, 0, 0]], w: 3, h: 2, result: Stack { item: HELMET_DIAMOND, count: 1, damage: 0 } },
    ShapedRecipe { pattern: [[DIAMOND, 0, DIAMOND], [DIAMOND, DIAMOND, DIAMOND], [DIAMOND, DIAMOND, DIAMOND]], w: 3, h: 3, result: Stack { item: CHEST_DIAMOND, count: 1, damage: 0 } },
    ShapedRecipe { pattern: [[DIAMOND, DIAMOND, DIAMOND], [DIAMOND, 0, DIAMOND], [DIAMOND, 0, DIAMOND]], w: 3, h: 3, result: Stack { item: LEGS_DIAMOND, count: 1, damage: 0 } },
    ShapedRecipe { pattern: [[DIAMOND, 0, DIAMOND], [DIAMOND, 0, DIAMOND], [0, 0, 0]], w: 3, h: 2, result: Stack { item: BOOTS_DIAMOND, count: 1, damage: 0 } },
    // Utility and food items
    ShapedRecipe { pattern: [[WHEAT_ITEM, WHEAT_ITEM, 0], [SUGAR, 0, 0], [0, 0, 0]], w: 2, h: 2, result: Stack { item: COOKIE, count: 8, damage: 0 } },
    ShapedRecipe { pattern: [[b::PLANKS_OAK, 0, 0], [b::PLANKS_OAK, 0, 0], [b::PLANKS_OAK, 0, 0]], w: 1, h: 3, result: Stack { item: BOWL, count: 1, damage: 0 } },
    ShapedRecipe { pattern: [[b::SUGAR_CANE, b::SUGAR_CANE, b::SUGAR_CANE], [0, 0, 0], [0, 0, 0]], w: 3, h: 1, result: Stack { item: PAPER, count: 3, damage: 0 } },
    ShapedRecipe { pattern: [[IRON_INGOT, 0, IRON_INGOT], [0, IRON_INGOT, 0], [0, 0, 0]], w: 3, h: 2, result: Stack { item: SHEARS, count: 1, damage: 0 } },
    ShapedRecipe { pattern: [[b::PLANKS_OAK, b::PLANKS_OAK, b::PLANKS_OAK], [b::PLANKS_OAK, REDSTONE, b::PLANKS_OAK], [b::PLANKS_OAK, b::PLANKS_OAK, b::PLANKS_OAK]], w: 3, h: 3, result: Stack { item: b::NOTE_BLOCK, count: 1, damage: 0 } },
    ShapedRecipe { pattern: [[WHEAT_ITEM, WHEAT_ITEM, WHEAT_ITEM], [SUGAR, SUGAR, SUGAR], [0, 0, 0]], w: 3, h: 2, result: Stack { item: b::CAKE, count: 1, damage: 0 } },
    // Storage blocks
    ShapedRecipe { pattern: [[IRON_INGOT, IRON_INGOT, IRON_INGOT], [IRON_INGOT, IRON_INGOT, IRON_INGOT], [IRON_INGOT, IRON_INGOT, IRON_INGOT]], w: 3, h: 3, result: Stack { item: b::IRON_BLOCK, count: 1, damage: 0 } },
    ShapedRecipe { pattern: [[GOLD_INGOT, GOLD_INGOT, GOLD_INGOT], [GOLD_INGOT, GOLD_INGOT, GOLD_INGOT], [GOLD_INGOT, GOLD_INGOT, GOLD_INGOT]], w: 3, h: 3, result: Stack { item: b::GOLD_BLOCK, count: 1, damage: 0 } },
    ShapedRecipe { pattern: [[DIAMOND, DIAMOND, DIAMOND], [DIAMOND, DIAMOND, DIAMOND], [DIAMOND, DIAMOND, DIAMOND]], w: 3, h: 3, result: Stack { item: b::DIAMOND_BLOCK, count: 1, damage: 0 } },
    // Stone bricks, bricks, sandstone, glass panes
    ShapedRecipe { pattern: [[b::STONE, b::STONE, 0], [b::STONE, b::STONE, 0], [0, 0, 0]], w: 2, h: 2, result: Stack { item: b::STONE_BRICKS, count: 4, damage: 0 } },
    ShapedRecipe { pattern: [[BRICK_ITEM, BRICK_ITEM, 0], [BRICK_ITEM, BRICK_ITEM, 0], [0, 0, 0]], w: 2, h: 2, result: Stack { item: b::BRICK, count: 1, damage: 0 } },
    ShapedRecipe { pattern: [[b::SAND, b::SAND, 0], [b::SAND, b::SAND, 0], [0, 0, 0]], w: 2, h: 2, result: Stack { item: b::SANDSTONE, count: 1, damage: 0 } },
    ShapedRecipe { pattern: [[b::GLASS, b::GLASS, b::GLASS], [b::GLASS, b::GLASS, b::GLASS], [0, 0, 0]], w: 3, h: 2, result: Stack { item: b::GLASS_PANE, count: 16, damage: 0 } },
    // Doors, ladders, fences, slabs
    ShapedRecipe { pattern: [[b::PLANKS_OAK, b::PLANKS_OAK, 0], [b::PLANKS_OAK, b::PLANKS_OAK, 0], [b::PLANKS_OAK, b::PLANKS_OAK, 0]], w: 2, h: 3, result: Stack { item: b::DOOR_WOOD, count: 1, damage: 0 } },
    ShapedRecipe { pattern: [[S, 0, S], [S, S, S], [S, 0, S]], w: 3, h: 3, result: Stack { item: b::LADDER, count: 2, damage: 0 } },
    ShapedRecipe { pattern: [[b::PLANKS_OAK, S, b::PLANKS_OAK], [b::PLANKS_OAK, S, b::PLANKS_OAK], [0, 0, 0]], w: 3, h: 2, result: Stack { item: b::FENCE_OAK, count: 2, damage: 0 } },
    ShapedRecipe { pattern: [[b::COBBLESTONE, b::COBBLESTONE, b::COBBLESTONE], [0, 0, 0], [0, 0, 0]], w: 3, h: 1, result: Stack { item: b::STONE_SLAB, count: 6, damage: 0 } },
    ShapedRecipe { pattern: [[b::PLANKS_OAK, b::PLANKS_OAK, b::PLANKS_OAK], [0, 0, 0], [0, 0, 0]], w: 3, h: 1, result: Stack { item: b::WOOD_SLAB, count: 6, damage: 0 } },
    ShapedRecipe { pattern: [[b::SANDSTONE, b::SANDSTONE, b::SANDSTONE], [0, 0, 0], [0, 0, 0]], w: 3, h: 1, result: Stack { item: b::SANDSTONE_SLAB, count: 6, damage: 0 } },
    ShapedRecipe { pattern: [[b::BRICK, b::BRICK, b::BRICK], [0, 0, 0], [0, 0, 0]], w: 3, h: 1, result: Stack { item: b::BRICK_SLAB, count: 6, damage: 0 } },
    ShapedRecipe { pattern: [[b::STONE_BRICKS, b::STONE_BRICKS, b::STONE_BRICKS], [0, 0, 0], [0, 0, 0]], w: 3, h: 1, result: Stack { item: b::STONE_BRICK_SLAB, count: 6, damage: 0 } },
    ShapedRecipe { pattern: [[S, b::PLANKS_OAK, S], [S, b::PLANKS_OAK, S], [0, 0, 0]], w: 3, h: 2, result: Stack { item: b::FENCE_GATE, count: 1, damage: 0 } },
    // Rails: plain iron, gold-powered, and the pressure-plate detector.
    ShapedRecipe { pattern: [[IRON_INGOT, 0, IRON_INGOT], [IRON_INGOT, S, IRON_INGOT], [IRON_INGOT, 0, IRON_INGOT]], w: 3, h: 3, result: Stack { item: b::RAIL, count: 16, damage: 0 } },
    ShapedRecipe { pattern: [[GOLD_INGOT, 0, GOLD_INGOT], [GOLD_INGOT, S, GOLD_INGOT], [GOLD_INGOT, REDSTONE, GOLD_INGOT]], w: 3, h: 3, result: Stack { item: b::POWERED_RAIL, count: 6, damage: 0 } },
    ShapedRecipe { pattern: [[IRON_INGOT, 0, IRON_INGOT], [IRON_INGOT, b::STONE_PRESSURE_PLATE, IRON_INGOT], [IRON_INGOT, REDSTONE, IRON_INGOT]], w: 3, h: 3, result: Stack { item: b::DETECTOR_RAIL, count: 6, damage: 0 } },
    ShapedRecipe { pattern: [[b::PLANKS_OAK, b::PLANKS_OAK, b::PLANKS_OAK], [b::PLANKS_OAK, b::PLANKS_OAK, b::PLANKS_OAK], [0, 0, 0]], w: 3, h: 2, result: Stack { item: b::TRAPDOOR, count: 2, damage: 0 } },
    ShapedRecipe { pattern: [[b::PLANKS_OAK, b::PLANKS_OAK, b::PLANKS_OAK], [b::PLANKS_OAK, b::PLANKS_OAK, b::PLANKS_OAK], [0, S, 0]], w: 3, h: 3, result: Stack { item: b::SIGN, count: 3, damage: 0 } },
    ShapedRecipe { pattern: [[b::WOOL_WHITE, b::WOOL_WHITE, b::WOOL_WHITE], [b::PLANKS_OAK, b::PLANKS_OAK, b::PLANKS_OAK], [0, 0, 0]], w: 3, h: 2, result: Stack { item: b::BED, count: 1, damage: 0 } },
    ShapedRecipe { pattern: [[b::STONE, b::STONE, 0], [0, 0, 0], [0, 0, 0]], w: 2, h: 1, result: Stack { item: b::STONE_PRESSURE_PLATE, count: 1, damage: 0 } },
    ShapedRecipe { pattern: [[b::PLANKS_OAK, b::PLANKS_OAK, 0], [0, 0, 0], [0, 0, 0]], w: 2, h: 1, result: Stack { item: b::WOOD_PRESSURE_PLATE, count: 1, damage: 0 } },
    ShapedRecipe { pattern: [[b::STONE, 0, 0], [0, 0, 0], [0, 0, 0]], w: 1, h: 1, result: Stack { item: b::STONE_BUTTON, count: 1, damage: 0 } },
    ShapedRecipe { pattern: [[b::PLANKS_OAK, 0, 0], [0, 0, 0], [0, 0, 0]], w: 1, h: 1, result: Stack { item: b::WOOD_BUTTON, count: 1, damage: 0 } },
    ShapedRecipe { pattern: [[b::PLANKS_OAK, b::PLANKS_OAK, b::PLANKS_OAK], [b::COBBLESTONE, IRON_INGOT, b::COBBLESTONE], [b::COBBLESTONE, REDSTONE, b::COBBLESTONE]], w: 3, h: 3, result: Stack { item: b::PISTON, count: 1, damage: 0 } },
    ShapedRecipe { pattern: [[b::COBBLESTONE, b::COBBLESTONE, b::COBBLESTONE], [b::COBBLESTONE, BOW, b::COBBLESTONE], [b::COBBLESTONE, REDSTONE, b::COBBLESTONE]], w: 3, h: 3, result: Stack { item: b::DISPENSER, count: 1, damage: 0 } },
    ShapedRecipe { pattern: [[S, S, S], [S, b::WOOL_WHITE, S], [S, S, S]], w: 3, h: 3, result: Stack { item: b::PAINTING_SMALL, count: 1, damage: 0 } },
    // Bow
    ShapedRecipe { pattern: [[0, S, STRING], [S, 0, STRING], [0, S, STRING]], w: 3, h: 3, result: Stack { item: BOW, count: 1, damage: 0 } },
    ShapedRecipe { pattern: [[FLINT, 0, 0], [S, 0, 0], [FEATHER, 0, 0]], w: 1, h: 3, result: Stack { item: ARROW, count: 4, damage: 0 } },
    // Bread
    ShapedRecipe { pattern: [[WHEAT_ITEM, WHEAT_ITEM, WHEAT_ITEM], [0, 0, 0], [0, 0, 0]], w: 3, h: 1, result: Stack { item: BREAD, count: 1, damage: 0 } },
    // Bookshelf
    ShapedRecipe { pattern: [[b::PLANKS_OAK, b::PLANKS_OAK, b::PLANKS_OAK], [0, 0, 0], [b::PLANKS_OAK, b::PLANKS_OAK, b::PLANKS_OAK]], w: 3, h: 3, result: Stack { item: b::BOOKSHELF, count: 1, damage: 0 } },
    // Jukebox
    ShapedRecipe { pattern: [[b::PLANKS_OAK, b::PLANKS_OAK, b::PLANKS_OAK], [b::PLANKS_OAK, DIAMOND, b::PLANKS_OAK], [b::PLANKS_OAK, b::PLANKS_OAK, b::PLANKS_OAK]], w: 3, h: 3, result: Stack { item: b::JUKEBOX, count: 1, damage: 0 } },
    // Bucket
    ShapedRecipe { pattern: [[IRON_INGOT, 0, IRON_INGOT], [0, IRON_INGOT, 0], [0, 0, 0]], w: 3, h: 2, result: Stack { item: BUCKET, count: 1, damage: 0 } },
    // TNT
    ShapedRecipe { pattern: [[GUNPOWDER, b::SAND, GUNPOWDER], [b::SAND, GUNPOWDER, b::SAND], [GUNPOWDER, b::SAND, GUNPOWDER]], w: 3, h: 3, result: Stack { item: b::TNT, count: 1, damage: 0 } },
    // Golden apple
    ShapedRecipe { pattern: [[b::GOLD_BLOCK, b::GOLD_BLOCK, b::GOLD_BLOCK], [b::GOLD_BLOCK, APPLE, b::GOLD_BLOCK], [b::GOLD_BLOCK, b::GOLD_BLOCK, b::GOLD_BLOCK]], w: 3, h: 3, result: Stack { item: GOLDEN_APPLE, count: 1, damage: 0 } },
];

pub static SHAPELESS: &[ShapelessRecipe] = &[
    ShapelessRecipe { ingredients: &[b::PISTON, SLIMEBALL], result: Stack { item: b::STICKY_PISTON, count: 1, damage: 0 } },
    ShapelessRecipe { ingredients: &[b::SUGAR_CANE], result: Stack { item: SUGAR, count: 1, damage: 0 } },
    ShapelessRecipe { ingredients: &[PAPER, PAPER, PAPER, LEATHER], result: Stack { item: BOOK, count: 1, damage: 0 } },
    ShapelessRecipe { ingredients: &[FLINT, IRON_INGOT], result: Stack { item: FLINT_STEEL, count: 1, damage: 0 } },
    ShapelessRecipe {
        ingredients: &[b::BROWN_MUSHROOM, b::RED_MUSHROOM],
        result: Stack {
            item: MUSHROOM_STEW,
            count: 1,
            damage: 0,
        },
    },
    ShapelessRecipe {
        ingredients: &[b::MELON],
        result: Stack {
            item: MELON_SLICE,
            count: 9,
            damage: 0,
        },
    },
    ShapelessRecipe {
        ingredients: &[b::IRON_BLOCK],
        result: Stack {
            item: IRON_INGOT,
            count: 9,
            damage: 0,
        },
    },
    ShapelessRecipe {
        ingredients: &[b::GOLD_BLOCK],
        result: Stack {
            item: GOLD_INGOT,
            count: 9,
            damage: 0,
        },
    },
    ShapelessRecipe {
        ingredients: &[b::DIAMOND_BLOCK],
        result: Stack {
            item: DIAMOND,
            count: 9,
            damage: 0,
        },
    },
];

/// Result of a crafting lookup. `consumed` is one stack per non-empty grid cell.
pub struct CraftResult {
    pub result: Stack,
}

/// Try the 3x3 grid (row-major, 0 = empty) against the recipe tables.
pub fn craft(grid: &[Stack; 9]) -> Option<Stack> {
    // Shapeless first: exact multiset match.
    let mut items: [u16; 9] = [0; 9];
    let mut n = 0;
    for s in grid {
        if !s.is_empty() {
            items[n] = s.item;
            n += 1;
        }
    }
    for r in SHAPELESS {
        if r.ingredients.len() != n {
            continue;
        }
        let mut used = [false; 9];
        let mut ok = true;
        for ing in r.ingredients {
            let mut found = false;
            for i in 0..n {
                if !used[i] && items[i] == *ing {
                    used[i] = true;
                    found = true;
                    break;
                }
            }
            if !found {
                ok = false;
                break;
            }
        }
        if ok {
            return Some(r.result);
        }
    }

    // Shaped: find the grid's bounding box, then compare at every offset.
    let mut min_r = 3;
    let mut max_r = 0;
    let mut min_c = 3;
    let mut max_c = 0;
    for r in 0..3 {
        for c in 0..3 {
            if !grid[r * 3 + c].is_empty() {
                min_r = min_r.min(r);
                max_r = max_r.max(r);
                min_c = min_c.min(c);
                max_c = max_c.max(c);
            }
        }
    }
    if min_r > max_r {
        return None;
    }
    let gh = max_r - min_r + 1;
    let gw = max_c - min_c + 1;
    for rec in SHAPED {
        if rec.w as usize != gw || rec.h as usize != gh {
            continue;
        }
        let mut ok = true;
        for r in 0..gh {
            for c in 0..gw {
                let want = rec.pattern[r][c];
                let have = grid[(min_r + r) * 3 + (min_c + c)].item;
                if !grid[(min_r + r) * 3 + (min_c + c)].is_empty() && have != want {
                    ok = false;
                    break;
                }
                if grid[(min_r + r) * 3 + (min_c + c)].is_empty() && want != 0 {
                    ok = false;
                    break;
                }
                if want != 0 && have != want {
                    ok = false;
                    break;
                }
            }
            if !ok {
                break;
            }
        }
        if ok {
            return Some(rec.result);
        }
    }
    None
}

/// Furnace smelting table: (input, output).
pub static SMELTING: &[(u16, u16)] = &[
    (b::IRON_ORE, IRON_INGOT),
    (b::GOLD_ORE, GOLD_INGOT),
    (b::SAND, b::GLASS),
    (b::COBBLESTONE, b::STONE),
    (b::CLAY, BRICK_ITEM),
    (CLAY_BALL, BRICK_ITEM),
    (b::LOG_OAK, CHARCOAL),
    (b::LOG_SPRUCE, CHARCOAL),
    (b::LOG_BIRCH, CHARCOAL),
    (PORKCHOP, COOKED_PORKCHOP),
    (RAW_BEEF, STEAK),
    (RAW_CHICKEN, COOKED_CHICKEN),
    (RAW_FISH, COOKED_FISH),
    (b::NETHERRACK, b::NETHERRACK),
];

/// Requirements of a shaped recipe as (item, count) pairs.
pub fn shaped_requirements(r: &ShapedRecipe) -> Vec<(u16, u8)> {
    let mut out: Vec<(u16, u8)> = Vec::new();
    for row in &r.pattern {
        for item in row {
            if *item == 0 {
                continue;
            }
            match out.iter_mut().find(|(i, _)| i == item) {
                Some((_, c)) => *c += 1,
                None => out.push((*item, 1)),
            }
        }
    }
    out
}

/// Can the player craft this shaped recipe with what they are carrying?
pub fn can_craft(inv: &Inventory, r: &ShapedRecipe) -> (bool, Vec<(u16, u8)>) {
    let req = shaped_requirements(r);
    let ok = req.iter().all(|(item, n)| inv.count_of(*item) >= *n as u32);
    (ok, req)
}

pub fn can_craft_shapeless(inv: &Inventory, r: &ShapelessRecipe) -> bool {
    let mut counts: Vec<(u16, u8)> = Vec::new();
    for item in r.ingredients {
        match counts.iter_mut().find(|(i, _)| i == item) {
            Some((_, c)) => *c += 1,
            None => counts.push((*item, 1)),
        }
    }
    counts
        .iter()
        .all(|(item, n)| inv.count_of(*item) >= *n as u32)
}

/// Consume ingredients and add the result. Returns false if the player cannot
/// afford the recipe (nothing is consumed in that case).
pub fn craft_recipe(inv: &mut Inventory, index: usize) -> bool {
    if index < SHAPED.len() {
        let r = &SHAPED[index];
        let (ok, req) = can_craft(inv, r);
        if !ok {
            return false;
        }
        // Make sure the result will fit before eating the ingredients.
        let mut probe = inv.clone();
        for (item, n) in &req {
            probe.remove(*item, *n);
        }
        if probe.add(r.result) != 0 {
            return false;
        }
        for (item, n) in req {
            inv.remove(item, n);
        }
        inv.add(r.result);
        true
    } else {
        let si = index - SHAPED.len();
        let r = &SHAPELESS[si];
        if !can_craft_shapeless(inv, r) {
            return false;
        }
        let mut probe = inv.clone();
        for item in r.ingredients {
            probe.remove(*item, 1);
        }
        if probe.add(r.result) != 0 {
            return false;
        }
        for item in r.ingredients {
            inv.remove(*item, 1);
        }
        inv.add(r.result);
        true
    }
}

pub fn smelt(input: u16) -> Option<u16> {
    SMELTING
        .iter()
        .find(|(i, _)| *i == input)
        .map(|(_, o)| *o)
}

/// How long `block` takes to break with `held`, in seconds. Returns `None` when
/// the block cannot be broken at all.
pub fn break_time(block: u16, held: u16, on_ground: bool) -> Option<f32> {
    let d = blocks::def(block);
    if d.hardness < 0.0 {
        return None;
    }
    if d.hardness == 0.0 {
        return Some(0.05);
    }
    let mut speed = 1.0f32;
    if let Some(item) = item_def(held) {
        if let ItemKind::Tool {
            tool,
            tier,
            attack: _,
            ..
        } = item.kind
        {
            if tool == d.tool && tool != Tool::None {
                speed = 2.0 + tier as f32 * 2.0;
            }
        }
    }
    let mut t = d.hardness * 1.5 / speed;
    if !on_ground {
        t *= 5.0;
    }
    // Beta 1.8 rule: you cannot harvest stone-tier blocks by hand quickly, but
    // they still break, only slowly.
    if d.tool == Tool::Pickaxe && speed == 1.0 {
        t *= 3.0;
    }
    Some(t.max(0.05))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid(items: &[(usize, u16)]) -> [Stack; 9] {
        let mut g = [Stack::EMPTY; 9];
        for (i, it) in items {
            g[*i] = Stack::new(*it, 1);
        }
        g
    }

    #[test]
    fn item_table_is_indexed_correctly() {
        assert_eq!(ITEMS.len(), (LAST_ITEM - FIRST_ITEM + 1) as usize);
        assert_eq!(name_of(STICK), "stick");
        assert_eq!(name_of(DIAMOND), "diamond");
        assert_eq!(name_of(b::STONE), "stone");
        assert_eq!(ITEMS[0].name, "stick");
        assert_eq!(ITEMS[ITEMS.len() - 1].name, "record");
        assert_eq!(name_of(WATER_BUCKET), "water_bucket");
        assert_eq!(name_of(LAVA_BUCKET), "lava_bucket");
        assert_eq!(name_of(MINECART), "minecart");
        assert_eq!(name_of(BOAT), "boat");
    }

    #[test]
    fn crafting_pickaxe_anywhere_in_grid() {
        // pickaxe pattern placed in the bottom-right 3x3 area of the grid
        let g = grid(&[
            (0, b::PLANKS_OAK),
            (1, b::PLANKS_OAK),
            (2, b::PLANKS_OAK),
            (4, STICK),
            (7, STICK),
        ]);
        let r = craft(&g).expect("pickaxe");
        assert_eq!(r.item, PICK_WOOD);
    }

    #[test]
    fn crafting_planks_and_sticks() {
        let g = grid(&[(4, b::LOG_OAK)]);
        assert_eq!(craft(&g).unwrap().item, b::PLANKS_OAK);
        let g = grid(&[(0, b::PLANKS_OAK), (3, b::PLANKS_OAK)]);
        assert_eq!(craft(&g).unwrap().item, STICK);
    }

    #[test]
    fn crafting_shapeless_stew() {
        let g = grid(&[(0, b::RED_MUSHROOM), (1, b::BROWN_MUSHROOM)]);
        assert_eq!(craft(&g).unwrap().item, MUSHROOM_STEW);
    }

    #[test]
    fn no_recipe_returns_none() {
        let g = grid(&[(0, b::DIRT), (8, b::DIRT)]);
        assert!(craft(&g).is_none());
    }

    #[test]
    fn inventory_merges_and_overflows() {
        let mut inv = Inventory::default();
        assert_eq!(inv.add(Stack::new(b::STONE, 64)), 0);
        assert_eq!(inv.add(Stack::new(b::STONE, 10)), 0);
        assert_eq!(inv.count_of(b::STONE), 74);
        // Fill every remaining slot, then check the overflow is reported rather
        // than silently dropped.
        let mut overflow = 0;
        for _ in 0..40 {
            overflow += inv.add(Stack::new(b::DIRT, 64)) as u32;
        }
        assert!(overflow > 0, "a full inventory must report leftovers");
        assert_eq!(inv.add(Stack::new(DIAMOND, 1)), 1);
        assert_eq!(inv.count_of(DIAMOND), 0);
        // Freeing a slot makes room again.
        inv.slots[0] = Stack::EMPTY;
        assert_eq!(inv.add(Stack::new(DIAMOND, 1)), 0);
        assert_eq!(inv.count_of(DIAMOND), 1);
    }

    #[test]
    fn tool_durability_breaks() {
        let mut inv = Inventory::default();
        inv.slots[0] = Stack::new(PICK_WOOD, 1);
        let mut broke = false;
        for _ in 0..100 {
            broke |= inv.damage_held(1);
        }
        assert!(broke);
        assert!(inv.slots[0].is_empty());
    }

    #[test]
    fn break_times_are_ordered() {
        let bare_stone = break_time(b::STONE, 0, true).unwrap();
        let pick_stone = break_time(b::STONE, PICK_STONE, true).unwrap();
        assert!(pick_stone < bare_stone);
        assert!(break_time(b::BEDROCK, 0, true).is_none());
        assert!(break_time(b::TALL_GRASS, 0, true).unwrap() < 0.2);
    }

    #[test]
    fn smelting_table() {
        assert_eq!(smelt(b::IRON_ORE), Some(IRON_INGOT));
        assert_eq!(smelt(b::SAND), Some(b::GLASS));
        assert_eq!(smelt(b::DIRT), None);
        assert_eq!(smelt(b::SAND), Some(b::GLASS));
    }
}
