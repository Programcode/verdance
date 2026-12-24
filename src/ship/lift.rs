//! The lift from the hall up through the roof and along a main cable to the platform at the bow tower. It is a glass
//! cabin on a rail, and only moves with somebody in it.

use std::sync::LazyLock;

use glam::{DVec2, DVec3, Vec3, vec3};

use super::design;

/// Middle of the cabin's floor while it waits at the hall.
pub const HOME: Vec3 = vec3(41.8, 0.0, -43.0);
/// From the middle of the cabin to its walls inside.
pub const HALF: f32 = 1.2;
/// Where along the ship it stops at the top.
pub const TOP_Z: f32 = -407.0;
/// The cabin hangs this far from the cable: to the side and down.
const ASIDE: f32 = 4.2;
const UNDER: f32 = 4.0;
/// Seconds for the gate, before setting off and after stopping.
const GATE: f64 = 1.3;
const TICK: f64 = 0.05;

/// The way of the cabin's floor, a point every metre or so.
pub fn path() -> Vec<Vec3> {
    let along = |z: f32| design::cable(1.0, z) + vec3(ASIDE, -UNDER, 0.0);
    let straight = 50.0;
    let mut points: Vec<Vec3> = (0..=straight as i32).map(|i| HOME + Vec3::Y * i as f32).collect();
    // Out of the shaft and over to the cable in one bend.
    let (a, d) = (HOME + Vec3::Y * straight, along(-122.0));
    let (b, c) = (a + Vec3::Y * 34.0, d - (along(-123.0) - d).normalize() * 42.0);
    for i in 1..=100 {
        let t = i as f32 / 100.0;
        let u = 1.0 - t;
        points.push(a * u * u * u + b * 3.0 * u * u * t + c * 3.0 * u * t * t + d * t * t * t);
    }
    points.extend((1..=(-122.0 - TOP_Z) as i32).map(|i| along(-122.0 - i as f32)));
    points
}

struct Ride {
    /// Where the cabin is after every tick, measured from `HOME`.
    places: Vec<DVec3>,
}

static RIDE: LazyLock<Ride> = LazyLock::new(|| {
    let points = path();
    let mut far = vec![0.0f64];
    for w in points.windows(2) {
        far.push(far[far.len() - 1] + w[0].distance(w[1]) as f64);
    }
    let whole = far[far.len() - 1];
    let mut places = vec![DVec3::ZERO; (GATE / TICK) as usize];
    let (mut at, mut i) = (0.0, 0);
    while at < whole - 0.01 {
        // Gently off and gently to a stop. Slow in the shaft, quicker outside.
        let ease = |left: f64| (2.0 * 1.3 * left).sqrt() + 0.04;
        let t = ((at - 40.0) / 60.0).clamp(0.0, 1.0);
        let most = 6.0 + 8.0 * t * t * (3.0 - 2.0 * t);
        at = (at + most.min(ease(at)).min(ease(whole - at)) * TICK).min(whole);
        while far[i + 1] < at {
            i += 1;
        }
        let t = (at - far[i]) / (far[i + 1] - far[i]);
        places.push((points[i].lerp(points[i + 1], t as f32) - HOME).as_dvec3());
    }
    let top = places[places.len() - 1];
    places.extend(std::iter::repeat_n(top, (GATE / TICK) as usize));
    Ride { places }
});

/// Seconds from one end to the other.
pub fn seconds() -> f64 {
    (RIDE.places.len() - 1) as f64 * TICK
}

/// Where the cabin is, measured from its place at the hall, `time` seconds into the ride up. On the ship's own axes.
pub fn offset(time: f64) -> DVec3 {
    let t = (time / TICK).clamp(0.0, (RIDE.places.len() - 1) as f64);
    let i = (t as usize).min(RIDE.places.len() - 2);
    RIDE.places[i].lerp(RIDE.places[i + 1], t - i as f64)
}

/// 0 while the gate is open to 1 when it is up.
pub fn gate(time: f64) -> f64 {
    let t = (time.min(seconds() - time) / GATE).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Whether someone at a place in the hall or on the platform stands in the cabin. `up` tells which end is meant.
pub fn holds(feet: DVec3, up: bool) -> bool {
    let p = feet - HOME.as_dvec3() - offset(if up { f64::MAX } else { 0.0 });
    p.x.abs() < HALF as f64 && p.z.abs() < HALF as f64 && p.y.abs() < 1.0
}

/// Keeps someone inside while it moves. `flat` is x and z from the middle of the cabin. Whoever stands in the door is
/// drawn in gently while the gate closes: `since` counts the seconds from the button.
pub fn keep_in(flat: DVec2, body: f64, since: f64) -> DVec2 {
    let most = DVec2::splat(HALF as f64 - (since * 0.8).min(body));
    flat.clamp(-most, most)
}
