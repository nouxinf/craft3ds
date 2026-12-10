//! citro3d renderer: setup, shader programs, textures and the two draw passes.
//!
//! Two vertex shaders are used. `terrain` takes the 12-byte packed chunk vertex
//! (u8 position inside a 16^3 section, u8 atlas texel coordinates, u8 baked
//! light) and is what renders the world. `flat` takes float positions and is
//! used for entities and for the whole 2D interface, because screen coordinates
//! do not fit in a byte.
//!
//! The fragment stage is fixed-function TEV on this hardware: the shader only
//! modulates the texture with the per-vertex colour, which is why all lighting
//! is baked into the mesh.

use std::ffi::c_void;

use citro3d_sys as c3d;
use ctru_sys as ctru;

use craft_core::mesh::Vertex;

/// tex3ds support lives in libcitro3d but is not in these bindings, so declare
/// the two entry points we need.
extern "C" {
    fn Tex3DS_TextureImport(
        input: *const c_void,
        insize: usize,
        tex: *mut c3d::C3D_Tex,
        texcube: *mut c3d::C3D_TexCube,
        vram: bool,
    ) -> *mut c_void;
    fn Tex3DS_TextureFree(texture: *mut c_void);
}

/// Depth clear value: 1.0 in 24-bit fixed point, i.e. "as far as possible".
pub const DEPTH_FAR: u32 = 0x00FF_FFFF;

/// Colour buffer format and display-transfer format used for both LCDs.
///
/// The LCDs hold 24-bit BGR8 pixels, so the transfer must read 32-bit RGBA8 and
/// write 24-bit RGB8. Creating the render target with the 24-bit format instead
/// makes the GPU write three bytes per pixel while the transfer reads four, and
/// every channel shifts by a byte: blue screens, brown skies and a squeezed,
/// sheared picture.
const LCD_COLOR_FORMAT: u32 = ctru::GPU_RB_RGBA8 as u32;

pub const TOP_W: usize = 400;
pub const TOP_H: usize = 240;
pub const BOTTOM_W: usize = 320;
pub const BOTTOM_H: usize = 240;

/// One vertex for the flat pass: float position, float UV, byte colour.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct FlatVertex {
    pub pos: [f32; 2],
    pub uv: [f32; 2],
    pub color: [u8; 4],
}

impl FlatVertex {
    pub fn new(x: f32, y: f32, u: f32, v: f32, color: [u8; 4]) -> FlatVertex {
        FlatVertex {
            pos: [x, y],
            uv: [u, v],
            color,
        }
    }
}

struct Program {
    dvlb: *mut ctru::DVLB_s,
    sp: ctru::shaderProgram_s,
    /// Backing storage: DVLB_ParseFile keeps pointers into this buffer.
    _data: Vec<u32>,
}

impl Program {
    fn load(bytes: &[u8]) -> Program {
        // shbin data must be 4-byte aligned for the parser, so copy it into a
        // u32 buffer rather than pointing at the byte slice.
        let mut data: Vec<u32> = bytes
            .chunks_exact(4)
            .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
            .collect();
        // libctru wants the size in 32-bit words, not bytes: passing bytes makes
        // the parser read past the binary.
        let dvlb = unsafe { ctru::DVLB_ParseFile(data.as_mut_ptr(), data.len() as u32) };
        assert!(!dvlb.is_null(), "failed to parse shader binary");
        let mut sp = ctru::shaderProgram_s {
            vertexShader: std::ptr::null_mut(),
            geometryShader: std::ptr::null_mut(),
            geoShaderInputPermutation: [0; 2],
            geoShaderInputStride: 0,
        };
        unsafe {
            let r = ctru::shaderProgramInit(&mut sp);
            assert!(r >= 0, "shaderProgramInit failed");
            let dvle = (*dvlb).DVLE;
            assert!(!dvle.is_null(), "shader binary has no DVLE");
            let r = ctru::shaderProgramSetVsh(&mut sp, dvle);
            assert!(r >= 0, "shaderProgramSetVsh failed");
        }
        Program {
            dvlb,
            sp,
            _data: data,
        }
    }

    /// Uniform register index of a named `.fvec` in the shader source. Never
    /// assume the declaration order survives assembly: ask the shader.
    fn uniform(&self, name: &str) -> i32 {
        let c = std::ffi::CString::new(name).expect("uniform name");
        let loc = unsafe { ctru::shaderInstanceGetUniformLocation(self.sp.vertexShader, c.as_ptr()) };
        assert!(loc >= 0, "uniform {name} missing from shader");
        loc as i32
    }
}

/// Resolved uniform locations for both programs.
struct Locs {
    mvp: i32,
    view: i32,
    fog: i32,
    fogcol: i32,
    proj: i32,
    texscale: i32,
}

impl Drop for Program {
    fn drop(&mut self) {
        unsafe {
            ctru::shaderProgramFree(&mut self.sp);
            ctru::DVLB_Free(self.dvlb);
        }
    }
}

pub struct Tex {
    pub tex: c3d::C3D_Tex,
    handle: *mut c_void,
}

impl Tex {
    /// A plain white 8x8 texture. Used by the rendering self-test, which must
    /// not depend on the atlas import path at all.
    fn blank() -> Tex {
        let mut tex: c3d::C3D_Tex = unsafe { std::mem::zeroed() };
        unsafe {
            assert!(c3d::C3D_TexInit(&mut tex, 8, 8, ctru::GPU_RGBA8), "blank texture");
            c3d::C3D_TexSetFilter(&mut tex, ctru::GPU_NEAREST, ctru::GPU_NEAREST);
            c3d::C3D_TexSetWrap(&mut tex, ctru::GPU_CLAMP_TO_EDGE, ctru::GPU_CLAMP_TO_EDGE);
        }
        Tex {
            tex,
            handle: std::ptr::null_mut(),
        }
    }

    fn load(bytes: &[u8]) -> Tex {
        let mut tex: c3d::C3D_Tex = unsafe { std::mem::zeroed() };
        let handle = unsafe {
            Tex3DS_TextureImport(
                bytes.as_ptr() as *const c_void,
                bytes.len(),
                &mut tex,
                std::ptr::null_mut(),
                false,
            )
        };
        assert!(!handle.is_null(), "failed to import texture");
        unsafe {
            c3d::C3D_TexSetFilter(
                &mut tex,
                ctru::GPU_NEAREST,
                ctru::GPU_NEAREST,
            );
            c3d::C3D_TexSetWrap(&mut tex, ctru::GPU_CLAMP_TO_EDGE, ctru::GPU_CLAMP_TO_EDGE);
        }
        Tex { tex, handle }
    }
}

impl Drop for Tex {
    fn drop(&mut self) {
        unsafe {
            if !self.handle.is_null() {
                Tex3DS_TextureFree(self.handle);
            }
            c3d::C3D_TexDelete(&mut self.tex);
        }
    }
}

#[derive(Default)]
pub struct FrameStats {
    /// Counters for the terrain projection path.
    pub proj_verts: u32,
    pub proj_drawn: u32,
    pub draws: u32,
    pub triangles: u32,
    pub sections: u32,
    /// Diagnostics: whether the frame and the render target were accepted.
    pub frame_ok: bool,
    pub target_ok: bool,
    /// Draws skipped because their vertex arena was full. Must stay 0.
    pub dropped: u32,
}

/// Triangle used by the rendering self-test (see `mode.txt`).
#[repr(C)]
#[derive(Clone, Copy)]
struct TriVert {
    x: f32,
    y: f32,
    z: f32,
    r: f32,
    g: f32,
    b: f32,
}

static TRI_VERTS: [TriVert; 3] = [
    TriVert { x: 200.0, y: 200.0, z: 0.5, r: 1.0, g: 0.0, b: 0.0 },
    TriVert { x: 100.0, y: 40.0, z: 0.5, r: 0.0, g: 1.0, b: 0.0 },
    TriVert { x: 300.0, y: 40.0, z: 0.5, r: 0.0, g: 0.0, b: 1.0 },
];

/// Plain interface projection, laid out for the framebuffer as the raw dumps
/// show it (converted at 90 degrees). The earlier 180-degree correction was a
/// misreading of a dump rotated the wrong way, and it mirrored the interface.
pub fn ui_ortho(w: f32, h: f32) -> c3d::C3D_Mtx {
    ui_ortho_screen(w, h, true)
}
/// The bottom panel is mounted the other way round from the top one, so its
/// tilt matrix needs the bottom-screen form. Using the top-screen form on both
/// left the whole lower interface upside down.
pub fn ui_ortho_bottom(w: f32, h: f32) -> c3d::C3D_Mtx {
    ui_ortho_screen(w, h, false)
}

fn ui_ortho_screen(w: f32, h: f32, top: bool) -> c3d::C3D_Mtx {
    let mut m: c3d::C3D_Mtx = unsafe { std::mem::zeroed() };
    unsafe {
        c3d::Mtx_OrthoTilt(&mut m, 0.0, w, 0.0, h, 0.0, 1.0, top);
        // `Mtx_OrthoTilt` lays the picture into this panel's rotated buffer the
        // other way round from how the panel scans it out, so everything — world
        // and interface alike — reached the screen mirrored left to right and
        // read backwards. Negating the horizontal axis is exactly that mirror.
        // The world pass derives its tilt from this same matrix, so one fix
        // covers both, and the dump reader applies the matching flip.
        let v = &mut m.r[0].__bindgen_anon_1;
        v.x = -v.x;
        v.y = -v.y;
        v.z = -v.z;
        v.w = -v.w;
    }
    m
}

pub struct Gfx {
    top: *mut c3d::C3D_RenderTarget,
    bottom: *mut c3d::C3D_RenderTarget,
    terrain: Program,
    flat: Program,
    tri: Program,
    tri_proj: i32,
    /// The self-test triangle's vertices, in linear memory so the GPU can read
    /// them without a cache flush.
    tri_buf: *mut u8,
    pub atlas: Tex,
    pub font: Tex,
    attr_terrain: c3d::C3D_AttrInfo,
    attr_flat: c3d::C3D_AttrInfo,
    attr_tri: c3d::C3D_AttrInfo,
    /// Vertex buffer bindings for the next draw. Like the attribute state this
    /// is handed to citro3d with `C3D_SetBufInfo`; writing through the pointer
    /// from `C3D_GetBufInfo` never reaches the GPU, leaving it with no vertices.
    buf: c3d::C3D_BufInfo,
    /// Per-frame vertex scratch for the flat pass, in linear (GPU-visible) memory.
    dyn_buf: *mut u8,
    dyn_cap: usize,
    dyn_used: usize,
    /// Separate scratch for the interface. Sharing the world arena let a heavy
    /// terrain frame exhaust it, after which every interface draw was silently
    /// dropped and the HUD vanished (a clear-coloured bottom screen).
    ui_buf: *mut u8,
    ui_cap: usize,
    ui_used: usize,
    pub stats: FrameStats,
    /// Column-major projection * view, used to project sections on the CPU.
    world_pv: [f32; 16],
    /// Camera position for the frame, used to depth-sort sections.
    world_eye: [f32; 3],
    /// Rows 0 and 1 of the interface's ortho-tilt matrix. The world is projected
    /// on the CPU, so it needs the same LCD rotation as the interface; without
    /// it the world is drawn 90 degrees out of step with the UI.
    /// Whether the current flat batch samples a texture.
    textured: bool,
    /// Colour for the plain pass to emit from the combiner constant, if any.
    /// The flat program's vertex colour output does not reach the TEV on this
    /// build (every MODULATE samples the atlas at full white), so an exact
    /// overlay colour has to come from the constant instead.
    plain_const: Option<u32>,
    /// What the command list already has set up: 1 = interface TEV, 2 = plain
    /// TEV (with `tev_const`), 3 = neither. Re-sending a TEV setup costs several
    /// GPU commands, more than the draw itself, and the same configuration is
    /// used by hundreds of draws in a row. Rebuilt per frame.
    tev_key: u8,
    tev_const: u32,
    /// 1 = terrain, 2 = flat, 3 = the minimal-triangle program.
    bound_prog: u8,
    /// The flat program's screen projection is the same for every liquid batch,
    /// so the pass is begun once per frame instead of once per section.
    flat_active: bool,
    /// True between a successful C3D_FrameBegin and C3D_FrameEnd. FrameEnd sets
    /// the GPU command buffer to NULL, so issuing a draw after a failed begin
    /// or a second end would hit libctru's `!gpuCmdBuf` svcBreak.
    frame_open: bool,
    /// Clip-space vertex buffer in linear memory, the only kind citro3d can
    /// hand to the GPU.
    proj_buf: *mut u8,
    proj_cap: usize,
    /// Rows of the matrix that turns a clip-space world vertex into the
    /// tilted panel's clip space, and rows of the view matrix, both kept for
    /// the GPU terrain pass.
    world_mvp: [[f32; 4]; 4],
    world_view: [[f32; 4]; 4],
    /// Draw the world through the terrain shader instead of projecting every
    /// vertex on the CPU. `cpuworld.txt` selects the old path for comparison.
    pub gpu_world: bool,
    /// Camera parameters for the GPU projection, set by the frame code.
    pub world_fov: f32,
    pub world_near: f32,
    pub world_far: f32,
    /// Depth testing for the GPU terrain pass; a probe switch while the
    /// projection's depth convention is being pinned down.
    pub world_depth: bool,
    /// Reused scratch for one section's projected triangles.
    scratch: Vec<FlatVertex>,
    /// projection * view, recomputed once per world pass.
    pv: c3d::C3D_Mtx,
    locs: Locs,
    clear_top: u32,
    clear_bottom: u32,
    /// One-line summary of the target and LCD geometry, written to the SD card
    /// diagnostics so a wrong size can be read back without a debugger.
    pub info: String,
    /// Size-classed free lists for section buffers. Reusing a freed block of the
    /// same class avoids fragmenting the linear heap, which on a 64 MB console
    /// is the difference between running for hours and failing after minutes.
    pool: [Vec<*mut u8>; CLASSES],
}

/// citro3d's `C3D_FVec` stores its components as `{w, z, y, x}`; build one from
/// the usual order so call sites stay readable.
pub fn fvec(x: f32, y: f32, z: f32, w: f32) -> c3d::C3D_FVec {
    c3d::C3D_FVec {
        __bindgen_anon_1: c3d::C3D_FVec__bindgen_ty_1 { w, z, y, x },
    }
}

/// Row `i` of a matrix as `[x, y, z, w]`.
/// Rows of a citro3d matrix, which is already row-major.
fn c3d_rows(m: &c3d::C3D_Mtx) -> [[f32; 4]; 4] {
    let mut r = [[0.0f32; 4]; 4];
    for i in 0..4 {
        r[i] = row(m, i);
    }
    r
}

/// Split a column-major 4x4 into rows, which is the form the shader's
/// `dp4` uniforms take.
fn rows_of(m: &[f32; 16]) -> [[f32; 4]; 4] {
    let mut r = [[0.0f32; 4]; 4];
    for i in 0..4 {
        for j in 0..4 {
            r[i][j] = m[j * 4 + i];
        }
    }
    r
}

fn mat_mul_rows(a: &[[f32; 4]; 4], b: &[[f32; 4]; 4]) -> [[f32; 4]; 4] {
    let mut o = [[0.0f32; 4]; 4];
    for i in 0..4 {
        for j in 0..4 {
            let mut s = 0.0;
            for k in 0..4 {
                s += a[i][k] * b[k][j];
            }
            o[i][j] = s;
        }
    }
    o
}

fn row(m: &c3d::C3D_Mtx, i: usize) -> [f32; 4] {
    unsafe {
        let v = m.r[i].__bindgen_anon_1;
        [v.x, v.y, v.z, v.w]
    }
}

/// 268111856 Hz system tick, the only clock the device needs.
pub fn ticks() -> u64 {
    unsafe { ctru::svcGetSystemTick() as u64 }
}

const NEAR_PLANE: f32 = 0.01;

/// One terrain vertex in clip space, kept through near-plane clipping.
#[derive(Clone, Copy)]
struct ClipVert {
    x: f32,
    y: f32,
    z: f32,
    w: f32,
    u: f32,
    v: f32,
    c: [u8; 4],
}

impl ClipVert {
    fn lerp(&self, o: &ClipVert, t: f32) -> ClipVert {
        let mix = |a: f32, b: f32| a + (b - a) * t;
        let mut c = [0u8; 4];
        for k in 0..4 {
            c[k] = (self.c[k] as f32 + (o.c[k] as f32 - self.c[k] as f32) * t) as u8;
        }
        ClipVert {
            x: mix(self.x, o.x),
            y: mix(self.y, o.y),
            z: mix(self.z, o.z),
            w: mix(self.w, o.w),
            u: mix(self.u, o.u),
            v: mix(self.v, o.v),
            c,
        }
    }
}

pub fn ticks_to_us(t: u64) -> u64 {
    t * 1_000_000 / 268_111_856
}

impl Gfx {
    /// `minimal` skips everything the render self-test does not need (the second
    /// target and the atlas import), so a bare triangle can be checked in
    /// isolation. See `mode.txt`.
    pub fn new(minimal: bool) -> Gfx {
        unsafe {
            let ok = c3d::C3D_Init(0x40000);
            assert!(ok, "C3D_Init failed");

            // The LCD framebuffers are stored rotated: 240 wide by 400 (or 320)
            // tall, which the *Tilt matrices account for. Passing the landscape
            // size here renders into a buffer the display transfer cannot show.
            let depth = c3d::C3D_DEPTHTYPE {
                __e: ctru::GPU_RB_DEPTH24_STENCIL8,
            };
            // Take the colour format from the LCD itself and use it for both the
            // render target and the transfer. Writing a format the transfer does
            // not expect (RGBA8 in, RGB8 out) makes the emulator squeeze the
            // image to 4/5 width and leave the rest black, so the two must match.
            let (top_rb, bot_rb) = (LCD_COLOR_FORMAT, LCD_COLOR_FORMAT);

            let top = c3d::C3D_RenderTargetCreate(
                TOP_H as i32,
                TOP_W as i32,
                top_rb as u8,
                depth,
            );
            let bottom = if minimal {
                std::ptr::null_mut()
            } else {
                c3d::C3D_RenderTargetCreate(
                    BOTTOM_H as i32,
                    BOTTOM_W as i32,
                    bot_rb as u8,
                    depth,
                )
            };
            assert!(!top.is_null(), "render target creation failed");
            assert!(minimal || !bottom.is_null(), "bottom render target creation failed");

            // In-format describes the colour buffer the GPU rendered into;
            // out-format is what the LCD's framebuffer expects. They are not
            // the same, and using one value for both corrupts the picture.
            let flags = 0u32 // GX_TRANSFER_FLIP_VERT(0)
                | (ctru::GX_TRANSFER_FMT_RGBA8 as u32) << 8 // GX_TRANSFER_IN_FORMAT
                | (ctru::GX_TRANSFER_FMT_RGB8 as u32) << 12 // GX_TRANSFER_OUT_FORMAT
                | ((ctru::GX_TRANSFER_SCALE_NO as u32) << 24);
            c3d::C3D_RenderTargetSetOutput(top, ctru::GFX_TOP, ctru::GFX_LEFT, flags);
            if !bottom.is_null() {
                c3d::C3D_RenderTargetSetOutput(bottom, ctru::GFX_BOTTOM, ctru::GFX_LEFT, flags);
            }

            let mut attr_terrain: c3d::C3D_AttrInfo = std::mem::zeroed();
            c3d::AttrInfo_Init(&mut attr_terrain);
            c3d::AttrInfo_AddLoader(&mut attr_terrain, 0, ctru::GPU_FLOAT as u8, 3);
            c3d::AttrInfo_AddLoader(&mut attr_terrain, 1, ctru::GPU_FLOAT as u8, 2);
            c3d::AttrInfo_AddLoader(&mut attr_terrain, 2, ctru::GPU_UNSIGNED_BYTE as u8, 4);

            let mut attr_flat: c3d::C3D_AttrInfo = std::mem::zeroed();
            c3d::AttrInfo_Init(&mut attr_flat);
            c3d::AttrInfo_AddLoader(&mut attr_flat, 0, ctru::GPU_FLOAT as u8, 2);
            c3d::AttrInfo_AddLoader(&mut attr_flat, 1, ctru::GPU_FLOAT as u8, 2);
            c3d::AttrInfo_AddLoader(&mut attr_flat, 2, ctru::GPU_UNSIGNED_BYTE as u8, 4);

            let mut attr_tri: c3d::C3D_AttrInfo = std::mem::zeroed();
            c3d::AttrInfo_Init(&mut attr_tri);
            c3d::AttrInfo_AddLoader(&mut attr_tri, 0, ctru::GPU_FLOAT as u8, 3);
            c3d::AttrInfo_AddLoader(&mut attr_tri, 1, ctru::GPU_FLOAT as u8, 3);

            if !minimal {
                c3d::C3D_CullFace(ctru::GPU_CULL_NONE);
                c3d::C3D_DepthTest(true, ctru::GPU_LEQUAL, ctru::GPU_WRITE_ALL);
            }

            // Terrain and interface share this arena. A frame of projected
            // terrain is over a megabyte (127k vertices at 20 bytes), so a
            // quarter-megabyte buffer silently dropped every section.
            // The interface needs a few hundred kilobytes even on a busy frame.
            // Four megabytes left the linear heap (about six on the original
            // 3DS) with almost nothing for terrain, so sections failed to
            // upload and the world had holes in it.
            let dyn_cap = 1024 * 1024;
            let dyn_buf = ctru::linearAlloc(dyn_cap) as *mut u8;
            assert!(!dyn_buf.is_null(), "failed to allocate the UI vertex buffer");
            // Interface geometry gets its own arena so terrain can never crowd
            // the HUD out of the shared one. A busy bottom panel is a few tens of
            // kilobytes, so 512 KB only starved the section cache: with the
            // linear heap full, new sections failed to upload and left holes in
            // the world (see-through patches where ground should be).
            let ui_cap = 128 * 1024;
            let ui_buf = ctru::linearAlloc(ui_cap) as *mut u8;
            assert!(!ui_buf.is_null(), "failed to allocate the interface buffer");
            // CPU-projected terrain vertices land here; one megabyte holds about
            // 43k vertices, and larger sections are drawn in chunks. The same
            // reserve applies as for the interface: 128 KB is several frames'
            // worth of clipped terrain.
            let proj_cap = 128 * 1024;
            let proj_buf = ctru::linearAlloc(proj_cap) as *mut u8;
            assert!(!proj_buf.is_null(), "failed to allocate the terrain buffer");

            let terrain = Program::load(include_bytes!("../assets/terrain.v.shbin"));
            let flat = Program::load(include_bytes!("../assets/flat.v.shbin"));
            let locs = Locs {
                mvp: terrain.uniform("mvp"),
                view: terrain.uniform("view"),
                fog: terrain.uniform("fog"),
                fogcol: terrain.uniform("fogcol"),
                proj: flat.uniform("proj"),
                texscale: flat.uniform("texscale"),
            };

            let tri = Program::load(include_bytes!("../assets/tri.v.shbin"));
            let tri_proj = tri.uniform("projection");

            let tri_buf = ctru::linearAlloc(std::mem::size_of_val(&TRI_VERTS)) as *mut u8;
            assert!(!tri_buf.is_null(), "failed to allocate the self-test triangle");
            std::ptr::copy_nonoverlapping(
                TRI_VERTS.as_ptr() as *const u8,
                tri_buf,
                std::mem::size_of_val(&TRI_VERTS),
            );
            ctru::GSPGPU_FlushDataCache(
                tri_buf as *const c_void,
                std::mem::size_of_val(&TRI_VERTS) as u32,
            );

            let mut lcd = [0u16; 2];
            let top_fb = ctru::gfxGetFramebuffer(ctru::GFX_TOP as u8, ctru::GFX_LEFT as u8, &mut lcd[0], &mut lcd[1]);
            let _ = top_fb;
            let mut blcd = [0u16; 2];
            let bot_fb = ctru::gfxGetFramebuffer(ctru::GFX_BOTTOM as u8, ctru::GFX_LEFT as u8, &mut blcd[0], &mut blcd[1]);
            let _ = bot_fb;
            let top_fb_cfg = (*top).frameBuf;
            let bot_fb_cfg = if bottom.is_null() {
                top_fb_cfg
            } else {
                (*bottom).frameBuf
            };
            let gap = bot_fb_cfg.colorBuf as usize - top_fb_cfg.colorBuf as usize;
            let top_need = c3d::C3D_CalcColorBufSize(
                top_fb_cfg.width as u32,
                top_fb_cfg.height as u32,
                top_fb_cfg.colorFmt as u8,
            ) as usize;
            let info = format!(
                "tgt top {}x{} cf{} df{} {:p}/{:p} | bot {}x{} cf{} df{} {:p}/{:p} | gap {} need {} | lcd top {:p} bot {:p} | {}x{}",
                top_fb_cfg.width,
                top_fb_cfg.height,
                top_fb_cfg.colorFmt as u32,
                top_fb_cfg.depthFmt as u32,
                top_fb_cfg.colorBuf,
                top_fb_cfg.depthBuf,
                bot_fb_cfg.width,
                bot_fb_cfg.height,
                bot_fb_cfg.colorFmt as u32,
                bot_fb_cfg.depthFmt as u32,
                bot_fb_cfg.colorBuf,
                bot_fb_cfg.depthBuf,
                gap,
                top_need,
                top_fb,
                bot_fb,
                lcd[0],
                lcd[1],
            );
            let atlas = if minimal {
                Tex::blank()
            } else {
                Tex::load(include_bytes!("../assets/atlas.t3x"))
            };
            let font = if minimal {
                Tex::blank()
            } else {
                Tex::load(include_bytes!("../assets/font.t3x"))
            };
            let info = format!(
                "{} | locs m{} v{} f{} fc{} p{} t{}",
                info,
                locs.mvp,
                locs.view,
                locs.fog,
                locs.fogcol,
                locs.proj,
                locs.texscale
            );
            let mut gfx = Gfx {
                top,
                bottom,
                terrain,
                flat,
                tri,
                tri_proj,
                tri_buf,
                locs,
                atlas,
                font,
                attr_terrain,
                attr_flat,
                attr_tri,
                buf: std::mem::zeroed(),
                dyn_buf,
                dyn_cap,
                dyn_used: 0,
                ui_buf,
                ui_cap,
                ui_used: 0,
                stats: FrameStats::default(),
                world_pv: [0.0; 16],
                world_eye: [0.0; 3],
                textured: true,
                plain_const: None,
                tev_key: 0,
                tev_const: 0,
                bound_prog: 0,
                flat_active: false,
                frame_open: false,
                proj_buf,
                proj_cap,
                world_mvp: [[0.0; 4]; 4],
                world_view: [[0.0; 4]; 4],
                gpu_world: !std::path::Path::new("sdmc:/3ds/craft3ds/cpuworld.txt").exists(),
                world_fov: 70.0f32.to_radians(),
                world_near: 0.05,
                world_far: 80.0,
                world_depth: !std::path::Path::new("sdmc:/3ds/craft3ds/nodepth.txt").exists(),
                scratch: Vec::with_capacity(4096),
                pv: c3d::C3D_Mtx { m: [0.0; 16] },
                clear_top: 0,
                clear_bottom: 0,
                info,
                pool: Default::default(),
            };
            gfx
        }
    }

    /// Returns false when the GPU refused a new frame. The caller must not
    /// draw anything in that case: there is no command buffer to draw into.
    pub fn begin_frame(&mut self, clear_top: u32, clear_bottom: u32) -> bool {
        self.stats = FrameStats::default();
        // The command list is rebuilt from scratch every frame, so the cached
        // pipeline state describes a list that no longer exists.
        self.tev_key = 0;
        self.bound_prog = 0;
        self.flat_active = false;
        // One allocation arena per frame. The GPU executes the whole frame's
        // command list at C3D_FrameEnd, not during the build, so a batch may
        // never reuse the memory of an earlier one: it would overwrite the
        // vertices the earlier draw is going to read.
        self.dyn_used = 0;
        self.ui_used = 0;
        unsafe {
            self.clear_top = clear_top;
            self.clear_bottom = clear_bottom;
            let started = c3d::C3D_FrameBegin(c3d::C3D_FRAME_SYNCDRAW);
            self.stats.frame_ok = started;
            self.frame_open = started;
            if !started {
                return false;
            }
            // Clear right before selecting the target, exactly as the citro3d
            // examples do: the clear applies to the target being drawn into.
            // The depth value is 24-bit fixed point: passing 0 clears depth to
            // 0.0, after which every LEQUAL fragment fails and the world
            // vanishes while the (always-passing) interface still draws.
            c3d::C3D_RenderTargetClear(self.top, c3d::C3D_CLEAR_ALL, clear_top, DEPTH_FAR);
            self.stats.target_ok = c3d::C3D_FrameDrawOn(self.top);
        }
        true
    }

    pub fn end_frame(&mut self) {
        if !self.frame_open {
            return;
        }
        self.frame_open = false;
        unsafe {
            c3d::C3D_FrameEnd(0);
        }
    }

    pub fn pv_dbg(&self) -> [f32; 16] {
        self.world_pv
    }

    pub fn draw_on_bottom(&mut self) {
        if self.bottom.is_null() {
            return;
        }
        unsafe {
            c3d::C3D_RenderTargetClear(self.bottom, c3d::C3D_CLEAR_ALL, self.clear_bottom, DEPTH_FAR);
            c3d::C3D_FrameDrawOn(self.bottom);
        }
    }

    /// Force the viewport and scissor citro3d derives from the current target.
    /// `C3D_FrameDrawOn` is supposed to do this; setting it by hand checks
    /// whether it actually did.
    pub fn force_viewport(&mut self, w: u32, h: u32) {
        unsafe {
            c3d::C3D_SetViewport(0, 0, w, h);
            c3d::C3D_SetScissor(ctru::GPU_SCISSOR_NORMAL, 0, 0, w, h);
        }
    }

    pub fn draw_on_top(&mut self) {
        unsafe {
            c3d::C3D_RenderTargetClear(self.top, c3d::C3D_CLEAR_ALL, self.clear_top, DEPTH_FAR);
            c3d::C3D_FrameDrawOn(self.top);
        }
    }

    /// Point citro3d at one vertex buffer for the next draw.
    /// One interleaved buffer holding position, uv and colour.
    ///
    /// The buffer number and permutation are the pair this renderer has always
    /// needed: registering the buffer as 3 and permuting the three attributes
    /// onto 0..2 draws, while making the two agree (buffer 0, permutation 0)
    /// leaves the screen with nothing but sky. Leave it alone.
    unsafe fn set_buffer(&mut self, data: *const c_void, stride: isize, count: i32, perm: u64) {
        c3d::BufInfo_Init(&mut self.buf);
        c3d::BufInfo_Add(&mut self.buf, data, stride, count, perm);
        c3d::C3D_SetBufInfo(&mut self.buf);
    }

    /// Bind one planar buffer per attribute. citro3d's permutation nibble `i`
    /// names the buffer feeding attribute `i`, so three buffers give 0x210 and
    /// no attribute offsets have to be derived at all.
    unsafe fn set_planar(&mut self, pos: *const c_void, uv: *const c_void, col: *const c_void) {
        c3d::BufInfo_Init(&mut self.buf);
        c3d::BufInfo_Add(&mut self.buf, pos, 4, 1, 0x0);
        c3d::BufInfo_Add(&mut self.buf, uv, 4, 1, 0x10);
        c3d::BufInfo_Add(&mut self.buf, col, 4, 1, 0x200);
        c3d::C3D_SetBufInfo(&mut self.buf);
    }

    /// Configure the attribute loaders citro3d uses for the next draws. citro3d
    /// keeps its own copy of this state, so it must be handed over with
    /// `C3D_SetAttrInfo` rather than by mutating `C3D_GetAttrInfo`.
    unsafe fn apply_terrain_attrs(&mut self) {
        c3d::C3D_SetAttrInfo(&mut self.attr_terrain);
    }

    unsafe fn apply_flat_attrs(&mut self) {
        c3d::C3D_SetAttrInfo(&mut self.attr_flat);
    }

    /// Exact port of the devkitPro `simple_tri` example. Kept as the reference
    /// path: if this does not draw, nothing else can.
    pub fn minimal_triangle(&mut self) {
        unsafe {
            c3d::C3D_BindProgram(&mut self.tri.sp);
            self.bound_prog = 3;
            c3d::C3D_SetAttrInfo(&mut self.attr_tri);

            let mut m: c3d::C3D_Mtx = std::mem::zeroed();
            c3d::Mtx_OrthoTilt(&mut m, 0.0, 400.0, 0.0, 240.0, 0.0, 1.0, true);
            c3d::C3D_FVUnifMtx4x4(ctru::GPU_VERTEX_SHADER, self.tri_proj, &m);


            // C3D_GetTexEnv returns the stage inside the command buffer, which
            // is what the example configures in place.
            let env = c3d::C3D_GetTexEnv(0);
            c3d::C3D_TexEnvInit(env);
            c3d::C3D_TexEnvSrc(env, 3, ctru::GPU_PRIMARY_COLOR, 0, 0);
            c3d::C3D_TexEnvFunc(env, 3, ctru::GPU_REPLACE);

            c3d::C3D_DepthTest(false, ctru::GPU_ALWAYS, 0);
            c3d::C3D_AlphaTest(false, ctru::GPU_ALWAYS, 0);

            self.set_buffer(self.tri_buf as *const c_void, 24, 2, 0x10);

            c3d::C3D_DrawArrays(ctru::GPU_TRIANGLES, 0, 3);
            self.stats.draws += 1;
        }
    }

    /// Layout probe: fill the screen and mark the four corners of the layout
    /// plus its centre with known colours. What lands on the LCD then maps
    /// layout coordinates to pixels with no guesswork. See `mode.txt`.
    pub fn layout_probe(&mut self, w: f32, h: f32, bg: [u8; 4]) {
        // Same projection as the interface, so the probe measures the path the
        // game actually draws through.
        let m = ui_ortho(w, h);
        // Textured path on purpose: this probe must exercise the same pipeline
        // as the interface, otherwise a passing probe proves nothing.
        self.flat_plain_begin(&m);
        let mut v: Vec<FlatVertex> = Vec::with_capacity(48);
        let mut quad = |x: f32, y: f32, w: f32, h: f32, c: [u8; 4]| {
            let p = |dx: f32, dy: f32| FlatVertex::new(x + dx, y + dy, 0.0, 0.0, c);
            v.extend_from_slice(&[
                p(0.0, 0.0),
                p(w, 0.0),
                p(0.0, h),
                p(w, 0.0),
                p(w, h),
                p(0.0, h),
            ]);
        };
        quad(0.0, 0.0, w, h, bg);
        quad(0.0, 0.0, 24.0, 24.0, [255, 0, 0, 255]);
        quad(w - 24.0, 0.0, 24.0, 24.0, [0, 255, 0, 255]);
        quad(0.0, h - 24.0, 24.0, 24.0, [0, 0, 255, 255]);
        quad(w - 24.0, h - 24.0, 24.0, 24.0, [255, 255, 0, 255]);
        quad(w * 0.5 - 8.0, h * 0.5 - 8.0, 16.0, 16.0, [255, 0, 255, 255]);
        self.draw_flat(&v, 0, false);
    }

    /// Texture colour, interface alpha. The interface supplies its own alpha
    /// per vertex (panels are translucent); taking alpha from the atlas instead
    /// makes every fill that samples a transparent texel disappear.
    /// Texture * vertex colour, configured in place on the stage inside the
    /// command buffer. A local C3D_TexEnv passed to C3D_SetTexEnv never reached
    /// the stage, which is why the textured pass ignored the vertex colour and
    /// every fill took the atlas tile's own colour.
    fn ui_tev(&mut self) {
        if self.tev_key == 1 {
            return;
        }
        self.tev_key = 1;
        unsafe {
            let env = c3d::C3D_GetTexEnv(0);
            c3d::C3D_TexEnvInit(env);
            c3d::C3D_TexEnvSrc(
                env,
                3, // C3D_Both
                ctru::GPU_TEXTURE0,
                ctru::GPU_PRIMARY_COLOR,
                ctru::GPU_PRIMARY_COLOR,
            );
            c3d::C3D_TexEnvFunc(env, 3, ctru::GPU_MODULATE);
        }
    }

    /// Vertex colour only, for batches that must not sample a texture.
    fn plain_tev(&mut self) {
        let key = self.plain_const.unwrap_or(0);
        if self.tev_key == 2 && self.tev_const == key {
            return;
        }
        self.tev_key = 2;
        self.tev_const = key;
        unsafe {
            let env = c3d::C3D_GetTexEnv(0);
            c3d::C3D_TexEnvInit(env);
            if let Some(color) = self.plain_const {
                c3d::C3D_TexEnvSrc(
                    env,
                    3,
                    ctru::GPU_CONSTANT,
                    ctru::GPU_CONSTANT,
                    ctru::GPU_CONSTANT,
                );
                c3d::C3D_TexEnvColor(env, color);
            } else {
                c3d::C3D_TexEnvSrc(env, 3, ctru::GPU_PRIMARY_COLOR, 0, 0);
            }
            c3d::C3D_TexEnvFunc(env, 3, ctru::GPU_REPLACE);
        }
    }

    /// Begin the world pass. Terrain goes through the flat program — the one
    /// that provably produces pixels here — with vertices already projected on
    /// the CPU, so the shader is handed an identity matrix.
    pub fn world_begin(&mut self, pv: &[f32; 16], eye: [f32; 3], dir: [f32; 3]) {
        self.world_eye = eye;
        unsafe {
            self.world_pv = *pv;
            // Build both halves of the camera with citro3d's own matrix code:
            // the game's matrices use the other storage convention, and mixing
            // the two silently transposed the world.
            let mut proj: c3d::C3D_Mtx = std::mem::zeroed();
            c3d::Mtx_PerspTilt(
                &mut proj,
                self.world_fov,
                TOP_W as f32 / TOP_H as f32,
                self.world_near,
                self.world_far,
                false,
            );
            let mut view: c3d::C3D_Mtx = std::mem::zeroed();
            let pos = fvec(eye[0], eye[1], eye[2], 1.0);
            let target = fvec(eye[0] + dir[0], eye[1] + dir[1], eye[2] + dir[2], 1.0);
            c3d::Mtx_LookAt(&mut view, pos, target, fvec(0.0, 1.0, 0.0, 0.0), false);
            let mut mvp: c3d::C3D_Mtx = std::mem::zeroed();
            c3d::Mtx_Multiply(&mut mvp, &proj, &view);
            self.world_mvp = c3d_rows(&mvp);
            self.world_view = c3d_rows(&view);
            // citro3d's projection left the depth row almost empty at these
            // near/far values (4e-4 against a distance row of ~1e2), so every
            // section wrote the same depth, LEQUAL let the last one drawn win,
            // and the underground sections painted over the surface: the near
            // ground showed caves. Rebuild the row from the distance row (row
            // 3, the clip w) so the near plane lands on depth 0 and the far
            // plane on 1. It has to be negative: the PICA clips z to [-w, 0]
            // and stores depth as -z/w, so a positive row puts every section
            // outside the clip volume and the whole world disappears.
            let d = self.world_mvp[3];
            let a = self.world_far / (self.world_far - self.world_near);
            let b = self.world_far * self.world_near / (self.world_near - self.world_far);
            self.world_mvp[2] = [-d[0] * a, -d[1] * a, -d[2] * a, -(d[3] * a + b)];
            if self.gpu_world {
                c3d::C3D_BindProgram(&mut self.terrain.sp);
                self.apply_terrain_attrs();
                self.ui_tev();
                c3d::C3D_TexBind(0, &mut self.atlas.tex);
                self.bound_prog = 1;
                // Vertex fog stays off: the shader mixes it into the vertex
                // colour and the TEV then multiplies by the texture, so fogged
                // ground was stone tinted with the sky rather than the sky
                // itself. The horizon is hazed in screen space instead (see
                // `draw_horizon_haze`).
                c3d::C3D_FVUnifSet(ctru::GPU_VERTEX_SHADER, self.locs.fog, 1.0e6, 1.0, 0.0, 0.0);
                c3d::C3D_FVUnifSet(ctru::GPU_VERTEX_SHADER, self.locs.fogcol, 1.0, 1.0, 1.0, 1.0);
                c3d::C3D_CullFace(ctru::GPU_CULL_NONE);
            }
        }
        // Entity boxes and the block highlight are pixel-projected, so leave
        // that pass ready. Terrain draws rebind the terrain program, hence the
        // reset: it has to be set up again before the first such batch.
        self.flat_world_begin();
        self.flat_active = false;
    }

    /// The flat pass for already-projected world geometry: pixel coordinates
    /// with the interface projection, the atlas, alpha blending and depth.
    /// Entity boxes and the block highlight come through here; liquids and
    /// plants instead use the terrain shader, whose depth they share with the
    /// land.
    pub fn flat_world_begin(&mut self) {
        self.flat_active = true;
        self.bound_prog = 2;
        unsafe {
            c3d::C3D_BindProgram(&mut self.flat.sp);
            self.apply_flat_attrs();
            self.ui_tev();
            c3d::C3D_TexBind(0, &mut self.atlas.tex);
            // Pixel coordinates, with the same interface matrix the HUD uses.
            // Feeding pixel coordinates through `world_tilt` instead collapsed
            // every box and liquid triangle onto a single point, because that
            // matrix is already a projection.
            let pm = ui_ortho(TOP_W as f32, TOP_H as f32);
            let base = self.locs.proj;
            for i in 0..4usize {
                let r = row(&pm, i);
                c3d::C3D_FVUnifSet(
                    ctru::GPU_VERTEX_SHADER,
                    base + i as i32,
                    r[0],
                    r[1],
                    r[2],
                    r[3],
                );
            }
            c3d::C3D_FVUnifSet(ctru::GPU_VERTEX_SHADER, self.locs.texscale, 1.0, 1.0, 1.0, 1.0);
            c3d::C3D_AlphaBlend(
                ctru::GPU_BLEND_ADD,
                ctru::GPU_BLEND_ADD,
                ctru::GPU_SRC_ALPHA,
                ctru::GPU_ONE_MINUS_SRC_ALPHA,
                ctru::GPU_ONE,
                ctru::GPU_ONE_MINUS_SRC_ALPHA,
            );
            c3d::C3D_DepthTest(true, ctru::GPU_LEQUAL, ctru::GPU_WRITE_ALL);
            c3d::C3D_AlphaTest(true, ctru::GPU_GEQUAL, 8);
            c3d::C3D_CullFace(ctru::GPU_CULL_NONE);
        }
    }

    /// Draw one batch of already-projected terrain triangles. Each section gets
    /// its own slice of the dynamic buffer, which is what stops one section
    /// from overwriting another's vertices before C3D_FrameEnd submits them.
    pub fn draw_world(&mut self, verts: &[FlatVertex], depth: f32) {
        self.draw_world_impl(verts, depth, false);
    }

    fn draw_world_impl(&mut self, verts: &[FlatVertex], depth: f32, plain: bool) {
        if verts.is_empty() {
            return;
        }
        let bytes = verts.len() * std::mem::size_of::<FlatVertex>();
        // 32-byte alignment at both ends of the flush: an unaligned range leaves
        // the tail of the batch in a stale GPU-side copy.
        let start = (self.dyn_used + 31) & !31;
        let flush = (bytes + 31) & !31;
        if start + flush > self.dyn_cap {
            return;
        }
        unsafe {
            let dst = self.dyn_buf.add(start);
            std::ptr::copy_nonoverlapping(verts.as_ptr() as *const u8, dst, bytes);
            let _ = ctru::GSPGPU_FlushDataCache(dst as *const c_void, flush as u32);
            self.set_buffer(
                dst as *const c_void,
                std::mem::size_of::<FlatVertex>() as isize,
                3,
                0x210,
            );
            c3d::C3D_TexBind(0, &mut self.atlas.tex);
            if plain {
                self.plain_tev();
            } else {
                self.ui_tev();
            }
            // The flat shader derives z from the projection's third row with
            // w forced to 1, i.e. a constant per draw: give each section its
            // own depth so the depth buffer orders them.
            c3d::C3D_FVUnifSet(
                ctru::GPU_VERTEX_SHADER,
                self.locs.proj + 2,
                0.0,
                0.0,
                0.0,
                depth,
            );
            c3d::C3D_DepthTest(true, ctru::GPU_LEQUAL, ctru::GPU_WRITE_ALL);
            c3d::C3D_AlphaTest(true, ctru::GPU_GEQUAL, 8);
            c3d::C3D_DrawArrays(ctru::GPU_TRIANGLES, 0, verts.len() as i32);
            self.stats.draws += 1;
            self.stats.triangles += (verts.len() / 3) as u32;
            self.stats.sections += 1;
            self.stats.proj_drawn += verts.len() as u32;
            self.dyn_used = start + flush;
        }
    }

    /// Project one section on the CPU, clip at the near plane, then draw.
    pub fn draw_section(&mut self, buf: &SectionBuf, origin: [f32; 3], transparent: bool) {
        // Liquids and plants: outward faces only. Plants are emitted front and
        // back by the mesher, so culling costs them nothing, and water is a
        // closed volume whose inside faces are exactly what used to paint the
        // six faces of the camera's own block across the screen when the eye
        // went under. Culling them is what lets the lake stay drawn while you
        // swim, instead of the pass being dropped altogether.
        unsafe {
            c3d::C3D_CullFace(if transparent {
                ctru::GPU_CULL_BACK_CCW
            } else {
                ctru::GPU_CULL_NONE
            });
        }
        if self.gpu_world && !transparent {
            self.draw_section_gpu(buf, origin, transparent);
            return;
        }
        self.draw_section_flat(buf, origin, false);
    }

    /// Project one section on the CPU, clip at the near plane, and hand the
    /// batch to the flat pass. Liquids go through here: the flat program, the
    /// same one that draws plants, boxes and the interface, renders their
    /// horizontal quads where the terrain shader drops them. The flat shader
    /// carries one depth per draw, so a liquid section is placed on the plane
    /// its surface sits on; other callers fall back to the section distance.
    pub fn draw_section_flat(&mut self, buf: &SectionBuf, origin: [f32; 3], surface: bool) {
        let icount = buf.icount;
        if icount == 0 {
            return;
        }
        // The citro3d MVP, in the same row layout the terrain shader gets. The
        // game's own matrix uses the other storage convention; feeding that to
        // this path threw every vertex thousands of pixels off screen.
        let mut mv = self.world_mvp;
        for r in 0..4usize {
            mv[r][3] += mv[r][0] * origin[0] + mv[r][1] * origin[1] + mv[r][2] * origin[2];
        }
        let mut out = std::mem::take(&mut self.scratch);
        out.clear();
        unsafe {
            let src = buf.pos as *const u8;
            let read = |i: usize| -> ClipVert {
                let v = src.add(i * 24) as *const u8;
                let px = *(v as *const f32);
                let py = *(v.add(4) as *const f32);
                let pz = *(v.add(8) as *const f32);
                let u = *(v.add(12) as *const f32);
                let vv = *(v.add(16) as *const f32);
                let mut c = [0u8; 4];
                std::ptr::copy_nonoverlapping(v.add(20), c.as_mut_ptr(), 4);
                ClipVert {
                    x: mv[0][0] * px + mv[0][1] * py + mv[0][2] * pz + mv[0][3],
                    y: mv[1][0] * px + mv[1][1] * py + mv[1][2] * pz + mv[1][3],
                    z: mv[2][0] * px + mv[2][1] * py + mv[2][2] * pz + mv[2][3],
                    w: mv[3][0] * px + mv[3][1] * py + mv[3][2] * pz + mv[3][3],
                    u,
                    v: vv,
                    c,
                }
            };
            let total = icount as usize;
            let mut t = 0usize;
            while t + 3 <= total {
                let tri = [read(t), read(t + 1), read(t + 2)];
                t += 3;
                let mut poly = [tri[0]; 4];
                let mut pn = 0usize;
                for k in 0..3usize {
                    let cur = tri[k];
                    let nxt = tri[(k + 1) % 3];
                    let cin = cur.w >= NEAR_PLANE;
                    let nin = nxt.w >= NEAR_PLANE;
                    if cin {
                        poly[pn] = cur;
                        pn += 1;
                    }
                    if cin != nin {
                        let f = (NEAR_PLANE - cur.w) / (nxt.w - cur.w);
                        poly[pn] = cur.lerp(&nxt, f);
                        pn += 1;
                    }
                }
                let mut j = 1usize;
                while j + 1 < pn {
                    for k in [0usize, j, j + 1] {
                        let v = &poly[k];
                        // 400x240 pixels: the flat pass puts them through
                        // Mtx_OrthoTilt, which is what rotates them onto the
                        // panel. Tilting them here as well put every liquid
                        // section off screen.
                        // Same pixel placement as `project_world`: the tilt
                        // matrix that entity boxes and the block highlight go
                        // through. Building a separate ortho here put liquids on
                        // the opposite side of the frame from their own shore,
                        // so water painted the sky and the beach stayed dry.
                        let pos = self.pixel_from_clip(v.x, v.y, v.w);
                        out.push(FlatVertex {
                            pos,
                            uv: [v.u, v.v],
                            color: v.c,
                        });
                    }
                    j += 1;
                }
            }
        }
        self.stats.proj_verts += out.len() as u32;
        let depth = if surface {
            // The batch gets one depth, so anchor it to the highest vertex:
            // that is the liquid's own surface. Using the section's top instead
            // put lava, which fills only the bottom of its section, up to 13
            // blocks in front of the terrain and painted it over the ground.
            let mut surface_y = 0.0f32;
            for i in 0..buf.icount {
                let y = unsafe { *(buf.pos as *const f32).add(i * 6 + 1) };
                surface_y = surface_y.max(y);
            }
            let c = [origin[0] + 8.0, origin[1] + surface_y, origin[2] + 8.0];
            let m = self.world_mvp;
            let cw = m[3][0] * c[0] + m[3][1] * c[1] + m[3][2] * c[2] + m[3][3];
            let cz = m[2][0] * c[0] + m[2][1] * c[1] + m[2][2] * c[2] + m[2][3];
            // citro3d's projection already puts clip z in 0..1, which is what
            // the depth buffer stores; the -1..1 convention clipped every
            // liquid batch at negative z.
            if cw.abs() > 1e-6 {
                (-cz / cw).clamp(0.0, 1.0)
            } else {
                0.999
            }
        } else {
            let (ex, ey, ez) = (
                self.world_eye[0] - (origin[0] + 8.0),
                self.world_eye[1] - (origin[1] + 8.0),
                self.world_eye[2] - (origin[2] + 8.0),
            );
            ((ex * ex + ey * ey + ez * ez).sqrt() / 96.0).clamp(0.0, 1.0)
        };
        // Vertices already carry the tilt, exactly like the entity boxes, so the
        // pass draws with the identity matrix `world_begin` installed. Beginning
        // a fresh projection here used to leave the boxes that follow sharing it,
        // which placed every mob somewhere other than its body.
        if !self.flat_active {
            self.flat_world_begin();
        }
        self.draw_world(&out, depth);
        self.scratch = out;
    }

    /// Draw one section straight from its uploaded buffer, letting the terrain
    /// shader apply the transform the CPU path used to do per vertex.
    /// Begin a terrain pass: everything a section draw needs that does not
    /// change between sections. `draw_section_gpu` used to repeat all of it for
    /// every section, though none of it varies from one section to the next.
    pub fn terrain_pass_begin(&mut self) {
        unsafe {
            c3d::C3D_BindProgram(&mut self.terrain.sp);
            self.apply_terrain_attrs();
            c3d::C3D_TexBind(0, &mut self.atlas.tex);
            self.ui_tev();
            // The second pass is liquids and plants, and it is drawn solid:
            // no blending, depth written. A water tile is only 60% opaque, so
            // blending it let the pond bed show through and a lake read as a
            // hole with a lid. Plants survive on the alpha test alone.
            c3d::C3D_AlphaTest(true, ctru::GPU_GEQUAL, 8);
            c3d::C3D_AlphaBlend(
                ctru::GPU_BLEND_ADD,
                ctru::GPU_BLEND_ADD,
                ctru::GPU_ONE,
                ctru::GPU_ZERO,
                ctru::GPU_ONE,
                ctru::GPU_ZERO,
            );
            c3d::C3D_DepthTest(self.world_depth, ctru::GPU_LEQUAL, ctru::GPU_WRITE_ALL);
        }
        self.bound_prog = 1;
        self.flat_active = false;
    }

    pub fn draw_section_gpu(&mut self, buf: &SectionBuf, origin: [f32; 3], _transparent: bool) {
        if buf.icount == 0 {
            return;
        }
        let mut m = self.world_mvp;
        let mut v = self.world_view;
        for i in 0..4 {
            m[i][3] += m[i][0] * origin[0] + m[i][1] * origin[1] + m[i][2] * origin[2];
            v[i][3] += v[i][0] * origin[0] + v[i][1] * origin[1] + v[i][2] * origin[2];
        }
        unsafe {
            if self.bound_prog != 1 {
                c3d::C3D_BindProgram(&mut self.terrain.sp);
                self.apply_terrain_attrs();
                c3d::C3D_TexBind(0, &mut self.atlas.tex);
                self.ui_tev();
                c3d::C3D_AlphaTest(true, ctru::GPU_GEQUAL, 8);
                c3d::C3D_AlphaBlend(
                    ctru::GPU_BLEND_ADD,
                    ctru::GPU_BLEND_ADD,
                    ctru::GPU_ONE,
                    ctru::GPU_ZERO,
                    ctru::GPU_ONE,
                    ctru::GPU_ZERO,
                );
                c3d::C3D_DepthTest(self.world_depth, ctru::GPU_LEQUAL, ctru::GPU_WRITE_ALL);
                self.bound_prog = 1;
            }
            for i in 0..4usize {
                let r = m[i];
                c3d::C3D_FVUnifSet(ctru::GPU_VERTEX_SHADER, self.locs.mvp + i as i32, r[0], r[1], r[2], r[3]);
                let r = v[i];
                c3d::C3D_FVUnifSet(ctru::GPU_VERTEX_SHADER, self.locs.view + i as i32, r[0], r[1], r[2], r[3]);
            }
            self.set_buffer(buf.pos as *const c_void, 24, 3, 0x210);
            c3d::C3D_DrawArrays(ctru::GPU_TRIANGLES, 0, buf.icount as i32);
            self.stats.draws += 1;
            self.stats.triangles += (buf.icount / 3) as u32;
            self.stats.sections += 1;
            self.stats.proj_drawn += buf.icount as u32;
        }
    }

    /// Choose solid or translucent terrain state and bind the program.
    unsafe fn terrain_state(&mut self, blended: bool) {
        c3d::C3D_BindProgram(&mut self.terrain.sp);
        self.apply_terrain_attrs();
        c3d::C3D_TexBind(0, &mut self.atlas.tex);
        self.ui_tev();
        c3d::C3D_AlphaTest(true, ctru::GPU_GEQUAL, 8);
        if blended {
            // Liquids: the pass gives every fragment the water alpha, so the
            // lake bed and the shoreline stay visible through it, and nothing
            // translucent writes depth (the pass is already sorted far to near).
            c3d::C3D_AlphaBlend(
                ctru::GPU_BLEND_ADD,
                ctru::GPU_BLEND_ADD,
                ctru::GPU_SRC_ALPHA,
                ctru::GPU_ONE_MINUS_SRC_ALPHA,
                ctru::GPU_ONE,
                ctru::GPU_ONE_MINUS_SRC_ALPHA,
            );
            // Colour only: a depth write mask of 0 is not "none", it makes the
            // whole draw vanish, which is what kept every liquid and the
            // horizon haze off the screen.
            c3d::C3D_DepthTest(self.world_depth, ctru::GPU_LEQUAL, ctru::GPU_WRITE_COLOR);
        } else {
            c3d::C3D_AlphaBlend(
                ctru::GPU_BLEND_ADD,
                ctru::GPU_BLEND_ADD,
                ctru::GPU_ONE,
                ctru::GPU_ZERO,
                ctru::GPU_ONE,
                ctru::GPU_ZERO,
            );
            c3d::C3D_DepthTest(self.world_depth, ctru::GPU_LEQUAL, ctru::GPU_WRITE_ALL);
        }
        self.bound_prog = 1;
        self.flat_active = false;
    }

    /// Begin the liquid pass: the land's own program and depth, translucent.
    ///
    /// The atlas water tile is opaque, so the translucency has to come from the
    /// combiner: the texture is modulated by white at 60% alpha, which leaves
    /// the colour alone and gives every water fragment an alpha the blend can
    /// use. Without it a lake is a solid blue lid over its own bed.
    pub fn terrain_liquid_pass_begin(&mut self) {
        unsafe {
            self.terrain_state(true);
            let env = c3d::C3D_GetTexEnv(0);
            c3d::C3D_TexEnvInit(env);
            // 1 = RGB, 2 = alpha. The colour keeps the atlas tile, but the
            // alpha comes from the constant alone. Modulating both multiplied
            // the water tile's own 0.6 alpha by the pass's 0.6 and left only
            // 0.36 of blue, so lakes looked pale and washed out.
            c3d::C3D_TexEnvSrc(env, 1, ctru::GPU_TEXTURE0, ctru::GPU_CONSTANT, 0);
            c3d::C3D_TexEnvFunc(env, 1, ctru::GPU_MODULATE);
            c3d::C3D_TexEnvSrc(env, 2, ctru::GPU_CONSTANT, 0, 0);
            c3d::C3D_TexEnvFunc(env, 2, ctru::GPU_REPLACE);
            c3d::C3D_TexEnvColor(env, (0x99u32 << 24) | 0x00FF_FFFF);
            // Not the interface combiner any more: the next terrain draw has to
            // put its own TEV back, so mark the cache as something else.
            self.tev_key = 3;
        }
    }

    /// Draw terrain-format vertices (the section vertex layout) with the
    /// terrain program. Entities and the block highlight come through here so
    /// their depth is the depth the land wrote, and a hillside hides them.
    pub fn draw_terrain_verts(&mut self, verts: &[Vertex], origin: [f32; 3], blended: bool) {
        if verts.is_empty() {
            return;
        }
        let bytes = verts.len() * std::mem::size_of::<Vertex>();
        let start = (self.dyn_used + 31) & !31;
        let flush = (bytes + 31) & !31;
        if start + flush > self.dyn_cap {
            return;
        }
        let mut m = self.world_mvp;
        let mut v = self.world_view;
        for i in 0..4 {
            m[i][3] += m[i][0] * origin[0] + m[i][1] * origin[1] + m[i][2] * origin[2];
            v[i][3] += v[i][0] * origin[0] + v[i][1] * origin[1] + v[i][2] * origin[2];
        }
        unsafe {
            let dst = self.dyn_buf.add(start);
            std::ptr::copy_nonoverlapping(verts.as_ptr() as *const u8, dst, bytes);
            let _ = ctru::GSPGPU_FlushDataCache(dst as *const c_void, flush as u32);
            self.set_buffer(dst as *const c_void, 24, 3, 0x210);
            self.terrain_state(blended);
            for i in 0..4usize {
                let r = m[i];
                c3d::C3D_FVUnifSet(
                    ctru::GPU_VERTEX_SHADER,
                    self.locs.mvp + i as i32,
                    r[0],
                    r[1],
                    r[2],
                    r[3],
                );
                let r = v[i];
                c3d::C3D_FVUnifSet(
                    ctru::GPU_VERTEX_SHADER,
                    self.locs.view + i as i32,
                    r[0],
                    r[1],
                    r[2],
                    r[3],
                );
            }
            c3d::C3D_DrawArrays(ctru::GPU_TRIANGLES, 0, verts.len() as i32);
            self.stats.draws += 1;
            self.stats.triangles += (verts.len() / 3) as u32;
            self.dyn_used = start + flush;
        }
    }

    /// Turn clip-space x/y/w into the pixel coordinates a flat batch expects.
    /// One function for terrain-projected liquids, entity boxes and the block
    /// highlight, so they cannot drift apart again.
    fn pixel_from_clip(&self, cx: f32, cy: f32, cw: f32) -> [f32; 2] {
        let iw = 1.0 / cw;
        let x = cx * iw;
        let y = cy * iw;
        let px = (x * 0.5 + 0.5) * TOP_W as f32;
        let py = (0.5 - y * 0.5) * TOP_H as f32;
        [px, py]
    }

    /// Project one world-space point all the way to a framebuffer pixel: the
    /// same NDC -> 400x240 pixel -> LCD tilt path the chunk mesher uses.
    /// Batches built outside the mesher (entity boxes, the block highlight)
    /// need this; the flat program only has room for two coordinates, so
    /// handing it a world position would drop z and smear the box over the
    /// screen.
    pub fn project_world(&self, p: [f32; 3]) -> Option<[f32; 2]> {
        let m = self.world_pv;
        let cx = m[0] * p[0] + m[4] * p[1] + m[8] * p[2] + m[12];
        let cy = m[1] * p[0] + m[5] * p[1] + m[9] * p[2] + m[13];
        let cw = m[3] * p[0] + m[7] * p[1] + m[11] * p[2] + m[15];
        if cw < NEAR_PLANE {
            return None;
        }
        Some(self.pixel_from_clip(cx, cy, cw))
    }

    /// Begin the flat (float vertex) pass with a projection matrix.
    pub fn flat_begin(&mut self, projection: &c3d::C3D_Mtx) {
        self.plain_const = None;
        self.flat_begin_impl(projection, true);
    }

    /// Same pass, but ignoring the texture entirely: v0 * colour only. Used for
    /// solid geometry such as entity boxes, which must not depend on the atlas.
    pub fn flat_plain_begin(&mut self, projection: &c3d::C3D_Mtx) {
        self.plain_const = None;
        self.flat_begin_impl(projection, false);
    }

    /// Plain pass that emits one exact colour from the combiner constant rather
    /// than the vertex colour. See `plain_const`. `rgba` is in ordinary byte
    /// order; the constant register itself is packed 0xAABBGGRR, so passing the
    /// word straight through would swap red and blue and put the alpha in red.
    pub fn flat_plain_begin_const(&mut self, projection: &c3d::C3D_Mtx, rgba: [u8; 4]) {
        self.plain_const = Some(
            (rgba[3] as u32) << 24
                | (rgba[2] as u32) << 16
                | (rgba[1] as u32) << 8
                | rgba[0] as u32,
        );
        self.flat_begin_impl(projection, false);
    }

    fn flat_begin_impl(&mut self, projection: &c3d::C3D_Mtx, textured: bool) {
        self.bound_prog = 2;
        self.flat_active = true;
        unsafe {
            // Interface and entity draws are not part of the world: fogging
            // them by depth would tint the hotbar and the boxes.
            c3d::C3D_FogGasMode(ctru::GPU_NO_FOG, ctru::GPU_PLAIN_DENSITY, false);
            c3d::C3D_BindProgram(&mut self.flat.sp);
            self.apply_flat_attrs();
            self.textured = textured;
            if textured {
                self.ui_tev();
            } else {
                self.plain_tev();
            }
            let base = self.locs.proj;
            for i in 0..4usize {
                let r = row(projection, i);
                c3d::C3D_FVUnifSet(ctru::GPU_VERTEX_SHADER, base + i as i32, r[0], r[1], r[2], r[3]);
            }
            c3d::C3D_FVUnifSet(ctru::GPU_VERTEX_SHADER, self.locs.texscale, 1.0, 1.0, 1.0, 1.0);
            c3d::C3D_AlphaBlend(
                ctru::GPU_BLEND_ADD,
                ctru::GPU_BLEND_ADD,
                ctru::GPU_SRC_ALPHA,
                ctru::GPU_ONE_MINUS_SRC_ALPHA,
                ctru::GPU_ONE,
                ctru::GPU_ONE_MINUS_SRC_ALPHA,
            );
            c3d::C3D_DepthTest(false, ctru::GPU_ALWAYS, ctru::GPU_WRITE_ALL);
            c3d::C3D_AlphaTest(false, ctru::GPU_ALWAYS, 0);
            c3d::C3D_CullFace(ctru::GPU_CULL_NONE);
        }
    }

    pub fn draw_flat(&mut self, verts: &[FlatVertex], tex: u8, depth_test: bool) {
        if verts.is_empty() {
            return;
        }
        let bytes = verts.len() * std::mem::size_of::<FlatVertex>();
        // Aligned like the world arena: a flush whose ends are not 0x20-aligned
        // leaves the tail of the batch stale on the GPU side.
        let start = (self.ui_used + 31) & !31;
        let flush = (bytes + 31) & !31;
        if start + flush > self.ui_cap {
            self.stats.dropped += 1;
            return;
        }
        unsafe {
            let dst = self.ui_buf.add(start);
            std::ptr::copy_nonoverlapping(
                verts.as_ptr() as *const u8,
                dst,
                bytes,
            );
            ctru::GSPGPU_FlushDataCache(dst as *const c_void, flush as u32);

            self.set_buffer(
                dst as *const c_void,
                std::mem::size_of::<FlatVertex>() as isize,
                3,
                0x210,
            );
            let t = if tex == 1 { &mut self.font.tex } else { &mut self.atlas.tex };
            c3d::C3D_TexBind(0, t);
            if self.textured {
                self.ui_tev();
            } else {
                self.plain_tev();
            }
            if depth_test {
                c3d::C3D_DepthTest(true, ctru::GPU_LEQUAL, ctru::GPU_WRITE_ALL);
            } else {
                // Overlay: always pass. The write mask must be a valid value —
                // passing 0 here makes the draw vanish entirely — and the
                // target needs a depth buffer for the test to be enabled at all.
                c3d::C3D_DepthTest(true, ctru::GPU_ALWAYS, ctru::GPU_WRITE_ALL);
            }
            c3d::C3D_DrawArrays(ctru::GPU_TRIANGLES, 0, verts.len() as i32);
            self.stats.draws += 1;
            self.stats.triangles += (verts.len() / 3) as u32;
            self.ui_used = start + flush;
        }
    }

    pub fn free_section(&mut self, buf: SectionBuf) {
        self.free_section_buffer(buf.base, buf.class);
    }

    fn free_section_buffer(&mut self, ptr: *mut u8, class: usize) {
        if ptr.is_null() {
            return;
        }
        // Recycle a couple of buffers per size class, but do not let the pool
        // hoard memory: a section that changes size would strand its old
        // buffer forever and starve later uploads.
        if class < CLASSES && self.pool[class].len() < 2 {
            self.pool[class].push(ptr);
            return;
        }
        unsafe { ctru::linearFree(ptr as *mut c_void) }
    }

    /// Return every recycled buffer to the system, for when an upload ran out
    /// of linear memory and the pooled buffers are the cheapest memory to get
    /// back.
    pub fn compact_pools(&mut self) {
        for class in 0..CLASSES {
            while let Some(p) = self.pool[class].pop() {
                unsafe { ctru::linearFree(p as *mut c_void) }
            }
        }
    }

    pub fn alloc_section_buffer(&mut self, size: usize) -> *mut u8 {
        if size == 0 {
            return std::ptr::null_mut();
        }
        let class = size_class(size);
        if let Some(p) = self.pool[class].pop() {
            return p;
        }
        // Keep a reserve: a section that cannot be uploaded stays dirty and is
        // retried next frame rather than starving the rest of the game.
        let want = class_bytes(class) as u32;
        if unsafe { ctru::linearSpaceFree() } < want + 256 * 1024 {
            return std::ptr::null_mut();
        }
        unsafe { ctru::linearAlloc(want as usize) as *mut u8 }
    }
}

/// Section buffers are handed out in power-of-two classes from 4 KB to 1 MB.
const CLASS_MIN: usize = 4096;
const CLASSES: usize = 9;

fn size_class(size: usize) -> usize {
    let mut c = 0;
    while c + 1 < CLASSES && (CLASS_MIN << c) < size {
        c += 1;
    }
    c
}

fn class_bytes(class: usize) -> usize {
    CLASS_MIN << class
}

/// Copy a mesh into linear memory as a plain triangle list.
///
/// The indices are expanded here rather than handed to `C3D_DrawElements`: on
/// this target an indexed draw produced no fragments at all while the same
/// vertices drawn unindexed render correctly, so the sections are stored in
/// draw order and issued with `C3D_DrawArrays`.
pub fn upload_mesh(
    gfx: &mut Gfx,
    verts: &[Vertex],
    indices: &[u16],
    liquid: bool,
) -> Option<SectionBuf> {
    let n = if indices.is_empty() {
        verts.len()
    } else {
        indices.len()
    };
    let vbytes = n * std::mem::size_of::<Vertex>();
    // 32 bytes of lead-in, and a 32-byte aligned size: GSPGPU_FlushDataCache
    // wants both ends aligned to 0x20, and a range that is not gets the tail of
    // the buffer served from a stale GPU-side copy. The RAM then holds the right
    // vertices while the screen shows pieces of whatever mesh last used that
    // memory: stray wedges of another tile lying on the grass, even though the
    // buffer compares byte for byte with a fresh CPU build of the same section.
    // The lead-in also keeps the vertices off the PICA window base at offset 0,
    // where they are not the same memory.
    const LEAD_IN: usize = 32;
    let total = (vbytes + LEAD_IN + 31) & !31;
    let class = size_class(total);
    // A mesh bigger than the largest class would be copied past the end of its
    // allocation and corrupt whatever linear memory follows it, which is usually
    // another section's vertices: the screen then shows that section's geometry
    // stretched into stray triangles over the view. Never exceed the class.
    if total > class_bytes(class) {
        return None;
    }
    let base = gfx.alloc_section_buffer(total);
    if base.is_null() {
        return None;
    }
    unsafe {
        let p = base;
        let dst = p.add(LEAD_IN) as *mut Vertex;
        if indices.is_empty() {
            // Already a plain triangle list: copy straight through.
            std::ptr::copy_nonoverlapping(verts.as_ptr(), dst, verts.len());
        } else {
            for (i, idx) in indices.iter().enumerate() {
                *dst.add(i) = verts[*idx as usize];
            }
        }
        let used = (LEAD_IN + indices.len().max(verts.len()) * std::mem::size_of::<Vertex>() + 31)
            & !31;
        ctru::GSPGPU_FlushDataCache(p as *const c_void, used as u32);
        Some(SectionBuf {
            base: p,
            indices: p,
            pos: p.add(LEAD_IN),
            uv: p.add(LEAD_IN + 12),
            col: p.add(LEAD_IN + 20),
            icount: n,
            liquid,
            class,
        })
    }
}

pub struct SectionBuf {
    /// This mesh holds liquid faces; the renderer draws it on the flat path.
    pub liquid: bool,
    base: *mut u8,
    pub indices: *mut u8,
    pub pos: *mut u8,
    pub uv: *mut u8,
    pub col: *mut u8,
    pub icount: usize,
    class: usize,
}

impl SectionBuf {
    /// Bytes this section holds in the linear heap: its size class, which is
    /// what the allocation really costs, not the length of the mesh.
    pub fn bytes(&self) -> usize {
        class_bytes(self.class)
    }
}
