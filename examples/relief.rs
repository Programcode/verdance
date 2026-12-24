//! Pictures of the planet's shape without a graphics card.
//!
//!     cargo run --profile fast --example relief -- OUT_DIR [name ...]
//!
//! With no names it draws everything. Maps are seen from above, north up. Views stand somewhere and look at the ridge.

use glam::{DVec3, Vec3};
use rayon::prelude::*;
use std::sync::Arc;
use std::time::Instant;
use verdance::body::{Bodies, Ground};
use verdance::planet::{PLANET_RADIUS as R, Planet, Surface, east_north_up};

fn colour(s: &Surface, dust: bool) -> Vec3 {
    let mix = |a: Vec3, b: Vec3, t: f32| a.lerp(b, t.clamp(0.0, 1.0));
    let v = |r: f32, g: f32, b: f32| Vec3::new(r, g, b);
    if dust {
        let c = mix(v(0.40, 0.365, 0.315), v(0.105, 0.125, 0.15), s.sand);
        let c = mix(c, v(0.36, 0.235, 0.165), s.forest);
        return mix(mix(c, v(0.56, 0.55, 0.53), s.snow * 0.75), v(0.30, 0.28, 0.26), s.rock * 0.5);
    }
    let mut c = mix(v(0.36, 0.31, 0.17), v(0.20, 0.27, 0.09), s.moisture);
    c = mix(c, v(0.045, 0.115, 0.035), s.forest);
    c = mix(c, v(0.60, 0.50, 0.33), s.sand);
    c = mix(c, v(0.36, 0.32, 0.30), s.rock);
    c = mix(c, v(0.92, 0.94, 0.97), s.snow);
    if s.water > s.height {
        let d = (s.water - s.height) as f32;
        c = mix(v(0.10, 0.26, 0.28), v(0.012, 0.045, 0.10), 1.0 - (-d / 60.0).exp());
    }
    c
}

fn tone(c: Vec3) -> [u8; 3] {
    let c = c * 2.0;
    (c / (c + Vec3::splat(0.75)) * 1.25).to_array().map(|x| (x.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0) as u8)
}

fn save(path: &str, w: usize, h: usize, px: &[Vec3]) {
    let bytes: Vec<u8> = px.iter().flat_map(|c| tone(*c)).collect();
    image::save_buffer(path, &bytes, w as u32, h as u32, image::ColorType::Rgb8).unwrap();
}

/// Straight down. `width` metres across, or the whole visible half of the planet when 0.
fn map(planet: &dyn Ground, sun: Option<DVec3>, centre: DVec3, width: f64, n: usize) -> Vec<Vec3> {
    let r = planet.radius();
    let (e, no, up) = east_north_up(centre);
    let globe = width == 0.0;
    let width = if globe { 2.08 * r } else { width };
    let cell = width / n as f64;
    let dir = |x: f64, y: f64| {
        let (x, y) = ((x + 0.5 - n as f64 / 2.0) * cell, (n as f64 / 2.0 - y - 0.5) * cell);
        if globe {
            let z = 1.0 - (x * x + y * y) / (r * r);
            (z > 0.0).then(|| e * (x / r) + no * (y / r) + up * z.sqrt())
        } else {
            Some((up * r + e * x + no * y).normalize())
        }
    };
    let dust = !planet.has_air();
    let sun = sun.unwrap_or((up * 0.62 - e * 0.62 + no * 0.48).normalize());
    (0..n * n)
        .into_par_iter()
        .map(|i| {
            let (x, y) = ((i % n) as f64, (i / n) as f64);
            let Some(d) = dir(x, y) else { return Vec3::ZERO };
            let s = planet.surface(d, cell * 2.0);
            let (le, ln, lu) = east_north_up(d);
            let at = |v: DVec3| planet.height((d + v * (cell / r)).normalize(), cell * 2.0).max(s.water.max(-1e9));
            let h = s.height.max(s.water);
            let (dx, dy) = (at(le) - h, at(ln) - h);
            // Exaggerate slopes in wide maps, where real ones would vanish.
            let k = if dust { 1.0 } else { (cell / 60.0).powf(0.45).max(1.0) } / cell;
            let normal = (lu - le * (dx * k) - ln * (dy * k)).normalize();
            let light = normal.dot(sun).max(0.0) as f32;
            colour(&s, dust) * (if dust { 0.02 } else { 0.16 } + 1.25 * light)
        })
        .collect()
}

struct View {
    eye: DVec3,
    look: DVec3,
    fov: f64,
}

/// How far the land rises and falls within five kilometres, at growing distances from the landmark.
fn hilly(planet: &Planet) {
    let (e, n, up) = east_north_up(planet.site().landmark);
    for ring in [15e3, 25e3, 40e3, 60e3, 90e3, 130e3, 200e3, 300e3] {
        let mut rises: Vec<(f64, f64, f64)> = (0..48)
            .map(|i| {
                let (s, c) = (i as f64 * std::f64::consts::TAU / 48.0).sin_cos();
                let at = |x: f64, y: f64| planet.surface((up + (e * (c * ring + x) + n * (s * ring + y)) / R).normalize(), 200.0);
                let around: Vec<Surface> = (0..121).map(|k| at((k % 11) as f64 * 500.0 - 2500.0, (k / 11) as f64 * 500.0 - 2500.0)).collect();
                let (low, high) = around.iter().fold((f64::MAX, f64::MIN), |(a, b), s| (a.min(s.height), b.max(s.height)));
                (high - low, around.iter().map(|s| s.forest as f64).sum::<f64>() / 121.0, low)
            })
            .filter(|r| r.2 > 0.0)
            .collect();
        rises.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (n, q) = (rises.len(), |k: usize| rises[(rises.len() - 1) * k / 4].0);
        println!("{:>4} km out: rise in 5 km {:>5.0} {:>5.0} {:>5.0} m (quarters), forest {:.2}", ring / 1e3, q(1), q(2), q(3), rises.iter().map(|r| r.1).sum::<f64>() / n.max(1) as f64);
    }
}

/// Walks outward along each picture column and paints whatever rises above what is already painted.
fn view(planet: &dyn Ground, light_from: Option<DVec3>, v: &View, w: usize, h: usize, trees: bool) -> Vec<Vec3> {
    let (radius, dust) = (planet.radius(), !planet.has_air());
    // From here on everything is measured from the body's own centre.
    let eye = v.eye - planet.center();
    let up = eye.normalize();
    let to = v.look - v.eye;
    let ahead = (to - up * to.dot(up)).normalize();
    let right = ahead.cross(up);
    let pitch = to.dot(up).atan2(to.dot(ahead));
    let f = w as f64 * 0.5 / (v.fov * 0.5).tan();
    let sun = light_from.unwrap_or((up * 0.5 - right * 0.75 - ahead * 0.35).normalize());
    let sky = if dust { Vec3::ZERO } else { Vec3::new(0.42, 0.55, 0.70) };
    let columns: Vec<Vec<Vec3>> = (0..w)
        .into_par_iter()
        .map(|cx| {
            let mut col = vec![Vec3::ZERO; h];
            let a = (cx as f64 + 0.5 - w as f64 * 0.5) / f;
            let side = (ahead + right * a).normalize();
            let squash = 1.0 / (1.0 + a * a).sqrt();
            let mut painted = h as i64;
            let mut dist = 0.3f64;
            while dist < 420_000.0 && painted > 0 {
                let step = (dist * 0.0022).max(0.03);
                let dir = (eye + side * dist).normalize();
                let wide = step.max(dist / f);
                let mut top = planet.height(dir, wide);
                let ground = top;
                let mut s = None;
                if trees && dist > 25.0 {
                    let found = planet.surface(dir, wide);
                    top = top.max(found.water);
                    if found.forest > 0.3 {
                        let p = dir * radius;
                        let crown = ((p.x * 0.31).sin() * (p.y * 0.27 + p.x * 0.05).sin() * (p.z * 0.29).cos()).abs();
                        top += (16.0 + 22.0 * crown) * found.forest as f64;
                    }
                    s = Some(found);
                }
                let q = dir * (radius + top) - eye;
                let (z, y) = (q.dot(ahead).max(1e-3), q.dot(up));
                let tilt = (y.atan2(z / squash) - pitch * squash).max(-1.4);
                let row = (h as f64 * 0.5 - tilt.tan() * f).floor().max(0.0) as i64;
                if row < painted {
                    let s = s.unwrap_or_else(|| planet.surface(dir, wide));
                    let (e, n, u) = east_north_up(dir);
                    let k = wide.max(0.2);
                    let g = |o: DVec3| (planet.height((dir + o * (k / radius)).normalize(), wide) - ground) / k;
                    let normal = if s.water > s.height { u } else { (u - e * g(e) - n * g(n)).normalize() };
                    let light = normal.dot(sun).max(0.0) as f32;
                    let mut c = colour(&s, dust) * (if dust { 0.015 } else { 0.24 * (0.6 + 0.4 * normal.dot(u) as f32) } + 1.2 * light);
                    if s.water > s.height {
                        c = c * 0.5 + sky * 0.35;
                    }
                    let haze = if dust { 0.0 } else { 1.0 - (-(q.length() as f32) / 260_000.0).exp() };
                    let c = c.lerp(sky, haze);
                    for r in row..painted {
                        col[r as usize] = c;
                    }
                    painted = row;
                }
                dist += step;
            }
            for r in 0..painted.max(0) {
                col[r as usize] = sky * (0.75 + 0.4 * r as f32 / h as f32);
                if dust {
                    // The planet hangs in the black.
                    let tilt = ((h as f64 * 0.5 - r as f64) / f).atan() + pitch * squash;
                    let ray = side * tilt.cos() + up * tilt.sin();
                    let b = v.eye.dot(ray);
                    let inside = b * b - v.eye.length_squared() + R * R;
                    if b < 0.0 && inside > 0.0 {
                        let n = (v.eye + ray * (-b - inside.sqrt())).normalize();
                        col[r as usize] = Vec3::new(0.10, 0.30, 0.42) * (0.02 + 1.2 * n.dot(sun).max(0.0) as f32);
                    }
                }
            }
            col
        })
        .collect();
    (0..w * h).map(|i| columns[i % w][i / w]).collect()
}

fn speed(planet: &Planet) {
    let site = planet.site();
    let time = |name: &str, centre: DVec3, spread: f64, min: f64| {
        let n = 100_000;
        let (e, no, _) = east_north_up(centre);
        let dirs: Vec<DVec3> = (0..n)
            .map(|i| {
                let t = i as f64 * 0.618_034;
                (centre + (e * (t.fract() - 0.5) + no * (i as f64 / n as f64 - 0.5)) * (spread / R)).normalize()
            })
            .collect();
        let t = Instant::now();
        let sum: f64 = dirs.iter().map(|d| planet.height(*d, min)).sum();
        let a = t.elapsed().as_secs_f64() / n as f64 * 1e6;
        let t = Instant::now();
        let more: f64 = dirs.iter().map(|d| planet.surface(*d, min).height).sum();
        let b = t.elapsed().as_secs_f64() / n as f64 * 1e6;
        assert_eq!(sum, more);
        println!("{name:<28} height {a:.2} us, surface {b:.2} us");
    };
    time("far away, all detail", -site.landing, 3e5, 0.0);
    time("far away, 1 km and up", -site.landing, 3e6, 1000.0);
    time("mountains, all detail", planet.range(), 5e4, 0.0);
    time("mountains, 16 m and up", planet.range(), 5e4, 16.0);
    time("country, all detail", (site.landing + DVec3::Y * 0.015).normalize(), 5e4, 0.0);
    time("valley, all detail", site.valley, 8e3, 0.0);
    time("valley, 30 m and up", site.valley, 2e4, 30.0);
    time("clearing, all detail", site.landing, 100.0, 0.0);
}

/// The ridge alone in black, 200 pixels wide and three times as large beneath, overhang included.
fn silhouette(planet: &Planet, path: &str, eye: DVec3, look: DVec3, fov: f64) {
    let site = planet.site();
    let (e, no, up) = east_north_up(site.valley);
    let ahead = (look - eye).normalize();
    let right = ahead.cross(eye.normalize()).normalize();
    let above = right.cross(ahead);
    let n = 2000usize;
    let cell = 19.0;
    let points: Vec<Option<DVec3>> = (0..n * n)
        .into_par_iter()
        .map(|i| {
            let (x, y) = ((i % n) as f64 - n as f64 / 2.0, (i / n) as f64 - n as f64 / 2.0);
            let dir = (up * R + e * (x * cell) + no * (y * cell)).normalize();
            let s = planet.surface(dir, 40.0);
            let h = s.height;
            (s.rock > 0.3 && x.hypot(y) * cell < 21_000.0).then(|| dir * (R + h) + planet.overhang(dir, h) - eye)
        })
        .collect();
    let (w, h) = (600usize, 400usize);
    let mut px = vec![Vec3::splat(3.0); w * h];
    let f = w as f64 * 0.5 / (fov * 0.5).tan();
    let mut dot = |q: DVec3| {
        let z = q.dot(ahead);
        let (x, y) = (w as f64 * 0.5 + q.dot(right) / z * f, h as f64 * 0.5 - q.dot(above) / z * f);
        if z > 0.0 && x >= 0.0 && y >= 0.0 && x < w as f64 && y < h as f64 {
            px[y as usize * w + x as usize] = Vec3::ZERO;
        }
    };
    for i in 0..n * (n - 1) - 1 {
        let Some(a) = points[i] else { continue };
        for j in [i + 1, i + n] {
            let Some(b) = points[j] else { continue };
            let steps = ((b - a).length() / 7.0).ceil() as usize;
            for s in 0..steps {
                dot(a.lerp(b, s as f64 / steps as f64));
            }
        }
    }
    save(path, w, h, &px);
}

/// What stands above the horizon around the clearing, and the ground between it and the summit.
fn profile(planet: &Planet) {
    let site = planet.site();
    let up = site.landing;
    let ground = planet.height(up, 0.0);
    let eye = up * (R + ground + 1.7);
    let to = site.landmark - up * site.landmark.dot(up);
    let (ahead, far) = (to.normalize(), to.length() * R);
    let right = ahead.cross(up);
    let rise = |dir: DVec3| {
        let q = dir * (R + planet.height(dir, 2.0)) - eye;
        q.dot(up).atan2((q - up * q.dot(up)).length()).to_degrees()
    };
    println!("summit {far:.0} m away, {:.0} m above the clearing, {:.1} degrees up", planet.height(site.landmark, 0.0) - ground, rise(site.landmark));
    println!("towards the summit: metres away, height above the clearing, degrees up");
    for i in 1..=20 {
        let d = far * i as f64 / 20.0;
        let dir = (up + ahead * (d / R)).normalize();
        println!("  {d:6.0} {:6.0} {:6.1}", planet.height(dir, 2.0) - ground, rise(dir));
    }
    println!("skyline: degrees right of the summit, degrees up, metres away");
    for a in (-180..180).step_by(15) {
        let (s, c) = (a as f64).to_radians().sin_cos();
        let side = ahead * c + right * s;
        let mut best = (-90.0, 0.0);
        let mut d = 5.0f64;
        while d < 300_000.0 {
            let e = rise((up + side * (d / R)).normalize());
            if e > best.0 {
                best = (e, d);
            }
            d *= 1.01;
        }
        println!("  {a:5} {:6.1} {:8.0}", best.0, best.1);
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let out = args.next().expect("give an output folder");
    let only: Vec<String> = args.collect();
    let t = Instant::now();
    let planet = Arc::new(Planet::new(1));
    println!("planet ready in {:.2} s", t.elapsed().as_secs_f32());
    let wanted = |n: &str| only.is_empty() || only.iter().any(|o| o == n);
    std::fs::create_dir_all(&out).unwrap();
    let site = *planet.site();
    // The snowy range from where a player would come down on it.
    {
        let (e, n, up) = east_north_up(planet.range());
        let from = |x: f64, y: f64, h: f64| {
            let d = (up + (e * x + n * y) / R).normalize();
            d * (R + h)
        };
        let ground = |x: f64, y: f64| planet.height((up + (e * x + n * y) / R).normalize(), 0.0);
        let near = |x: f64, y: f64, h: f64| from(x, y, ground(x, y).max(0.0) + h);
        // The highest ground close by, and the highest that stands well away from it.
        let all: Vec<(f64, f64, f64)> = (0..14_400).into_par_iter().map(|k| ((k % 120) as f64 * 200.0 - 12e3, (k / 120) as f64 * 200.0 - 12e3)).map(|(x, y)| (x, y, ground(x, y))).collect();
        let best = |from: (f64, f64)| *all.iter().filter(|p| (p.0 - from.0).hypot(p.1 - from.1) > 5e3).max_by(|a, b| a.2.total_cmp(&b.2)).unwrap();
        let high = best((1e6, 0.0));
        let second = best((high.0, high.1));
        let lakes = planet.lakes();
        let tarn = lakes.iter().map(|d| (d.dot(e) / d.dot(up) * R, d.dot(n) / d.dot(up) * R)).min_by(|a, b| a.0.hypot(a.1).total_cmp(&b.0.hypot(b.1))).unwrap_or((0.0, 0.0));
        // The shore opposite the highest ground.
        let towards = (high.0 - tarn.0).atan2(high.1 - tarn.1);
        let mut shore = tarn;
        while planet.surface((up + (e * shore.0 + n * shore.1) / R).normalize(), 0.0).water > ground(shore.0, shore.1) && (shore.0 - tarn.0).hypot(shore.1 - tarn.1) < 900.0 {
            shore = (shore.0 - 4.0 * towards.sin(), shore.1 - 4.0 * towards.cos());
        }
        let (spot, ahead) = planet.pass();
        let pass = (spot.dot(e) / spot.dot(up) * R, spot.dot(n) / spot.dot(up) * R);
        let look = (ahead.dot(e), ahead.dot(n));
        println!("pass at {:.0} {:.0}, {:.0} m up", pass.0, pass.1, ground(pass.0, pass.1));
        println!("{} lakes, nearest at {:.0} {:.0}, shore {:.0} m from its middle", lakes.len(), tarn.0, tarn.1, (shore.0 - tarn.0).hypot(shore.1 - tarn.1));
        println!("highest {:.0} m at {:.0} {:.0}, then {:.0} m", high.2, high.0, high.1, second.2);
        for (name, eye, look, fov) in [
            ("range-100", from(-20e3, 130e3, 100e3), from(0.0, 10e3, 2e3), 0.95),
            ("range-30", from(10e3, 62e3, 30e3), from(0.0, 12e3, 3e3), 1.0),
            ("range-7", from(4e3, 30e3, 8.5e3), from(-2e3, 8e3, 3.5e3), 1.1),
            ("range-3", near(3e3, 9e3, 900.0), from(-3e3, -6e3, 4e3), 1.2),
            ("range-lake", near(shore.0, shore.1, 1.7), near(high.0, high.1, 0.0), 1.3),
            ("range-lake-high", near(shore.0 * 1.0 + 900.0, shore.1 - 700.0, 700.0), near(tarn.0, tarn.1, 0.0), 1.2),
            ("range-foot", near(pass.0 + 110.0 * look.0, pass.1 + 110.0 * look.1, 1.7), near(pass.0 + 6e3 * look.0, pass.1 + 6e3 * look.1, -400.0), 1.25),
            ("range-foot-back", near(pass.0, pass.1, 1.7), near(pass.0 - 6e3 * look.0, pass.1 - 6e3 * look.1, 1_500.0), 1.25),
            ("range-pass", near(pass.0 - 1_400.0 * look.0, pass.1 - 1_400.0 * look.1, 1_500.0), near(pass.0 + 500.0 * look.0, pass.1 + 500.0 * look.1, 0.0), 1.2),
        ] {
            if wanted(name) {
                save(&format!("{out}/view-{name}.png"), 1200, 675, &view(&*planet, None, &View { eye, look, fov }, 1200, 675, name.contains("lake")));
            }
        }
    }
    if wanted("speed") {
        speed(&planet);
    }
    if wanted("hilly") {
        hilly(&planet);
    }
    if wanted("profile") {
        profile(&planet);
    }
    if wanted("silhouettes") {
        let to = (site.landmark - site.landing * site.landmark.dot(site.landing)).normalize();
        let place = |back: f64, side: f64, h: f64| {
            let d = (site.landing - to * (back / R) + to.cross(site.landing) * (side / R)).normalize();
            d * (R + 390.0 + h)
        };
        let aim = |h: f64| site.landmark * (R + 390.0 + h);
        // The trip's own cameras at the break in the cloud, on approach and in the clearing.
        for (name, eye, look, fov) in [
            ("orbit", place(230_000.0, -42_000.0, 165_000.0), site.valley * (R + 800.0), 0.17),
            ("approach", place(13_000.0, -1_900.0, 5_200.0), aim(900.0), 1.35),
            ("clearing", place(0.0, 0.0, 1.7), aim(1_700.0), 1.5),
        ] {
            silhouette(&planet, &format!("{out}/shape-{name}.png"), eye, look, fov);
        }
    }
    let n = 900;
    let maps = [
        ("globe", site.landmark, 0.0),
        ("globe-east", (DVec3::Y.cross(site.landmark) - site.landmark * 0.5).normalize(), 0.0),
        ("globe-west", (-DVec3::Y.cross(site.landmark) - site.landmark * 0.5).normalize(), 0.0),
        ("4000km", site.landmark, 4e6),
        ("1000km", site.landmark, 1e6),
        ("range-330km", planet.range(), 3.3e5),
        ("range-120km", planet.range(), 1.2e5),
        ("range-30km", planet.range(), 3e4),
        ("range-8km", planet.range(), 8e3),
        ("460km", site.landmark, 4.6e5),
        ("100km", site.landmark, 1e5),
        ("200km", site.landmark, 2e5),
        ("40km", site.valley, 4e4),
        ("10km", site.landing, 1e4),
        ("summit", site.landmark, 2.6e3),
        ("1km", site.landing, 1e3),
        ("100m", site.landing, 1e2),
    ];
    for (name, centre, width) in maps {
        if wanted(name) {
            let t = Instant::now();
            save(&format!("{out}/map-{name}.png"), n, n, &map(&*planet, None, centre, width, n));
            println!("map-{name} {:.1} s", t.elapsed().as_secs_f32());
        }
    }
    let (e, no, up) = east_north_up(site.landing);
    let from = |x: f64, y: f64, h: f64| {
        let d = (up * R + e * x + no * y).normalize();
        let s = planet.surface(d, 0.0);
        d * (R + s.height.max(s.water) + h)
    };
    let summit = |h: f64| site.landmark * (R + 390.0 + h);
    // Metres east and north of the clearing, height above ground, aim above the valley floor, field of view, trees.
    let views = [
        ("ground", from(0.0, 0.0, 1.7), summit(1500.0), 1.25, false),
        ("ground-trees", from(0.0, 0.0, 1.7), summit(1500.0), 1.25, true),
        ("horn", from(0.0, 0.0, 1.7), summit(2100.0), 0.42, false),
        ("ground-south", from(0.0, 0.0, 1.7), from(-2000.0, -9000.0, 100.0), 1.25, false),
        ("bank", from(-150.0, -350.0, 3.0), from(300.0, 500.0, 2.0), 1.1, false),
        ("low", from(500.0, -5000.0, 700.0), summit(1300.0), 1.3, false),
        ("approach", from(-3000.0, -16000.0, 4500.0), summit(700.0), 1.2, false),
        ("gap", from(-26000.0, 2000.0, 2500.0), summit(1000.0), 1.1, false),
        ("back", from(12000.0, 21000.0, 3500.0), summit(1500.0), 1.2, false),
        ("far", from(-20000.0, -70000.0, 9000.0), summit(1000.0), 0.7, false),
    ];
    for (name, eye, look, fov, trees) in views {
        if wanted(name) {
            let t = Instant::now();
            save(&format!("{out}/view-{name}.png"), 1200, 675, &view(&*planet, None, &View { eye, look, fov }, 1200, 675, trees));
            println!("view-{name} {:.1} s", t.elapsed().as_secs_f32());
        }
    }
    moon(&planet, &out, &wanted);
}

fn moon(planet: &Arc<Planet>, out: &str, wanted: &dyn Fn(&str) -> bool) {
    let site = planet.site();
    let onward = site.landmark.reject_from(site.landing).normalize();
    let sun = (site.landing * 0.26 + onward.cross(site.landing) * 0.955 - onward * 0.13).normalize();
    // The planet has turned a little by the time the scripted trip gets there.
    let sun = glam::DQuat::from_rotation_y(-240.0 * std::f64::consts::TAU / 86_400.0) * sun;
    let t = Instant::now();
    let bodies = Bodies::new(planet.clone(), sun);
    let ground = &*bodies.moon;
    println!("moon ready in {:.2} s", t.elapsed().as_secs_f32());
    let (landing, home) = (ground.landing(), -ground.center().normalize());
    let degrees = |a: f64| a.clamp(-1.0, 1.0).asin().to_degrees();
    println!("moon landing: planet {:.1} degrees up, sun {:.1} degrees up, planet {:.0}% lit", degrees(landing.dot(home)), degrees(landing.dot(sun)), 50.0 - 50.0 * home.dot(sun));
    if wanted("moon-profile") {
        let spot = ground.landing();
        let onward = (-ground.center()).normalize().reject_from(spot).normalize();
        for m in [0.0, 20.0, 30.0, 40.0, 60.0, 100.0, 200.0, 500.0, 1000.0, 1500.0, 2500.0, 4000.0, 6000.0, 8000.0, 10_000.0, 11_000.0, 12_000.0, 14_000.0f64] {
            let h = |m: f64| ground.height((spot + onward * (m / ground.radius())).normalize(), 1.0);
            println!("moon profile {m:>6} m out: {:>6.0} m, {:>3.0} degrees", h(m) - h(0.0), ((h(m + 5.0) - h(m - 5.0)) / 10.0).atan().to_degrees());
        }
        // How high the wall's shadow reaches where the middle peak stands, and how much of the peak is above it.
        let r = ground.radius();
        let place = |x: f64, y: f64| (spot + (onward * x + onward.cross(spot) * y) / r).normalize();
        let (top, x, y) = (0..6_400).map(|k| (4_700.0 + (k % 80) as f64 * 25.0, (k / 80) as f64 * 25.0 - 1_000.0)).map(|(x, y)| (ground.height(place(x, y), 1.0), x, y)).max_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
        let floor = ground.height(place(4_000.0, 0.0), 1.0);
        let clear = |h: f64| (30..400).all(|k| {
            let q = place(x, y) * (r + h) + sun * (k as f64 * 50.0);
            q.length() - r > ground.height(q.normalize(), 20.0)
        });
        let edge = (0..400).map(|k| floor + k as f64 * 5.0).find(|h| clear(*h)).unwrap_or(f64::NAN);
        println!("peak {:.0} m above the floor, {x:.0} m onward, {y:.0} m right; shadow reaches {:.0} m, so {:.0} m stand in the sun", top - floor, edge - floor, top - edge);
        let eye = place(30.0, -20.0) * (r + ground.height(place(30.0, -20.0), 0.0) + 1.7);
        let up = eye.normalize();
        let rises = |x: f64, y: f64| { let q = place(x, y); let d = q * (r + ground.height(q, 5.0)) - eye; (d.dot(up) / d.length()).asin().to_degrees() };
        println!("from the edge: peak at {:.1} degrees, skyline behind it at {:.1}", rises(x, y), (100..180).map(|k| rises(k as f64 * 100.0, y * k as f64 * 100.0 / x)).fold(-90.0, f64::max));
        // The steepest two metres anywhere on the way over the crest.
        let right = onward.cross(spot);
        let h = |x: f64, y: f64| ground.height((spot + (onward * x + right * y) / ground.radius()).normalize(), 0.0);
        for from in [0.0, 14.0, 25.0, 35.0, 45.0, 60.0] {
            let steps = (0..1600).map(|k| (from + (k % 40) as f64 * 0.375, (k / 40) as f64 - 20.0));
            let worst = steps.map(|(x, y)| ((h(x + 1.0, y) - h(x - 1.0, y)).hypot(h(x, y + 1.0) - h(x, y - 1.0)) / 2.0, x, y)).max_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
            println!("steepest from {from} m on: {:.2} at {:.0} m out, {:.0} m aside", worst.0, worst.1, worst.2);
        }
    }
    if wanted("moon-speed") {
        let n = 60_000;
        for (name, spread, min) in [("boots", 100.0, 0.0), ("10 m and up", 1e4, 10.0), ("1 km and up", 1e6, 1000.0)] {
            let (e, no, _) = east_north_up(landing);
            let dirs: Vec<DVec3> = (0..n).map(|i| (landing + (e * ((i as f64 * 0.618_034).fract() - 0.5) + no * (i as f64 / n as f64 - 0.5)) * (spread / ground.radius())).normalize()).collect();
            let t = Instant::now();
            let sum: f64 = dirs.iter().map(|d| ground.height(*d, min)).sum();
            println!("moon {name:<14} height {:.2} us (average {:.0} m)", t.elapsed().as_secs_f64() / n as f64 * 1e6, sum / n as f64);
        }
    }
    for (name, centre, width) in [
        ("moon-face", home, 0.0),
        ("moon-600km", landing, 6e5),
        ("moon-60km", landing, 6e4),
        ("moon-6km", landing, 6e3),
        ("moon-600m", landing, 6e2),
        ("moon-60m", landing, 6e1),
    ] {
        if wanted(name) {
            // The face as it is lit, closer maps with the light from the side.
            save(&format!("{out}/map-{name}.png"), 900, 900, &map(ground, (width == 0.0).then_some(sun), centre, width, 900));
        }
    }
    if wanted("moon-seen") {
        // The same camera as `moon-near` in the sky_views example, so both pictures of the moon can be laid over each other.
        let center = ground.center();
        let eye = center * (1.0 - 3.6 * ground.radius() / center.length()) - center;
        let ahead = -eye.normalize();
        let right = ahead.cross(site.landing).normalize();
        let up = right.cross(ahead);
        let n = 900;
        let tan = 20f64.to_radians().tan();
        let px: Vec<Vec3> = (0..n * n)
            .into_par_iter()
            .map(|i| {
                let (x, y) = (((i % n) as f64 + 0.5) / n as f64 * 2.0 - 1.0, 1.0 - ((i / n) as f64 + 0.5) / n as f64 * 2.0);
                let ray = (ahead + right * (x * tan) + up * (y * tan)).normalize();
                let b = eye.dot(ray);
                let inside = b * b - eye.length_squared() + ground.radius().powi(2);
                if inside < 0.0 {
                    return Vec3::ZERO;
                }
                let d = (eye + ray * (-b - inside.sqrt())).normalize();
                let cell = 2.6 * ground.radius() * 2.0 * tan / n as f64;
                let s = ground.surface(d, cell * 2.0);
                let (e, no, u) = east_north_up(d);
                let g = |v: DVec3| (ground.height((d + v * (cell / ground.radius())).normalize(), cell * 2.0) - s.height) / cell;
                let normal = (u - e * g(e) - no * g(no)).normalize();
                colour(&s, true) * (0.005 + 1.4 * normal.dot(sun).max(0.0) as f32)
            })
            .collect();
        save(&format!("{out}/map-moon-seen.png"), n, n, &px);
    }
    let onward = home.reject_from(landing).normalize();
    let right = onward.cross(landing);
    let from = |along: f64, aside: f64, h: f64| {
        let d = (landing + (onward * along + right * aside) / ground.radius()).normalize();
        ground.point(d, 0.0) + d * h
    };
    for (name, eye, look, fov) in [
        ("moon-stand", from(0.0, 0.0, 1.7), from(3000.0, 0.0, 900.0), 1.2),
        ("moon-crest", from(13.0, 0.0, 1.7), from(4000.0, 1200.0, 300.0), 1.3),
        ("moon-behind", from(-900.0, 300.0, 160.0), from(3000.0, 0.0, 200.0), 1.2),
        ("moon-back", from(30.0, 0.0, 1.7), from(9_000.0, 0.0, 700.0), 1.35),
        ("moon-rim", from(-2_500.0, 2_500.0, 1_800.0), from(6_000.0, 0.0, -1_200.0), 1.2),
        ("moon-high", from(-30_000.0, 0.0, 14_000.0), from(8_000.0, 0.0, 0.0), 1.2),
    ] {
        if wanted(name) {
            save(&format!("{out}/view-{name}.png"), 1200, 675, &view(ground, Some(sun), &View { eye, look, fov }, 1200, 675, false));
        }
    }
}
