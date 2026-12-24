//! Two glass cabins on rails, both boarded in the hall: the lift goes up through the roof and along a main cable to the
//! platform at the bow tower, and the car runs along the outside of the bridge to the helm. A cabin only moves with
//! somebody in it.

use std::sync::LazyLock;

use glam::{DVec2, DVec3, Vec3, vec3};

use super::design;

/// The two cabins, by their places in every list of them.
pub const LIFT: usize = 0;
pub const CAR: usize = 1;
/// Middle of each cabin's floor while it waits at the hall.
pub const HOMES: [Vec3; 2] = [vec3(41.8, 0.0, -43.0), vec3(48.8, 0.0, -50.6)];
/// Which side their doors are on, along x.
pub const DOORS: [f32; 2] = [1.0, -1.0];
/// From the middle of a cabin to its walls inside.
pub const HALF: f32 = 1.2;
/// Where along the ship they stop.
pub const TOP_Z: f32 = -407.0;
pub const HELM_Z: f32 = -892.0;
/// The lift hangs this far from the cable: to the side and down.
const ASIDE: f32 = 4.2;
const UNDER: f32 = 4.0;
/// The car's floor beside the bridge, and at the helm.
const BESIDE: Vec3 = vec3(18.5, 73.4, 0.0);
/// Seconds for the gate, before setting off and after stopping.
const GATE: f64 = 1.3;
const TICK: f64 = 0.05;

fn bend(points: &mut Vec<Vec3>, [a, b, c, d]: [Vec3; 4]) {
    for i in 1..=100 {
        let t = i as f32 / 100.0;
        let u = 1.0 - t;
        points.push(a * u * u * u + b * 3.0 * u * u * t + c * 3.0 * u * t * t + d * t * t * t);
    }
}

/// The way of a cabin's floor, a point every metre or so.
pub fn path(line: usize) -> Vec<Vec3> {
    let home = HOMES[line];
    let straight = [50.0, 47.0][line];
    let mut points: Vec<Vec3> = (0..=straight as i32).map(|i| home + Vec3::Y * i as f32).collect();
    let a = home + Vec3::Y * straight;
    if line == LIFT {
        // Out of the shaft and over to the cable in one bend.
        let along = |z: f32| design::cable(1.0, z) + vec3(ASIDE, -UNDER, 0.0);
        let d = along(-122.0);
        bend(&mut points, [a, a + Vec3::Y * 34.0, d - (along(-123.0) - d).normalize() * 42.0, d]);
        points.extend((1..=(-122.0 - TOP_Z) as i32).map(|i| along(-122.0 - i as f32)));
    } else {
        // Over to the bridge, along it, and up the prow to the floor of the helm.
        let along = |z: f32| {
            let t = ((-775.0 - z) / 95.0).clamp(0.0, 1.0);
            BESIDE.with_z(z) + Vec3::Y * (design::HELM_FLOOR - BESIDE.y) * t * t * (3.0 - 2.0 * t)
        };
        let d = along(-150.0);
        bend(&mut points, [a, a + Vec3::Y * 24.0, d + Vec3::Z * 60.0, d]);
        points.extend((1..=(-150.0 - HELM_Z) as i32).map(|i| along(-150.0 - i as f32)));
    }
    points
}

struct Ride {
    /// Where the cabin is after every tick, measured from its home.
    places: Vec<DVec3>,
}

static RIDES: LazyLock<[Ride; 2]> = LazyLock::new(|| [LIFT, CAR].map(ride));

fn ride(line: usize) -> Ride {
    let points = path(line);
    let mut far = vec![0.0f64];
    for w in points.windows(2) {
        far.push(far[far.len() - 1] + w[0].distance(w[1]) as f64);
    }
    let whole = far[far.len() - 1];
    let mut places = vec![DVec3::ZERO; (GATE / TICK) as usize];
    let (mut at, mut i) = (0.0, 0);
    // How hard it pulls, and what it gets to outside. The car has twice as far to go.
    let (pull, shaft, outside, from) = [(1.3, 6.0, 8.0, 60.0), (2.8, 10.0, 28.0, 80.0)][line];
    while at < whole - 0.01 {
        // Gently off and gently to a stop. Slow in the shaft, quicker outside.
        let ease = |left: f64| (2.0 * pull * left).sqrt() + 0.04;
        let t = ((at - 40.0) / from).clamp(0.0, 1.0);
        let most = shaft + outside * t * t * (3.0 - 2.0 * t);
        at = (at + most.min(ease(at)).min(ease(whole - at)) * TICK).min(whole);
        while far[i + 1] < at {
            i += 1;
        }
        let t = (at - far[i]) / (far[i + 1] - far[i]);
        places.push((points[i].lerp(points[i + 1], t as f32) - HOMES[line]).as_dvec3());
    }
    let top = places[places.len() - 1];
    places.extend(std::iter::repeat_n(top, (GATE / TICK) as usize));
    Ride { places }
}

/// Seconds from one end to the other.
pub fn seconds(line: usize) -> f64 {
    (RIDES[line].places.len() - 1) as f64 * TICK
}

/// Where a cabin is, measured from its place at the hall, `time` seconds into the way out. On the ship's own axes.
pub fn offset(line: usize, time: f64) -> DVec3 {
    let places = &RIDES[line].places;
    let t = (time / TICK).clamp(0.0, (places.len() - 1) as f64);
    let i = (t as usize).min(places.len() - 2);
    places[i].lerp(places[i + 1], t - i as f64)
}

/// 0 while the gate is open to 1 when it is up.
pub fn gate(line: usize, time: f64) -> f64 {
    let t = (time.min(seconds(line) - time) / GATE).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Whether someone at a place in the hall or at the other end stands in a cabin. `away` tells which end is meant.
pub fn holds(line: usize, feet: DVec3, away: bool) -> bool {
    let p = feet - HOMES[line].as_dvec3() - offset(line, if away { f64::MAX } else { 0.0 });
    p.x.abs() < HALF as f64 && p.z.abs() < HALF as f64 && p.y.abs() < 1.0
}

/// Keeps someone inside while it moves. `flat` is x and z from the middle of the cabin. Whoever stands in the door is
/// drawn in gently while the gate closes: `since` counts the seconds from the button.
pub fn keep_in(flat: DVec2, body: f64, since: f64) -> DVec2 {
    let most = DVec2::splat(HALF as f64 - (since * 0.8).min(body));
    flat.clamp(-most, most)
}
