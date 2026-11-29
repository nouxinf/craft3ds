//! Section-mesh cache trimming.
//!
//! A section mesh lives in a linear-memory buffer until it is evicted. The
//! original 3DS has only about 29 MB of linear heap, and keeping every section
//! of the 7x7 chunk area needs more than that. When an allocation failed, the
//! surface section of each newly streamed chunk was the one dropped while the
//! already-uploaded horizon stayed drawn, so the ground under the player read as
//! caves and a gray floor that grew as they moved.
//!
//! The rule that keeps the near ground alive lives here, away from the GPU
//! types, so `craft_core`'s host tests can pin it: never evict a section the
//! frame drew or the uploader would rebuild, and take the farthest off-screen
//! section first until the cache fits its budget.

use crate::math::Frustum;

/// Radius around the player the uploader always rebuilds. Turning around must
/// not pop the ground at the player's feet, so those sections are never evicted.
pub const NEAR_RADIUS: f32 = 24.0;

#[derive(Clone, Copy, Debug)]
pub struct CacheSection {
    /// `(chunk x, chunk z, section y)`. Transparent sections carry the
    /// renderer's offset in `sy`; callers keep the key exactly as it is stored.
    pub key: (i32, i32, u8),
    /// Bytes this section really costs in the linear heap (its size class).
    pub bytes: usize,
    /// Section box origin in world blocks.
    pub origin: [f32; 3],
    /// Whether the last frame drew this section.
    pub drawn: bool,
}

/// Keys to evict so the cache fits `budget`, farthest first.
///
/// Drawn, near and in-view sections are kept even while the cache is over
/// budget: evicting one only makes the next frame rebuild it, and the surface
/// under the player is precisely what must never disappear. If nothing
/// evictable is left, the returned list is short and the uploader's allocation
/// retry has to cope with the pressure itself.
pub fn sections_to_evict(
    sections: &[CacheSection],
    budget: usize,
    eye: [f32; 3],
    frustum: &Frustum,
) -> Vec<(i32, i32, u8)> {
    let mut bytes: usize = sections.iter().map(|s| s.bytes).sum();
    if bytes <= budget {
        return Vec::new();
    }

    let mut victims: Vec<(&CacheSection, f32)> = sections
        .iter()
        .filter(|s| !s.drawn)
        .filter_map(|s| {
            let mx = s.origin[0] + 8.0 - eye[0];
            let my = s.origin[1] + 8.0 - eye[1];
            let mz = s.origin[2] + 8.0 - eye[2];
            let distance_sq = mx * mx + my * my + mz * mz;
            if distance_sq <= NEAR_RADIUS * NEAR_RADIUS {
                return None;
            }
            let max = [
                s.origin[0] + 16.0,
                s.origin[1] + 16.0,
                s.origin[2] + 16.0,
            ];
            if frustum.intersects_box(s.origin, max) {
                return None;
            }
            Some((s, distance_sq))
        })
        .collect();

    // Farthest first: the sections the player is least likely to need again.
    victims.sort_unstable_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));

    let mut out = Vec::new();
    for (s, _) in victims {
        if bytes <= budget {
            break;
        }
        bytes = bytes.saturating_sub(s.bytes);
        out.push(s.key);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::v3;

    fn empty_view(eye: [f32; 3]) -> Frustum {
        // Near and far planes meet at the eye, so no section box is inside.
        Frustum::new(
            v3(eye[0], eye[1], eye[2]),
            v3(1.0, 0.0, 0.0),
            70.0f32.to_radians(),
            1.6,
            0.0,
            0.0,
        )
    }

    fn area() -> Vec<CacheSection> {
        let mut sections = Vec::new();
        for cx in -3..=3 {
            for cz in -3..=3 {
                for sy in 0..8u8 {
                    sections.push(CacheSection {
                        key: (cx, cz, sy),
                        // A representative opaque section allocation.
                        bytes: 64 * 1024,
                        origin: [
                            (cx * 16) as f32,
                            (sy as i32 * 16) as f32,
                            (cz * 16) as f32,
                        ],
                        drawn: false,
                    });
                }
            }
        }
        sections
    }

    #[test]
    fn trims_far_sections_but_never_the_near_ground() {
        let eye = [8.0, 88.0, 8.0];
        let sections = area();
        let total: usize = sections.iter().map(|s| s.bytes).sum();
        let budget = 18 * 1024 * 1024;
        assert!(
            total > budget,
            "the whole 7x7x8 area really does not fit the linear heap ({total} > {budget})"
        );

        let evicted = sections_to_evict(&sections, budget, eye, &empty_view(eye));
        assert!(!evicted.is_empty(), "an over-budget cache must evict");
        let after = total - evicted
            .iter()
            .map(|key| sections.iter().find(|s| s.key == *key).unwrap().bytes)
            .sum::<usize>();
        assert!(after <= budget, "cache still over budget: {after} > {budget}");

        // The section under the player's feet, and everything the uploader
        // would rebuild on the next frame, must survive.
        for s in &sections {
            let dx = s.origin[0] + 8.0 - eye[0];
            let dy = s.origin[1] + 8.0 - eye[1];
            let dz = s.origin[2] + 8.0 - eye[2];
            if dx * dx + dy * dy + dz * dz <= NEAR_RADIUS * NEAR_RADIUS {
                assert!(
                    !evicted.contains(&s.key),
                    "evicted the near section {:?}",
                    s.key
                );
            }
        }

        // Eviction order matters: the first victim is one of the farthest
        // sections, not a nearer one that happens to be off screen.
        let distance_sq = |s: &CacheSection| {
            let dx = s.origin[0] + 8.0 - eye[0];
            let dy = s.origin[1] + 8.0 - eye[1];
            let dz = s.origin[2] + 8.0 - eye[2];
            dx * dx + dy * dy + dz * dz
        };
        let first = sections.iter().find(|s| s.key == evicted[0]).unwrap();
        let farthest = sections
            .iter()
            .map(|s| distance_sq(s))
            .fold(0.0f32, f32::max);
        assert!(
            (distance_sq(first) - farthest).abs() < 1.0,
            "evicted a nearer section first"
        );
    }

    #[test]
    fn keeps_drawn_visible_and_near_sections() {
        let eye = [8.0, 88.0, 8.0];
        let frustum = Frustum::new(
            v3(eye[0], eye[1], eye[2]),
            v3(1.0, 0.0, 0.0),
            70.0f32.to_radians(),
            1.6,
            0.05,
            400.0,
        );
        let mut sections = Vec::new();
        for i in 0..12 {
            // Behind the camera, so only the two sections below are in view.
            let x = -100.0 - i as f32 * 16.0;
            sections.push(CacheSection {
                key: (i, 0, 4),
                bytes: 2 * 1024 * 1024,
                origin: [x, 64.0, 0.0],
                drawn: false,
            });
        }
        // First far section was drawn last frame; second is in view.
        sections[0].drawn = true;
        sections[1].origin = [40.0, 88.0, 8.0];
        // A section right beside the player.
        sections[2].origin = [16.0, 88.0, 8.0];

        let evicted = sections_to_evict(&sections, 2 * 1024 * 1024, eye, &frustum);
        assert!(!evicted.contains(&sections[0].key), "evicted a drawn section");
        assert!(
            !evicted.contains(&sections[1].key),
            "evicted a section that is in view"
        );
        assert!(
            !evicted.contains(&sections[2].key),
            "evicted the ground next to the player"
        );
        assert!(
            evicted.len() >= 8,
            "not enough far sections evicted: {}",
            evicted.len()
        );
    }
}
