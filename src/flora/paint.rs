//! A canvas for drawing leaves and twigs, one texture layer at a time.

use super::textures::SIZE;
use super::util::*;
use glam::{Vec2, Vec3, Vec4};
use rayon::prelude::*;

/// One layer before packing. Colour is linear.
pub struct Canvas {
    /// rgb, coverage
    pub color: Vec<Vec4>,
    /// Surface height in texture widths.
    pub height: Vec<f32>,
    pub rough: Vec<f32>,
    /// 1 blocks all light.
    pub thick: Vec<f32>,
    /// Extra slope (dh/du, dh/dv) on top of the one from `height`.
    pub slope: Vec<Vec2>,
}

impl Canvas {
    pub fn new() -> Self {
        let n = SIZE * SIZE;
        Canvas {
            color: vec![Vec4::ZERO; n],
            height: vec![0.0; n],
            rough: vec![0.7; n],
            thick: vec![1.0; n],
            slope: vec![Vec2::ZERO; n],
        }
    }

    /// Fills every pixel of a repeating layer from its uv: colour, height, roughness.
    pub fn solid(f: impl Fn(&mut Walk, Vec2) -> (Vec3, f32, f32) + Sync) -> Self {
        let mut c = Self::new();
        let rows = (c.color.par_chunks_mut(SIZE)).zip(c.height.par_chunks_mut(SIZE)).zip(c.rough.par_chunks_mut(SIZE));
        rows.enumerate().with_min_len(16).for_each_init(Walk::new, |walk, (y, ((color, height), rough))| {
            for x in 0..SIZE {
                walk.step();
                let p = f(walk, Vec2::new(x as f32 + 0.5, y as f32 + 0.5) / SIZE as f32);
                color[x] = p.0.max(Vec3::ZERO).extend(1.0);
                (height[x], rough[x]) = (p.1, p.2);
            }
        });
        c
    }
}

/// A window of the canvas with its own units: `at` and `size` in uv, `aspect` = width / height
/// in the real world. Paper coordinates run 0..aspect by 0..1.
#[derive(Clone, Copy)]
pub struct Paper {
    pub at: Vec2,
    pub size: Vec2,
    pub aspect: f32,
}

impl Paper {
    pub fn full(aspect: f32) -> Self {
        Paper {
            at: Vec2::ZERO,
            size: Vec2::ONE,
            aspect,
        }
    }
    fn px(&self) -> Vec2 {
        Vec2::new(self.size.x / self.aspect, self.size.y) * SIZE as f32
    }
    fn to_px(self, p: Vec2) -> Vec2 {
        self.at * SIZE as f32 + p * self.px()
    }
    /// Pixel rows and columns touched by a box in paper space.
    fn pixels(&self, lo: Vec2, hi: Vec2) -> impl Iterator<Item = (usize, Vec2)> + use<> {
        let s = SIZE as f32;
        let (w0, w1) = (self.at * s, (self.at + self.size) * s);
        let a = (self.to_px(lo) - 1.0).max(w0).max(Vec2::ZERO);
        let b = (self.to_px(hi) + 1.0).min(w1).min(Vec2::splat(s));
        let (at, px) = (self.at * s, self.px());
        (a.y as usize..b.y.max(0.0) as usize).flat_map(move |y| {
            (a.x as usize..b.x.max(0.0) as usize).map(move |x| {
                let c = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                (y * SIZE + x, (c - at) / px)
            })
        })
    }
}

/// Quarter circle: 0 at 0, 1 at 1, starting steeply.
fn round_off(x: f32) -> f32 {
    let y = 1.0 - x.clamp(0.0, 1.0);
    (1.0 - y * y).sqrt()
}

/// Where the stalk meets a heart-shaped leaf, as a share of its length.
pub const HEART_STALK: f32 = 0.2;

#[derive(Clone, Copy)]
pub enum Shape {
    /// Widest near the middle, ending in a long drip tip.
    Drip,
    /// Rounded at both ends.
    Oval,
    /// Long and even.
    Lance,
    /// Two lobes at the base.
    Heart,
}

impl Shape {
    /// Half width 0..1 at `t` along the leaf.
    fn width(self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Shape::Drip => {
                let body = (std::f32::consts::PI * t.powf(0.85).min(1.0) * 0.98 + 0.02).sin().max(0.0);
                let tail = 0.09 * (1.0 - t).powf(0.6);
                (body.powf(0.9) * (1.0 - smooth(0.62, 0.92, t) * 0.75)).max(tail)
            }
            Shape::Oval => (4.0 * t * (1.0 - t)).max(0.0).powf(0.55),
            Shape::Lance => smooth(-0.02, 0.22, t).powf(0.8) * (1.0 - t.powf(3.0)).max(0.0).powf(0.8),
            Shape::Heart => {
                let lobe = 0.52 + 0.40 * round_off(t / HEART_STALK) + 0.08 * smooth(0.16, 0.36, t);
                let x = (t - 0.34).max(0.0) / 0.66;
                let body = (1.0 - x * x).max(0.0).powf(1.25) * (1.0 - 0.25 * x);
                if t < 0.34 { lobe } else { body.max(0.05 * (1.0 - t).sqrt()) }
            }
        }
    }
}

#[derive(Clone, Copy)]
pub struct Leaf {
    pub base: Vec2,
    /// Radians, 0 points up the paper (+v), positive leans towards +u.
    pub angle: f32,
    pub len: f32,
    /// Half width at the widest place.
    pub half: f32,
    /// Sideways bend of the midrib as a share of the length.
    pub curve: f32,
    pub shape: Shape,
    pub color: Vec3,
    pub vein: Vec3,
    /// Side veins per half, 0 for none.
    pub veins: f32,
    /// How far side veins lean towards the tip.
    pub lean: f32,
    /// Slope of the two halves away from the midrib.
    pub fold: f32,
    /// Slope of the whole leaf.
    pub tilt: Vec2,
    pub gloss: f32,
    pub thick: f32,
    /// Ragged and lobed edges, 0..1.
    pub ragged: f32,
    /// Browning at tip and edge, 0..1.
    pub age: f32,
    pub seed: u32,
}

impl Default for Leaf {
    fn default() -> Self {
        Leaf {
            base: Vec2::ZERO,
            angle: 0.0,
            len: 0.2,
            half: 0.05,
            curve: 0.0,
            shape: Shape::Drip,
            color: Vec3::new(0.055, 0.115, 0.022),
            vein: Vec3::new(0.13, 0.19, 0.055),
            veins: 8.0,
            lean: 0.6,
            fold: 0.25,
            tilt: Vec2::ZERO,
            gloss: 0.6,
            thick: 0.42,
            ragged: 0.0,
            age: 0.0,
            seed: 0,
        }
    }
}

impl Canvas {
    /// Lays colour over what is already there.
    #[allow(clippy::too_many_arguments)]
    fn over(&mut self, i: usize, c: Vec3, a: f32, h: f32, rough: f32, thick: f32, slope: Vec2) {
        let old = self.color[i];
        let out = a + old.w * (1.0 - a);
        if out <= 0.0 {
            return;
        }
        let k = a / out;
        self.color[i] = old.truncate().lerp(c, k).extend(out);
        self.height[i] = mix(self.height[i], h, k);
        self.rough[i] = mix(self.rough[i], rough, k);
        self.thick[i] = mix(self.thick[i], thick, k);
        self.slope[i] = self.slope[i].lerp(slope, k);
    }

    pub fn leaf(&mut self, p: Paper, l: &Leaf) {
        let along = Vec2::new(l.angle.sin(), l.angle.cos());
        let across = Vec2::new(along.y, -along.x);
        let bend = |t: f32| l.curve * l.len * t * t;
        let reach = l.half * 1.35 + (l.curve * l.len).abs() + 0.01;
        let ends = [l.base, l.base + along * l.len];
        let lo = ends[0].min(ends[1]) - reach;
        let hi = ends[0].max(ends[1]) + reach;
        let px = p.px().min_element();
        let mut walk = Walk::new();
        let soft = 0.012 + l.half * 0.25;
        for (i, q) in p.pixels(lo, hi) {
            walk.step();
            let mut n3 = |x: f32, y: f32, k: u32| walk.noise3(Vec3::new(x, y, 0.5), l.seed + k);
            let d = q - l.base;
            let (x, y) = (d.dot(along), d.dot(across));
            let t = x / l.len;
            if !(-0.06..=1.06).contains(&t) {
                continue;
            }
            let y = y - bend(t.clamp(0.0, 1.0));
            if y.abs() > l.half * 1.4 + soft {
                continue;
            }
            let mut w = l.shape.width(t) * l.half;
            if l.ragged > 0.0 {
                let lobes = (t * l.veins * std::f32::consts::TAU).cos() * 0.12;
                w *= 1.0 + l.ragged * (lobes + 0.35 * n3(t * 9.0, y.signum() * 3.0, 3));
            }
            let mut gap = w - y.abs();
            if t < 0.0 {
                gap = gap.min(x);
            } else if t > 1.0 {
                gap = gap.min(l.len - x);
            }
            if matches!(l.shape, Shape::Heart) && t < HEART_STALK {
                // The stalk joins in the notch between two lobes.
                gap = gap.min(y.abs() - l.half * 0.52 * (1.0 - round_off(t / HEART_STALK)));
            }
            // Contact shadow on whatever lies below.
            if gap < 0.0 && gap > -soft {
                let k = 1.0 - 0.30 * (1.0 + gap / soft).powi(2);
                let c = &mut self.color[i];
                *c = (c.truncate() * k).extend(c.w);
            }
            let a = (gap * px + 0.5).clamp(0.0, 1.0);
            if a <= 0.0 {
                continue;
            }
            let s = y / w.max(1e-5);
            let side = s.abs().min(1.0);
            // Veins.
            let rib_w = l.half * 0.045 * (1.2 - t) + 0.35 / px;
            let rib = (-(y / rib_w).powi(2)).exp();
            let (mut vein, mut puff) = (0.0, 0.0);
            if l.veins > 0.0 {
                let from = if matches!(l.shape, Shape::Heart) { 0.4 * side } else { 0.0 };
                let c = (t + from * (HEART_STALK - t).max(0.0) - l.lean * side.powf(1.25) * l.half / l.len
                    + 0.012 * n3(t * 12.0, s * 3.0, 5)
                    + if y > 0.0 { 0.35 / l.veins } else { 0.0 })
                    * l.veins;
                let f = (c - c.round()).abs();
                let width = 0.045 + 0.35 * l.veins / (l.len * px);
                vein = (-(f / width).powi(2)).exp() * (1.0 - side * 0.65) * smooth(0.0, 0.06, t);
                puff = (f * std::f32::consts::PI).sin();
            }
            let cells = n3(x * 170.0, y * 170.0, 7);
            let mut c = l.color
                * (1.0 + 0.16 * cells + 0.10 * n3(t * 4.0, s * 2.0, 9) - 0.18 * (1.0 - side) * (1.0 - t));
            c = c.lerp(l.vein, (rib * 0.85).max(vein * 0.55));
            // Yellowed edge and dead spots.
            let edge = smooth(0.72, 1.0, side.max(t * t)) * l.age;
            c = c.lerp(Vec3::new(0.21, 0.17, 0.03), edge * 0.6);
            if l.age > 0.0 {
                let spot = smooth(0.55, 0.75, n3(x * 34.0, y * 34.0, 11) + l.age * 0.3);
                c = c.lerp(Vec3::new(0.10, 0.055, 0.02), spot * l.age.min(1.0) * 0.8);
            }
            let h = l.half * (0.032 * puff * (1.0 - side * 0.5) - 0.05 * rib - 0.012 * vein);
            let curl = l.fold * s.signum() * (0.35 + 0.65 * side);
            let slope = across * curl * (1.0 - rib) + l.tilt + across * 0.05 * cells;
            let rough = (l.gloss + 0.07 * cells + 0.12 * vein).clamp(0.2, 1.0);
            let thick = (l.thick + 0.35 * rib + 0.14 * vein + 0.05 * cells).clamp(0.0, 1.0);
            self.over(i, c, a, h, rough, thick, slope);
        }
    }

    /// Round twig between two points.
    pub fn twig(&mut self, p: Paper, a: Vec2, b: Vec2, ra: f32, rb: f32, color: Vec3) {
        let r = ra.max(rb);
        let d = b - a;
        let len = d.length().max(1e-6);
        let (u, n) = (d / len, Vec2::new(d.y, -d.x) / len);
        let px = p.px().min_element();
        for (i, q) in p.pixels(a.min(b) - r, a.max(b) + r) {
            let t = ((q - a).dot(u) / len).clamp(0.0, 1.0);
            let w = mix(ra, rb, t).max(0.6 / px);
            let off = q - a - d * t;
            let gap = w - off.length();
            let k = (gap * px + 0.5).clamp(0.0, 1.0);
            if k > 0.0 {
                let s = (off.dot(n) / w).clamp(-1.0, 1.0);
                let g = 1.0 + 0.35 * noise3(Vec3::new(q.x * 60.0, q.y * 200.0, 1.0), 77);
                let slope = n * -s / (1.05 - s * s).sqrt();
                self.over(i, color * g, k, 0.0, 0.75, 1.0, slope);
            }
        }
    }
}
