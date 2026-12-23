//! The shape of the world. Rough stand-in: owned by the planet work.

use glam::DVec3;

pub const PLANET_RADIUS: f64 = 6_371_000.0;

#[derive(Clone, Copy, Debug, Default)]
pub struct Surface {
    pub height: f64,
    /// Height of the water surface here, or `f64::MIN` when dry.
    pub water: f64,
    pub rock: f32,
    pub snow: f32,
    pub sand: f32,
    /// Tree cover, 0 to 1.
    pub forest: f32,
    pub moisture: f32,
}

/// The authored place the trip leads to. All unit directions.
#[derive(Clone, Copy, Debug)]
pub struct Site {
    pub landmark: DVec3,
    pub landing: DVec3,
    pub valley: DVec3,
}

pub struct Planet {
    seed: u32,
    site: Site,
}

/// Local axes at a direction: east, north, up.
pub fn east_north_up(dir: DVec3) -> (DVec3, DVec3, DVec3) {
    let east = DVec3::Y.cross(dir).normalize();
    (east, dir.cross(east), dir)
}

impl Planet {
    pub fn new(seed: u32) -> Self {
        let landmark = DVec3::new(0.62, 0.21, 0.75).normalize();
        let (east, north, up) = east_north_up(landmark);
        let offset = |e: f64, n: f64| (up * PLANET_RADIUS + east * e + north * n).normalize();
        Self { seed, site: Site { landmark, landing: offset(-1_500.0, -4_500.0), valley: offset(0.0, -4_000.0) } }
    }

    pub fn site(&self) -> &Site {
        &self.site
    }

    pub fn height(&self, dir: DVec3, min_wavelength: f64) -> f64 {
        let p = dir * PLANET_RADIUS;
        let continents = self.fbm(p, 6_000_000.0, 5, min_wavelength);
        let mountains = 1.0 - self.fbm(p + 7_000.0, 90_000.0, 14, min_wavelength).abs() * 2.0;
        let land = (continents * 5.0 + 0.4).clamp(0.0, 1.0);
        let mut h = continents * 5_000.0 + 400.0 + land * mountains.max(0.0).powi(2) * 3_500.0;
        // A lone ridge to aim for.
        let (east, north, _) = east_north_up(self.site.landmark);
        let d = p - self.site.landmark * PLANET_RADIUS;
        let (x, y) = (d.dot(east) / 9_000.0, d.dot(north) / 1_600.0);
        let near = (-(x * x + y * y) * 0.05).exp();
        h = h * (1.0 - near) + near * 350.0;
        h + (-(x * x) - y * y).exp() * (2_400.0 + 500.0 * self.fbm(p, 1_500.0, 9, min_wavelength))
    }

    pub fn surface(&self, dir: DVec3, min_wavelength: f64) -> Surface {
        let height = self.height(dir, min_wavelength);
        let forest = (1.0 - ((height - 900.0) / 900.0).clamp(0.0, 1.0)) as f32;
        Surface {
            height,
            water: if height < 0.0 { 0.0 } else { f64::MIN },
            rock: 1.0 - forest,
            snow: ((height - 3_200.0) / 500.0).clamp(0.0, 1.0) as f32,
            sand: (1.0 - (height / 25.0).abs()).clamp(0.0, 1.0) as f32,
            forest: if height > 20.0 { forest } else { 0.0 },
            moisture: 0.6,
        }
    }

    /// Roughly -1..1.
    fn fbm(&self, p: DVec3, wavelength: f64, octaves: u32, min_wavelength: f64) -> f64 {
        let (mut sum, mut amp, mut w) = (0.0, 0.5, wavelength);
        for i in 0..octaves {
            // Fade the last octave in, so detail levels agree.
            let fade = if min_wavelength > 0.0 { (w / min_wavelength - 1.0).clamp(0.0, 1.0) } else { 1.0 };
            if fade == 0.0 {
                break;
            }
            sum += amp * fade * value_noise(p / w, self.seed.wrapping_add(i * 7919));
            amp *= 0.5;
            w *= 0.5;
        }
        sum
    }
}

fn value_noise(p: DVec3, seed: u32) -> f64 {
    let c = p.floor();
    let f = p - c;
    let u = f * f * (3.0 - 2.0 * f);
    let h = |x: i64, y: i64, z: i64| {
        let mut n = (c.x as i64 + x)
            .wrapping_mul(0x9E37_79B9_7F4A_7C15_u64 as i64)
            .wrapping_add((c.y as i64 + y).wrapping_mul(0xC2B2_AE3D_27D4_EB4F_u64 as i64))
            .wrapping_add((c.z as i64 + z).wrapping_mul(0x1656_67B1_9E37_79F9))
            .wrapping_add(seed as i64) as u64;
        n = (n ^ (n >> 31)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        n = (n ^ (n >> 29)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((n >> 40) as f64) / ((1u64 << 23) as f64) - 1.0
    };
    let l = |a: f64, b: f64, t: f64| a + (b - a) * t;
    l(
        l(l(h(0, 0, 0), h(1, 0, 0), u.x), l(h(0, 1, 0), h(1, 1, 0), u.x), u.y),
        l(l(h(0, 0, 1), h(1, 0, 1), u.x), l(h(0, 1, 1), h(1, 1, 1), u.x), u.y),
        u.z,
    )
}
