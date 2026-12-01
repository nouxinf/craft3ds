//! Flowing liquids.
//!
//! A liquid cell carries its flow level in its state byte: level 0 is a source,
//! 1..=7 are water flowing away from one, 1..=3 are lava. The simulation is a
//! cellular update over cells the game has scheduled, so a lake that nobody
//! touches costs nothing and a broken dam drains over the next few ticks.
//!
//! Beta 1.8 rules that matter to a builder are all here: water reaches seven
//! blocks and lava three, falling liquid fills the column below, two sources
//! with a gap between them keep that gap filled, and lava next to water turns
//! to obsidian (source) or cobblestone (flowing).

use crate::blocks::{self, b, liquid_falling, liquid_level, liquid_state};
use crate::world::World;

pub const WATER_SPREAD: u8 = 7;
pub const LAVA_SPREAD: u8 = 3;

/// A cell whose block or state changed during one fluid update.
#[derive(Clone, Copy, Debug)]
pub struct FluidChange {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    /// The id changed (air <-> liquid, or lava -> stone), so light has to be
    /// recalculated. A level-only change just needs a new mesh.
    pub relight: bool,
}

pub fn max_spread(id: u16) -> u8 {
    if id == b::LAVA {
        LAVA_SPREAD
    } else {
        WATER_SPREAD
    }
}

#[inline]
pub fn is_source(id: u16, state: u8) -> bool {
    blocks::is_liquid(id) && liquid_level(state) == 0 && !liquid_falling(state)
}

fn push(out: &mut Vec<FluidChange>, x: i32, y: i32, z: i32, relight: bool) {
    out.push(FluidChange {
        x,
        y,
        z,
        relight,
    });
}

fn set_block(
    world: &mut World,
    x: i32,
    y: i32,
    z: i32,
    id: u16,
    state: u8,
    out: &mut Vec<FluidChange>,
) -> bool {
    let old = world.get_block(x, y, z);
    if world.set_block_state(x, y, z, id, state) {
        push(out, x, y, z, old != id);
        true
    } else {
        false
    }
}

/// Can liquid `id` move into this cell?
fn can_flow_into(world: &World, id: u16, x: i32, y: i32, z: i32) -> bool {
    let cur = world.get_block(x, y, z);
    if cur == id {
        return false;
    }
    // Another liquid is not displaced by flow: the reaction pass handles it.
    if blocks::is_liquid(cur) {
        return false;
    }
    blocks::is_replaceable(cur)
}

/// Water flowing beside lava turns the lava solid.
fn water_meets_lava(world: &mut World, x: i32, y: i32, z: i32, out: &mut Vec<FluidChange>) {
    for n in neighbours(x, y, z) {
        if world.get_block(n.0, n.1, n.2) != b::LAVA {
            continue;
        }
        let state = world.get_state(n.0, n.1, n.2);
        let id = if is_source(b::LAVA, state) {
            b::OBSIDIAN
        } else {
            b::COBBLESTONE
        };
        set_block(world, n.0, n.1, n.2, id, 0, out);
    }
}

/// A lava cell that touches water solidifies where it stands.
fn lava_meets_water(world: &mut World, x: i32, y: i32, z: i32, out: &mut Vec<FluidChange>) -> bool {
    let source = is_source(b::LAVA, world.get_state(x, y, z));
    for n in neighbours(x, y, z) {
        if world.get_block(n.0, n.1, n.2) == b::WATER {
            let id = if source {
                b::OBSIDIAN
            } else {
                b::COBBLESTONE
            };
            set_block(world, x, y, z, id, 0, out);
            return true;
        }
    }
    false
}

fn neighbours(x: i32, y: i32, z: i32) -> [(i32, i32, i32); 6] {
    [
        (x + 1, y, z),
        (x - 1, y, z),
        (x, y + 1, z),
        (x, y - 1, z),
        (x, y, z + 1),
        (x, y, z - 1),
    ]
}

/// Spread from this cell at `level` into the four horizontal neighbours.
fn spread(
    world: &mut World,
    x: i32,
    y: i32,
    z: i32,
    id: u16,
    level: u8,
    out: &mut Vec<FluidChange>,
) -> bool {
    let mut changed = false;
    for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
        let (tx, ty, tz) = (x + dx, y, z + dz);
        let cur = world.get_block(tx, ty, tz);
        if cur == id {
            // Never weaken a neighbour that already carries a stronger flow.
            let cs = world.get_state(tx, ty, tz);
            if !liquid_falling(cs) && liquid_level(cs) > level {
                changed |= set_block(world, tx, ty, tz, id, liquid_state(level, false), out);
            }
            continue;
        }
        if !can_flow_into(world, id, tx, ty, tz) {
            continue;
        }
        changed |= set_block(world, tx, ty, tz, id, liquid_state(level, false), out);
    }
    changed
}

/// Fall straight down, as a full-height falling cell.
fn fall(
    world: &mut World,
    x: i32,
    y: i32,
    z: i32,
    id: u16,
    out: &mut Vec<FluidChange>,
) -> bool {
    if !can_flow_into(world, id, x, y - 1, z) {
        return false;
    }
    set_block(world, x, y - 1, z, id, liquid_state(0, true), out)
}

/// Advance one liquid cell. Returns true when anything changed.
///
/// `out` receives every changed cell so the caller can repaint exactly those
/// sections; it is not cleared here.
pub fn update(world: &mut World, x: i32, y: i32, z: i32, out: &mut Vec<FluidChange>) -> bool {
    let id = world.get_block(x, y, z);
    if !blocks::is_liquid(id) {
        return false;
    }
    // Lava in contact with water becomes solid rock and stops being a liquid.
    if id == b::LAVA && lava_meets_water(world, x, y, z, out) {
        return true;
    }
    if id == b::WATER {
        water_meets_lava(world, x, y, z, out);
    }

    let state = world.get_state(x, y, z);
    let level = liquid_level(state);
    let falling = liquid_falling(state);
    let source = level == 0 && !falling;
    let max = max_spread(id);

    if source {
        let mut changed = fall(world, x, y, z, id, out);
        changed |= spread(world, x, y, z, id, 1, out);
        return changed;
    }

    let above = world.get_block(x, y + 1, z);
    if above == id {
        // Fed from the column above: this cell is part of a waterfall. It stays
        // at level 0 with the falling flag so it never widens on the way down,
        // and it spreads at level 1 when it reaches a floor.
        let mut changed = false;
        if !falling || level != 0 {
            changed |= set_block(world, x, y, z, id, liquid_state(0, true), out);
        }
        changed |= fall(world, x, y, z, id, out);
        changed |= spread(world, x, y, z, id, 1, out);
        return changed;
    }

    // A flowing cell is only sustained by an exact upstream step: a level-1
    // cell needs a source (or the foot of a falling column), a level-2 cell
    // needs level 1, and so on. Accepting "any lower neighbour" let an
    // orphaned stream support itself in a ring and never drain.
    let mut fed = false;
    let mut sources = 0u8;
    for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
        let (nx, nz) = (x + dx, z + dz);
        if world.get_block(nx, y, nz) != id {
            continue;
        }
        let ns = world.get_state(nx, y, nz);
        let nl = liquid_level(ns);
        let nf = liquid_falling(ns);
        if nl == 0 && !nf {
            sources += 1;
        }
        let upstream = if level == 1 {
            // Both a source and a falling column spread at level 1.
            nl == 0
        } else {
            !nf && nl + 1 == level
        };
        if upstream {
            fed = true;
        }
    }

    if id == b::WATER && sources >= 2 {
        // The gap between two sources becomes a source of its own.
        let mut changed = set_block(world, x, y, z, id, liquid_state(0, false), out);
        changed |= fall(world, x, y, z, id, out);
        changed |= spread(world, x, y, z, id, 1, out);
        return changed;
    }

    if !fed {
        // Nothing feeds this cell any more: it drains away. Its neighbours are
        // scheduled by the caller, so the whole stream dries up.
        return set_block(world, x, y, z, b::AIR, 0, out);
    }

    let mut changed = false;
    if falling {
        // A horizontally fed cell is no longer part of a waterfall.
        changed |= set_block(world, x, y, z, id, liquid_state(level, false), out);
    }
    // Even a flowing cell drops if the floor disappears under it.
    changed |= fall(world, x, y, z, id, out);
    if level < max {
        changed |= spread(world, x, y, z, id, level + 1, out);
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::{Chunk, World};

    fn flat_world() -> World {
        let mut w = World::new(1);
        let mut c = Chunk::new(0, 0);
        for z in 0..16 {
            for x in 0..16 {
                for y in 0..10 {
                    c.set(x, y, z, b::STONE);
                }
            }
        }
        c.recalc_height();
        w.insert_chunk(c);
        // Keep the neighbouring chunks loaded so flow at a chunk border is
        // simulated exactly like flow in the middle.
        for (cx, cz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            w.insert_chunk(Chunk::new(cx, cz));
        }
        w
    }

    fn settle(w: &mut World) {
        let mut out = Vec::new();
        for _ in 0..80 {
            let mut changed = false;
            for y in 0..24 {
                for z in 0..16 {
                    for x in 0..16 {
                        if blocks::is_liquid(w.get_block(x, y, z)) {
                            changed |= update(w, x, y, z, &mut out);
                        }
                        out.clear();
                        // Settling a source into itself forever is the classic
                        // cellular-automaton bug; running the scan again with no
                        // change must stop.
                    }
                }
            }
            if !changed {
                return;
            }
        }
        panic!("liquids did not settle");
    }

    fn state_at(w: &World, x: i32, y: i32, z: i32) -> u8 {
        w.get_state(x, y, z)
    }

    #[test]
    fn water_reaches_seven_blocks_and_stops() {
        let mut w = flat_world();
        w.set_block(8, 10, 8, b::WATER);
        settle(&mut w);
        for i in 1..=7 {
            assert_eq!(w.get_block(8 + i, 10, 8), b::WATER, "level {i} missing");
            assert_eq!(liquid_level(state_at(&w, 8 + i, 10, 8)), i as u8);
        }
        assert_eq!(w.get_block(8 + 8, 10, 8), b::AIR, "flowed further than seven");
    }

    #[test]
    fn water_falls_down_before_it_spreads_wide() {
        let mut w = flat_world();
        // A shaft three blocks deep with a source above it.
        for y in 7..10 {
            w.set_block(8, y, 8, b::AIR);
        }
        // Open a landing space at the bottom so the column has somewhere to
        // spread into.
        w.set_block(7, 7, 8, b::AIR);
        w.set_block(9, 7, 8, b::AIR);
        w.set_block(8, 10, 8, b::WATER);
        settle(&mut w);
        for y in 7..10 {
            assert_eq!(w.get_block(8, y, 8), b::WATER, "column at y={y}");
            assert!(liquid_falling(state_at(&w, 8, y, 8)), "y={y} is not falling");
        }
        // At the bottom it spreads out at level 1, not level 0.
        assert_eq!(liquid_level(state_at(&w, 9, 7, 8)), 1);
    }

    #[test]
    fn breaking_the_source_drains_the_stream() {
        let mut w = flat_world();
        w.set_block(8, 10, 8, b::WATER);
        settle(&mut w);
        assert_eq!(w.get_block(15, 10, 8), b::WATER);
        w.set_block(8, 10, 8, b::AIR);
        settle(&mut w);
        for i in 0..8 {
            assert_eq!(
                w.get_block(8 + i, 10, 8),
                b::AIR,
                "water at {i} did not drain"
            );
        }
    }

    #[test]
    fn two_sources_keep_the_gap_filled() {
        let mut w = flat_world();
        w.set_block(8, 10, 8, b::WATER);
        w.set_block(10, 10, 8, b::WATER);
        settle(&mut w);
        assert_eq!(w.get_block(9, 10, 8), b::WATER);
        assert!(
            is_source(b::WATER, state_at(&w, 9, 10, 8)),
            "the gap stayed a flowing block instead of becoming a source"
        );
    }

    #[test]
    fn lava_spreads_three_blocks() {
        let mut w = flat_world();
        w.set_block(8, 10, 8, b::LAVA);
        settle(&mut w);
        for i in 1..=3 {
            assert_eq!(w.get_block(8 + i, 10, 8), b::LAVA, "lava level {i} missing");
        }
        assert_eq!(w.get_block(12, 10, 8), b::AIR, "lava reached too far");
    }

    #[test]
    fn water_turns_a_lava_source_to_obsidian() {
        let mut w = flat_world();
        w.set_block(8, 10, 8, b::LAVA);
        // The water has to touch the source: a water two cells away cannot
        // displace the lava that spread into the gap.
        w.set_block(9, 10, 8, b::WATER);
        settle(&mut w);
        assert_eq!(w.get_block(8, 10, 8), b::OBSIDIAN);
        assert_eq!(w.get_block(9, 10, 8), b::WATER);
    }

    #[test]
    fn flowing_lava_turns_to_cobblestone() {
        let mut w = flat_world();
        w.set_block_state(8, 10, 8, b::LAVA, liquid_state(2, false));
        w.set_block(9, 10, 8, b::WATER);
        settle(&mut w);
        assert_eq!(
            w.get_block(8, 10, 8),
            b::COBBLESTONE,
            "flowing lava should cool to cobblestone"
        );
    }

    #[test]
    fn state_helpers_round_trip() {
        for level in 0..=7u8 {
            for falling in [false, true] {
                let s = liquid_state(level, falling);
                assert_eq!(liquid_level(s), level);
                assert_eq!(liquid_falling(s), falling);
            }
        }
        assert_eq!(blocks::liquid_height(0), 14);
        assert_eq!(blocks::liquid_height(liquid_state(7, false)), 2);
        assert_eq!(blocks::liquid_height(liquid_state(0, true)), 16);
    }
}
