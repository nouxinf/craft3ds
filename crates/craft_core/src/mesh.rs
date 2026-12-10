//! Chunk meshing.
//!
//! Produces one vertex/index buffer per 16x16x16 section, with interior faces
//! removed, ambient occlusion and light baked into the vertex colour, and the
//! atlas coordinate precomputed as a texel index.
//!
//! Vertex layout is 24 bytes, matching the PICA attribute setup in the renderer:
//!
//! ```text
//! offset  0: f32 x, y, z, pad  section-local position in blocks (0..=16)
//! offset 16: f32 u, v          atlas texcoord, 0..1 across the whole atlas
//! offset 24: u8 r, g, b        baked light * ambient occlusion
//!            u8 a             255
//! ```
//!
//! Position and texcoord are floats on purpose: the integer attribute path
//! handed the shader garbage texcoords on this renderer, while float
//! attributes are proven to work by the whole 2D interface.

use crate::blocks::{self, b, Shape};
use crate::light::combined_brightness;
use crate::world::{ChunkPos, World};

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vertex {
    pub pos: [f32; 3],
    pub uv: [f32; 2],
    pub col: [u8; 4],
}

pub const ATLAS_TILES: u8 = 16;
pub const ATLAS_PIXELS: u16 = 256;

#[derive(Default)]
pub struct MeshData {
    pub verts: Vec<Vertex>,
    pub indices: Vec<u16>,
    /// Set when any face of a liquid block went into this mesh, so the
    /// renderer can draw liquids separately from cutout plants.
    pub liquid: bool,
}

impl MeshData {
    pub fn is_empty(&self) -> bool {
        self.indices.is_empty()
    }
    pub fn clear(&mut self) {
        self.verts.clear();
        self.indices.clear();
        self.liquid = false;
    }
    pub fn byte_len(&self) -> usize {
        self.verts.len() * std::mem::size_of::<Vertex>() + self.indices.len() * 2
    }
}

/// Corner positions for each face, in 0/1 units, counter-clockwise seen from
/// outside the block.
const FACE_CORNERS: [[[u8; 3]; 4]; 6] = [
    // +X east
    [[1, 0, 1], [1, 0, 0], [1, 1, 0], [1, 1, 1]],
    // -X west
    [[0, 0, 0], [0, 0, 1], [0, 1, 1], [0, 1, 0]],
    // +Y up
    [[0, 1, 1], [1, 1, 1], [1, 1, 0], [0, 1, 0]],
    // -Y down
    [[0, 0, 0], [1, 0, 0], [1, 0, 1], [0, 0, 1]],
    // +Z south
    [[0, 0, 1], [1, 0, 1], [1, 1, 1], [0, 1, 1]],
    // -Z north
    [[1, 0, 0], [0, 0, 0], [0, 1, 0], [1, 1, 0]],
];

const FACE_UV: [[[u8; 2]; 4]; 6] = [
    [[0, 1], [1, 1], [1, 0], [0, 0]],
    [[0, 1], [1, 1], [1, 0], [0, 0]],
    [[0, 0], [1, 0], [1, 1], [0, 1]],
    [[0, 1], [1, 1], [1, 0], [0, 0]],
    [[0, 1], [1, 1], [1, 0], [0, 0]],
    [[0, 1], [1, 1], [1, 0], [0, 0]],
];

/// Build the opaque and translucent meshes for one section.
///
/// `sy` is the section index (0..8) and `daylight` scales sky light so the world
/// darkens at night without re-meshing.
pub fn build_section(
    world: &World,
    pos: ChunkPos,
    sy: usize,
    daylight: f32,
) -> (MeshData, MeshData) {
    let mut opaque = MeshData::default();
    let mut transparent = MeshData::default();
    let base_x = pos.0 * 16;
    let base_z = pos.1 * 16;
    let base_y = sy as i32 * 16;

    for ly in 0..16usize {
        for lz in 0..16usize {
            for lx in 0..16usize {
                let wx = base_x + lx as i32;
                let wy = base_y + ly as i32;
                let wz = base_z + lz as i32;
                let id = world.get_block(wx, wy, wz);
                if id == b::AIR {
                    continue;
                }
                let state = world.get_state(wx, wy, wz);
                let def = blocks::def(id);
                // Liquids keep their own mesh, separate from the rock, so the
                // renderer can drop that pass in one go when the camera is
                // inside a liquid. It is drawn solid (alpha-tested, depth
                // written, no blending), which is what makes it cover the bed
                // instead of showing it through.
                let target = if def.liquid
                    || (def.cutout
                        && id != b::LEAVES_OAK
                    && id != b::LEAVES_BIRCH
                    && id != b::LEAVES_SPRUCE
                        && id != b::GLASS
                        && id != b::GLASS_PANE)
                {
                    &mut transparent
                } else {
                    &mut opaque
                };
                match def.shape {
                    Shape::Cube => {
                        emit_cube(world, target, id, state, wx, wy, wz, lx, ly, lz, daylight)
                    }
                    Shape::Liquid => {
                        emit_liquid(world, target, id, state, wx, wy, wz, lx, ly, lz, daylight)
                    }
                    Shape::Cross => {
                        emit_cross(world, target, id, wx, wy, wz, lx, ly, lz, daylight)
                    }
                    Shape::Fence => {
                        emit_fence(world, target, id, wx, wy, wz, lx, ly, lz, daylight)
                    }
                    Shape::Pane => {
                        emit_pane(world, target, id, wx, wy, wz, lx, ly, lz, daylight)
                    }
                    Shape::Rail => {
                        emit_rail(world, target, id, state, wx, wy, wz, lx, ly, lz, daylight)
                    }
                    Shape::Post
                        if state & blocks::STATE_WALL != 0
                            && matches!(id, b::TORCH | b::REDSTONE_TORCH) =>
                    {
                        emit_wall_torch(world, target, id, state, wx, wy, wz, lx, ly, lz, daylight)
                    }
                    shape => {
                        for ub in shape.boxes_state(state) {
                            emit_box(
                                world, target, id, state, wx, wy, wz, lx, ly, lz, ub.min,
                                ub.max, daylight,
                            );
                        }
                    }
                }
            }
        }
    }
    (opaque, transparent)
}

#[inline]
fn tile_uv(tile: u8, u: u8, v: u8) -> [u8; 2] {
    // Atlas is 16x16 tiles of 16 pixels; u and v are 0 or 1 (texel corner).
    let tx = (tile % ATLAS_TILES) as u16 * 16;
    let ty = (tile / ATLAS_TILES) as u16 * 16;
    let px = tx + (u.min(1) as u16) * 15;
    let py = ty + (v.min(1) as u16) * 15;
    // The asset baker stores texture rows bottom-up (tex3ds convention), so the
    // atlas is sampled with a flipped V axis.
    let py = 255 - py;
    [px as u8, py as u8]
}

/// Exact atlas pixel for a texel inside a tile.
#[inline]
fn tile_texel(tile: u8, x: u8, y: u8) -> [u8; 2] {
    let tx = (tile % ATLAS_TILES) as u16 * 16;
    let ty = (tile / ATLAS_TILES) as u16 * 16;
    [
        (tx + x.min(15) as u16) as u8,
        (255 - (ty + y.min(15) as u16)) as u8,
    ]
}

#[inline]
fn ao_factor(side1: bool, side2: bool, corner: bool) -> u8 {
    // Beta 1.8's smooth lighting: 0 occluders is full brightness, three is dark.
    if side1 && side2 {
        2
    } else {
        3 - (side1 as u8 + side2 as u8 + corner as u8)
    }
}

/// Vertex positions inside a section are in whole blocks, but the shape tables
/// for boxes, plants and liquids are in 1/16 block units. Mixing the two made a
/// single plant 16 blocks tall and a water surface float 16 blocks up.
#[inline]
fn sub_block(l: usize, units: u8) -> f32 {
    l as f32 + units as f32 / 16.0
}

#[inline]
fn shade(light: u8, ao: u8) -> u8 {
    // ao 3 -> 100%, 2 -> 80%, 1 -> 62%, 0 -> 45%
    let scale = match ao {
        3 => 1.0,
        2 => 0.80,
        1 => 0.62,
        _ => 0.45,
    };
    ((light as f32) * scale) as u8
}

#[allow(clippy::too_many_arguments)]
fn emit_cube(
    world: &World,
    out: &mut MeshData,
    id: u16,
    state: u8,
    wx: i32,
    wy: i32,
    wz: i32,
    lx: usize,
    ly: usize,
    lz: usize,
    daylight: f32,
) {
    for face in 0..6 {
        let n = blocks::FACE_NORMALS[face];
        let nb = world.get_block(wx + n[0], wy + n[1], wz + n[2]);
        if !blocks::face_visible(id, nb) {
            continue;
        }
        let sky = world.sky_light(wx + n[0], wy + n[1], wz + n[2]);
        let blk = world.block_light(wx + n[0], wy + n[1], wz + n[2]);
        let light = combined_brightness(sky, blk, daylight);
        let tile = blocks::texture(id, state, face);

        // Ambient occlusion per corner.
        let (ax, ay, az) = (n[0], n[1], n[2]);
        for c in 0..4 {
            let corner = FACE_CORNERS[face][c];
            let uv = FACE_UV[face][c];
            let (s1, s2, co) = ao_samples(world, wx, wy, wz, ax, ay, az, corner);
            let ao = ao_factor(s1, s2, co);
            let mut v = Vertex::default();
            v.pos = [
                (((lx as u8) + corner[0]) as f32) as f32,
                (((ly as u8) + corner[1]) as f32) as f32,
                (((lz as u8) + corner[2]) as f32) as f32,
                ];
            let t = tile_uv(tile, uv[0], uv[1]);
            v.uv = [t[0] as f32 / 255.0, t[1] as f32 / 255.0];
            let s = shade(light, ao);
            v.col = [s, s, s, 255];
            out.verts.push(v);
        }
        push_quad_indices(out);
    }
}

/// The three blocks that occlude one corner of a face.
#[allow(clippy::too_many_arguments)]
fn ao_samples(
    world: &World,
    wx: i32,
    wy: i32,
    wz: i32,
    ax: i32,
    ay: i32,
    az: i32,
    corner: [u8; 3],
) -> (bool, bool, bool) {
    let dx = if corner[0] == 1 { 1 } else { -1 };
    let dy = if corner[1] == 1 { 1 } else { -1 };
    let dz = if corner[2] == 1 { 1 } else { -1 };
    let solid = |x: i32, y: i32, z: i32| blocks::is_opaque(world.get_block(x, y, z));
    if ax != 0 {
        (
            solid(wx + ax, wy + dy, wz),
            solid(wx + ax, wy, wz + dz),
            solid(wx + ax, wy + dy, wz + dz),
        )
    } else if ay != 0 {
        (
            solid(wx + dx, wy + ay, wz),
            solid(wx, wy + ay, wz + dz),
            solid(wx + dx, wy + ay, wz + dz),
        )
    } else {
        (
            solid(wx + dx, wy, wz + az),
            solid(wx, wy + dy, wz + az),
            solid(wx + dx, wy + dy, wz + az),
        )
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_box(
    world: &World,
    out: &mut MeshData,
    id: u16,
    state: u8,
    wx: i32,
    wy: i32,
    wz: i32,
    lx: usize,
    ly: usize,
    lz: usize,
    min: [u8; 3],
    max: [u8; 3],
    daylight: f32,
) {
    let sky = world.sky_light(wx, wy, wz);
    let blk = world.block_light(wx, wy, wz);
    let light = combined_brightness(sky, blk, daylight);
    let mut tiles = [0u8; 6];
    for face in 0..6 {
        tiles[face] = blocks::texture(id, state, face);
    }
    emit_box_lit(out, tiles, lx, ly, lz, min, max, light);
}

/// A wall torch is one sheared cuboid rather than the two stacked boxes its
/// collision uses. Its 2x2 body is textured down the centre of the torch sprite,
/// from the brown shaft to the bright head, so the silhouette is one solid
/// angled stick from every side instead of two transparent-face stripes.
#[allow(clippy::too_many_arguments)]
fn emit_wall_torch(
    world: &World,
    out: &mut MeshData,
    id: u16,
    state: u8,
    wx: i32,
    wy: i32,
    wz: i32,
    lx: usize,
    ly: usize,
    lz: usize,
    daylight: f32,
) {
    let tile = blocks::def(id).tex[0];
    let light = block_light_at(world, wx, wy, wz, daylight);
    let normal = blocks::DIR_NORMALS[(state & blocks::STATE_DIR_MASK) as usize];
    let base = [
        8.0 + normal[0] as f32 * 5.0,
        3.0,
        8.0 + normal[2] as f32 * 5.0,
    ];
    let tip = [
        8.0 + normal[0] as f32 * 1.0,
        13.0,
        8.0 + normal[2] as f32 * 1.0,
    ];
    let lean = [-normal[0] as f32, -normal[2] as f32];
    let across = if normal[0] != 0 {
        [0.0, 1.0]
    } else {
        [1.0, 0.0]
    };
    let offset = |along_lean: f32, along_across: f32| {
        [
            lean[0] * along_lean + across[0] * along_across,
            lean[1] * along_lean + across[1] * along_across,
        ]
    };
    let offsets = [
        offset(-1.0, -1.0),
        offset(1.0, -1.0),
        offset(1.0, 1.0),
        offset(-1.0, 1.0),
    ];
    let mut foot = [[0.0; 3]; 4];
    let mut tip_corners = [[0.0; 3]; 4];
    for (i, d) in offsets.iter().enumerate() {
        foot[i] = [base[0] + d[0], base[1], base[2] + d[1]];
        tip_corners[i] = [tip[0] + d[0], tip[1], tip[2] + d[1]];
    }

    // The centre line of the sprite is opaque from the head down the shaft.
    // Stretching it along the body keeps the whole render surface solid.
    let foot_uv = tile_texel(tile, 8, 15);
    let head_uv = tile_texel(tile, 8, 4);
    let side_uv = [foot_uv, foot_uv, head_uv, head_uv];
    let outward = [
        [-across[0], 0.0, -across[1]],
        [lean[0], 0.0, lean[1]],
        [across[0], 0.0, across[1]],
        [-lean[0], 0.0, -lean[1]],
    ];
    for i in 0..4 {
        let next = (i + 1) & 3;
        emit_quad_positions(
            out,
            lx,
            ly,
            lz,
            [foot[i], foot[next], tip_corners[next], tip_corners[i]],
            side_uv,
            light,
            outward[i],
        );
    }
    emit_quad_positions(
        out,
        lx,
        ly,
        lz,
        tip_corners,
        [tile_texel(tile, 8, 5); 4],
        light,
        [0.0, 1.0, 0.0],
    );
    emit_quad_positions(
        out,
        lx,
        ly,
        lz,
        [foot[3], foot[2], foot[1], foot[0]],
        [tile_texel(tile, 8, 14); 4],
        light,
        [0.0, -1.0, 0.0],
    );
}

/// One quad with arbitrary block-local positions. The winding is corrected
/// against `outward`, so sheared faces cannot disappear under back-face culling.
#[allow(clippy::too_many_arguments)]
fn emit_quad_positions(
    out: &mut MeshData,
    lx: usize,
    ly: usize,
    lz: usize,
    mut pos: [[f32; 3]; 4],
    mut uv: [[u8; 2]; 4],
    light: u8,
    outward: [f32; 3],
) {
    let e1 = [pos[1][0] - pos[0][0], pos[1][1] - pos[0][1], pos[1][2] - pos[0][2]];
    let e2 = [pos[2][0] - pos[0][0], pos[2][1] - pos[0][1], pos[2][2] - pos[0][2]];
    let normal = [
        e1[1] * e2[2] - e1[2] * e2[1],
        e1[2] * e2[0] - e1[0] * e2[2],
        e1[0] * e2[1] - e1[1] * e2[0],
    ];
    if normal[0] * outward[0] + normal[1] * outward[1] + normal[2] * outward[2] < 0.0 {
        pos.swap(1, 3);
        uv.swap(1, 3);
    }
    let s = shade(light, 3);
    for i in 0..4 {
        let t = uv[i];
        out.verts.push(Vertex {
            pos: [
                lx as f32 + pos[i][0] / 16.0,
                ly as f32 + pos[i][1] / 16.0,
                lz as f32 + pos[i][2] / 16.0,
            ],
            uv: [t[0] as f32 / 255.0, t[1] as f32 / 255.0],
            col: [s, s, s, 255],
        });
    }
    push_quad_indices(out);
}

/// Six faces of one box, with an explicit tile per face and one light value.
///
/// Fences and panes build their arms out of several boxes that all share the
/// block's light, so they skip the per-box light lookup this way.
#[allow(clippy::too_many_arguments)]
fn emit_box_lit(
    out: &mut MeshData,
    tiles: [u8; 6],
    lx: usize,
    ly: usize,
    lz: usize,
    min: [u8; 3],
    max: [u8; 3],
    light: u8,
) {
    for face in 0..6 {
        let tile = tiles[face];
        for c in 0..4 {
            let corner = FACE_CORNERS[face][c];
            let uv = FACE_UV[face][c];
            let mut v = Vertex::default();
            v.pos = [
                sub_block(lx, if corner[0] == 1 { max[0] } else { min[0] }),
                sub_block(ly, if corner[1] == 1 { max[1] } else { min[1] }),
                sub_block(lz, if corner[2] == 1 { max[2] } else { min[2] }),
            ];
            let t = tile_uv(tile, uv[0], uv[1]);
            v.uv = [t[0] as f32 / 255.0, t[1] as f32 / 255.0];
            let s = shade(light, 3);
            v.col = [s, s, s, 255];
            out.verts.push(v);
        }
        push_quad_indices(out);
    }
}

/// Whether a fence or pane at `id` connects to its neighbour `nb`.
fn connects(id: u16, nb: u16) -> bool {
    if nb == b::AIR {
        return false;
    }
    let mine = blocks::def(id).shape;
    let theirs = blocks::def(nb).shape;
    if mine == theirs {
        return true;
    }
    // Panes and bars also run into full blocks, the way a window meets a wall.
    mine == Shape::Pane && theirs == Shape::Cube && blocks::is_opaque(nb)
}

fn block_light_at(world: &World, wx: i32, wy: i32, wz: i32, daylight: f32) -> u8 {
    combined_brightness(
        world.sky_light(wx, wy, wz),
        world.block_light(wx, wy, wz),
        daylight,
    )
}

/// Fence: a post plus two rails towards every fence or gate beside it.
#[allow(clippy::too_many_arguments)]
fn emit_fence(
    world: &World,
    out: &mut MeshData,
    id: u16,
    wx: i32,
    wy: i32,
    wz: i32,
    lx: usize,
    ly: usize,
    lz: usize,
    daylight: f32,
) {
    let light = block_light_at(world, wx, wy, wz, daylight);
    let tiles = [blocks::def(id).tex[0]; 6];
    emit_box_lit(out, tiles, lx, ly, lz, [6, 0, 6], [10, 16, 10], light);
    for dir in 0..4usize {
        let n = blocks::DIR_NORMALS[dir];
        if !connects(id, world.get_block(wx + n[0], wy + n[1], wz + n[2])) {
            continue;
        }
        for (y0, y1) in [(6u8, 9u8), (12, 15)] {
            let (min, max) = match dir {
                0 => ([10, y0, 7], [16, y1, 9]),
                1 => ([7, y0, 10], [9, y1, 16]),
                2 => ([0, y0, 7], [6, y1, 9]),
                _ => ([7, y0, 0], [9, y1, 6]),
            };
            emit_box_lit(out, tiles, lx, ly, lz, min, max, light);
        }
    }
}

/// Rail: one textured top surface along the shape. Straight pieces lie flat,
/// ascending pieces tilt up towards their high end, and curves turn the texture
/// and the cart path through the state's two connected sides.
#[allow(clippy::too_many_arguments)]
fn emit_rail(
    world: &World,
    out: &mut MeshData,
    id: u16,
    state: u8,
    wx: i32,
    wy: i32,
    wz: i32,
    lx: usize,
    ly: usize,
    lz: usize,
    daylight: f32,
) {
    let light = block_light_at(world, wx, wy, wz, daylight);
    let tile = blocks::def(id).tex[0];
    let shape = state & blocks::RAIL_SHAPE_MASK;
    let slope = blocks::rail_slope_dir(shape);
    let height = |x: u8, z: u8| -> f32 {
        let high = match slope {
            Some(0) => x == 16,
            Some(1) => z == 16,
            Some(2) => x == 0,
            Some(3) => z == 0,
            _ => false,
        };
        if high {
            16.0
        } else {
            1.0
        }
    };
    let corners = [(0u8, 0u8), (16, 0), (16, 16), (0, 16)];
    let mut pos = [[0.0f32; 3]; 4];
    for (i, (x, z)) in corners.iter().enumerate() {
        pos[i] = [*x as f32, height(*x, *z), *z as f32];
    }
    // The sprite's two rails run down its V axis, so a north-south rail uses
    // u across and v along; an east-west one swaps them.
    let along_x = blocks::rail_axis(shape) == 0;
    let uv = if along_x {
        [
            tile_texel(tile, 0, 0),
            tile_texel(tile, 0, 15),
            tile_texel(tile, 15, 15),
            tile_texel(tile, 15, 0),
        ]
    } else {
        [
            tile_texel(tile, 0, 0),
            tile_texel(tile, 15, 0),
            tile_texel(tile, 15, 15),
            tile_texel(tile, 0, 15),
        ]
    };
    let outward = match slope {
        Some(0) => [-1.0, 1.0, 0.0],
        Some(2) => [1.0, 1.0, 0.0],
        Some(1) => [0.0, 1.0, -1.0],
        Some(3) => [0.0, 1.0, 1.0],
        _ => [0.0, 1.0, 0.0],
    };
    emit_quad_positions(out, lx, ly, lz, pos, uv, light, outward);
}

/// Pane: a thin post with an arm towards every neighbour it connects to.
#[allow(clippy::too_many_arguments)]
fn emit_pane(
    world: &World,
    out: &mut MeshData,
    id: u16,
    wx: i32,
    wy: i32,
    wz: i32,
    lx: usize,
    ly: usize,
    lz: usize,
    daylight: f32,
) {
    let light = block_light_at(world, wx, wy, wz, daylight);
    let tiles = [blocks::def(id).tex[0]; 6];
    emit_box_lit(out, tiles, lx, ly, lz, [7, 0, 7], [9, 16, 9], light);
    for dir in 0..4usize {
        let n = blocks::DIR_NORMALS[dir];
        if !connects(id, world.get_block(wx + n[0], wy + n[1], wz + n[2])) {
            continue;
        }
        let (min, max) = match dir {
            0 => ([9, 0, 7], [16, 16, 9]),
            1 => ([7, 0, 9], [9, 16, 16]),
            2 => ([0, 0, 7], [7, 16, 9]),
            _ => ([7, 0, 0], [9, 16, 7]),
        };
        emit_box_lit(out, tiles, lx, ly, lz, min, max, light);
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_cross(
    world: &World,
    out: &mut MeshData,
    id: u16,
    wx: i32,
    wy: i32,
    wz: i32,
    lx: usize,
    ly: usize,
    lz: usize,
    daylight: f32,
) {
    let def = blocks::def(id);
    let tile = def.tex[0];
    let sky = world.sky_light(wx, wy, wz);
    let blk = world.block_light(wx, wy, wz);
    let s = shade(combined_brightness(sky, blk, daylight), 3);
    // Two crossed quads, each emitted twice (front and back) so plants are
    // visible from every angle without disabling back-face culling globally.
    let quads: [[[u8; 2]; 4]; 2] = [
        [[2, 2], [14, 2], [14, 14], [2, 14]],
        [[2, 14], [14, 14], [14, 2], [2, 2]],
    ];
    for q in quads {
        for flip in 0..2 {
            for (i, p) in q.iter().enumerate() {
                let uv = FACE_UV[4][if flip == 0 { i } else { 3 - i }];
                let mut v = Vertex::default();
                v.pos = [
                    sub_block(lx, p[0]),
                    sub_block(ly, if uv[1] == 0 { 16 } else { 0 }),
                    sub_block(lz, p[1]),
                ];
                let t = tile_uv(tile, uv[0], uv[1]);
                v.uv = [t[0] as f32 / 255.0, t[1] as f32 / 255.0];
                v.col = [s, s, s, 255];
                out.verts.push(v);
            }
            push_quad_indices(out);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_liquid(
    world: &World,
    out: &mut MeshData,
    id: u16,
    state: u8,
    wx: i32,
    wy: i32,
    wz: i32,
    lx: usize,
    ly: usize,
    lz: usize,
    daylight: f32,
) {
    out.liquid = true;
    let def = blocks::def(id);
    let tile = def.tex[0];
    let above = world.get_block(wx, wy + 1, wz);
    // A cell under the same liquid has no free surface, and a falling column
    // fills its block; otherwise the flow level sets the top of the stream.
    let top: u8 = if (blocks::is_liquid(above) && above == id) || blocks::liquid_falling(state) {
        16
    } else {
        blocks::liquid_height(state)
    };
    // Light the surface from the air above it, not from the water itself: sky
    // light does not pass through water, so a pool lit by its own cell was a
    // black slab with black sides.
    let (lx_, ly_, lz_) = if above == b::AIR {
        (wx, wy + 1, wz)
    } else {
        (wx, wy, wz)
    };
    let sky = world.sky_light(lx_, ly_, lz_);
    let blk = world.block_light(lx_, ly_, lz_);
    let light = combined_brightness(sky, blk, daylight);
    // Top face.
    if above != id {
        emit_face_quad(
            out, tile, 2, lx, ly, lz, [0, 0, 0], [16, top, 16], light,
        );
    }
    // Sides where the neighbour is not the same liquid.
    for face in [0usize, 1, 4, 5] {
        let n = blocks::FACE_NORMALS[face];
        let nb = world.get_block(wx + n[0], wy + n[1], wz + n[2]);
        if blocks::is_opaque(nb) {
            continue;
        }
        let mut y0 = 0u8;
        if nb == id {
            // A neighbouring cell of the same liquid only hides this side up
            // to its own surface. Its top follows the same rules as ours, so a
            // shallower neighbour exposes a step band instead of leaving a
            // hole between two flat surfaces.
            let ns = world.get_state(wx + n[0], wy + n[1], wz + n[2]);
            let n_above = world.get_block(wx + n[0], wy + 1, wz + n[2]);
            let n_top = if (blocks::is_liquid(n_above) && n_above == id)
                || blocks::liquid_falling(ns)
            {
                16
            } else {
                blocks::liquid_height(ns)
            };
            if n_top >= top {
                continue;
            }
            y0 = n_top;
        }
        let dim = if face == 0 || face == 1 {
            [16u8, top, 1u8]
        } else {
            [1, top, 16]
        };
        emit_face_quad(out, tile, face, lx, ly, lz, [0, y0, 0], dim, light);
    }
    // Bottom face.
    let below = world.get_block(wx, wy - 1, wz);
    if below != id && !blocks::is_opaque(below) {
        emit_face_quad(out, tile, 3, lx, ly, lz, [0, 0, 0], [16, 1, 16], light);
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_face_quad(
    out: &mut MeshData,
    tile: u8,
    face: usize,
    lx: usize,
    ly: usize,
    lz: usize,
    min: [u8; 3],
    max: [u8; 3],
    light: u8,
) {
    for c in 0..4 {
        let corner = FACE_CORNERS[face][c];
        let uv = FACE_UV[face][c];
        let mut v = Vertex::default();
        v.pos = [
            sub_block(lx, if corner[0] == 1 { max[0] } else { min[0] }),
            sub_block(ly, if corner[1] == 1 { max[1] } else { min[1] }),
            sub_block(lz, if corner[2] == 1 { max[2] } else { min[2] }),
        ];
        let t = tile_uv(tile, uv[0], uv[1]);
        v.uv = [t[0] as f32 / 255.0, t[1] as f32 / 255.0];
        let s = shade(light, 3);
        v.col = [s, s, s, 255];
        out.verts.push(v);
    }
    push_quad_indices(out);
}

#[inline]
fn push_quad_indices(out: &mut MeshData) {
    let base = out.verts.len() as u16 - 4;
    out.indices.extend_from_slice(&[
        base,
        base + 1,
        base + 2,
        base,
        base + 2,
        base + 3,
    ]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::{Chunk, World};

    fn flat_world(material: u16) -> World {
        let mut w = World::new(1);
        let mut c = Chunk::new(0, 0);
        for z in 0..16 {
            for x in 0..16 {
                for y in 0..8 {
                    c.set(x, y, z, material);
                }
                c.set_sky_light(x, 8, z, 15);
            }
        }
        c.recalc_height();
        w.insert_chunk(c);
        w
    }

    #[test]
    fn flat_surface_emits_one_quad_per_column() {
        let w = flat_world(b::STONE);
        let (opaque, trans) = build_section(&w, ChunkPos(0, 0), 0, 1.0);
        // 16x16 top faces, no bottom (y=0 is world bottom, neighbour is air
        // below so it is drawn) and no side faces of the outer ring because
        // those neighbours are unloaded air.
        assert!(trans.is_empty());
        // 16*16 top + 16*16 bottom + 4 edges * 16 columns * 8 blocks of side
        // faces = 256 + 256 + 512 = 1024 quads.
        assert_eq!(opaque.indices.len() / 6, 1024, "quads");
        assert_eq!(opaque.verts.len(), 1024 * 4);
    }

    #[test]
    fn interior_faces_are_culled() {
        let w = flat_world(b::STONE);
        let (opaque, _) = build_section(&w, ChunkPos(0, 0), 0, 1.0);
        // A 16x16x8 solid slab has only its shell meshed: 1024 quads, far fewer
        // than the 12288 faces of every block (which is what face culling saves).
        assert!(
            opaque.verts.len() / 4 == 1024,
            "shell should be 1024 quads, got {}",
            opaque.verts.len() / 4
        );
    }

    #[test]
    fn vertices_are_within_section_bounds() {
        let w = flat_world(b::DIRT);
        let (m, _) = build_section(&w, ChunkPos(0, 0), 0, 1.0);
        for v in &m.verts {
            assert!(v.pos[0] <= 16.0 && v.pos[1] <= 16.0 && v.pos[2] <= 16.0);
            // Texel coordinates address a 256-texel atlas exactly.
            assert!(v.uv[0] <= 255.0 && v.uv[1] <= 255.0);
            assert_eq!(v.col[3], 255);
        }
        assert_eq!(std::mem::size_of::<Vertex>(), 24);
    }

    #[test]
    fn indices_are_in_range() {
        let w = flat_world(b::GRASS);
        let (m, _) = build_section(&w, ChunkPos(0, 0), 0, 1.0);
        for i in &m.indices {
            assert!((*i as usize) < m.verts.len());
        }
        assert_eq!(m.indices.len() % 3, 0);
    }

    #[test]
    fn light_changes_vertex_colour() {
        let mut w = flat_world(b::STONE);
        let (bright, _) = build_section(&w, ChunkPos(0, 0), 0, 1.0);
        let (dark, _) = build_section(&w, ChunkPos(0, 0), 0, 0.2);
        assert_ne!(bright.verts[0].col[0], dark.verts[0].col[0]);
    }

    #[test]
    fn water_keeps_its_own_mesh_so_it_can_be_skipped() {
        // Water has to be separable from the rock: the renderer skips this mesh
        // while the camera is inside a liquid, so a solid water block can never
        // paint over the world.
        let w = flat_world(b::WATER);
        let (opaque, trans) = build_section(&w, ChunkPos(0, 0), 0, 1.0);
        assert!(opaque.is_empty());
        assert!(!trans.is_empty());
    }

    #[test]
    fn water_top_face_samples_the_water_tile() {
        // Regression: the liquid pass reads these UVs straight into the atlas.
        // If the top face ever samples another tile the lake loses the blue
        // water colour and reads as a plain surface.
        let w = flat_world(b::WATER);
        let (_, trans) = build_section(&w, ChunkPos(0, 0), 0, 1.0);
        assert!(trans.liquid, "water mesh not marked liquid");
        let max_y = trans.verts.iter().map(|v| v.pos[1]).fold(f32::MIN, f32::max);
        let top: Vec<_> = trans.verts.iter().filter(|v| v.pos[1] == max_y).collect();
        assert!(top.len() >= 4, "water top face missing");
        let px: Vec<f32> = top.iter().map(|v| v.uv[0] * 255.0).collect();
        let py: Vec<f32> = top.iter().map(|v| v.uv[1] * 255.0).collect();
        let (minx, maxx) = (px.iter().cloned().fold(f32::MAX, f32::min), px.iter().cloned().fold(f32::MIN, f32::max));
        let (miny, maxy) = (py.iter().cloned().fold(f32::MAX, f32::min), py.iter().cloned().fold(f32::MIN, f32::max));
        assert!(minx >= 240.0 && maxx <= 255.0 && miny >= 128.0 && maxy <= 143.0);
    }

    #[test]
    fn empty_section_is_empty() {
        let mut w = World::new(1);
        w.insert_chunk(Chunk::new(0, 0));
        let (opaque, trans) = build_section(&w, ChunkPos(0, 0), 3, 1.0);
        assert!(opaque.is_empty() && trans.is_empty());
    }

    #[test]
    fn shaped_blocks_stay_within_the_section() {
        let mut w = World::new(1);
        let mut c = Chunk::new(0, 0);
        c.set(5, 8, 5, b::TALL_GRASS);
        c.set(7, 8, 7, b::WATER);
        c.recalc_height();
        w.insert_chunk(c);
        let (_, trans) = build_section(&w, ChunkPos(0, 0), 0, 1.0);
        assert!(!trans.verts.is_empty(), "no shaped geometry");
        for v in &trans.verts {
            for (axis, p) in v.pos.iter().enumerate() {
                assert!(
                    (0.0..=16.0).contains(p),
                    "axis {axis} at {p} escapes the section"
                );
            }
        }
    }

    #[test]
    fn fence_rails_appear_only_between_fences() {
        let mut w = World::new(1);
        let mut lone = Chunk::new(0, 0);
        lone.set(4, 8, 4, b::FENCE_OAK);
        lone.recalc_height();
        w.insert_chunk(lone);
        let (_, single) = build_section(&w, ChunkPos(0, 0), 0, 1.0);
        assert_eq!(single.indices.len() / 6, 6, "a lone fence is one post");

        let mut pair = Chunk::new(0, 0);
        pair.set(4, 8, 4, b::FENCE_OAK);
        pair.set(5, 8, 4, b::FENCE_OAK);
        pair.recalc_height();
        w.insert_chunk(pair);
        let (_, joined) = build_section(&w, ChunkPos(0, 0), 0, 1.0);
        // Post plus two rails towards the neighbour, on both fences.
        assert_eq!(joined.indices.len() / 6, 36, "fences did not connect");
    }

    #[test]
    fn panes_run_into_walls() {
        let mut w = World::new(1);
        let mut c = Chunk::new(0, 0);
        c.set(4, 8, 4, b::GLASS_PANE);
        c.recalc_height();
        w.insert_chunk(c);
        let (lone, _) = build_section(&w, ChunkPos(0, 0), 0, 1.0);
        // Panes are drawn in the opaque pass, so the whole section is counted.
        assert_eq!(lone.indices.len() / 6, 6, "a lone pane is one post");

        let mut c2 = Chunk::new(0, 0);
        c2.set(4, 8, 4, b::GLASS_PANE);
        c2.set(5, 8, 4, b::STONE);
        c2.recalc_height();
        w.insert_chunk(c2);
        let (wall, _) = build_section(&w, ChunkPos(0, 0), 0, 1.0);
        // Two pane boxes plus the stone's six faces: the arm reached the wall.
        assert_eq!(wall.indices.len() / 6, 18, "pane did not reach the wall");
    }

    #[test]
    fn stairs_mesh_as_the_boxes_collision_uses() {
        let mut w = World::new(1);
        let mut c = Chunk::new(0, 0);
        let state = crate::blocks::make_state(0, false, false);
        c.set_state(4, 8, 4, b::OAK_STAIRS, state);
        c.recalc_height();
        w.insert_chunk(c);
        let (opaque, _) = build_section(&w, ChunkPos(0, 0), 0, 1.0);
        let boxes = Shape::Stairs.boxes_state(state);
        assert_eq!(opaque.indices.len() / 6, boxes.len() * 6);
        for v in &opaque.verts {
            for p in v.pos.iter() {
                assert!((0.0..=16.0).contains(p));
            }
        }
    }

    #[test]
    fn wall_torch_mesh_is_one_slanted_cuboid() {
        let mut w = World::new(1);
        let mut c = Chunk::new(0, 0);
        let state = crate::blocks::make_state(0, false, true);
        c.set_state(4, 8, 4, b::TORCH, state);
        c.recalc_height();
        w.insert_chunk(c);
        let (_, trans) = build_section(&w, ChunkPos(0, 0), 0, 1.0);
        // One closed cuboid: six quads, eight unique corners, no stepped boxes.
        assert_eq!(trans.indices.len() / 6, 6, "wall torch must be one body");
        assert_eq!(trans.verts.len(), 24);

        let foot_min_x = trans
            .verts
            .iter()
            .filter(|v| v.pos[1] < 8.5)
            .map(|v| v.pos[0])
            .fold(f32::MAX, f32::min);
        let tip_min_x = trans
            .verts
            .iter()
            .filter(|v| v.pos[1] > 8.5)
            .map(|v| v.pos[0])
            .fold(f32::MAX, f32::min);
        assert!(
            tip_min_x < foot_min_x - 0.2,
            "tip does not lean away from the wall: foot x {foot_min_x}, tip x {tip_min_x}"
        );
    }

    #[test]
    fn plants_emit_geometry() {
        let mut w = World::new(1);
        let mut c = Chunk::new(0, 0);
        c.set(5, 8, 5, b::TALL_GRASS);
        c.recalc_height();
        w.insert_chunk(c);
        let (_, trans) = build_section(&w, ChunkPos(0, 0), 0, 1.0);
        assert!(!trans.is_empty(), "tall grass produced no geometry");
    }

    #[test]
    fn liquid_step_between_levels_is_closed() {
        let mut w = World::new(1);
        let mut c = Chunk::new(0, 0);
        c.set_state(4, 8, 4, b::WATER, blocks::liquid_state(0, false));
        c.set_state(5, 8, 4, b::WATER, blocks::liquid_state(7, false));
        c.recalc_height();
        w.insert_chunk(c);
        let (_, trans) = build_section(&w, ChunkPos(0, 0), 0, 1.0);
        // The source's +X face is against the shallow cell. It has to expose a
        // vertical band from the shallow surface up to the source surface, not
        // vanish because both cells are water.
        let mut step_quads = 0;
        for q in trans.indices.chunks(6) {
            let vs: Vec<_> = q[..4]
                .iter()
                .map(|i| &trans.verts[*i as usize])
                .collect();
            let at_edge = vs.iter().all(|v| (v.pos[0] - 5.0).abs() < 0.01);
            let low = vs.iter().any(|v| v.pos[1] - 8.0 < 3.0 / 16.0);
            let high = vs.iter().any(|v| v.pos[1] - 8.0 > 13.0 / 16.0);
            if at_edge && low && high {
                step_quads += 1;
            }
        }
        assert_eq!(step_quads, 1, "the level step between two water cells is open");
    }
}
