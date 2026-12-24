//! Small shapes computed on the spot: everything the grids are too coarse to hold.

use super::noise::simplex;
use glam::{DMat3, DVec3, Vec3};

pub const OCTAVES: usize = 17;
/// Wavelength of the first detail octave in metres.
pub const TOP: f64 = 20_000.0;
pub const STEP: f64 = 0.4931;

/// Octaves of terrain detail from `TOP` metres down to about 0.3 m, each turned so no lattice direction repeats.
pub struct Detail {
    turn: [DMat3; OCTAVES],
    back: [glam::Mat3; OCTAVES],
    pub wavelength: [f64; OCTAVES],
    seed: u32,
}

/// How rough the ground is.
pub struct Roughness {
    /// Height in metres of features one kilometre across.
    pub relief: f32,
    /// How fast features shrink in height as they shrink in width. 1 keeps the same steepness at every size.
    pub falloff: f32,
    /// 0 for rounded bumps, 1 for sharp crests.
    pub ridged: f32,
    /// How far inside the country grid and one of the fine grids this is. They already hold the bigger shapes.
    pub country: f32,
    pub fine: f32,
    /// Widest shape in metres that the finest of them leaves to this.
    pub finest: f32,
    /// How deep snow has filled everything narrower than 50 m, 0 to 1.
    pub buried: f32,
}

impl Detail {
    pub fn new(seed: u32) -> Self {
        let mut wavelength = [0.0; OCTAVES];
        let mut turn = [DMat3::IDENTITY; OCTAVES];
        let mut w = TOP;
        let mut rot = DMat3::IDENTITY;
        let step = DMat3::from_axis_angle(DVec3::new(0.36, 0.48, 0.8).normalize(), 1.176);
        for o in 0..OCTAVES {
            wavelength[o] = w;
            turn[o] = rot * (1.0 / w);
            rot = step * rot;
            w *= STEP;
        }
        let back = turn.map(|m| m.transpose().as_mat3());
        Self { turn, back, wavelength, seed }
    }

    /// Adds detail finer than `r.top` and coarser than `min_wavelength`. Returns height and slope vector.
    pub fn sample(&self, p: DVec3, up: Vec3, r: &Roughness, min_wavelength: f64) -> (f32, Vec3) {
        let mut h = 0.0f32;
        let mut g = Vec3::ZERO;
        let mut size = r.relief * ((TOP * 1e-3) as f32).powf(r.falloff);
        let shrink = (STEP as f32).powf(r.falloff);
        for o in 0..OCTAVES {
            let w = self.wavelength[o];
            if w < min_wavelength {
                break;
            }
            let below = |top: f32| (2.0 * (top / w as f32 - 1.0)).clamp(0.0, 1.0);
            let inner = below(1000.0) * (1.0 - r.fine) + below(r.finest) * r.fine;
            let fade_in = 1.0 - r.country + inner * r.country;
            // Above a few kilometres hills stop growing in height.
            let amp = size / (1.0 + (w * 1.3e-4) as f32);
            let amp = amp * (1.0 - r.buried * below(50.0));
            size *= shrink;
            if fade_in == 0.0 {
                continue;
            }
            let fade = fade_in * ((w / min_wavelength.max(1e-9) - 1.0) as f32).clamp(0.0, 1.0);
            let (n, d) = simplex(self.turn[o] * p, self.seed.wrapping_add(o as u32 * 7919));
            let d = self.back[o] * d;
            // A rounded absolute value gives crests without a hard crease. The offset keeps its average at zero.
            let soft = (n * n + 0.004).sqrt();
            let (rn, rd) = (0.62 - 2.0 * soft, d * (-2.0 * n / soft));
            let n = n + (rn - n) * r.ridged;
            let d = d + (rd - d) * r.ridged;
            // Steep ground sheds small detail, flat ground collects it: valleys stay smooth and crests stay sharp.
            let damp = 1.0 / (1.0 + 1.5 * g.length_squared());
            let amp = amp * fade * damp;
            h += amp * n;
            g += (d - up * d.dot(up)) * amp;
        }
        (h, g)
    }
}
