//! Continents, mountain belts, ocean floor and climate for the whole planet, worn down by rivers.

use super::erosion::{self, AROUND, Mesh, Rock};
use super::grid::{Cube, face_dir, main_face, on_face};
use super::noise::{at, fbm, hash, lerp, smoothstep, unit};
use super::local::Local;
use super::{PLANET_RADIUS as R, cache::Cache};
use glam::DVec3;
use rayon::prelude::*;

const N: usize = 1024;
const CLIMATE_N: usize = 256;

pub const CODE: &[&str] = &[include_str!("globe.rs"), include_str!("erosion.rs"), include_str!("grid.rs"), include_str!("noise.rs"), include_str!("local.rs")];

pub struct Globe {
    pub height: Cube,
    /// Typical steepness of the surroundings, 0 on plains to about 1 in high mountains.
    pub relief: Cube,
    /// Rainfall, 0 desert to 1 rainforest.
    pub rain: Cube,
}

struct Plate {
    centre: DVec3,
    spin: DVec3,
}

pub struct Plan {
    seed: u32,
    plates: Vec<Plate>,
    local: Local,
}

/// What the ground looked like before rivers.
struct Raw {
    height: f64,
    uplift: f64,
}

impl Plan {
    pub fn new(seed: u32, local: Local) -> Self {
        let random = |i: i32, k: i32| {
            let u = |c| unit(hash(i, k, c, seed)) * 2.0 - 1.0;
            // Reject corners of the cube so directions are even.
            let mut c = 0;
            loop {
                let v = DVec3::new(u(c), u(c + 1), u(c + 2));
                if v.length_squared() < 1.0 && v.length_squared() > 0.01 {
                    return v;
                }
                c += 3;
            }
        };
        let plates = (0..18).map(|i| Plate { centre: random(i, 0).normalize(), spin: random(i, 1) }).collect();
        Self { seed, plates, local }
    }

    fn raw(&self, dir: DVec3) -> Raw {
        let s = self.seed;
        let p = dir * R;
        let warp = DVec3::new(fbm(p, 5.0e6, 5, 0.55, s + 11), fbm(p, 5.0e6, 5, 0.55, s + 12), fbm(p, 5.0e6, 5, 0.55, s + 13));
        let q = (dir + warp * 0.32).normalize();

        // Plates push together or pull apart where they meet.
        let (mut a, mut b) = ((-2.0, 0), (-2.0, 0));
        for (i, plate) in self.plates.iter().enumerate() {
            let d = q.dot(plate.centre);
            if d > a.0 {
                b = a;
                a = (d, i);
            } else if d > b.0 {
                b = (d, i);
            }
        }
        let edge = (b.0.clamp(-1.0, 1.0).acos() - a.0.clamp(-1.0, 1.0).acos()) * 0.5 * R;
        let (pa, pb) = (&self.plates[a.1], &self.plates[b.1]);
        let across = (pb.centre - pa.centre).normalize();
        let push = (pa.spin.cross(q) - pb.spin.cross(q)).dot(across);
        let squeeze = smoothstep(0.05, 0.8, push);
        let rift = smoothstep(0.05, 0.8, -push);

        // Distance inland in kilometres, roughly.
        let shape = fbm(p + warp * 9.0e5, 8.5e6, 7, 0.52, s + 1) * 1.15 + fbm(p, 1.6e6, 5, 0.6, s + 2) * 0.22;
        let mut inland = shape * 2600.0 - 150.0 + squeeze * 500.0 * (-edge / 5.0e5).exp();

        // The landmark's own country: a coast to the north-west, high ground to the south-east.
        let (x, y) = self.local.to_local(dir);
        let near = (x * x + y * y).sqrt();
        let home = if self.local.faces(dir) { 1.0 - smoothstep(2.6e5, 1.1e6, near) } else { 0.0 };
        let along = (x - y) * std::f64::consts::FRAC_1_SQRT_2;
        let bend = fbm(p, 2.4e5, 5, 0.55, s + 3) * 1.1e5;
        inland = lerp(inland, (along + bend + 1.75e5) * 1e-3, home);

        let belt_noise = 0.65 + 0.7 * fbm(p, 9.0e5, 4, 0.55, s + 4);
        let mut belt = squeeze * (-(edge / 2.4e5).powi(2)).exp() * belt_noise * smoothstep(-250.0, 200.0, inland);
        let old = smoothstep(0.25, 0.65, fbm(p, 2.6e6, 4, 0.5, s + 5)) * 0.35 * smoothstep(0.0, 300.0, inland);
        belt = (belt + old).max(0.0);
        let home_belt = {
            // A belt that rises in the south-east and bends round the north, so it stands behind the ridge on the way down.
            let cross = (x + y) * std::f64::consts::FRAC_1_SQRT_2;
            let bow = fbm(p, 3.0e5, 4, 0.5, s + 14) * 9.0e4;
            let line = 1.28e5 - 1.5e5 * (cross.max(0.0) / 1.9e5).powi(2);
            (-((along + bow - line) / 4.6e4).powi(2)).exp() * (0.85 + 0.9 * fbm(p, 1.4e5, 4, 0.55, s + 6)) * smoothstep(6.5e5, 3.5e5, near)
        };
        belt = lerp(belt, home_belt, home).max(0.0);

        let height = if inland > 0.0 {
            let plain = 35.0 * (1.0 - (-inland / 60.0).exp()) + 420.0 * (1.0 - (-inland / 900.0).exp());
            let bumps = fbm(p, 4.0e5, 6, 0.55, s + 7);
            plain + bumps.max(-0.6) * (plain * 0.8 + 900.0 * belt) + belt * 1500.0
        } else {
            let d = -inland;
            let shelf = -110.0 * smoothstep(0.0, 90.0, d) - 6.0 * smoothstep(0.0, 6.0, d);
            let deep = -4100.0 * smoothstep(90.0, 420.0, d);
            let ridge = rift * 2100.0 * (-edge / 3.5e5).exp() * smoothstep(300.0, 700.0, d);
            let trench = -3000.0 * squeeze * (-(edge / 7.0e4).powi(2)).exp() * smoothstep(250.0, 500.0, d);
            // Chains of volcanic islands.
            let hot = smoothstep(0.55, 0.95, at(p, 1.7e6, s + 8)) * smoothstep(0.1, 0.8, at(p, 2.3e5, s + 9)) * 5600.0;
            shelf + deep + ridge + trench + hot + 380.0 * fbm(p, 3.0e5, 5, 0.6, s + 10) * smoothstep(100.0, 400.0, d)
        };
        Raw { height, uplift: belt }
    }
}

struct CubeMesh {
    n: usize,
}

impl CubeMesh {
    fn dir(&self, i: usize) -> DVec3 {
        let n = self.n;
        let c = |c: usize| (c as f64 + 0.5) * 2.0 / n as f64 - 1.0;
        face_dir(i / (n * n), c(i % n), c(i / n % n))
    }
}

impl Mesh for CubeMesh {
    fn len(&self) -> usize {
        6 * self.n * self.n
    }
    fn neighbours(&self, i: usize) -> [u32; 8] {
        let n = self.n as i32;
        let face = i / (self.n * self.n);
        let (x, y) = ((i % self.n) as i32, (i / self.n % self.n) as i32);
        AROUND.map(|(dx, dy)| {
            let (a, b) = (x + dx, y + dy);
            if a >= 0 && b >= 0 && a < n && b < n {
                return (face as i32 * n * n + b * n + a) as u32;
            }
            let c = |c: i32| (c as f64 + 0.5) * 2.0 / n as f64 - 1.0;
            let dir = face_dir(face, c(a), c(b));
            let f = main_face(dir);
            let (u, v) = on_face(f, dir);
            let g = |a: f64| (((a + 1.0) * 0.5 * n as f64) as i32).clamp(0, n - 1);
            (f as i32 * n * n + g(v) * n + g(u)) as u32
        })
    }
    fn distance(&self, _: usize, k: usize) -> f32 {
        // Cells vary by a fifth across a face. Rivers do not mind.
        let cell = R * std::f64::consts::FRAC_PI_2 / self.n as f64 * 0.88;
        cell as f32 * if k < 4 { 1.0 } else { std::f32::consts::SQRT_2 }
    }
    fn area(&self, _: usize) -> f32 {
        let cell = R * std::f64::consts::FRAC_PI_2 / self.n as f64 * 0.88;
        (cell * cell) as f32
    }
}

fn carve(plan: &Plan) -> Vec<f32> {
    let mut height: Vec<f32> = Vec::new();
    for (n, steps) in [(256usize, 36), (512, 10), (N, 4)] {
        let mesh = CubeMesh { n };
        let coarse = (!height.is_empty()).then(|| Cube::new(n / 2, &height, 1));
        let cells: Vec<(f32, f32, f32)> = (0..mesh.len())
            .into_par_iter()
            .map(|i| {
                let dir = mesh.dir(i);
                let raw = plan.raw(dir);
                let cell = R * 1.4 / n as f64;
                let h = match &coarse {
                    // Land keeps its rivers. The sea floor and the coast come straight from the plan.
                    Some(c) if raw.height > 0.0 => {
                        let bump = at(dir * R, cell * 2.5, plan.seed + 40 + n as u32) * (15.0 + 140.0 * raw.uplift);
                        (c.sample(dir, 0) as f64 + bump).max(2.0)
                    }
                    _ => raw.height,
                };
                let soft = 0.6 + 0.8 * unit(hash(i as i32, 0, 0, plan.seed));
                (h as f32, raw.uplift as f32, soft as f32)
            })
            .collect();
        height = cells.iter().map(|c| c.0).collect();
        let fixed: Vec<bool> = height.iter().map(|&h| h <= 0.0).collect();
        let softness: Vec<f32> = cells.iter().map(|c| c.2).collect();
        let uplift: Vec<f32> = cells.iter().map(|c| 3.0 + 190.0 * c.1).collect();
        let steepest = vec![0.35; mesh.len()];
        for _ in 0..steps {
            erosion::step(&mesh, &mut height, &fixed, &Rock { softness: &softness, steepest: &steepest, uplift: &uplift }, 55.0);
        }
    }
    height
}

impl Globe {
    pub fn new(plan: &Plan, cache: &Cache) -> Self {
        let height = cache.get("globe", CODE, 6 * N * N, || carve(plan));

        let mesh = CubeMesh { n: N };
        // Steepness of each cell, softened by averaging into the coarser grid.
        let steep: Vec<f32> = (0..mesh.len())
            .into_par_iter()
            .map(|i| {
                let mut top = 0.0f32;
                for (k, j) in mesh.neighbours(i).into_iter().enumerate() {
                    top = top.max((height[j as usize].max(0.0) - height[i].max(0.0)).abs() / mesh.distance(i, k));
                }
                (top / 0.09).min(1.4)
            })
            .collect();
        let relief = Cube::new(N / 4, &Cube::averaged(&steep, N, 2), 1);

        let small = Cube::averaged(&height, N, 2);
        let rain = Cube::new(CLIMATE_N, &rain(plan, &small), 1);
        Self { height: Cube::new(N, &height, 6), relief, rain }
    }

    /// Takes over a finer grid's heights where it is authoritative. `inner` gives weight and height at local metres.
    pub fn adopt(&mut self, local: &Local, inner: impl Fn(f64, f64) -> (f64, f32) + Sync) {
        let mesh = CubeMesh { n: N };
        let height = self.height.unpadded();
        let new: Vec<f32> = (0..mesh.len())
            .into_par_iter()
            .map(|i| {
                let dir = mesh.dir(i);
                if !local.faces(dir) {
                    return height[i];
                }
                let (x, y) = local.to_local(dir);
                let (w, h) = inner(x, y);
                lerp(height[i] as f64, h as f64, w) as f32
            })
            .collect();
        self.height = Cube::new(N, &new, 6);
    }
}

/// Carries moist air along the prevailing winds. Sea wets it, land and mountains wring it out.
fn rain(plan: &Plan, height: &[f32]) -> Vec<f32> {
    let n = CLIMATE_N;
    let mesh = CubeMesh { n };
    let dirs: Vec<DVec3> = (0..mesh.len()).map(|i| mesh.dir(i)).collect();
    let index = |dir: DVec3| {
        let f = main_face(dir);
        let (a, b) = on_face(f, dir);
        let g = |a: f64| (((a + 1.0) * 0.5 * n as f64) as usize).min(n - 1);
        f * n * n + g(b) * n + g(a)
    };
    let upwind: Vec<usize> = dirs
        .par_iter()
        .map(|&d| {
            let east = DVec3::Y.cross(d).normalize_or(DVec3::X);
            let north = d.cross(east);
            let lat = d.y.asin().to_degrees();
            // Trade winds blow west near the equator, westerlies blow east further out.
            let zonal = -(lat.abs() * 3.0).to_radians().cos();
            let to_equator = if lat.abs() < 30.0 { -lat.signum() * 0.35 } else { lat.signum() * 0.35 };
            let swirl = at(d * R, 3.0e6, plan.seed + 60);
            let wind = east * (zonal + 0.35 * swirl) + north * (to_equator + 0.6 * swirl);
            index((d - wind.normalize_or(east) * 0.011).normalize())
        })
        .collect();
    let mut air = vec![0.6f32; mesh.len()];
    let mut wet = vec![0.0f32; mesh.len()];
    for _ in 0..260 {
        let next: Vec<(f32, f32)> = (0..mesh.len())
            .into_par_iter()
            .map(|i| {
                let j = upwind[i];
                let mut a = air[j];
                if height[i] <= 0.0 {
                    a += (1.0 - a) * 0.12;
                    return (a, a * 0.5);
                }
                let climb = ((height[i].max(0.0) - height[j].max(0.0)) / 700.0).clamp(0.0, 1.0);
                let fall = a * (0.022 + 0.35 * climb);
                // Forests give back much of what falls.
                a += -fall + 0.011 * (1.0 - a);
                (a, fall * 9.0 + a * 0.55)
            })
            .collect();
        for (i, (a, w)) in next.into_iter().enumerate() {
            air[i] = a;
            wet[i] = w;
        }
    }
    let mut out: Vec<f32> = wet
        .par_iter()
        .zip(&dirs)
        .map(|(&w, &d)| {
            let lat = d.y.asin().to_degrees().abs();
            let band = 1.0 - smoothstep(6.0, 17.0, lat) + 0.55 * smoothstep(33.0, 50.0, lat);
            let v = w as f64 * 0.8 + band * 0.45 - 0.02 + 0.3 * fbm(d * R, 1.1e6, 5, 0.6, plan.seed + 61);
            let near = if plan.local.faces(d) {
                let (x, y) = plan.local.to_local(d);
                1.0 - smoothstep(2.5e5, 9.0e5, (x * x + y * y).sqrt())
            } else {
                0.0
            };
            lerp(v, 0.86, near).clamp(0.0, 1.0) as f32
        })
        .collect();
    for _ in 0..3 {
        erosion::creep(&mesh, &mut out, &vec![false; mesh.len()], |_| 0.2);
    }
    out
}
