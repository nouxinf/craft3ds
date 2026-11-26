//! Reference: the citro3d-rs "hello triangle" example, kept only to check that
//! this machine's emulator setup can render at all.

#![feature(allocator_api)]

use citro3d::math::{AspectRatio, ClipPlanes, Matrix4, Projection, StereoDisplacement};
use citro3d::render::{ClearFlags, Frame, ScreenTarget, Target};
use citro3d::texenv;
use citro3d::{attrib, buffer, shader};
use ctru::prelude::*;
use ctru::services::gfx::{RawFrameBuffer, Screen, TopScreen3D};

#[repr(C)]
#[derive(Copy, Clone)]
struct Vec3 {
    x: f32,
    y: f32,
    z: f32,
}

impl Vec3 {
    const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }
}

#[repr(C)]
#[derive(Copy, Clone)]
struct Vertex {
    pos: Vec3,
    color: Vec3,
}

static VERTICES: &[Vertex] = &[
    Vertex { pos: Vec3::new(0.0, 0.5, -3.0), color: Vec3::new(1.0, 0.0, 0.0) },
    Vertex { pos: Vec3::new(-0.5, -0.5, -3.0), color: Vec3::new(0.0, 1.0, 0.0) },
    Vertex { pos: Vec3::new(0.5, -0.5, -3.0), color: Vec3::new(0.0, 0.0, 1.0) },
];

static SHADER_BYTES: &[u8] = include_bytes!("assets/vshader.shbin");
/// The game's self-test shader: clip-space positions, colour from v1, no
/// uniforms at all.
static GAME_SHADER: &[u8] = include_bytes!("../../../crates/craft3ds/assets/tri.v.shbin");
/// The game's 2D interface shader, tested on the bottom screen.
static FLAT_SHADER: &[u8] = include_bytes!("../../../crates/craft3ds/assets/flat.v.shbin");
const CLEAR_COLOR: u32 = 0x68_B0_D8_FF;

/// Vertex layout for the raw (game) path: clip-space position and colour.
#[repr(C)]
#[derive(Copy, Clone)]
struct RawVert {
    x: f32,
    y: f32,
    z: f32,
    r: f32,
    g: f32,
    b: f32,
}

static RAW_VERTS: [RawVert; 3] = [
    RawVert { x: 200.0, y: 200.0, z: 0.5, r: 1.0, g: 0.0, b: 0.0 },
    RawVert { x: 100.0, y: 40.0, z: 0.5, r: 0.0, g: 1.0, b: 0.0 },
    RawVert { x: 300.0, y: 40.0, z: 0.5, r: 0.0, g: 0.0, b: 1.0 },
];

/// One interface vertex: float position, float uv, byte colour (20 bytes).
#[repr(C)]
#[derive(Copy, Clone)]
struct UiVert {
    x: f32,
    y: f32,
    u: f32,
    v: f32,
    c: [u8; 4],
}

static UI_VERTS: [UiVert; 6] = [
    UiVert { x: 60.0, y: 40.0, u: 0.5, v: 0.5, c: [255, 255, 0, 255] },
    UiVert { x: 180.0, y: 40.0, u: 0.5, v: 0.5, c: [255, 255, 0, 255] },
    UiVert { x: 180.0, y: 160.0, u: 0.5, v: 0.5, c: [255, 255, 0, 255] },
    UiVert { x: 60.0, y: 40.0, u: 0.5, v: 0.5, c: [255, 255, 0, 255] },
    UiVert { x: 180.0, y: 160.0, u: 0.5, v: 0.5, c: [255, 255, 0, 255] },
    UiVert { x: 60.0, y: 160.0, u: 0.5, v: 0.5, c: [255, 255, 0, 255] },
];

/// The game's 2D interface path, reduced to one quad.
struct FlatProgram {
    dvlb: *mut ctru_sys::DVLB_s,
    sp: ctru_sys::shaderProgram_s,
    _data: Vec<u32>,
    proj_loc: i32,
    attr: citro3d_sys::C3D_AttrInfo,
    buf: citro3d_sys::C3D_BufInfo,
    vbo: *mut u8,
}

impl FlatProgram {
    fn new() -> FlatProgram {
        let mut data: Vec<u32> = FLAT_SHADER
            .chunks_exact(4)
            .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
            .collect();
        unsafe {
            let dvlb = ctru_sys::DVLB_ParseFile(data.as_mut_ptr(), (data.len() * 4) as u32);
            assert!(!dvlb.is_null(), "bad flat dvlb");
            let mut sp: ctru_sys::shaderProgram_s = std::mem::zeroed();
            assert!(ctru_sys::shaderProgramInit(&mut sp) >= 0, "init flat sp");
            assert!(
                ctru_sys::shaderProgramSetVsh(&mut sp, (*dvlb).DVLE) >= 0,
                "set flat vsh"
            );

            let mut attr: citro3d_sys::C3D_AttrInfo = std::mem::zeroed();
            citro3d_sys::AttrInfo_Init(&mut attr);
            citro3d_sys::AttrInfo_AddLoader(&mut attr, 0, ctru_sys::GPU_FLOAT as u8, 2);
            citro3d_sys::AttrInfo_AddLoader(&mut attr, 1, ctru_sys::GPU_FLOAT as u8, 2);
            citro3d_sys::AttrInfo_AddLoader(&mut attr, 2, citro3d_sys::C3D_UNSIGNED_BYTE as u8, 4);

            let vbo = ctru_sys::linearAlloc(256 * 1024) as *mut u8;
            assert!(!vbo.is_null(), "dynamic buffer");

            let name = std::ffi::CString::new("proj").unwrap();
            let proj_loc =
                ctru_sys::shaderInstanceGetUniformLocation(sp.vertexShader, name.as_ptr()) as i32;
            FlatProgram {
                dvlb,
                sp,
                _data: data,
                proj_loc,
                attr,
                buf: std::mem::zeroed(),
                vbo,
            }
        }
    }

    unsafe fn draw(&mut self) {
        citro3d_sys::C3D_BindProgram(&mut self.sp);
        citro3d_sys::C3D_SetAttrInfo(&mut self.attr);
        let mut m: citro3d_sys::C3D_Mtx = std::mem::zeroed();
        citro3d_sys::Mtx_OrthoTilt(&mut m, 0.0, 320.0, 0.0, 240.0, -1.0, 1.0, true);
        citro3d_sys::C3D_FVUnifMtx4x4(ctru_sys::GPU_VERTEX_SHADER, self.proj_loc, &m);

        // The game's interface pass turns on straight alpha blending.
        citro3d_sys::C3D_AlphaBlend(
            ctru_sys::GPU_BLEND_ADD,
            ctru_sys::GPU_BLEND_ADD,
            ctru_sys::GPU_SRC_ALPHA,
            ctru_sys::GPU_ONE_MINUS_SRC_ALPHA,
            ctru_sys::GPU_ONE,
            ctru_sys::GPU_ONE_MINUS_SRC_ALPHA,
        );

        let env = citro3d_sys::C3D_GetTexEnv(0);
        citro3d_sys::C3D_TexEnvInit(env);
        citro3d_sys::C3D_TexEnvSrc(env, 3, ctru_sys::GPU_PRIMARY_COLOR, 0, 0);
        citro3d_sys::C3D_TexEnvFunc(env, 3, ctru_sys::GPU_REPLACE);

        // Copy per frame into the dynamic scratch, exactly like draw_flat.
        let bytes = std::mem::size_of_val(&UI_VERTS);
        std::ptr::copy_nonoverlapping(UI_VERTS.as_ptr() as *const u8, self.vbo, bytes);
        let _ = ctru_sys::GSPGPU_FlushDataCache(self.vbo as *const _, bytes as u32);

        citro3d_sys::BufInfo_Init(&mut self.buf);
        citro3d_sys::BufInfo_Add(&mut self.buf, self.vbo as *const _, 20, 3, 0x210);
        citro3d_sys::C3D_SetBufInfo(&mut self.buf);
        citro3d_sys::C3D_DrawArrays(ctru_sys::GPU_TRIANGLES, 0, 6);
    }
}

/// Program plus state for the raw path, mirroring `craft3ds::gfx`.
struct RawProgram {
    dvlb: *mut ctru_sys::DVLB_s,
    sp: ctru_sys::shaderProgram_s,
    _data: Vec<u32>,
    attr: citro3d_sys::C3D_AttrInfo,
    buf: citro3d_sys::C3D_BufInfo,
    vbo: *mut u8,
    proj_loc: i32,
}

impl RawProgram {
    fn new() -> RawProgram {
        let mut data: Vec<u32> = GAME_SHADER
            .chunks_exact(4)
            .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
            .collect();
        unsafe {
            let dvlb = ctru_sys::DVLB_ParseFile(data.as_mut_ptr(), data.len() as u32);
            assert!(!dvlb.is_null(), "bad dvlb");
            let mut sp: ctru_sys::shaderProgram_s = std::mem::zeroed();
            assert!(ctru_sys::shaderProgramInit(&mut sp) >= 0, "init sp");
            let dvle = (*dvlb).DVLE;
            assert!(!dvle.is_null(), "no dvle");
            assert!(ctru_sys::shaderProgramSetVsh(&mut sp, dvle) >= 0, "set vsh");

            let mut attr: citro3d_sys::C3D_AttrInfo = std::mem::zeroed();
            citro3d_sys::AttrInfo_Init(&mut attr);
            citro3d_sys::AttrInfo_AddLoader(&mut attr, 0, ctru_sys::GPU_FLOAT as u8, 3);
            citro3d_sys::AttrInfo_AddLoader(&mut attr, 1, ctru_sys::GPU_FLOAT as u8, 3);

            let bytes = std::mem::size_of_val(&RAW_VERTS);
            let vbo = ctru_sys::linearAlloc(bytes) as *mut u8;
            std::ptr::copy_nonoverlapping(RAW_VERTS.as_ptr() as *const u8, vbo, bytes);
            let _ = ctru_sys::GSPGPU_FlushDataCache(vbo as *const _, bytes as u32);

            let name = std::ffi::CString::new("projection").unwrap();
            let proj_loc = ctru_sys::shaderInstanceGetUniformLocation(sp.vertexShader, name.as_ptr()) as i32;
            RawProgram {
                dvlb,
                sp,
                _data: data,
                attr,
                buf: std::mem::zeroed(),
                vbo,
                proj_loc,
            }
        }
    }

    /// `bind_own` false leaves the wrapper's program bound, which isolates the
    /// program-loading path from the rest of the draw.
    unsafe fn draw(&mut self, bind_own: bool) {
        if bind_own {
            citro3d_sys::C3D_BindProgram(&mut self.sp);
        }
        citro3d_sys::C3D_SetAttrInfo(&mut self.attr);

        let env = citro3d_sys::C3D_GetTexEnv(0);
        citro3d_sys::C3D_TexEnvInit(env);
        citro3d_sys::C3D_TexEnvSrc(env, 3, ctru_sys::GPU_PRIMARY_COLOR, 0, 0);
        citro3d_sys::C3D_TexEnvFunc(env, 3, ctru_sys::GPU_REPLACE);

        let mut m: citro3d_sys::C3D_Mtx = std::mem::zeroed();
        citro3d_sys::Mtx_OrthoTilt(&mut m, 0.0, 400.0, 0.0, 240.0, 0.0, 1.0, true);
        citro3d_sys::C3D_FVUnifMtx4x4(ctru_sys::GPU_VERTEX_SHADER, self.proj_loc, &m);

        citro3d_sys::BufInfo_Init(&mut self.buf);
        citro3d_sys::BufInfo_Add(&mut self.buf, self.vbo as *const _, 24, 2, 0x10);
        citro3d_sys::C3D_SetBufInfo(&mut self.buf);
        citro3d_sys::C3D_DrawArrays(ctru_sys::GPU_TRIANGLES, 0, 3);
    }
}

fn main() {
    let gfx = Gfx::new().expect("Couldn't obtain GFX controller");
    let mut hid = Hid::new().expect("Couldn't obtain HID controller");
    let apt = Apt::new().expect("Couldn't obtain APT controller");
    let mut instance = citro3d::Instance::new().expect("failed to initialize Citro3D");

    let top_screen = TopScreen3D::from(&gfx.top_screen);
    let (mut top_left, mut top_right) = top_screen.split_mut();

    let RawFrameBuffer { width, height, .. } = top_left.raw_framebuffer();
    println!("top-left framebuffer: {width}x{height}");
    let mut top_left_target = instance
        .render_target(width, height, top_left, None)
        .expect("failed to create render target");

    let RawFrameBuffer { width, height, .. } = top_right.raw_framebuffer();
    let mut top_right_target = instance
        .render_target(width, height, top_right, None)
        .expect("failed to create render target");

    let mut bottom_screen = gfx.bottom_screen.borrow_mut();
    let RawFrameBuffer { width, height, .. } = bottom_screen.raw_framebuffer();
    println!("bottom framebuffer: {width}x{height}");
    let mut bottom_target = instance
        .render_target(width, height, bottom_screen, None)
        .expect("failed to create bottom screen render target");

    let shader = shader::Library::from_bytes(SHADER_BYTES).unwrap();
    let vertex_shader = shader.get(0).unwrap();
    let program = shader::Program::new(vertex_shader).unwrap();
    let projection_uniform_idx = program.get_vertex_uniform("projection").unwrap();

    let vbo_data = buffer::Buffer::new(VERTICES);
    let mut buf_info = buffer::Info::new();
    let attr_info = prepare_vbos(&mut buf_info, vbo_data);

    let stage0 = texenv::TexEnv::new()
        .src(texenv::Mode::BOTH, texenv::Source::PrimaryColor, None, None)
        .func(texenv::Mode::BOTH, texenv::CombineFunc::Replace);

    let mut raw = RawProgram::new();
    let mut flatp = FlatProgram::new();
    // Same NDC vertices, but allocated by the reference wrapper's own buffer
    // type, to tell a bad vertex allocation apart from bad draw state.
    // Our own shader binary, but loaded through the reference's safe wrapper.
    let game_lib = shader::Library::from_bytes(GAME_SHADER).unwrap();
    let game_program = shader::Program::new(game_lib.get(0).unwrap()).unwrap();

    let mut raw_attr = attrib::Info::new();
    raw_attr.add_loader(attrib::Register::V0, attrib::Format::Float, 3).unwrap();
    raw_attr.add_loader(attrib::Register::V1, attrib::Format::Float, 3).unwrap();
    let raw_vbo = buffer::Buffer::new(&RAW_VERTS[..]);
    let mut raw_buf_info = buffer::Info::new();
    raw_buf_info.add(raw_vbo, raw_attr.permutation()).unwrap();

    while apt.main_loop() {
        hid.scan_input();
        if hid.keys_down().contains(KeyPad::START) {
            break;
        }

        instance.render_frame_with(|mut frame| {
            fn cast_lifetime_to_closure<'frame, T>(x: T) -> T
            where
                T: Fn(&mut Frame<'frame>, &'frame mut ScreenTarget<'_>, &Matrix4),
            {
                x
            }

            let render_to = cast_lifetime_to_closure(|frame, target, projection| {
                target.clear(ClearFlags::ALL, CLEAR_COLOR, 0);
                frame
                    .select_render_target(target)
                    .expect("failed to set render target");
                frame.bind_vertex_uniform(projection_uniform_idx, projection);
                frame.set_texenvs(&[stage0]);
                frame.set_attr_info(&attr_info);
                frame
                    .draw_arrays(buffer::Primitive::Triangles, &buf_info, None)
                    .unwrap();
            });

            frame.bind_program(&program);

            let Projections { left_eye, right_eye, center } = calculate_projections();
            render_to(&mut frame, &mut top_left_target, &left_eye);
            render_to(&mut frame, &mut top_right_target, &right_eye);

            // Bottom screen: the game's own raw draw path, so one screenshot
            // shows whether that path works here.
            bottom_target.clear(ClearFlags::ALL, 0x30_30_30_FF, 0);
            frame
                .select_render_target(&bottom_target)
                .expect("failed to select bottom target");
            // Bottom screen: the game's 2D interface path.
            unsafe { flatp.draw() };

            frame
        });
    }
}

fn prepare_vbos(buf_info: &mut buffer::Info, vbo_data: buffer::Buffer) -> attrib::Info {
    let mut attr_info = attrib::Info::new();
    attr_info.add_loader(attrib::Register::V0, attrib::Format::Float, 3).unwrap();
    attr_info.add_loader(attrib::Register::V1, attrib::Format::Float, 3).unwrap();
    buf_info.add(vbo_data, attr_info.permutation()).unwrap();
    attr_info
}

struct Projections {
    left_eye: Matrix4,
    right_eye: Matrix4,
    center: Matrix4,
}

fn calculate_projections() -> Projections {
    let slider_val = ctru::os::current_3d_slider_state();
    let interocular_distance = slider_val / 2.0;
    let vertical_fov = 40.0_f32.to_radians();
    let screen_depth = 2.0;
    let clip_planes = ClipPlanes { near: 0.01, far: 100.0 };
    let (left, right) = StereoDisplacement::new(interocular_distance, screen_depth);
    let (left_eye, right_eye) = Projection::perspective(vertical_fov, AspectRatio::TopScreen, clip_planes)
        .stereo_matrices(left, right);
    let center = Projection::perspective(vertical_fov, AspectRatio::BottomScreen, clip_planes).into();
    Projections { left_eye, right_eye, center }
}
