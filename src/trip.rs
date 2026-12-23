//! The scripted trip: fixed clock, same frame number, same picture. Rough stand-in.

use glam::DVec3;

use crate::planet::{PLANET_RADIUS, Planet, east_north_up};
use crate::view::View;

pub const SHOTS: [&str; 8] = ["orbit", "break", "descent", "approach", "landing", "canopy", "walk", "takeoff"];

/// Metres east, north and above ground of the landing spot, then the height on the landmark to look at.
const PLACES: [(f64, f64, f64, f64); 8] = [
    (-300_000.0, -900_000.0, 900_000.0, 0.0),
    (-60_000.0, -260_000.0, 240_000.0, 0.0),
    (-9_000.0, -60_000.0, 38_000.0, 500.0),
    (-2_500.0, -9_000.0, 2_600.0, 1_200.0),
    (0.0, 0.0, 12.0, 1_500.0),
    (0.0, 0.0, 1.7, 2_300.0),
    (60.0, 90.0, 1.7, 900.0),
    (-300.0, -1_600.0, 900.0, 1_500.0),
];

pub fn shot(planet: &Planet, name: &str) -> Option<View> {
    let i = SHOTS.iter().position(|s| *s == name)?;
    let (e, n, h, look) = PLACES[i];
    let site = planet.site();
    let (east, north, up) = east_north_up(site.landing);
    let dir = (up * PLANET_RADIUS + east * e + north * n).normalize();
    let eye = dir * (PLANET_RADIUS + planet.height(dir, 0.0).max(0.0) + h);
    let foot = planet.height(site.landmark, 5_000.0).max(0.0);
    let target = site.landmark * (PLANET_RADIUS + foot.min(400.0) + look);
    let sun_dir = (up * 0.45 + east * 0.8 - north * 0.25).normalize().as_vec3();
    let _: DVec3 = target;
    Some(View { eye, rotation: View::look_at(eye, target, dir), fov_y: 0.9, sun_dir, time: i as f64 * 20.0 })
}
