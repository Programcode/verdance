//! Light inside the ship. Lamps, windows and walls hold still, so what reaches each corner of the shape is worked out
//! once at the start. Drawing it then costs the same with one lamp or a hundred. Direct sunlight is not in here.

use glam::{Vec3, vec3};
use rayon::prelude::*;

use super::build::{Build, Corner};
use super::design;
use super::hull::Solid;

/// The most light a corner can hold. The sun is 20.
pub const BRIGHTEST: f32 = 24.0;
/// What the sunlit planet looks like from here, per steradian.
const PLANET: Vec3 = vec3(0.62, 0.86, 1.15);
/// Openings are cut into this many squares each way.
const GRID: usize = 4;

struct Source {
    pos: Vec3,
    color: Vec3,
    facing: Vec3,
    /// Fades by how it faces, or shines all round.
    flat: bool,
}

/// Lamp light and the share of the planet's light, for every corner.
pub fn bake(build: &Build, sun: Vec3) -> Vec<[f32; 4]> {
    let mut sources: Vec<Source> = (build.lamps.iter())
        .map(|l| Source { pos: l.pos, color: l.color, facing: l.facing.normalize_or_zero(), flat: l.facing != Vec3::ZERO })
        .collect();
    let lamps = sources.len();
    for (at, u, v) in design::openings() {
        let inward = Vec3::NEG_X;
        let (area, n) = (u.length() * v.length(), GRID as f32);
        for i in 0..GRID * GRID {
            let (s, t) = (((i % GRID) as f32 + 0.5) / n, ((i / GRID) as f32 + 0.5) / n);
            let pos = at + u * s + v * t;
            sources.push(Source { pos, color: PLANET * area / (n * n), facing: inward, flat: true });
            // Where the sun that comes in here lands on the deck, it lights the room again.
            if sun.y > 0.05 && sun.x > 0.05 {
                let landed = pos - sun * (pos.y / sun.y);
                let color = vec3(1.0, 0.90, 0.72) * 20.0 * sun.x * area / (n * n) * 0.16 / 3.14;
                sources.push(Source { pos: landed + Vec3::Y * 0.15, color, facing: Vec3::Y, flat: true });
            }
        }
    }
    // Only what is near the rooms can stand in the way.
    let (low, high) = (vec3(-10.0, -1.0, -90.0), vec3(75.0, 40.0, 34.0));
    let solids: Vec<&Solid> = (build.solids.iter())
        .filter(|s| s.high.as_vec3().cmpgt(low).all() && s.low.as_vec3().cmplt(high).all())
        .collect();
    (build.corners.par_iter().with_min_len(256))
        .map(|c| if c.room == 0 { outside(c, &sources[..lamps]) } else { inside(c, &sources, &solids) })
        .collect()
}

/// Light from one source on a corner, whatever stands between.
fn shine(c: &Corner, s: &Source) -> Vec3 {
    let to = s.pos - c.pos;
    let d2 = to.length_squared().max(0.04);
    let way = to / d2.sqrt();
    let lit = way.dot(c.normal).max(0.0) * if s.flat { (-way.dot(s.facing)).max(0.0) } else { 1.0 };
    s.color * lit / (d2 + 0.05)
}

/// The skin of the ship sees the whole planet, and the few lamps that hang outside.
fn outside(c: &Corner, lamps: &[Source]) -> [f32; 4] {
    let near = lamps.iter().filter(|s| s.pos.x > 65.0);
    let sum: Vec3 = near.map(|s| shine(c, s)).sum();
    [sum.x, sum.y, sum.z, BRIGHTEST]
}

fn inside(c: &Corner, sources: &[Source], solids: &[&Solid]) -> [f32; 4] {
    let from = (c.pos + c.normal * 0.06).as_dvec3();
    let open = |to: Vec3| !solids.iter().any(|s| s.between(from, to.as_dvec3()));
    let mut sum = Vec3::ZERO;
    for s in sources {
        let light = shine(c, s);
        if light.max_element() > 0.004 && open(s.pos + (from.as_vec3() - s.pos).normalize() * 0.12) {
            sum += light;
        }
    }
    // Light that has been round the room a few times, less of it in corners.
    let side = c.normal.any_orthonormal_vector();
    let other = c.normal.cross(side);
    const RAYS: usize = 12;
    let free = (0..RAYS)
        .filter(|i| {
            let (a, h) = (*i as f32 * 2.399_963, (*i as f32 + 0.5) / RAYS as f32);
            let flat = h.sqrt();
            let way = (side * a.cos() + other * a.sin()) * flat + c.normal * (1.0 - h).sqrt();
            open(c.pos + c.normal * 0.06 + way * 2.6)
        })
        .count();
    let round = match c.room {
        1 => vec3(0.42, 0.40, 0.40),
        2 => vec3(0.42, 0.27, 0.15),
        _ => vec3(0.46, 0.46, 0.48),
    };
    sum += round * (0.25 + 0.75 * free as f32 / RAYS as f32);
    [sum.x, sum.y, sum.z, 0.0]
}
