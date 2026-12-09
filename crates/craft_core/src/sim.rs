//! Physics, the player, and mobs.
//!
//! Collision is axis-separated AABB sweeping against the block shapes in the
//! world. Movement is sub-stepped so a fast fall cannot tunnel through a floor
//! at 20 ticks per second.

use crate::blocks::{self, b, Shape, UBox};
use crate::math::{floor_i, v3, Aabb, Vec3};
use crate::rng::Rng;
use crate::world::{World, CHUNK_H};

pub const GRAVITY: f32 = 32.0;
pub const TERMINAL_VELOCITY: f32 = 60.0;
pub const PLAYER_WIDTH: f32 = 0.6;
pub const PLAYER_HEIGHT: f32 = 1.8;
pub const PLAYER_EYE: f32 = 1.62;

#[derive(Clone, Copy, Debug)]
pub struct Body {
    /// Position of the feet.
    pub pos: Vec3,
    pub vel: Vec3,
    pub on_ground: bool,
    pub in_water: bool,
    pub width: f32,
    pub height: f32,
}

impl Body {
    pub fn new(pos: Vec3, width: f32, height: f32) -> Body {
        Body {
            pos,
            vel: Vec3::ZERO,
            on_ground: false,
            in_water: false,
            width,
            height,
        }
    }

    pub fn aabb(&self) -> Aabb {
        Aabb::entity(self.pos, self.width, self.height)
    }

    pub fn eye(&self) -> Vec3 {
        v3(self.pos.x, self.pos.y + self.height * 0.9, self.pos.z)
    }
}

/// Does this AABB overlap any collidable block?
pub fn collides(world: &World, aabb: Aabb) -> bool {
    let x0 = floor_i(aabb.min.x);
    let x1 = floor_i(aabb.max.x - 1e-4);
    let y0 = floor_i(aabb.min.y);
    let y1 = floor_i(aabb.max.y - 1e-4);
    let z0 = floor_i(aabb.min.z);
    let z1 = floor_i(aabb.max.z - 1e-4);
    for y in y0..=y1 {
        for z in z0..=z1 {
            for x in x0..=x1 {
                let id = world.get_block(x, y, z);
                if id == b::AIR {
                    continue;
                }
                let def = blocks::def(id);
                if !def.solid {
                    continue;
                }
                for ub in shape_boxes(def.shape, world.get_state(x, y, z)) {
                    if block_box_intersects(x, y, z, *ub, aabb) {
                        return true;
                    }
                }
            }
        }
    }
    false
}

fn shape_boxes(shape: Shape, state: u8) -> &'static [UBox] {
    if shape == Shape::Cube {
        &[UBox {
            min: [0, 0, 0],
            max: [16, 16, 16],
        }]
    } else {
        shape.boxes_state(state)
    }
}

fn block_box_intersects(bx: i32, by: i32, bz: i32, ub: UBox, aabb: Aabb) -> bool {
    let s = 1.0 / 16.0;
    let min = v3(
        bx as f32 + ub.min[0] as f32 * s,
        by as f32 + ub.min[1] as f32 * s,
        bz as f32 + ub.min[2] as f32 * s,
    );
    let max = v3(
        bx as f32 + ub.max[0] as f32 * s,
        by as f32 + ub.max[1] as f32 * s,
        bz as f32 + ub.max[2] as f32 * s,
    );
    Aabb::new(min, max).intersects(aabb)
}

/// Move a body with collision response. `dt` is in seconds.
pub fn move_body(world: &World, body: &mut Body, dt: f32) {
    let grounded = body.on_ground;
    move_body_grounded(world, body, dt, grounded);
}

/// Move a body whose caller has already cleared `on_ground` for this tick.
/// `grounded` is the state from before gravity, so a walking body still steps
/// over a low edge while an airborne one does not.
pub fn move_body_grounded(world: &World, body: &mut Body, dt: f32, grounded: bool) {
    // Sub-step to avoid tunnelling.
    let speed = body.vel.len();
    let steps = ((speed * dt) / 0.25).ceil().max(1.0).min(8.0) as usize;
    let step_dt = dt / steps as f32;
    for _ in 0..steps {
        move_axis(world, body, body.vel.x * step_dt, 0, grounded);
        move_axis(world, body, body.vel.z * step_dt, 2, grounded);
        move_axis(world, body, body.vel.y * step_dt, 1, false);
    }
}

/// How far a body can rise to walk over a slab or the low half of a stair.
const STEP_HEIGHT: f32 = 0.55;

fn move_axis(world: &World, body: &mut Body, amount: f32, axis: usize, can_step: bool) {
    if amount == 0.0 {
        return;
    }
    let start = body.pos;
    let offset = |base: Vec3, d: f32| -> Vec3 {
        match axis {
            0 => v3(base.x + d, base.y, base.z),
            1 => v3(base.x, base.y + d, base.z),
            _ => v3(base.x, base.y, base.z + d),
        }
    };

    // Fast path: the whole step fits.
    let full = offset(start, amount);
    if !collides(world, Aabb::entity(full, body.width, body.height)) {
        body.pos = full;
        return;
    }

    // Otherwise bisect for the furthest free position along this axis. This is
    // exact enough (1e-3 of a block) and cannot leave the body embedded.
    let mut lo = 0.0f32;
    let mut hi = amount;
    for _ in 0..12 {
        let mid = (lo + hi) * 0.5;
        let p = offset(start, mid);
        if collides(world, Aabb::entity(p, body.width, body.height)) {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    body.pos = offset(start, lo);

    // A grounded body steps over a low edge instead of stopping dead against
    // it. The first try is at the raised height; it only wins if it gets the
    // body further than the floor-level slide did, so a full block is still a
    // wall (its top is above the raised feet).
    if axis != 1 && amount != 0.0 && can_step && lo.abs() < amount.abs() * 0.999 {
        let raised = v3(start.x, start.y + STEP_HEIGHT, start.z);
        if !collides(world, Aabb::entity(raised, body.width, body.height)) {
            let mut step_lo = 0.0f32;
            let mut step_hi = amount;
            for _ in 0..12 {
                let mid = (step_lo + step_hi) * 0.5;
                let p = offset(raised, mid);
                if collides(world, Aabb::entity(p, body.width, body.height)) {
                    step_hi = mid;
                } else {
                    step_lo = mid;
                }
            }
            if step_lo.abs() > lo.abs() + 0.01 {
                body.pos = offset(raised, step_lo);
                // Let the vertical pass settle the feet onto the step.
                body.on_ground = false;
                return;
            }
        }
    }

    match axis {
        1 => {
            if amount < 0.0 {
                body.on_ground = true;
            }
            body.vel.y = 0.0;
        }
        0 => body.vel.x = 0.0,
        _ => body.vel.z = 0.0,
    }
}

/// Is this point inside a liquid? The renderer uses it on the camera to decide
/// whether the liquid pass can be drawn at all: solid water with no back-face
/// culling would otherwise paint the block around the camera over everything.
pub fn liquid_at_point(world: &World, x: f32, y: f32, z: f32) -> Option<u16> {
    let id = world.get_block(
        floor_i(x),
        floor_i(y),
        floor_i(z),
    );
    if blocks::is_liquid(id) {
        Some(id)
    } else {
        None
    }
}

/// Is the body standing in a liquid (water or lava)?
pub fn liquid_at(world: &World, body: &Body) -> Option<u16> {
    let a = body.aabb();
    let x = floor_i((a.min.x + a.max.x) * 0.5);
    let z = floor_i((a.min.z + a.max.z) * 0.5);
    let y = floor_i(a.min.y + 0.1);
    let id = world.get_block(x, y, z);
    if blocks::is_liquid(id) {
        Some(id)
    } else {
        None
    }
}

// ---------------------------------------------------------------------------
// Player
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GameMode {
    Survival,
    Creative,
}

pub struct Player {
    pub body: Body,
    /// Yaw in radians, 0 = +X, increasing towards +Z.
    pub yaw: f32,
    pub pitch: f32,
    pub health: f32,
    pub max_health: f32,
    pub hunger: f32,
    pub saturation: f32,
    pub exhaustion: f32,
    pub xp: u32,
    /// Equipped armor item ids: helmet, chest, legs, boots.
    pub armor: [u16; 4],
    pub mode: GameMode,
    pub flying: bool,
    pub sprinting: bool,
    pub sneaking: bool,
    /// Holding use with a sword up. Halves incoming damage and slows walking.
    pub blocking: bool,
    pub on_ground: bool,
    /// Ticks remaining of the "just took damage" flash, for the HUD.
    pub hurt_time: f32,
    pub dead: bool,
    pub fall_distance: f32,
    pub breath: f32,
    /// Ticks since the player last ate, used for the regeneration timer.
    pub regen_timer: f32,
    pub eat_timer: f32,
    pub bob_phase: f32,
}

impl Player {
    pub fn new(pos: Vec3) -> Player {
        Player {
            body: Body::new(pos, PLAYER_WIDTH, PLAYER_HEIGHT),
            yaw: 0.0,
            pitch: 0.0,
            health: 20.0,
            max_health: 20.0,
            hunger: 20.0,
            saturation: 5.0,
            exhaustion: 0.0,
            xp: 0,
            armor: [0; 4],
            // Survival is not worth playing yet: there is no way to earn gear
            // and a death just ends the session, so a new player starts in
            // creative where nothing can kill them.
            mode: GameMode::Creative,
            flying: false,
            sprinting: false,
            sneaking: false,
            blocking: false,
            on_ground: false,
            hurt_time: 0.0,
            dead: false,
            fall_distance: 0.0,
            breath: 10.0,
            regen_timer: 0.0,
            eat_timer: 0.0,
            bob_phase: 0.0,
        }
    }

    pub fn eye(&self) -> Vec3 {
        v3(
            self.body.pos.x,
            self.body.pos.y + PLAYER_EYE,
            self.body.pos.z,
        )
    }

    pub fn look_dir(&self) -> Vec3 {
        let cp = crate::math::cos(self.pitch);
        v3(
            crate::math::cos(self.yaw) * cp,
            crate::math::sin(self.pitch),
            crate::math::sin(self.yaw) * cp,
        )
        .normalized()
    }

    /// Apply damage and report whether it landed. Creative players and a player
    /// still flashing from the previous hit ignore it; the caller uses the
    /// answer to decide knockback, so mobs cannot shove a player they cannot
    /// hurt (which looked like the world moving on its own).
    pub fn damage(&mut self, amount: f32) -> bool {
        if self.mode == GameMode::Creative || self.dead || self.hurt_time > 0.0 {
            return false;
        }
        let points = self.armor_points();
        // Beta 1.8 armor absorbs 4% per defense point, capped at 80%.
        let absorbed = (points as f32 * 0.04).min(0.8);
        // A raised sword takes half the hit, like Beta 1.8 block.
        let amount = if self.blocking { amount * 0.5 } else { amount };
        let amount = amount * (1.0 - absorbed);
        self.health = (self.health - amount).max(0.0);
        self.hurt_time = 0.35;
        if self.health <= 0.0 {
            self.dead = true;
        }
        true
    }

    pub fn armor_points(&self) -> u8 {
        self.armor
            .iter()
            .filter_map(|id| crate::items::item_def(*id))
            .map(|d| match d.kind {
                crate::items::ItemKind::Armor { points, .. } => points,
                _ => 0,
            })
            .sum()
    }

    pub fn heal(&mut self, amount: f32) {
        self.health = (self.health + amount).min(self.max_health);
    }

    /// Advance movement for one 1/20 s tick.
    #[allow(clippy::too_many_arguments)]
    pub fn tick_move(
        &mut self,
        world: &World,
        forward: f32,
        strafe: f32,
        jump: bool,
        sneak: bool,
    ) {
        let dt = 1.0 / 20.0;
        // Creative has no hunger, drowning or regeneration loop to feed.
        if self.mode == GameMode::Creative {
            self.hunger = 20.0;
            self.saturation = 5.0;
            self.exhaustion = 0.0;
            self.breath = 10.0;
        }
        self.body.in_water = liquid_at(world, &self.body).is_some();
        let in_water = self.body.in_water;
        let speed = if self.flying {
            10.9
        } else if in_water {
            2.2
        } else if self.sneaking || self.blocking {
            1.3
        } else if self.sprinting {
            5.6
        } else {
            4.317
        };
        let yaw = self.yaw;
        let (s, c) = (crate::math::sin(yaw), crate::math::cos(yaw));
        // Forward is (cos, sin) in XZ; strafe is perpendicular.
        let mut wish_x = c * forward - s * strafe;
        let mut wish_z = s * forward + c * strafe;
        let wl = (wish_x * wish_x + wish_z * wish_z).sqrt();
        if wl > 1e-4 {
            wish_x /= wl;
            wish_z /= wl;
        } else {
            wish_x = 0.0;
            wish_z = 0.0;
        }
        let wish_speed = speed * wl.min(1.0);

        if self.flying {
            self.body.vel.x = wish_x * wish_speed;
            self.body.vel.z = wish_z * wish_speed;
            self.body.vel.y = if jump { 6.0 } else { 0.0 };
            if sneak {
                self.body.vel.y = -6.0;
            }
        } else {
            // Ground friction / acceleration.
            let accel = if self.body.on_ground { 0.6 } else { 0.12 };
            self.body.vel.x += (wish_x * wish_speed - self.body.vel.x) * accel;
            self.body.vel.z += (wish_z * wish_speed - self.body.vel.z) * accel;
            if in_water {
                self.body.vel.y -= GRAVITY * 0.25 * dt;
                self.body.vel.y *= 0.85;
                if jump {
                    self.body.vel.y = 3.0;
                }
            } else {
                self.body.vel.y -= GRAVITY * dt;
                if self.body.vel.y < -TERMINAL_VELOCITY {
                    self.body.vel.y = -TERMINAL_VELOCITY;
                }
                if jump && self.body.on_ground {
                    self.body.vel.y = 8.4;
                    self.exhaustion += 0.2;
                }
            }
        }

        let before_y = self.body.pos.y;
        let was_grounded = self.body.on_ground;
        self.body.on_ground = false;
        move_body_grounded(world, &mut self.body, dt, was_grounded);
        self.on_ground = self.body.on_ground;

        // Fall damage.
        if self.body.on_ground {
            if self.fall_distance > 3.0 {
                let dmg = (self.fall_distance - 3.0).floor();
                if dmg > 0.0 {
                    self.damage(dmg);
                }
            }
            self.fall_distance = 0.0;
        } else if self.body.pos.y < before_y && !in_water && !self.flying {
            self.fall_distance += before_y - self.body.pos.y;
        }

        // Sprinting costs hunger.
        if self.sprinting && (wl > 0.1) {
            self.exhaustion += 0.1;
        }
        if self.body.in_water && self.breath > 0.0 {
            self.breath = (self.breath - dt).max(0.0);
            if self.breath <= 0.0 && (self.hunger > 0.0) {
                self.damage(1.0);
            }
        } else if !self.body.in_water {
            self.breath = (self.breath + dt * 4.0).min(10.0);
        }

        let hspeed = (self.body.vel.x * self.body.vel.x + self.body.vel.z * self.body.vel.z).sqrt();
        self.bob_phase += hspeed * dt * 1.6;
        self.hurt_time = (self.hurt_time - dt).max(0.0);

        // Hunger mechanics (Beta 1.8): regenerate above 90%, starve at zero.
        self.exhaustion = self.exhaustion.min(20.0);
        if self.exhaustion >= 4.0 && self.saturation > 0.0 {
            self.exhaustion -= 4.0;
            self.saturation = (self.saturation - 1.0).max(0.0);
        } else if self.exhaustion >= 4.0 && self.hunger > 0.0 {
            self.exhaustion -= 4.0;
            self.hunger = (self.hunger - 1.0).max(0.0);
        }
        if self.hunger >= 18.0 && self.health < self.max_health {
            self.regen_timer += dt;
            if self.regen_timer > 2.5 {
                self.regen_timer = 0.0;
                self.heal(1.0);
                self.exhaustion += 1.0;
            }
        } else if self.hunger <= 0.0 {
            self.regen_timer += dt;
            if self.regen_timer > 4.0 {
                self.regen_timer = 0.0;
                self.damage(1.0);
            }
        } else {
            self.regen_timer = 0.0;
        }

        // Never leave the world vertically.
        if self.body.pos.y < -8.0 {
            self.damage(4.0);
            self.body.pos.y = 70.0;
        }
        if self.body.pos.y > CHUNK_H as f32 + 20.0 {
            self.body.pos.y = CHUNK_H as f32;
        }
    }
}

/// Raycast through the voxel grid; returns the first solid block hit.
#[derive(Clone, Copy, Debug)]
pub struct RayHit {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    /// Face normal of the hit block.
    pub nx: i32,
    pub ny: i32,
    pub nz: i32,
}

pub fn raycast(world: &World, origin: Vec3, dir: Vec3, max_dist: f32) -> Option<RayHit> {
    // Amanatides & Woo voxel traversal.
    let mut x = floor_i(origin.x);
    let mut y = floor_i(origin.y);
    let mut z = floor_i(origin.z);
    let step_x = if dir.x > 0.0 { 1 } else { -1 };
    let step_y = if dir.y > 0.0 { 1 } else { -1 };
    let step_z = if dir.z > 0.0 { 1 } else { -1 };
    let t_delta_x = (1.0 / dir.x.abs()).min(1e9);
    let t_delta_y = (1.0 / dir.y.abs()).min(1e9);
    let t_delta_z = (1.0 / dir.z.abs()).min(1e9);
    let mut t_max_x = if dir.x > 0.0 {
        (x as f32 + 1.0 - origin.x) * t_delta_x
    } else {
        (origin.x - x as f32) * t_delta_x
    };
    let mut t_max_y = if dir.y > 0.0 {
        (y as f32 + 1.0 - origin.y) * t_delta_y
    } else {
        (origin.y - y as f32) * t_delta_y
    };
    let mut t_max_z = if dir.z > 0.0 {
        (z as f32 + 1.0 - origin.z) * t_delta_z
    } else {
        (origin.z - z as f32) * t_delta_z
    };
    let mut face = (0i32, 0i32, 0i32);
    let mut t = 0.0f32;
    while t <= max_dist {
        let id = world.get_block(x, y, z);
        // Thin and non-solid blocks still have a hit cell: torches, levers,
        // wires, rails, ladders and plants all have to be selectable, or the
        // crosshair passes through them and they cannot be used or broken.
        // Liquids stay transparent to the ray.
        if id != b::AIR && !blocks::is_liquid(id) {
            return Some(RayHit {
                x,
                y,
                z,
                nx: face.0,
                ny: face.1,
                nz: face.2,
            });
        }
        if t_max_x < t_max_y && t_max_x < t_max_z {
            x += step_x;
            t = t_max_x;
            t_max_x += t_delta_x;
            face = (-step_x, 0, 0);
        } else if t_max_y < t_max_z {
            y += step_y;
            t = t_max_y;
            t_max_y += t_delta_y;
            face = (0, -step_y, 0);
        } else {
            z += step_z;
            t = t_max_z;
            t_max_z += t_delta_z;
            face = (0, 0, -step_z);
        }
    }
    None
}

/// Raycast that stops at a liquid instead of passing through it, for filling a
/// bucket. Solid blocks still win, so a bucket dipped into a lake from the
/// shore fills from the water surface rather than from the ground behind it.
pub fn raycast_liquid(world: &World, origin: Vec3, dir: Vec3, max_dist: f32) -> Option<RayHit> {
    let mut x = floor_i(origin.x);
    let mut y = floor_i(origin.y);
    let mut z = floor_i(origin.z);
    let step_x = if dir.x > 0.0 { 1 } else { -1 };
    let step_y = if dir.y > 0.0 { 1 } else { -1 };
    let step_z = if dir.z > 0.0 { 1 } else { -1 };
    let t_delta_x = (1.0 / dir.x.abs()).min(1e9);
    let t_delta_y = (1.0 / dir.y.abs()).min(1e9);
    let t_delta_z = (1.0 / dir.z.abs()).min(1e9);
    let mut t_max_x = if dir.x > 0.0 {
        (x as f32 + 1.0 - origin.x) * t_delta_x
    } else {
        (origin.x - x as f32) * t_delta_x
    };
    let mut t_max_y = if dir.y > 0.0 {
        (y as f32 + 1.0 - origin.y) * t_delta_y
    } else {
        (origin.y - y as f32) * t_delta_y
    };
    let mut t_max_z = if dir.z > 0.0 {
        (z as f32 + 1.0 - origin.z) * t_delta_z
    } else {
        (origin.z - z as f32) * t_delta_z
    };
    let mut face = (0i32, 0i32, 0i32);
    let mut t = 0.0f32;
    while t <= max_dist {
        let id = world.get_block(x, y, z);
        if blocks::is_liquid(id) {
            return Some(RayHit {
                x,
                y,
                z,
                nx: face.0,
                ny: face.1,
                nz: face.2,
            });
        }
        if id != b::AIR && blocks::def(id).solid {
            return None;
        }
        if t_max_x < t_max_y && t_max_x < t_max_z {
            x += step_x;
            t = t_max_x;
            t_max_x += t_delta_x;
            face = (-step_x, 0, 0);
        } else if t_max_y < t_max_z {
            y += step_y;
            t = t_max_y;
            t_max_y += t_delta_y;
            face = (0, -step_y, 0);
        } else {
            z += step_z;
            t = t_max_z;
            t_max_z += t_delta_z;
            face = (0, 0, -step_z);
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Mobs
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MobKind {
    Pig,
    Sheep,
    Cow,
    Chicken,
    Squid,
    Wolf,
    Zombie,
    Skeleton,
    Creeper,
    Spider,
    CaveSpider,
    Silverfish,
    Enderman,
    ZombiePigman,
    Ghast,
}

impl MobKind {
    pub fn name(self) -> &'static str {
        match self {
            MobKind::Pig => "pig",
            MobKind::Sheep => "sheep",
            MobKind::Cow => "cow",
            MobKind::Chicken => "chicken",
            MobKind::Squid => "squid",
            MobKind::Wolf => "wolf",
            MobKind::Zombie => "zombie",
            MobKind::Skeleton => "skeleton",
            MobKind::Creeper => "creeper",
            MobKind::Spider => "spider",
            MobKind::CaveSpider => "cave spider",
            MobKind::Silverfish => "silverfish",
            MobKind::Enderman => "enderman",
            MobKind::ZombiePigman => "zombie pigman",
            MobKind::Ghast => "ghast",
        }
    }

    pub fn hostile(self) -> bool {
        matches!(
            self,
            MobKind::Zombie
                | MobKind::Skeleton
                | MobKind::Creeper
                | MobKind::Spider
                | MobKind::CaveSpider
                | MobKind::Silverfish
                | MobKind::Enderman
                | MobKind::ZombiePigman
                | MobKind::Ghast
        )
    }

    pub fn size(self) -> (f32, f32) {
        match self {
            MobKind::Chicken => (0.4, 0.7),
            MobKind::Squid => (0.6, 0.6),
            MobKind::Silverfish => (0.4, 0.3),
            MobKind::CaveSpider => (0.7, 0.5),
            MobKind::Spider => (1.4, 0.9),
            MobKind::Ghast => (4.0, 4.0),
            _ => (0.6, 1.8),
        }
    }

    pub fn health(self) -> f32 {
        match self {
            MobKind::Chicken => 4.0,
            MobKind::Pig | MobKind::Sheep => 10.0,
            MobKind::Cow | MobKind::Squid => 10.0,
            MobKind::Wolf => 8.0,
            MobKind::Zombie => 20.0,
            MobKind::Skeleton => 20.0,
            MobKind::Creeper => 20.0,
            MobKind::Spider => 16.0,
            MobKind::CaveSpider => 12.0,
            MobKind::Silverfish => 8.0,
            MobKind::Enderman => 40.0,
            MobKind::ZombiePigman => 20.0,
            MobKind::Ghast => 10.0,
        }
    }

    pub fn attack(self) -> f32 {
        match self {
            MobKind::Zombie => 3.0,
            MobKind::Skeleton => 2.0,
            MobKind::Spider => 2.0,
            MobKind::CaveSpider => 2.0,
            MobKind::Silverfish => 1.0,
            MobKind::Enderman => 7.0,
            MobKind::ZombiePigman => 5.0,
            MobKind::Ghast => 6.0,
            _ => 0.0,
        }
    }

    /// Body colours for the box renderer: (body, head, legs).
    pub fn colours(self) -> ([u8; 3], [u8; 3], [u8; 3]) {
        match self {
            MobKind::Pig => ([240, 160, 170], [240, 160, 170], [230, 140, 150]),
            MobKind::Sheep => ([235, 235, 230], [215, 200, 190], [210, 210, 205]),
            MobKind::Cow => ([90, 70, 55], ([60, 50, 45]), [80, 60, 50]),
            MobKind::Chicken => ([240, 240, 240], [250, 250, 250], [230, 200, 60]),
            MobKind::Squid => ([40, 60, 90], [40, 60, 90], [30, 50, 80]),
            MobKind::Wolf => ([200, 200, 200], [210, 210, 210], [190, 190, 190]),
            MobKind::Zombie => ([60, 120, 70], ([80, 140, 90]), [70, 70, 110]),
            MobKind::Skeleton => ([220, 220, 220], [235, 235, 235], [210, 210, 210]),
            MobKind::Creeper => ([90, 200, 90], [100, 210, 100], [80, 180, 80]),
            MobKind::Spider => ([50, 45, 40], [60, 50, 45], [40, 35, 30]),
            MobKind::CaveSpider => ([40, 70, 90], [50, 80, 100], [35, 60, 80]),
            MobKind::Silverfish => ([150, 150, 155], [160, 160, 165], [140, 140, 145]),
            MobKind::Enderman => ([20, 20, 25], [25, 25, 30], [15, 15, 20]),
            MobKind::ZombiePigman => ([220, 160, 140], ([240, 180, 150]), [110, 90, 80]),
            MobKind::Ghast => ([240, 240, 240], [245, 245, 245], [230, 230, 230]),
        }
    }
}

#[derive(Clone)]
pub struct Entity {
    /// Stable across ticks, so a headless run can follow one mob.
    pub id: u64,
    pub kind: MobKind,
    pub body: Body,
    pub health: f32,
    pub yaw: f32,
    /// Ticks until the next AI decision.
    pub ai_timer: f32,
    pub wander_dir: Vec3,
    pub attack_cooldown: f32,
    pub hurt_time: f32,
    /// Set for one tick when this mob lands a hit on the player.
    pub attack_hit: bool,
    pub alive: bool,
    /// Ticks this entity has existed, used for despawning.
    pub age: f32,
    pub jumping: bool,
}

impl Entity {
    pub fn new(kind: MobKind, pos: Vec3, rng: &mut Rng) -> Entity {
        let (w, h) = kind.size();
        Entity {
            id: 0,
            kind,
            body: Body::new(pos, w, h),
            health: kind.health(),
            yaw: rng.next_f32() * 6.2831855,
            ai_timer: rng.next_f32() * 0.5,
            wander_dir: Vec3::ZERO,
            attack_cooldown: 0.0,
            hurt_time: 0.0,
            attack_hit: false,
            alive: true,
            age: 0.0,
            jumping: false,
        }
    }

    pub fn is_hostile(&self) -> bool {
        self.kind.hostile()
    }

    /// One 1/20 s AI tick.
    pub fn tick(&mut self, world: &World, player: Option<Vec3>, dt: f32, rng: &mut Rng) {
        self.age += dt;
        self.attack_hit = false;
        self.attack_cooldown = (self.attack_cooldown - dt).max(0.0);
        self.hurt_time = (self.hurt_time - dt).max(0.0);

        let mut target_dir = Vec3::ZERO;
        let mut want_jump = false;
        let player_dist = player.map(|p| (p.sub(self.body.pos)).len());

        let mut chasing = false;
        if let (Some(p), Some(d)) = (player, player_dist) {
            if self.is_hostile() && d < 16.0 {
                // Chase the player.
                let d3 = p.sub(self.body.pos);
                target_dir = v3(d3.x, 0.0, d3.z).normalized();
                chasing = true;
                // Attack when in reach.
                if d < 1.6 + self.body.width * 0.5 && self.attack_cooldown <= 0.0 {
                    self.attack_cooldown = 1.0;
                    self.attack_hit = true;
                }
            }
        }
        if !chasing {
            self.ai_timer -= dt;
            if self.ai_timer <= 0.0 {
                self.ai_timer = 2.0 + rng.next_f32() * 3.0;
                if rng.chance(0.35) {
                    self.wander_dir = Vec3::ZERO;
                } else {
                    let a = rng.next_f32() * 6.2831855;
                    self.wander_dir = v3(crate::math::cos(a), 0.0, crate::math::sin(a));
                }
            }
            target_dir = self.wander_dir;
        }

        let speed = if chasing { 3.2 } else { 1.4 };
        self.body.in_water = liquid_at(world, &self.body).is_some();
        self.body.vel.x = target_dir.x * speed;
        self.body.vel.z = target_dir.z * speed;
        if target_dir.len_sq() > 0.01 {
            self.yaw = crate::math::atan2(target_dir.z, target_dir.x);
        }
        if self.body.in_water {
            self.body.vel.y = (self.body.vel.y - GRAVITY * 0.2 * dt).max(-2.0);
            if self.body.in_water {
                self.body.vel.y = 1.6;
            }
        } else {
            self.body.vel.y -= GRAVITY * dt;
        }

        // Hop over single-block obstacles instead of grinding into them.
        let ahead = v3(
            self.body.pos.x + target_dir.x * 0.6,
            self.body.pos.y,
            self.body.pos.z + target_dir.z * 0.6,
        );
        let probe = Aabb::entity(ahead, self.body.width, self.body.height);
        if self.body.on_ground && collides(world, probe) {
            want_jump = true;
        }
        if want_jump && self.body.on_ground {
            self.body.vel.y = 8.0;
        }

        let was_grounded = self.body.on_ground;
        self.body.on_ground = false;
        move_body_grounded(world, &mut self.body, dt, was_grounded);
        self.jumping = !self.body.on_ground;

        // Suffocation / void safety.
        if self.body.pos.y < -4.0 {
            self.alive = false;
        }
    }

    pub fn damage(&mut self, amount: f32) {
        self.health -= amount;
        self.hurt_time = 0.3;
        if self.health <= 0.0 {
            self.alive = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::{Chunk, World};

    fn flat_world(top: i32, material: u16) -> World {
        let mut w = World::new(1);
        let mut c = Chunk::new(0, 0);
        for z in 0..16 {
            for x in 0..16 {
                for y in 0..=top {
                    c.set(x, y as usize, z, material);
                }
            }
        }
        c.recalc_height();
        w.insert_chunk(c);
        w
    }

    #[test]
    fn a_blocked_hit_does_half_damage() {
        // Beta 1.8: a raised sword halves the hit instead of letting the mob
        // damage through at full strength.
        let mut p = Player::new(v3(8.0, 12.0, 8.0));
        p.mode = GameMode::Survival;
        assert!(p.damage(8.0));
        assert_eq!(p.health, 12.0);
        p.hurt_time = 0.0;
        p.blocking = true;
        assert!(p.damage(8.0));
        assert_eq!(p.health, 8.0, "blocking must halve the hit");
    }

    #[test]
    fn liquid_is_found_at_the_eye_and_nowhere_else() {
        // The renderer drops the whole liquid pass when this answers Some for
        // the camera position, so it has to be exact.
        let mut w = flat_world(10, b::STONE);
        for y in 11..14 {
            for z in 0..16 {
                for x in 0..16 {
                    w.set_block(x, y, z, b::WATER);
                }
            }
        }
        assert_eq!(liquid_at_point(&w, 8.5, 12.5, 8.5), Some(b::WATER));
        assert_eq!(liquid_at_point(&w, 8.5, 10.5, 8.5), None, "inside the floor");
        assert_eq!(liquid_at_point(&w, 8.5, 14.5, 8.5), None, "in the air above");
    }

    #[test]
    fn body_sinks_into_water() {
        // Water must not be a floor: walking into a pond has to put you in it,
        // chest deep, instead of letting you walk across the top.
        let mut w = flat_world(10, b::STONE);
        for y in 11..14 {
            for z in 0..16 {
                for x in 0..16 {
                    w.set_block(x, y, z, b::WATER);
                }
            }
        }
        let mut body = Body::new(v3(8.0, 14.0, 8.0), 0.6, 1.8);
        for _ in 0..200 {
            body.vel.y -= GRAVITY * 0.05;
            body.on_ground = false;
            move_body(&w, &mut body, 0.05);
        }
        assert!(
            body.pos.y < 11.5,
            "body floated on the water at {} instead of sinking to the bed",
            body.pos.y
        );
    }

    #[test]
    fn body_falls_and_lands() {
        let w = flat_world(10, b::STONE);
        let mut body = Body::new(v3(8.0, 14.0, 8.0), 0.6, 1.8);
        for _ in 0..120 {
            body.vel.y -= GRAVITY * 0.05;
            body.on_ground = false;
            move_body(&w, &mut body, 0.05);
        }
        assert!(body.on_ground, "body never landed");
        assert!(
            (body.pos.y - 11.0).abs() < 0.2,
            "landed at {} (expected 11)",
            body.pos.y
        );
    }

    #[test]
    fn body_cannot_walk_through_walls() {
        let mut w = flat_world(10, b::STONE);
        for y in 11..14 {
            for z in 0..16 {
                w.set_block(12, y, z, b::STONE);
            }
        }
        let mut body = Body::new(v3(8.0, 11.0, 8.0), 0.6, 1.8);
        for _ in 0..40 {
            body.vel.x = 6.0;
            body.on_ground = true;
            move_body(&w, &mut body, 0.05);
        }
        assert!(body.pos.x < 12.0, "walked through wall to {}", body.pos.x);
        assert!(body.pos.x > 10.0, "stopped too early at {}", body.pos.x);
    }

    #[test]
    fn high_speed_fall_does_not_tunnel() {
        let w = flat_world(10, b::STONE);
        let mut body = Body::new(v3(8.0, 60.0, 8.0), 0.6, 1.8);
        body.vel.y = -50.0;
        for _ in 0..80 {
            body.on_ground = false;
            move_body(&w, &mut body, 0.25);
        }
        assert!(body.pos.y > 10.0, "fell through the floor to {}", body.pos.y);
    }

    #[test]
    fn slab_collision_is_half_height() {
        let mut w = World::new(1);
        let mut c = Chunk::new(0, 0);
        c.set(8, 10, 8, b::STONE_SLAB);
        c.recalc_height();
        w.insert_chunk(c);
        let mut body = Body::new(v3(8.5, 12.0, 8.5), 0.6, 1.8);
        for _ in 0..80 {
            body.vel.y -= GRAVITY * 0.05;
            body.on_ground = false;
            move_body(&w, &mut body, 0.05);
        }
        // Feet should rest on the slab's top surface at y = 10 + 8/16.
        assert!(
            (body.pos.y - 10.5).abs() < 0.2,
            "rested at {} instead of 10.5",
            body.pos.y
        );
    }

    #[test]
    fn a_grounded_body_steps_onto_a_stair() {
        let mut w = World::new(1);
        let mut c = Chunk::new(0, 0);
        for z in 0..16 {
            for x in 0..16 {
                for y in 0..=10 {
                    c.set(x, y, z, b::STONE);
                }
            }
        }
        c.set(10, 11, 8, b::OAK_STAIRS);
        c.recalc_height();
        w.insert_chunk(c);
        let mut body = Body::new(v3(8.0, 11.0, 8.5), 0.6, 1.8);
        body.on_ground = true;
        for _ in 0..15 {
            body.vel.x = 4.0;
            body.vel.y -= GRAVITY * 0.05;
            move_body(&w, &mut body, 0.05);
        }
        assert!(
            body.pos.x > 10.0,
            "stair blocked the body at x={}",
            body.pos.x
        );
        assert!(
            body.pos.y > 11.2,
            "body did not rise onto the stair, y={}",
            body.pos.y
        );
    }

    #[test]
    fn raycast_hits_nearest_block() {
        let w = flat_world(10, b::STONE);
        let hit = raycast(&w, v3(8.0, 12.0, 8.0), v3(0.0, -1.0, 0.0), 8.0).expect("floor hit");
        assert_eq!(hit.y, 10);
        assert_eq!(hit.ny, 1);
        let miss = raycast(&w, v3(8.0, 12.0, 8.0), v3(0.0, 1.0, 0.0), 8.0);
        assert!(miss.is_none());
    }

    #[test]
    fn raycast_targets_thin_blocks_and_passes_through_water() {
        let mut w = flat_world(10, b::STONE);
        w.set_block(8, 11, 8, b::LEVER);
        let hit = raycast(&w, v3(8.5, 11.5, 10.0), v3(0.0, 0.0, -1.0), 4.0)
            .expect("lever should be targetable");
        assert_eq!((hit.x, hit.y, hit.z), (8, 11, 8));

        w.set_block(8, 11, 8, b::WATER);
        let through = raycast(&w, v3(8.5, 11.5, 10.0), v3(0.0, 0.0, -1.0), 4.0);
        assert!(through.is_none(), "water must not stop the ray");
    }

    #[test]
    fn player_takes_fall_damage() {
        let w = flat_world(10, b::STONE);
        let mut p = Player::new(v3(8.0, 40.0, 8.0));
        // A new player starts creative; fall damage is the survival rule.
        p.mode = GameMode::Survival;
        for _ in 0..200 {
            p.tick_move(&w, 0.0, 0.0, false, false);
        }
        assert!(p.health < 20.0, "no fall damage, health {}", p.health);
    }

    #[test]
    fn creative_players_are_invulnerable() {
        // The default is already creative, so this also covers a new player.
        let mut p = Player::new(v3(0.0, 40.0, 0.0));
        assert_eq!(p.mode, GameMode::Creative);
        p.damage(100.0);
        assert_eq!(p.health, 20.0);
    }

    #[test]
    fn mobs_walk_and_stay_on_ground() {
        let w = flat_world(10, b::STONE);
        let mut rng = Rng::new(3);
        let mut e = Entity::new(MobKind::Pig, v3(8.0, 11.0, 8.0), &mut rng);
        for _ in 0..100 {
            e.tick(&w, None, 0.05, &mut rng);
        }
        assert!(e.body.pos.y > 10.5 && e.body.pos.y < 12.5, "pig y = {}", e.body.pos.y);
        assert!(e.alive);
    }

    #[test]
    fn hostile_mobs_chase_the_player() {
        let w = flat_world(10, b::STONE);
        let mut rng = Rng::new(4);
        let mut e = Entity::new(MobKind::Zombie, v3(2.0, 11.0, 8.0), &mut rng);
        let start = (v3(14.0, 11.0, 8.0).sub(e.body.pos)).len();
        for _ in 0..40 {
            e.tick(&w, Some(v3(14.0, 11.0, 8.0)), 0.05, &mut rng);
        }
        let end = (v3(14.0, 11.0, 8.0).sub(e.body.pos)).len();
        assert!(end < start, "zombie did not approach: {start} -> {end}");
    }
}
