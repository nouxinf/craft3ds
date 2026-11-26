//! Gradient noise used by terrain and cave generation.
//!
//! This is a small, table-driven implementation: a 256-entry permutation table
//! and 2D/3D value-gradient noise. It is deliberately allocation-free and uses
//! only integer hashing plus `f32` lerps, because a 16x16x128 chunk column has
//! to be generated inside a few milliseconds on a 268 MHz core.

use crate::rng::Rng;

const GRAD3: [[f32; 3]; 16] = [
    [1.0, 1.0, 0.0],
    [-1.0, 1.0, 0.0],
    [1.0, -1.0, 0.0],
    [-1.0, -1.0, 0.0],
    [1.0, 0.0, 1.0],
    [-1.0, 0.0, 1.0],
    [1.0, 0.0, -1.0],
    [-1.0, 0.0, -1.0],
    [0.0, 1.0, 1.0],
    [0.0, -1.0, 1.0],
    [0.0, 1.0, -1.0],
    [0.0, -1.0, -1.0],
    [1.0, 1.0, 0.0],
    [-1.0, 1.0, 0.0],
    [0.0, -1.0, 1.0],
    [0.0, -1.0, -1.0],
];

pub struct Noise {
    perm: [u8; 512],
}

impl Noise {
    pub fn new(seed: u64) -> Noise {
        let mut rng = Rng::new(seed);
        let mut p = [0u8; 256];
        for (i, slot) in p.iter_mut().enumerate() {
            *slot = i as u8;
        }
        // Fisher-Yates
        for i in (1..256).rev() {
            let j = rng.below(i as u32 + 1) as usize;
            p.swap(i, j);
        }
        let mut perm = [0u8; 512];
        perm[..256].copy_from_slice(&p);
        perm[256..].copy_from_slice(&p);
        Noise { perm }
    }

    #[inline]
    fn hash(&self, x: i32, y: i32, z: i32) -> usize {
        let a = self.perm[(x & 255) as usize] as usize;
        let b = self.perm[(a + (y & 255) as usize) & 255] as usize;
        self.perm[(b + (z & 255) as usize) & 255] as usize
    }

    #[inline]
    fn fade(t: f32) -> f32 {
        t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
    }

    #[inline]
    fn lerp(a: f32, b: f32, t: f32) -> f32 {
        a + (b - a) * t
    }

    #[inline]
    fn grad_dot(&self, x: i32, y: i32, z: i32, dx: f32, dy: f32, dz: f32) -> f32 {
        let g = &GRAD3[self.hash(x, y, z) & 15];
        g[0] * dx + g[1] * dy + g[2] * dz
    }

    /// 3D Perlin-style noise in roughly [-1, 1].
    pub fn noise3(&self, x: f32, y: f32, z: f32) -> f32 {
        let xi = x.floor();
        let yi = y.floor();
        let zi = z.floor();
        let (fx, fy, fz) = (x - xi, y - yi, z - zi);
        let (ix, iy, iz) = (xi as i32, yi as i32, zi as i32);
        let u = Self::fade(fx);
        let v = Self::fade(fy);
        let w = Self::fade(fz);

        let c000 = self.grad_dot(ix, iy, iz, fx, fy, fz);
        let c100 = self.grad_dot(ix + 1, iy, iz, fx - 1.0, fy, fz);
        let c010 = self.grad_dot(ix, iy + 1, iz, fx, fy - 1.0, fz);
        let c110 = self.grad_dot(ix + 1, iy + 1, iz, fx - 1.0, fy - 1.0, fz);
        let c001 = self.grad_dot(ix, iy, iz + 1, fx, fy, fz - 1.0);
        let c101 = self.grad_dot(ix + 1, iy, iz + 1, fx - 1.0, fy, fz - 1.0);
        let c011 = self.grad_dot(ix, iy + 1, iz + 1, fx, fy - 1.0, fz - 1.0);
        let c111 = self.grad_dot(ix + 1, iy + 1, iz + 1, fx - 1.0, fy - 1.0, fz - 1.0);

        let x00 = Self::lerp(c000, c100, u);
        let x10 = Self::lerp(c010, c110, u);
        let x01 = Self::lerp(c001, c101, u);
        let x11 = Self::lerp(c011, c111, u);
        let y0 = Self::lerp(x00, x10, v);
        let y1 = Self::lerp(x01, x11, v);
        Self::lerp(y0, y1, w)
    }

    pub fn noise2(&self, x: f32, z: f32) -> f32 {
        self.noise3(x, 0.0, z)
    }

    /// Fractional Brownian motion: `octaves` layers, each at double frequency
    /// and half amplitude.
    pub fn fbm2(&self, x: f32, z: f32, octaves: u32, scale: f32) -> f32 {
        let mut sum = 0.0;
        let mut amp = 1.0;
        let mut freq = scale;
        let mut norm = 0.0;
        for _ in 0..octaves {
            sum += self.noise2(x * freq, z * freq) * amp;
            norm += amp;
            amp *= 0.5;
            freq *= 2.0;
        }
        if norm > 0.0 {
            sum / norm
        } else {
            0.0
        }
    }

    pub fn fbm3(&self, x: f32, y: f32, z: f32, octaves: u32, scale: f32) -> f32 {
        let mut sum = 0.0;
        let mut amp = 1.0;
        let mut freq = scale;
        let mut norm = 0.0;
        for _ in 0..octaves {
            sum += self.noise3(x * freq, y * freq, z * freq) * amp;
            norm += amp;
            amp *= 0.5;
            freq *= 2.0;
        }
        if norm > 0.0 {
            sum / norm
        } else {
            0.0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deterministic() {
        let a = Noise::new(9);
        let b = Noise::new(9);
        for i in 0..50 {
            let x = i as f32 * 1.7;
            assert_eq!(a.noise2(x, x * 0.5), b.noise2(x, x * 0.5));
        }
    }

    #[test]
    fn bounded() {
        let n = Noise::new(3);
        let mut lo = f32::MAX;
        let mut hi = f32::MIN;
        for i in 0..2000 {
            let x = i as f32 * 0.13;
            let v = n.noise2(x, x * 0.37);
            lo = lo.min(v);
            hi = hi.max(v);
        }
        assert!(lo > -1.5 && hi < 1.5, "range {lo}..{hi}");
    }

    #[test]
    fn fbm_is_normalised() {
        let n = Noise::new(5);
        let mut lo = f32::MAX;
        let mut hi = f32::MIN;
        for i in 0..500 {
            let v = n.fbm2(i as f32 * 0.05, 0.0, 4, 0.01);
            lo = lo.min(v);
            hi = hi.max(v);
        }
        assert!(lo >= -1.01 && hi <= 1.01, "fbm range {lo}..{hi}");
    }

    #[test]
    fn adjacent_samples_are_continuous() {
        let n = Noise::new(11);
        let a = n.noise2(10.0, 10.0);
        let b = n.noise2(10.01, 10.0);
        assert!((a - b).abs() < 0.05);
    }
}
