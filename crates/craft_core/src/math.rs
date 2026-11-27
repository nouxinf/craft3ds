//! Small `f32` vector/matrix helpers.
//!
//! The 3DS ARM11 has single-precision-only VFP: `f64` is emulated in software
//! and is roughly an order of magnitude slower, so nothing in this crate uses it.

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

pub const fn v3(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3 { x, y, z }
}

impl Vec3 {
    pub const ZERO: Vec3 = v3(0.0, 0.0, 0.0);

    pub fn add(self, o: Vec3) -> Vec3 {
        v3(self.x + o.x, self.y + o.y, self.z + o.z)
    }
    pub fn sub(self, o: Vec3) -> Vec3 {
        v3(self.x - o.x, self.y - o.y, self.z - o.z)
    }
    pub fn mul(self, s: f32) -> Vec3 {
        v3(self.x * s, self.y * s, self.z * s)
    }
    pub fn len(self) -> f32 {
        sqrt(self.x * self.x + self.y * self.y + self.z * self.z)
    }
    pub fn len_sq(self) -> f32 {
        self.x * self.x + self.y * self.y + self.z * self.z
    }
    pub fn dot(self, o: Vec3) -> f32 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }
    pub fn cross(self, o: Vec3) -> Vec3 {
        v3(
            self.y * o.z - self.z * o.y,
            self.z * o.x - self.x * o.z,
            self.x * o.y - self.y * o.x,
        )
    }
    pub fn normalized(self) -> Vec3 {
        let l = self.len();
        if l > 1e-6 {
            self.mul(1.0 / l)
        } else {
            Vec3::ZERO
        }
    }
    pub fn yaw_pitch(self) -> (f32, f32) {
        let horiz = sqrt(self.x * self.x + self.z * self.z);
        (atan2(self.z, self.x), atan2(self.y, horiz))
    }
}

/// The camera's view volume as six inward planes, for culling whole sections.
///
/// A section is skipped only when every part of its box is outside this volume,
/// so nothing that could be on screen is ever dropped: an earlier version culled
/// anything well below the camera on the guess that the surface hid it, which
/// tore holes in hills and pits.
#[derive(Clone, Copy)]
pub struct Frustum {
    /// `[nx, ny, nz, d]`; a point is inside when `dot(n, p) + d >= 0`.
    pub planes: [[f32; 4]; 6],
}

impl Frustum {
    pub fn new(eye: Vec3, dir: Vec3, fov_y: f32, aspect: f32, near: f32, far: f32) -> Frustum {
        let fwd = dir.normalized();
        // Looking straight up or down leaves the first cross product degenerate.
        let mut right = fwd.cross(v3(0.0, 1.0, 0.0));
        if right.len_sq() < 1e-8 {
            right = fwd.cross(v3(1.0, 0.0, 0.0));
        }
        let right = right.normalized();
        let up = right.cross(fwd).normalized();
        let ty = (fov_y * 0.5).tan();
        let tx = ty * aspect;
        let through_eye = |n: Vec3| {
            let n = n.normalized();
            [n.x, n.y, n.z, -n.dot(eye)]
        };
        Frustum {
            planes: [
                // Near and far are the only planes not through the eye.
                {
                    let n = fwd;
                    [n.x, n.y, n.z, -n.dot(eye) + near]
                },
                {
                    let n = fwd.mul(-1.0);
                    [n.x, n.y, n.z, fwd.dot(eye) + far]
                },
                through_eye(right.add(fwd.mul(tx))),
                through_eye(right.mul(-1.0).add(fwd.mul(tx))),
                through_eye(up.add(fwd.mul(ty))),
                through_eye(up.mul(-1.0).add(fwd.mul(ty))),
            ],
        }
    }

    /// Whether any part of the axis-aligned box lies inside the view volume.
    pub fn intersects_box(&self, min: [f32; 3], max: [f32; 3]) -> bool {
        for p in &self.planes {
            // The corner furthest along the plane normal: if even that one is
            // behind the plane, every corner is.
            let x = if p[0] >= 0.0 { max[0] } else { min[0] };
            let y = if p[1] >= 0.0 { max[1] } else { min[1] };
            let z = if p[2] >= 0.0 { max[2] } else { min[2] };
            if p[0] * x + p[1] * y + p[2] * z + p[3] < 0.0 {
                return false;
            }
        }
        true
    }
}

/// Axis-aligned box, the only collision primitive the game uses.
#[derive(Clone, Copy, Debug)]
pub struct Aabb {
    pub min: Vec3,
    pub max: Vec3,
}

impl Aabb {
    pub fn new(min: Vec3, max: Vec3) -> Aabb {
        Aabb { min, max }
    }
    /// Box of `w` x `h` x `w` centred on `feet` (the block-space position of the
    /// entity's feet).
    pub fn entity(feet: Vec3, w: f32, h: f32) -> Aabb {
        let hw = w * 0.5;
        Aabb {
            min: v3(feet.x - hw, feet.y, feet.z - hw),
            max: v3(feet.x + hw, feet.y + h, feet.z + hw),
        }
    }
    pub fn expand(self, d: Vec3) -> Aabb {
        Aabb {
            min: v3(
                if d.x < 0.0 { self.min.x + d.x } else { self.min.x },
                if d.y < 0.0 { self.min.y + d.y } else { self.min.y },
                if d.z < 0.0 { self.min.z + d.z } else { self.min.z },
            ),
            max: v3(
                if d.x > 0.0 { self.max.x + d.x } else { self.max.x },
                if d.y > 0.0 { self.max.y + d.y } else { self.max.y },
                if d.z > 0.0 { self.max.z + d.z } else { self.max.z },
            ),
        }
    }
    pub fn intersects(self, o: Aabb) -> bool {
        self.min.x < o.max.x
            && self.max.x > o.min.x
            && self.min.y < o.max.y
            && self.max.y > o.min.y
            && self.min.z < o.max.z
            && self.max.z > o.min.z
    }
    pub fn contains_point(self, p: Vec3) -> bool {
        p.x >= self.min.x
            && p.x <= self.max.x
            && p.y >= self.min.y
            && p.y <= self.max.y
            && p.z >= self.min.z
            && p.z <= self.max.z
    }
    pub fn grow(self, d: f32) -> Aabb {
        Aabb {
            min: v3(self.min.x - d, self.min.y - d, self.min.z - d),
            max: v3(self.max.x + d, self.max.y + d, self.max.z + d),
        }
    }
}

pub fn sqrt(x: f32) -> f32 {
    // VFP provides VSQRT.F32, so this is a single instruction on the device.
    x.sqrt()
}

pub fn atan2(y: f32, x: f32) -> f32 {
    // Polynomial approximation: this is only used for entity yaw/pitch and
    // camera look vectors, never inside the inner render or tick loops.
    let abs_y = if y < 0.0 { -y } else { y } + 1e-10;
    let (r, angle) = if x >= 0.0 {
        ((x - abs_y) / (x + abs_y), 0.785_398_2)
    } else {
        ((x + abs_y) / (abs_y - x), 2.356_194_5)
    };
    let angle = angle + (0.196_3 - 0.981_7 * r * r) * r;
    if y < 0.0 {
        -angle
    } else {
        angle
    }
}

pub fn sin(x: f32) -> f32 {
    // Range-reduce to [-pi, pi] then use a 7th-order odd polynomial.
    const PI: f32 = 3.141_592_7;
    const TAU: f32 = 6.283_185_5;
    let mut t = x - TAU * ((x + PI) * (1.0 / TAU)).floor();
    let sign = if t > PI * 0.5 {
        t = PI - t;
        1.0
    } else if t < -PI * 0.5 {
        t = -PI - t;
        1.0
    } else {
        1.0
    };
    let t2 = t * t;
    sign * t * (1.0 - t2 * (0.166_666_67 - t2 * (0.008_333_334 - t2 * 0.000_198_412_7)))
}

pub fn cos(x: f32) -> f32 {
    sin(x + 1.570_796_3)
}

/// 4x4 row-major matrix, the layout citro3d's `C3D_Mtx` uses.
#[derive(Clone, Copy, Debug)]
pub struct Mat4 {
    pub r: [[f32; 4]; 4],
}

impl Mat4 {
    pub const IDENTITY: Mat4 = Mat4 {
        r: [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ],
    };

    pub fn mul(a: &Mat4, b: &Mat4) -> Mat4 {
        let mut out = Mat4 { r: [[0.0; 4]; 4] };
        for i in 0..4 {
            for j in 0..4 {
                let mut s = 0.0;
                for k in 0..4 {
                    s += a.r[i][k] * b.r[k][j];
                }
                out.r[i][j] = s;
            }
        }
        out
    }

    /// Right-handed perspective projection for the 3DS convention where the
    /// framebuffer's Y axis points up in eye space (citro3d's `Mtx_PerspTilt`
    /// also negates the appropriate entries).
    pub fn perspective(fovy: f32, aspect: f32, near: f32, far: f32) -> Mat4 {
        let f = 1.0 / (fovy * 0.5).tan();
        let mut m = Mat4 { r: [[0.0; 4]; 4] };
        m.r[0][0] = f / aspect;
        m.r[1][1] = f;
        m.r[2][2] = (far + near) / (near - far);
        m.r[2][3] = (2.0 * far * near) / (near - far);
        m.r[3][2] = -1.0;
        m
    }

    pub fn ortho(left: f32, right: f32, bottom: f32, top: f32, near: f32, far: f32) -> Mat4 {
        let mut m = Mat4::IDENTITY;
        m.r[0][0] = 2.0 / (right - left);
        m.r[1][1] = 2.0 / (top - bottom);
        m.r[2][2] = -2.0 / (far - near);
        m.r[0][3] = -(right + left) / (right - left);
        m.r[1][3] = -(top + bottom) / (top - bottom);
        m.r[2][3] = -(far + near) / (far - near);
        m
    }

    pub fn translate(x: f32, y: f32, z: f32) -> Mat4 {
        let mut m = Mat4::IDENTITY;
        m.r[0][3] = x;
        m.r[1][3] = y;
        m.r[2][3] = z;
        m
    }

    pub fn scale(x: f32, y: f32, z: f32) -> Mat4 {
        let mut m = Mat4::IDENTITY;
        m.r[0][0] = x;
        m.r[1][1] = y;
        m.r[2][2] = z;
        m
    }

    pub fn rotate_x(a: f32) -> Mat4 {
        let (s, c) = (sin(a), cos(a));
        let mut m = Mat4::IDENTITY;
        m.r[1][1] = c;
        m.r[1][2] = -s;
        m.r[2][1] = s;
        m.r[2][2] = c;
        m
    }

    pub fn rotate_y(a: f32) -> Mat4 {
        let (s, c) = (sin(a), cos(a));
        let mut m = Mat4::IDENTITY;
        m.r[0][0] = c;
        m.r[0][2] = s;
        m.r[2][0] = -s;
        m.r[2][2] = c;
        m
    }

    pub fn rotate_z(a: f32) -> Mat4 {
        let (s, c) = (sin(a), cos(a));
        let mut m = Mat4::IDENTITY;
        m.r[0][0] = c;
        m.r[0][1] = -s;
        m.r[1][0] = s;
        m.r[1][1] = c;
        m
    }

    /// View matrix looking from `eye` along `dir`.
    pub fn look_at(eye: Vec3, dir: Vec3, up: Vec3) -> Mat4 {
        let f = dir.normalized();
        let s = f.cross(up).normalized();
        let u = s.cross(f);
        let mut m = Mat4::IDENTITY;
        m.r[0][0] = s.x;
        m.r[0][1] = s.y;
        m.r[0][2] = s.z;
        m.r[0][3] = -s.dot(eye);
        m.r[1][0] = u.x;
        m.r[1][1] = u.y;
        m.r[1][2] = u.z;
        m.r[1][3] = -u.dot(eye);
        m.r[2][0] = -f.x;
        m.r[2][1] = -f.y;
        m.r[2][2] = -f.z;
        m.r[2][3] = f.dot(eye);
        m
    }
}

pub fn clampf(v: f32, lo: f32, hi: f32) -> f32 {
    if v < lo {
        lo
    } else if v > hi {
        hi
    } else {
        v
    }
}

pub fn clamp_i(v: i32, lo: i32, hi: i32) -> i32 {
    if v < lo {
        lo
    } else if v > hi {
        hi
    } else {
        v
    }
}

/// Integer floor of a float coordinate, without the `libm` call.
pub fn floor_i(v: f32) -> i32 {
    let i = v as i32;
    if v < i as f32 {
        i - 1
    } else {
        i
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frustum_keeps_what_is_in_view_and_drops_what_is_behind() {
        let eye = v3(8.0, 70.0, 8.0);
        let f = Frustum::new(eye, v3(1.0, 0.0, 0.0), 70f32.to_radians(), 1.6, 0.05, 80.0);
        // Straight ahead and below the camera: on screen. This is the case the
        // old vertical cull wrongly dropped, opening holes under hills.
        assert!(f.intersects_box([24.0, 52.0, 0.0], [40.0, 68.0, 16.0]));
        // Directly behind the camera.
        assert!(!f.intersects_box([-40.0, 64.0, 0.0], [-24.0, 80.0, 16.0]));
        // Far off to the side, outside the field of view.
        assert!(!f.intersects_box([24.0, 64.0, 200.0], [40.0, 80.0, 216.0]));
        // Beyond the far plane.
        assert!(!f.intersects_box([200.0, 64.0, 0.0], [216.0, 80.0, 16.0]));
        // A section the camera stands inside is always kept.
        assert!(f.intersects_box([0.0, 64.0, 0.0], [16.0, 80.0, 16.0]));
    }

    #[test]
    fn sin_cos_are_sane() {
        assert!((sin(0.0) - 0.0).abs() < 1e-4);
        assert!((sin(1.5707963) - 1.0).abs() < 1e-3);
        assert!((sin(3.1415927)).abs() < 1e-4);
        // The 7th-order polynomial is good to about 1.6e-4 at its peak, which is
        // far below anything visible in camera or entity angles.
        assert!((cos(0.0) - 1.0).abs() < 3e-4);
        assert!((cos(1.5707963)).abs() < 1e-3);
        // wrap-around must stay periodic
        assert!((sin(6.2831853 + 0.5) - sin(0.5)).abs() < 1e-3);
    }

    #[test]
    fn atan2_quadrants() {
        assert!(atan2(0.0, 1.0).abs() < 1e-2);
        assert!((atan2(1.0, 0.0) - 1.5707963).abs() < 2e-2);
        assert!((atan2(0.0, -1.0) - 3.1415927).abs() < 2e-2);
        assert!((atan2(-1.0, 0.0) + 1.5707963).abs() < 2e-2);
    }

    #[test]
    fn aabb_overlap() {
        let a = Aabb::new(v3(0.0, 0.0, 0.0), v3(1.0, 1.0, 1.0));
        let b = Aabb::new(v3(0.5, 0.5, 0.5), v3(2.0, 2.0, 2.0));
        let c = Aabb::new(v3(2.0, 2.0, 2.0), v3(3.0, 3.0, 3.0));
        assert!(a.intersects(b));
        assert!(!a.intersects(c));
        assert!(a.contains_point(v3(0.5, 0.5, 0.5)));
    }

    #[test]
    fn perspective_puts_near_plane_at_minus_one() {
        let p = Mat4::perspective(1.2, 1.6667, 0.1, 100.0);
        let v = [0.0, 0.0, -0.1, 1.0];
        let mut out = [0.0f32; 4];
        for i in 0..4 {
            out[i] = p.r[i][0] * v[0] + p.r[i][1] * v[1] + p.r[i][2] * v[2] + p.r[i][3] * v[3];
        }
        let ndc_z = out[2] / out[3];
        assert!((ndc_z + 1.0).abs() < 1e-3, "ndc_z = {ndc_z}");
    }
}
