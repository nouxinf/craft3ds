//! Deterministic pseudo-random numbers.
//!
//! Everything in world generation derives from a seed so that a given world
//! always looks the same, on the device and in host tests.

#[derive(Clone)]
pub struct Rng {
    state: u64,
}

impl Rng {
    pub fn new(seed: u64) -> Rng {
        // SplitMix64 scramble so that nearby seeds do not produce correlated
        // streams (players type small numbers).
        let mut r = Rng {
            state: seed.wrapping_add(0x9E37_79B9_7F4A_7C15),
        };
        r.next_u64();
        r
    }

    pub fn from_pos(seed: u64, x: i32, y: i32, z: i32) -> Rng {
        let mut h = seed ^ 0x2545_F491_4F6C_DD1D;
        h = h.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (x as u32 as u64);
        h = h.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (y as u32 as u64);
        h = h.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (z as u32 as u64);
        Rng::new(h)
    }

    pub fn next_u64(&mut self) -> u64 {
        // xorshift64*
        let mut x = self.state;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.state = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    pub fn next_u32(&mut self) -> u32 {
        (self.next_u64() >> 32) as u32
    }

    /// Uniform in [0, 1).
    pub fn next_f32(&mut self) -> f32 {
        (self.next_u32() >> 8) as f32 * (1.0 / 16_777_216.0)
    }

    /// Uniform in [0, n).
    pub fn below(&mut self, n: u32) -> u32 {
        if n == 0 {
            0
        } else {
            self.next_u32() % n
        }
    }

    /// Uniform in [lo, hi].
    pub fn range_i(&mut self, lo: i32, hi: i32) -> i32 {
        if hi <= lo {
            lo
        } else {
            lo + self.below((hi - lo + 1) as u32) as i32
        }
    }

    pub fn chance(&mut self, p: f32) -> bool {
        self.next_f32() < p
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deterministic_for_seed() {
        let mut a = Rng::new(42);
        let mut b = Rng::new(42);
        for _ in 0..100 {
            assert_eq!(a.next_u32(), b.next_u32());
        }
    }

    #[test]
    fn position_seeds_differ() {
        let a = Rng::from_pos(7, 1, 2, 3).next_u32();
        let b = Rng::from_pos(7, 1, 2, 4).next_u32();
        assert_ne!(a, b);
    }

    #[test]
    fn f32_in_unit_interval() {
        let mut r = Rng::new(1);
        for _ in 0..1000 {
            let v = r.next_f32();
            assert!((0.0..1.0).contains(&v), "{v}");
        }
    }
}
