//! The great storm on the coast beyond the landmark's horizon: where it stands, how deep under it the eye is, its
//! lightning, the rain before the eye, and a flight through it to the hole in its middle.
//! Its clouds are painted in clouds_weather.wgsl. Costs nothing anywhere else.

use bytemuck::{Pod, Zeroable};
use glam::{DVec2, DVec3, dvec2};

use crate::gpu::{Gpu, HDR_FORMAT, Later, OVER_BACKGROUND, texture_entry};
use crate::planet::{PLANET_RADIUS, Planet, east_north_up};
use crate::renderer::{Globals, Targets, color_pass};
use crate::sound::Stance;
use crate::trip::{Script, Sun};
use crate::view::View;

/// Latitude and longitude of the middle, over open grass by a rainforest coast.
const PLACE: (f64, f64) = (-0.156, 2.480);
/// Half width of its own weather map, metres.
pub const REACH: f64 = 330_000.0;
/// From further than this it is only a pattern of clouds.
const NEAR: f64 = 1_600_000.0;
const BOLTS: usize = 4;

/// Unit direction of its middle.
pub fn middle() -> DVec3 {
    direction(PLACE)
}

fn direction((lat, lon): (f64, f64)) -> DVec3 {
    DVec3::new(lat.cos() * lon.sin(), lat.sin(), lat.cos() * lon.cos())
}

/// The world's other storms, as in `LOWS` in clouds_weather.wgsl: latitude, longitude, size in planet radii.
const OTHERS: [(f64, f64, f64); 12] = [
    (0.29, 0.75, 0.055), (0.33, 2.80, 0.06), (0.27, 4.55, 0.05), (-0.28, 1.30, 0.055), (-0.33, 3.90, 0.06),
    (-0.26, 5.45, 0.05), (0.76, 2.35, 0.17), (0.84, 4.05, 0.16), (0.78, 5.75, 0.15), (-0.82, 0.10, 0.16),
    (-0.78, 1.75, 0.17), (-0.76, 4.95, 0.17),
];

/// What shaders know of the storm. Part of the frame uniform, matches globals.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Default)]
pub struct Now {
    /// The middle at sea level relative to the eye. w: 1 near enough to matter.
    middle: [f32; 4],
    /// At the eye: how dark the clouds overhead make it, how hard it rains. Then the brightest flash, and how much
    /// stronger the wind is.
    pub here: [f32; 4],
    /// The way rain falls past a moving eye, and how far it has fallen, metres.
    fall: [f32; 4],
    /// Lightning inside the clouds: where, relative to the eye, and how bright.
    bolts: [[f32; 4]; BOLTS],
}

fn smooth(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Kilometres from the middle along the ground, and up. The shapes below match atmosphere.wgsl.
fn gloom(r: f64, h: f64) -> f64 {
    smooth(20.0, 36.0, r) * (1.0 - smooth(106.0, 146.0, r)) * (1.0 - smooth(2.2, 8.5, h))
}

fn rain(r: f64, h: f64) -> f64 {
    smooth(23.0, 31.0, r) * (1.0 - smooth(95.0, 135.0, r)) * (1.0 - smooth(1.2, 3.2, h))
}

fn chance(slot: u32, turn: u32, k: u32) -> f64 {
    let mut h = slot.wrapping_mul(0x9e37_79b9) ^ turn.wrapping_mul(0x85eb_ca6b) ^ k.wrapping_mul(0xc2b2_ae35);
    h = (h ^ h >> 15).wrapping_mul(0x2c1b_3c6d);
    h = (h ^ h >> 12).wrapping_mul(0x297a_2d39);
    (h ^ h >> 15) as f64 / u32::MAX as f64
}

/// How bright a stroke is some seconds after it began: a few quick pulses, each dimmer.
fn pulses(age: f64, slot: u32, turn: u32) -> f64 {
    (0..4)
        .map(|k| {
            let since = age - k as f64 * (0.07 + 0.10 * chance(slot, turn, 20 + k));
            if since < 0.0 { 0.0 } else { (-since / 0.055).exp() * (0.35 + 0.65 * chance(slot, turn, 30 + k)) }
        })
        .fold(0.0, f64::max)
}

impl Now {
    pub fn at(view: &View, eye_delta: DVec3, step: f64) -> Self {
        let center = middle();
        let spot = center * PLANET_RADIUS;
        let up = view.eye.normalize();
        let r = up.angle_between(center) * PLANET_RADIUS / 1000.0;
        let h = (view.eye.length() - PLANET_RADIUS) / 1000.0;
        let near = view.eye.distance(spot) < NEAR;
        let mut now = Self::default();
        if near {
            now.middle = (spot - view.eye).as_vec3().extend(1.0).to_array();
            now.here = [gloom(r, h) as f32, rain(r, h) as f32, 0.0, (gloom(r, h) * 1.8) as f32];
            let out = (up - center * up.dot(center)).normalize_or(center.any_orthonormal_vector());
            // The wind blows round the middle, clockwise south of the equator.
            let around = out.cross(center);
            let moved = if step > 0.0 { eye_delta / step } else { DVec3::ZERO };
            let falls = -up * 9.0 + around * 7.0 - moved.clamp_length_max(40.0);
            now.fall = falls.normalize().as_vec3().extend((view.time * falls.length()).rem_euclid(4096.0) as f32).to_array();
        }
        for (slot, bolt) in now.bolts.iter_mut().enumerate() {
            let slot = slot as u32;
            let wait = [3.1, 4.3, 1.9, 2.7][slot as usize];
            let clock = view.time / wait + slot as f64 * 0.37;
            let turn = clock.floor() as i64 as u32;
            let age = (clock.fract() - 0.55 * chance(slot, turn, 1)) * wait;
            if !(0.0..0.7).contains(&age) {
                continue;
            }
            let bright = pulses(age, slot, turn);
            let (way, far) = (chance(slot, turn, 2) * std::f64::consts::TAU, chance(slot, turn, 3));
            let at = if near {
                // Two of them anywhere in it, two not far from the eye. From orbit most strike along its two arms.
                let along_arm = 110.0 + 200.0 * far;
                let way = if h > 100.0 && slot < 3 {
                    2.5 * (along_arm / 24.0f64).ln() + 0.4 + if chance(slot, turn, 5) < 0.5 { 0.0 } else { std::f64::consts::PI }
                } else {
                    way
                };
                let (from, reach) = if h > 100.0 && slot < 3 { (center, along_arm * 1000.0) } else if slot < 2 || r > 260.0 { (center, 30_000.0 + 170_000.0 * far) } else { (up, 9_000.0 + 32_000.0 * far) };
                let (e, n, _) = east_north_up(from);
                let at = (from + (e * way.cos() + n * way.sin()) * (reach / PLANET_RADIUS)).normalize();
                let off = at.angle_between(center) * PLANET_RADIUS;
                if !(26_000.0..320_000.0).contains(&off) {
                    continue;
                }
                at
            } else {
                // From far away only the night shows them.
                let (lat, lon, size) = OTHERS[(chance(slot, turn, 4) * OTHERS.len() as f64) as usize % OTHERS.len()];
                let from = direction((lat, lon));
                let (e, n, _) = east_north_up(from);
                let at = (from + (e * way.cos() + n * way.sin()) * size * (0.2 + 0.7 * far)).normalize();
                if at.dot(view.sun_dir.as_dvec3()) > -0.08 {
                    continue;
                }
                at
            };
            let place = at * (PLANET_RADIUS + 5_500.0) - view.eye;
            *bolt = place.as_vec3().extend(bright as f32).to_array();
            now.here[2] = now.here[2].max(bright as f32);
        }
        now
    }
}

/// The same for whoever listens: darkness, rain, flash and wind as in `Now::here`, and the lightning.
pub fn heard(view: &View) -> ([f32; 4], [glam::Vec4; BOLTS]) {
    let now = Now::at(view, DVec3::ZERO, 0.0);
    (now.here, now.bolts.map(glam::Vec4::from_array))
}

/// Rain close to the eye.
pub struct Rain {
    layout: wgpu::BindGroupLayout,
    bind_group: wgpu::BindGroup,
    pipeline: Later<wgpu::RenderPipeline>,
}

impl Rain {
    pub fn new(gpu: &Gpu, globals: &Globals, targets: &Targets) -> Self {
        let layout = gpu.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("rain"),
            entries: &[texture_entry(0, wgpu::TextureSampleType::Depth)],
        });
        let groups = [&globals.layout, &layout].map(Clone::clone);
        let pipeline = gpu.later(move |gpu| {
            let module = gpu.shader("rain", include_str!("shaders/rain.wgsl"));
            gpu.fullscreen_pipeline("rain", &module, &groups.each_ref(), HDR_FORMAT, Some(OVER_BACKGROUND))
        });
        Self { bind_group: Self::bind(gpu, &layout, targets), layout, pipeline }
    }

    fn bind(gpu: &Gpu, layout: &wgpu::BindGroupLayout, targets: &Targets) -> wgpu::BindGroup {
        gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("rain"),
            layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&targets.depth) }],
        })
    }

    pub fn resize(&mut self, gpu: &Gpu, targets: &Targets) {
        self.bind_group = Self::bind(gpu, &self.layout, targets);
    }

    pub fn draw(&self, globals: &Globals, targets: &Targets, encoder: &mut wgpu::CommandEncoder) {
        if globals.frame.storm.here[1] < 0.02 {
            return;
        }
        let mut pass = color_pass(encoder, "rain", &targets.hdr, wgpu::LoadOp::Load);
        pass.set_bind_group(0, &globals.bind_group, &[]);
        self.fall(3, &mut pass);
    }

    /// Use it without drawing it. See `Renderer::use_rest`.
    pub fn touch(&self, pass: &mut wgpu::RenderPass<'_>) {
        self.fall(1, pass);
    }

    fn fall(&self, corners: u32, pass: &mut wgpu::RenderPass<'_>) {
        let Some(pipeline) = self.pipeline.get() else { return };
        pass.set_pipeline(pipeline);
        pass.set_bind_group(1, &self.bind_group, &[]);
        pass.draw(0..corners, 0..1);
    }
}

pub const SHOTS: [&str; 5] = ["stormfar", "stormwall", "stormunder", "stormeye", "stormnight"];
const SHOT_TIMES: [f64; 5] = [8.0, 46.0, 67.0, 112.0, 128.0];
/// Then a look at it from orbit by night.
const LANDED: f64 = 124.0;
pub const DURATION: f64 = 140.0;

/// Which side to come from, degrees round from the sun's: over deep sea, with the wall lit from the side.
const SIDE: f64 = 292.0;

/// Seconds, kilometres out from the middle and to the side, metres above the ground, then where to look: how far to
/// the right of the middle, and how far up, in degrees. The last keys move to where there is room to land.
const WAY: [[f64; 6]; 17] = [
    [0.0, 1150.0, -260.0, 640_000.0, 0.0, -30.0],
    [10.0, 900.0, -200.0, 500_000.0, 0.0, -31.0],
    [24.0, 330.0, -60.0, 60_000.0, 0.0, -10.0],
    [36.0, 176.0, -15.0, 6_500.0, 0.0, 3.0],
    [40.0, 148.0, -8.0, 1_900.0, 0.0, 9.0],
    [47.0, 135.0, -5.0, 1_700.0, 0.0, 19.0],
    [51.0, 128.0, -3.0, 2_200.0, 0.0, 12.0],
    [55.0, 116.0, 0.0, 2_000.0, 0.0, -2.0],
    [59.0, 108.0, 0.0, 700.0, -70.0, 0.0],
    [64.0, 103.0, 0.0, 330.0, -142.0, 3.0],
    [70.0, 100.0, 0.0, 120.0, -150.0, 4.0],
    [78.0, 92.0, 0.0, 75.0, -20.0, 1.0],
    [86.0, 44.0, 0.0, 380.0, 0.0, 3.0],
    [94.0, 20.5, 0.0, 800.0, 0.0, 8.0],
    [103.0, 0.0, 0.0, 60.0, 10.0, 9.0],
    [107.0, 0.0, 0.0, 1.8, 20.0, 13.0],
    [124.0, 0.0, 0.0, 1.8, 55.0, 15.0],
];

/// A flight from orbit through the wall, under the clouds and into the eye.
pub struct StormTrip {
    planet: std::sync::Arc<Planet>,
    sun: Sun,
    way: [[f64; 6]; WAY.len()],
}

impl StormTrip {
    pub fn new(planet: std::sync::Arc<Planet>) -> Self {
        let mut trip = Self { sun: Sun::new(&planet), planet, way: WAY };
        let clearing = trip.clearing();
        for key in trip.way.iter_mut().rev().take(3) {
            (key[1], key[2]) = (clearing.x, clearing.y);
        }
        trip
    }

    /// Kilometres out from the middle on the side to come from, and across, over the ground.
    fn place(&self, p: DVec2, sun: DVec3) -> DVec3 {
        let center = middle();
        let toward = (sun - center * sun.dot(center)).normalize();
        let out = glam::DQuat::from_axis_angle(center, -SIDE.to_radians()) * toward;
        let way = (out * p.x + out.cross(center) * p.y).normalize_or(out);
        let far = p.length() * 1000.0 / PLANET_RADIUS;
        (center * far.cos() + way * far.sin()).normalize()
    }

    /// The most open ground the sun reaches past the wall.
    fn clearing(&self) -> DVec2 {
        let sun = self.sun.at(SHOT_TIMES[3]);
        let trees = |p: DVec2, near: f64| {
            let s = self.planet.surface(self.place(p, sun), near);
            if s.water > s.height - 0.5 { 9.0 } else { s.forest as f64 + 0.3 * s.moisture as f64 }
        };
        let mut spots: Vec<(f64, DVec2)> = (0..900)
            .map(|i| {
                // Towards the sun, and to the right of that.
                let p = dvec2(-13.0 + 0.6 * (i % 30) as f64, -9.0 + 0.6 * (i / 30) as f64);
                let p = DVec2::from_angle(-SIDE.to_radians()).rotate(p);
                (trees(p, 200.0), p)
            })
            .collect();
        spots.sort_by(|a, b| a.0.total_cmp(&b.0));
        // Of the best, the one with the fewest trees all around, most of all ahead.
        let around = |p: DVec2| -> f64 {
            (0..36)
                .map(|i| {
                    let (way, far) = ((i % 12) as f64 * std::f64::consts::TAU / 12.0, [0.02, 0.07, 0.2][i / 12]);
                    let step = dvec2(way.cos(), way.sin());
                    trees(p + step * far, 10.0) * if step.x < 0.3 { 2.0 } else { 1.0 }
                })
                .sum()
        };
        spots[..40].iter().map(|s| (around(s.1), s.1)).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap().1
    }

    /// From orbit, half a turn of the globe later.
    fn by_night(&self, time: f64) -> View {
        let center = middle();
        let (east, north, _) = east_north_up(center);
        let eye = (center - north * (0.074 - 0.0015 * (time - LANDED)) + east * 0.02).normalize() * (PLANET_RADIUS + 600_000.0);
        let sun_dir = (east * 0.8 - center * 0.55 + north * 0.1).normalize().as_vec3();
        let target = (center + north * 0.012).normalize() * PLANET_RADIUS;
        View { eye, rotation: View::look_at(eye, target, eye.normalize()), fov_y: 0.95, sun_dir, time }
    }

    /// Between the keys around `time`, smooth where the way passes through them.
    fn key(&self, time: f64) -> [f64; 6] {
        let way = &self.way;
        let i = WAY.iter().rposition(|k| k[0] <= time).unwrap_or(0).min(WAY.len() - 2);
        let at = |k: usize| way[k.min(WAY.len() - 1)];
        let (p, a, b, q) = (at(i.saturating_sub(1)), at(i), at(i + 1), at(i + 2));
        let span = b[0] - a[0];
        let t = ((time - a[0]) / span).clamp(0.0, 1.0);
        std::array::from_fn(|c| {
            // Heights change by whole powers.
            let v = |k: [f64; 6]| if c == 3 { k[3].ln() } else { k[c] };
            let slope = |l: [f64; 6], m: [f64; 6], r: [f64; 6]| {
                let (before, after) = (m[0] - l[0], r[0] - m[0]);
                if before <= 0.0 || after <= 0.0 {
                    return 0.0;
                }
                let (x, y) = ((v(m) - v(l)) / before, (v(r) - v(m)) / after);
                // Never past the keys themselves.
                if x * y <= 0.0 { 0.0 } else { 2.0 * x * y / (x + y) }
            };
            let (m0, m1) = (slope(p, a, b) * span, slope(a, b, q) * span);
            let (t2, t3) = (t * t, t * t * t);
            let y = v(a) * (2.0 * t3 - 3.0 * t2 + 1.0) + m0 * (t3 - 2.0 * t2 + t) + v(b) * (3.0 * t2 - 2.0 * t3) + m1 * (t3 - t2);
            if c == 3 { y.exp() } else { y }
        })
    }
}

impl Script for StormTrip {
    fn duration(&self) -> f64 {
        DURATION
    }

    fn shot_time(&self, name: &str) -> Option<f64> {
        SHOTS.iter().position(|s| *s == name).map(|i| SHOT_TIMES[i])
    }

    fn view(&self, time: f64) -> View {
        if time > LANDED {
            return self.by_night(time);
        }
        let [_, along, side, height, right, rise] = self.key(time.max(0.0));
        let sun = self.sun.at(time);
        let place = |p: DVec2| self.place(p, sun);
        let up = place(dvec2(along, side));
        let ground = self.planet.height(up, 0.0).max(0.0);
        let eye = up * (PLANET_RADIUS + ground + height);
        // Along the ground towards the far side of the middle.
        let ahead = (place(dvec2(-60.0, 0.0)) - up).reject_from(up).normalize();
        let (turn, rise) = (right.to_radians(), rise.to_radians());
        let look = (ahead * turn.cos() + ahead.cross(up) * turn.sin()) * rise.cos() + up * rise.sin();
        View { eye, rotation: View::look_at(eye, eye + look * 1000.0, up), fov_y: 0.95, sun_dir: sun.as_vec3(), time }
    }

    fn lander(&self, _time: f64) -> Option<(DVec3, glam::DQuat)> {
        None
    }

    fn chapter(&self, time: f64) -> &'static str {
        match time {
            ..30.0 => "coming down",
            ..50.0 => "the wall",
            ..88.0 => "in the storm",
            ..=LANDED => "the eye",
            _ => "by night",
        }
    }

    fn clearance(&self, eye: DVec3) -> f64 {
        eye.length() - PLANET_RADIUS - self.planet.height(eye.normalize(), 0.0)
    }

    fn ground(&self, eye: DVec3) -> (usize, DVec3, f64) {
        let up = eye.normalize();
        (0, up, self.planet.height(up, 0.0))
    }

    fn distance(&self, eye: DVec3) -> f64 {
        eye.normalize().angle_between(middle()) * PLANET_RADIUS
    }

    fn on_foot(&self, _time: f64) -> bool {
        false
    }

    /// It ends standing on the grass.
    fn stance(&self, time: f64) -> Stance {
        let down = (104.8..=LANDED).contains(&time);
        Stance { aloft: !down, out: if down { smooth(105.0, 107.0, time) } else { 0.0 }, ..Default::default() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The storm must not reach anything the landing trip shows.
    #[test]
    fn stays_beyond_the_landmarks_horizon() {
        let planet = crate::flight::test_planet();
        let away = middle().angle_between(planet.site().landmark);
        assert!(away - REACH / PLANET_RADIUS > 0.5, "{away}");
    }

    #[test]
    fn calm_in_the_eye_and_dark_around_it() {
        assert_eq!((gloom(10.0, 0.0), rain(10.0, 0.0)), (0.0, 0.0));
        assert!(gloom(80.0, 0.3) > 0.95 && rain(80.0, 0.3) > 0.95);
        assert_eq!(gloom(80.0, 20.0), 0.0);
        let strokes = (0..6_000).filter(|i| {
            let view = View { eye: middle() * (PLANET_RADIUS + 300.0), rotation: Default::default(), fov_y: 1.0, sun_dir: glam::Vec3::X, time: *i as f64 / 60.0 };
            Now::at(&view, DVec3::ZERO, 0.0).here[2] > 0.3
        });
        let share = strokes.count() as f64 / 6_000.0;
        assert!((0.01..0.25).contains(&share), "lit {share} of the time");
    }
}
