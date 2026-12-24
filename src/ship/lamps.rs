//! Light inside the ship. Lamps, windows and walls hold still, so what reaches each corner of the shape is worked out
//! once at the start. Drawing it then costs the same with one lamp or a hundred. Direct sunlight is not in here.

use glam::{Vec3, Vec3A, vec3};
use rayon::prelude::*;

use super::build::{Build, Corner};
use super::design;

/// The most light a corner can hold. The sun is 20.
pub const BRIGHTEST: f32 = 24.0;
/// What the sunlit planet looks like from here, per steradian.
const PLANET: Vec3 = vec3(1.0, 1.4, 1.9);
/// Openings are cut into this many squares each way.
const GRID: usize = 3;

struct Source {
    pos: Vec3,
    color: Vec3,
    facing: Vec3,
    /// Fades by how it faces, or shines all round.
    flat: bool,
}

/// Lamp light and the share of the planet's light, for every corner. `sun` and `planet` are the ways to them on the ship's axes.
pub fn bake(build: &Build, sun: Vec3, planet: Vec3) -> Vec<[f32; 4]> {
    let mut sources: Vec<Source> = (build.lamps.iter())
        .map(|l| Source { pos: l.pos, color: l.color, facing: l.facing.normalize_or_zero(), flat: l.facing != Vec3::ZERO })
        .collect();
    let lamps = sources.len();
    for (at, u, v, back) in design::openings() {
        let inward = Vec3::NEG_X;
        let (area, n) = (u.length() * v.length(), GRID as f32);
        for i in 0..GRID * GRID {
            let (s, t) = (((i % GRID) as f32 + 0.5) / n, ((i / GRID) as f32 + 0.5) / n);
            let pos = at + u * s + v * t;
            sources.push(Source { pos, color: PLANET * area / (n * n), facing: inward, flat: true });
            // Where the sun that comes in here lands on the deck, it lights the room again.
            if sun.y > 0.05 && sun.x > 0.05 {
                let landed = pos - sun * (pos.y / sun.y);
                let color = vec3(1.0, 0.80, 0.54) * 20.0 * sun.x * area / (n * n) * back / std::f32::consts::PI;
                sources.push(Source { pos: landed + Vec3::Y * 0.15, color, facing: Vec3::Y, flat: true });
            }
        }
    }
    // Only what is near the rooms can stand in the way.
    let (low, high) = (vec3(-10.0, -1.0, -90.0), vec3(75.0, 40.0, 34.0));
    let solids: Vec<[Vec3A; 2]> = (build.solids.iter())
        .map(|s| [s.low.as_vec3a(), s.high.as_vec3a()])
        .filter(|[a, b]| Vec3::from(*b).cmpgt(low).all() && Vec3::from(*a).cmplt(high).all())
        .collect();
    (build.corners.par_iter().with_min_len(256))
        .map(|c| if c.room == 0 { outside(c, &sources[..lamps], planet) } else { inside(c, &sources, &solids) })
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
fn outside(c: &Corner, lamps: &[Source], planet: Vec3) -> [f32; 4] {
    let near = lamps.iter().filter(|s| s.pos.x > 65.0 || s.pos.y > 100.0);
    let sum: Vec3 = near.map(|s| shine(c, s)).sum();
    // Less of it on the sides, or the blue of the planet drowns the paint. More underneath, to show the plates there.
    let share = 0.5 + 0.22 * c.normal.dot(planet).max(0.0);
    [sum.x, sum.y, sum.z, BRIGHTEST * share]
}

/// Whether anything stands between two places. What stood in the way last time often does again, so ask that first.
fn blocked(solids: &[[Vec3A; 2]], last: &mut usize, a: Vec3, b: Vec3) -> bool {
    let a = Vec3A::from(a);
    let inverse = (Vec3A::from(b) - a).recip();
    let hits = |[low, high]: &[Vec3A; 2]| {
        let (t0, t1) = ((*low - a) * inverse, (*high - a) * inverse);
        t0.min(t1).max_element().max(0.0) < t0.max(t1).min_element().min(1.0)
    };
    if solids.get(*last).is_some_and(hits) {
        return true;
    }
    let found = solids.iter().position(hits);
    *last = found.unwrap_or(*last);
    found.is_some()
}

fn inside(c: &Corner, sources: &[Source], solids: &[[Vec3A; 2]]) -> [f32; 4] {
    let from = c.pos + c.normal * 0.06;
    let mut last = usize::MAX;
    let mut sum = Vec3::ZERO;
    for s in sources {
        let light = shine(c, s);
        if light.max_element() > 0.02 && !blocked(solids, &mut last, from, s.pos + (from - s.pos).normalize() * 0.12) {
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
            !blocked(solids, &mut last, from, from + way * 2.6)
        })
        .count();
    let round = match c.room {
        1 => vec3(1.0, 0.98, 1.05),
        2 => vec3(1.5, 1.0, 0.60),
        design::CABIN_ROOM => vec3(0.5, 0.45, 0.4),
        _ => vec3(1.1, 1.12, 1.25),
    };
    sum += round * (0.25 + 0.75 * free as f32 / RAYS as f32);
    // The lift goes outside, and it is all glass.
    [sum.x, sum.y, sum.z, if c.room == design::CABIN_ROOM { BRIGHTEST * 0.4 } else { 0.0 }]
}
