//! Tile addresses on the cube sphere, and the ranges that decide which level is drawn where.

use glam::{DVec3, Vec3};
use std::f64::consts::FRAC_PI_4;

/// The most levels any body has. The planet needs them all.
pub const MAX_LEVEL: u8 = 20;
/// Repeating ground detail is anchored to positions wrapped at this length.
pub const WRAP: f64 = 4096.0;

/// Outward, u and v axes of each cube face, with u × v = outward.
pub const FACES: [[DVec3; 3]; 6] = [
    [DVec3::X, DVec3::Y, DVec3::Z],
    [DVec3::NEG_X, DVec3::Z, DVec3::Y],
    [DVec3::Y, DVec3::Z, DVec3::X],
    [DVec3::NEG_Y, DVec3::X, DVec3::Z],
    [DVec3::Z, DVec3::X, DVec3::Y],
    [DVec3::NEG_Z, DVec3::Y, DVec3::X],
];

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub struct TileId {
    /// Place in the list of bodies.
    pub body: u8,
    pub face: u8,
    pub level: u8,
    pub x: u32,
    pub y: u32,
}

impl TileId {
    pub fn root(body: u8, face: u8) -> Self {
        Self { body, face, level: 0, x: 0, y: 0 }
    }

    /// Quadrant 0..4: bit 0 is the upper half in u, bit 1 in v.
    pub fn child(self, quadrant: usize) -> Self {
        Self {
            body: self.body,
            face: self.face,
            level: self.level + 1,
            x: self.x * 2 + (quadrant as u32 & 1),
            y: self.y * 2 + (quadrant as u32 >> 1),
        }
    }

    pub fn parent(self) -> Option<Self> {
        (self.level > 0).then(|| Self { level: self.level - 1, x: self.x / 2, y: self.y / 2, ..self })
    }

    pub fn quadrant(self) -> usize {
        (self.x & 1) as usize | ((self.y & 1) as usize) << 1
    }

    /// Metres along an edge, on a body of this radius.
    pub fn size(self, radius: f64) -> f64 {
        tile_size(radius, self.level)
    }

    /// Direction at tile coordinates 0..1. Values outside continue smoothly past the edge.
    pub fn dir(self, u: f64, v: f64) -> DVec3 {
        let scale = 2.0 / (1u64 << self.level) as f64;
        face_dir(self.face, (self.x as f64 + u) * scale - 1.0, (self.y as f64 + v) * scale - 1.0)
    }

    /// Metres along the face's u and v axes at the tile corner, wrapped.
    pub fn wrapped_corner(self, radius: f64) -> [f32; 2] {
        [self.x, self.y].map(|i| (i as f64 * self.size(radius)).rem_euclid(WRAP) as f32)
    }
}

pub fn tile_size(radius: f64, level: u8) -> f64 {
    radius * 2.0 * FRAC_PI_4 / (1u64 << level) as f64
}

/// The level whose tiles are about 10 m across, so mesh vertices sit 0.3 m apart.
pub fn finest_level(radius: f64) -> u8 {
    (tile_size(radius, 0) / 9.6).log2().round() as u8
}

pub fn face_dir(face: u8, a: f64, b: f64) -> DVec3 {
    let [n, u, v] = FACES[face as usize];
    (n + u * (a * FRAC_PI_4).tan() + v * (b * FRAC_PI_4).tan()).normalize()
}

/// Face and position on it, each axis -1..1.
pub fn locate(dir: DVec3) -> (u8, f64, f64) {
    let face = (0..6).max_by(|&a, &b| FACES[a][0].dot(dir).total_cmp(&FACES[b][0].dot(dir))).unwrap();
    let [n, u, v] = FACES[face];
    let w = n.dot(dir);
    (face as u8, (u.dot(dir) / w).atan() / FRAC_PI_4, (v.dot(dir) / w).atan() / FRAC_PI_4)
}

/// Where within its range a tile starts and finishes turning into its parent's shape.
pub const MORPH_START: f64 = 0.76;
pub const MORPH_END: f64 = 0.95;
/// Most a range may grow in one frame. A tile it newly reaches is still past `MORPH_END`, so it
/// appears in its parent's shape.
pub const GROWTH: f64 = 1.05;

/// 0 is the tile's own shape, 1 its parent's. Matches `morph_at` in terrain.wgsl.
pub fn morph(distance: f64, range: f64) -> f64 {
    let t = ((distance / range - MORPH_START) / (MORPH_END - MORPH_START)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// True when a piece of ground is entirely behind the curve of its body. All positions are measured
/// from the body's centre, `top` is the highest point, and everything within `solid` of the centre is rock.
pub fn below_horizon(eye: DVec3, center: DVec3, radius: f64, top: f64, solid: f64) -> bool {
    let (e, c) = (eye.length(), center.length());
    if e <= solid || radius > solid * 0.5 {
        return false;
    }
    let reach = (solid / e).acos() + (solid / top.max(solid)).acos();
    eye.angle_between(center) - (radius / c).asin() > reach
}

/// Extra detail around the landmark when seen from high up.
#[derive(Clone, Copy, Debug, Default)]
pub struct Focus {
    /// The landmark relative to the eye.
    pub at: Vec3,
    /// Distances right beside it are multiplied by this, 1 or less.
    pub closer: f32,
}

impl Focus {
    const NEAR: f32 = 24_000.0;
    const FAR: f32 = 120_000.0;

    pub fn new(landmark: DVec3, eye: DVec3, height: f64) -> Self {
        // From 150 km down to 25 km the landmark keeps the same tiles, then ordinary distance takes over.
        Self { at: (landmark - eye).as_vec3(), closer: (25_000.0 / height.max(1.0)).clamp(1.0 / 6.0, 1.0) as f32 }
    }

    fn factor(&self, from_landmark: f32) -> f32 {
        let t = ((from_landmark - Self::NEAR) / (Self::FAR - Self::NEAR)).clamp(0.0, 1.0);
        self.closer + (1.0 - self.closer) * t * t * (3.0 - 2.0 * t)
    }

    /// Distance of a point relative to the eye, for choosing detail.
    pub fn judge(&self, p: Vec3) -> f32 {
        p.length() * self.factor(p.distance(self.at))
    }

    /// Least and greatest judged distance inside a sphere.
    pub fn judge_sphere(&self, center: Vec3, radius: f32) -> (f32, f32) {
        let (d, away) = (center.length(), center.distance(self.at));
        ((d - radius).max(0.0) * self.factor(away - radius), (d + radius) * self.factor(away + radius))
    }
}
