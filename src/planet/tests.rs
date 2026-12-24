use super::*;
use std::sync::OnceLock;

fn planet() -> &'static Planet {
    static P: OnceLock<Planet> = OnceLock::new();
    P.get_or_init(|| Planet::new(1))
}

/// Directions spread over the whole planet.
fn everywhere(n: usize) -> impl Iterator<Item = DVec3> {
    (0..n).map(move |i| {
        let z = 1.0 - 2.0 * (i as f64 + 0.5) / n as f64;
        let a = i as f64 * 2.399_963_229_7;
        let r = (1.0 - z * z).sqrt();
        DVec3::new(r * a.cos(), z, r * a.sin())
    })
}

#[test]
fn no_steps_across_cube_edges_or_grid_rims() {
    let p = planet();
    // Lines that cross cube edges, a cube corner, and the rims of both inner grids.
    let local = p.local;
    let mut lines: Vec<(DVec3, DVec3)> = Vec::new();
    for k in 0..40 {
        let t = k as f64 / 40.0 * 1.9 - 0.95;
        lines.push((DVec3::new(1.0, 1.0, t), DVec3::new(-1.0, 1.0, 0.0)));
        lines.push((DVec3::new(-1.0, t, 1.0), DVec3::new(1.0, 0.0, 1.0)));
        lines.push((DVec3::new(t, -1.0, 1.0), DVec3::new(0.0, 1.0, 1.0)));
        for half in [region::VALLEY_CELL * region::VALLEY_N as f64 * 0.5, region::COUNTRY_CELL * region::COUNTRY_N as f64 * 0.5] {
            for edge in [0.86, 1.0] {
                lines.push((local.to_dir(half * edge, half * t), local.east));
                lines.push((local.to_dir(half * t, -half * edge), local.north));
            }
        }
    }
    lines.push((DVec3::ONE, DVec3::new(1.0, -1.0, 0.0)));
    // The rims of the fine mountains, where they begin, and the shores of their lakes.
    let half = peaks::RANGE_CELL * peaks::RANGE_N as f64 * 0.5;
    for k in 0..24 {
        let turn = DVec2::from_angle(k as f64 * 0.27);
        for m in [31_000.0, 47_000.0] {
            lines.push((local.to_dir(turn.x * m, turn.y * m), local.east * turn.x + local.north * turn.y));
        }
        for edge in [0.86, 1.0] {
            let q = peaks::RANGE_MIDDLE + DVec2::new(half * edge, half * turn.y);
            lines.push((local.to_dir(q.x, q.y), local.east));
        }
        let t = p.tarns[k];
        for off in [1.0, 1.2, 1.5, 2.6, 3.6] {
            let q = peaks::RANGE_MIDDLE + t.at + turn * t.reach * off;
            lines.push((local.to_dir(q.x, q.y), local.east * turn.x + local.north * turn.y));
        }
    }
    for min in [0.0, 300.0, 20_000.0] {
        for (mid, along) in &lines {
            let mid = mid.normalize();
            let at = |m: f64| p.height((mid + along.normalize() * (m / PLANET_RADIUS)).normalize(), min);
            // A real slope shrinks with the step. A break does not.
            let step = 0.002;
            for i in -3..3 {
                let jump = (at((i + 1) as f64 * step) - at(i as f64 * step)).abs();
                assert!(jump < 0.05, "{jump} m jump over {step} m at {mid}, detail {min}");
            }
        }
    }
}

#[test]
fn ground_underfoot_never_breaks() {
    let p = planet();
    for walk in 0..12 {
        let turn = DVec2::from_angle(walk as f64 * 0.55);
        let at = |m: f64| p.height(p.local.to_dir(p.landing.x + turn.x * m, p.landing.y + turn.y * m), 0.0);
        for i in 1..12_000 {
            let m = i as f64 * 0.01;
            // Rocks have steep sides, but over half a millimetre only a break climbs this much.
            let step = at(m + 0.0005) - at(m);
            assert!(step.abs() < 0.006, "{step} m step {m} m from the clearing");
        }
        // The smallest change of direction must not matter.
        for i in 0..400 {
            let d = p.local.to_dir(p.landing.x + turn.x * i as f64 * 0.31, p.landing.y + turn.y * i as f64 * 0.31);
            let nudged = DVec3::new(d.x + 1.2e-16, d.y - 1.2e-16, d.z);
            assert!((p.height(d, 0.0) - p.height(nudged, 0.0)).abs() < 1e-3);
        }
    }
}

#[test]
fn coarse_ground_is_the_same_place_as_fine_ground() {
    let p = planet();
    let c = p.local.to_local(p.site.landmark);
    for (min, allowed) in [(60.0, 60.0), (250.0, 90.0), (1000.0, 130.0), (4000.0, 380.0)] {
        // Compare a coarse sample with the average of fine ones around it.
        let (mut worst, mut bias, mut count) = (0.0f64, 0.0, 0.0);
        for gy in -6..=6 {
            for gx in -6..=6 {
                let (x, y) = (c.0 + gx as f64 * 900.0, c.1 + gy as f64 * 900.0);
                let n = 12;
                let mut mean = 0.0;
                for j in 0..n {
                    for i in 0..n {
                        let o = |i: i32| ((i as f64 + 0.5) / n as f64 - 0.5) * min;
                        mean += p.height(p.local.to_dir(x + o(i), y + o(j)), 0.0);
                    }
                }
                let d = p.height(p.local.to_dir(x, y), min) - mean / (n * n) as f64;
                worst = worst.max(d.abs());
                bias += d;
                count += 1.0;
            }
        }
        let bias: f64 = bias / count;
        println!("detail {min}: worst {worst:.1} m, average {bias:.1} m");
        assert!(worst < allowed && bias.abs() < min.sqrt() * 0.4, "detail {min}: worst {worst}, average {bias}");
    }
}

#[test]
fn the_landmark_and_clearing_are_where_the_trip_expects_them() {
    let p = planet();
    let s = p.site();
    let summit = p.height(s.landmark, 0.0);
    let ground = p.surface(s.landing, 0.0);
    let far = s.landmark.dot(s.landing).acos() * PLANET_RADIUS;
    assert!((summit - ground.height) / far > 0.5, "the summit should tower over the clearing: {summit} m, {far} m away");
    assert!(ground.water < ground.height && ground.forest < 0.05);
    let (e, n, u) = east_north_up(s.landing);
    for i in 0..64 {
        let a = i as f64 * 0.7;
        let d = (u * PLANET_RADIUS + (e * a.cos() + n * a.sin()) * (i as f64 * 0.2)).normalize();
        assert!((p.height(d, 0.0) - ground.height).abs() < 2.5, "the clearing should be flat enough to land on");
    }
}

#[test]
fn every_sample_is_a_number_and_repeats() {
    let p = planet();
    for d in everywhere(20_000).chain([DVec3::X, DVec3::Y, DVec3::NEG_Y, DVec3::Z, DVec3::ONE.normalize()]) {
        let s = p.surface(d, 0.0);
        assert!(s.height.is_finite() && s.height.abs() < 12_000.0);
        for v in [s.rock, s.snow, s.sand, s.forest, s.moisture] {
            assert!((0.0..=1.0).contains(&v), "{s:?}");
        }
        assert_eq!(s.height, p.height(d, 0.0));
    }
}

#[test]
fn mountain_lakes_hold_their_water() {
    let p = planet();
    assert!(p.tarns.len() > 20);
    for t in &p.tarns {
        let at = |d: DVec2| p.surface(p.local.to_dir(peaks::RANGE_MIDDLE.x + d.x, peaks::RANGE_MIDDLE.y + d.y), 0.0);
        let middle = at(t.at);
        assert!((middle.water - t.level).abs() < 0.01 && middle.height < t.level - 5.0, "{t:?} is dry: {middle:?}");
        for k in 0..72 {
            let turn = DVec2::from_angle(k as f64 * std::f64::consts::TAU / 72.0);
            // Some ground on the way out stands above the water, and no water stands beyond it.
            let rim = (0..80).map(|i| at(t.at + turn * t.reach * (0.6 + i as f64 * 0.0125)).height).fold(f64::MIN, f64::max);
            assert!(rim > t.level, "{t:?} runs out towards {turn}: rim {rim}");
        }
    }
}

#[test]
fn the_pass_is_high_level_and_dry() {
    let p = planet();
    let (spot, look) = p.pass();
    let here = p.surface(spot, 0.0);
    assert!(here.height > 4_000.0 && here.water < here.height && here.forest < 0.05, "{here:?}");
    let aside = look.cross(spot);
    for i in 0..64 {
        let a = i as f64 * 0.7;
        let d = (spot * PLANET_RADIUS + (look * a.cos() + aside * a.sin()) * (i as f64 * 0.25)).normalize();
        assert!((p.height(d, 0.0) - here.height).abs() < 2.5, "the pass should be flat enough to land on");
    }
    let ahead = p.height((spot * PLANET_RADIUS + look * 3_000.0).normalize(), 0.0);
    assert!(here.height - ahead > 500.0, "the ground ahead should fall away, not {ahead}");
}

#[test]
fn the_shore_of_the_mountain_lake_is_made_for_landing() {
    let p = planet();
    let (spot, wall) = p.haven();
    let here = p.surface(spot, 0.0);
    let ahead = (wall - spot * wall.dot(spot)).normalize();
    let aside = ahead.cross(spot);
    for i in 0..64 {
        let a = i as f64 * 0.7;
        let d = (spot * PLANET_RADIUS + (ahead * a.cos() + aside * a.sin()) * (i as f64 * 0.12)).normalize();
        let s = p.surface(d, 0.0);
        assert!((s.height - here.height).abs() < 0.8 && s.water < s.height, "{} m off level", s.height - here.height);
    }
    let water = p.surface((spot * PLANET_RADIUS + ahead * 60.0).normalize(), 0.0);
    assert!(water.water > water.height && here.height - water.water < 4.0, "the water should lie just ahead: {water:?}");
    let up = (p.height(wall, 0.0) - here.height) / (wall.dot(spot).acos() * PLANET_RADIUS);
    println!("lake at {:.0} m, wall {:.0} m over it, {:.0} degrees up", water.water, p.height(wall, 0.0) - here.height, up.atan().to_degrees());
    assert!(up > 0.25, "no wall over the lake");
}

#[test]
fn the_high_meadow_is_open_level_and_beside_a_brook() {
    let p = planet();
    let spot = p.meadow();
    let here = p.surface(spot, 0.0);
    let (east, north, _) = east_north_up(spot);
    let mut wet = 0;
    for i in 0..400 {
        let (a, r) = (i as f64 * 2.399_963, 2.0 * (i as f64).sqrt());
        let d = (spot * PLANET_RADIUS + (east * a.cos() + north * a.sin()) * r).normalize();
        let s = p.surface(d, 0.0);
        wet += (s.water > s.height) as u32;
        if r < 7.0 {
            assert!((s.height - here.height).abs() < 0.8 && s.water < s.height, "{} m off level", s.height - here.height);
        }
        assert!(s.snow < 0.1 && s.forest < 0.2, "trees or snow in the meadow: {s:?}");
    }
    // Between two bends of the brook the ground must not jump from one level to the other.
    for k in 0..24 {
        let way = east * (k as f64 * 0.2618).cos() + north * (k as f64 * 0.2618).sin();
        let height = |i: i32| p.height((spot * PLANET_RADIUS + way * (i as f64 * 0.5)).normalize(), 0.0);
        for i in 0..180 {
            assert!((height(i + 1) - height(i)).abs() < 0.8, "a step {} m from the meadow", i as f64 * 0.5);
        }
    }
    println!("meadow at {:.0} m, climb {:.2}, {wet} of 400 spots in the brook", here.height, here.climb);
    assert!((0.55..0.85).contains(&here.climb), "not at the tree line: {}", here.climb);
    assert!(wet > 10, "no brook beside the meadow");
}
