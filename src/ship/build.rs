//! Shapes the ship is put together from, in metres on the ship's own axes: x towards the side that faces the planet,
//! y up from the decks, z towards the stern.

use glam::{Vec2, Vec3, vec2, vec3};

use super::hull::{Deck, Solid};
use super::moving::Mover;

/// How far away a part still matters. Each is drawn only that near.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Size {
    /// The silhouette, always drawn.
    Hull,
    /// Ribs, lattice, tanks.
    Large,
    /// Pipes, ladders, vents.
    Small,
    /// Rooms and what is in them.
    Inside,
    /// Stands in for a room behind glass where `Inside` is too far off to be drawn.
    Far,
}

/// The pattern `ship.wgsl` lays over a surface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Skin {
    Plain,
    /// Plates outside, up to 24 m long.
    Plates,
    /// Panels in rooms, about a metre.
    Panels,
    /// Ribbed floor to walk on.
    Tread,
    /// Rows of cabin windows, a few of them lit.
    Cabins,
    /// Small likenesses of the three worlds.
    Planet,
    Moon,
    Ember,
}

/// How the light a surface gives off changes with time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Beat {
    Steady,
    /// A wave that runs along the ship to its bow.
    Wave,
    /// On its last legs.
    Failing,
    /// A slow beacon.
    Beacon,
    /// Deep in the engines: a dull red at rest, bright when they push.
    Drive,
}

#[derive(Clone, Copy, Debug)]
pub struct Paint {
    pub color: [f32; 3],
    pub rough: f32,
    pub metal: f32,
    /// Light given off, times the colour.
    pub glow: f32,
    pub skin: Skin,
    pub beat: Beat,
}

impl Paint {
    pub const fn new(color: [f32; 3], rough: f32, metal: f32, skin: Skin) -> Self {
        Self { color, rough, metal, glow: 0.0, skin, beat: Beat::Steady }
    }
    pub const fn lamp(color: [f32; 3], glow: f32) -> Self {
        Self { color, rough: 0.4, metal: 0.0, glow, skin: Skin::Plain, beat: Beat::Steady }
    }
    pub const fn beating(self, beat: Beat) -> Self {
        Self { beat, ..self }
    }
}

#[derive(Clone, Copy)]
pub struct Corner {
    pub pos: Vec3,
    pub normal: Vec3,
    pub paint: Paint,
    /// 0 is outside. Anything else is lit by lamps and openings, not by the whole planet.
    pub room: u8,
    pub mover: Mover,
}

/// Light that never changes, so it is worked out once for every corner.
#[derive(Clone, Copy, Debug)]
pub struct Lamp {
    pub pos: Vec3,
    /// Light on a surface a metre away, on the scale where the sun is 20.
    pub color: Vec3,
    /// Shines this way only, most straight ahead. Zero shines all round.
    pub facing: Vec3,
    /// Whether it also lights what moves about: the lander and props.
    pub shines_on_all: bool,
}

pub struct Build {
    pub corners: Vec<Corner>,
    /// Three corners each, and the size they were drawn at.
    pub triangles: Vec<([u32; 3], Size)>,
    /// What the parts made from now on count as.
    pub size: Size,
    pub room: u8,
    pub mover: Mover,
    pub lamps: Vec<Lamp>,
    pub solids: Vec<Solid>,
    /// Walls for people only, and walls for the lander only.
    pub rails: Vec<Solid>,
    pub nets: Vec<Solid>,
    pub decks: Vec<Deck>,
}

impl Build {
    pub fn new() -> Self {
        Self {
            corners: Vec::new(),
            triangles: Vec::new(),
            size: Size::Hull,
            room: 0,
            mover: Mover::Still,
            lamps: Vec::new(),
            solids: Vec::new(),
            rails: Vec::new(),
            nets: Vec::new(),
            decks: Vec::new(),
        }
    }

    fn corner(&mut self, pos: Vec3, normal: Vec3, paint: Paint) -> u32 {
        self.corners.push(Corner { pos, normal, paint, room: self.room, mover: self.mover });
        self.corners.len() as u32 - 1
    }

    /// A flat polygon without dents, corners against the clock seen from its front.
    pub fn face(&mut self, points: &[Vec3], paint: Paint) {
        let normal = (points[1] - points[0]).cross(points[2] - points[0]).normalize_or(Vec3::Y);
        let first = self.corners.len() as u32;
        for p in points {
            self.corner(*p, normal, paint);
        }
        for i in 1..points.len() as u32 - 1 {
            self.triangles.push(([first, first + i, first + i + 1], self.size));
        }
    }

    /// Something to bump into, drawn or not.
    pub fn wall(&mut self, a: Vec3, b: Vec3) {
        self.solids.push(Solid { low: a.min(b).as_dvec3(), high: a.max(b).as_dvec3() });
    }

    /// The same for people only. Light goes through, so what lies on it is not in the dark.
    pub fn seat(&mut self, a: Vec3, b: Vec3) {
        self.rails.push(Solid { low: a.min(b).as_dvec3(), high: a.max(b).as_dvec3() });
    }

    /// A box that is also solid.
    pub fn crate_(&mut self, a: Vec3, b: Vec3, paint: Paint) {
        self.block(a, b, paint);
        self.wall(a, b);
    }

    /// A flat sheet from `at` along `u` and `v`, facing u x v, cut into squares of about `cell` so that light can vary
    /// over it. `holes` are left out: u and v of one corner, then of the other, in metres.
    pub fn sheet(&mut self, at: Vec3, u: Vec3, v: Vec3, holes: &[[f32; 4]], cell: f32, paint: Paint) {
        let normal = u.cross(v).normalize();
        let cuts = |whole: f32, pick: [usize; 2]| {
            let mut edges = vec![0.0, whole];
            edges.extend(holes.iter().flat_map(|h| pick.map(|i| h[i])).filter(|e| *e > 0.0 && *e < whole));
            edges.sort_by(f32::total_cmp);
            edges.dedup_by(|a, b| (*a - *b).abs() < 1e-3);
            let mut out = vec![0.0];
            for w in edges.windows(2) {
                let n = ((w[1] - w[0]) / cell).ceil().max(1.0);
                out.extend((1..=n as usize).map(|i| w[0] + (w[1] - w[0]) * i as f32 / n));
            }
            out
        };
        let (us, vs) = (cuts(u.length(), [0, 2]), cuts(v.length(), [1, 3]));
        let (ud, vd) = (u.normalize(), v.normalize());
        let first = self.corners.len() as u32;
        for y in &vs {
            for x in &us {
                self.corner(at + ud * *x + vd * *y, normal, paint);
            }
        }
        let row = us.len() as u32;
        for j in 0..vs.len() - 1 {
            for i in 0..us.len() - 1 {
                let (x, y) = ((us[i] + us[i + 1]) * 0.5, (vs[j] + vs[j + 1]) * 0.5);
                if holes.iter().any(|h| x > h[0] && x < h[2] && y > h[1] && y < h[3]) {
                    continue;
                }
                let a = first + j as u32 * row + i as u32;
                self.triangles.push(([a, a + 1, a + row + 1], self.size));
                self.triangles.push(([a, a + row + 1, a + row], self.size));
            }
        }
    }

    /// The inside of a box, cut into squares. `holes` go by side: -x, +x, -y, +y, -z, +z, as the two free coordinates
    /// in the order x, y, z.
    pub fn room(&mut self, low: Vec3, high: Vec3, holes: &[(usize, [f32; 4])], cell: f32, paints: [Paint; 6]) {
        let d = high - low;
        let (x, y, z) = (Vec3::X * d.x, Vec3::Y * d.y, Vec3::Z * d.z);
        // Each side as its corner and the two ways along it that make it face inwards.
        let sides = [
            (low, y, z), (low + x, z, y), (low, z, x), (low + y, x, z), (low, x, y), (low + z, y, x),
        ];
        for (i, (at, u, v)) in sides.into_iter().enumerate() {
            let cut: Vec<[f32; 4]> = (holes.iter())
                .filter(|(side, _)| *side == i)
                .map(|(_, h)| {
                    // From coordinates to metres along u and v.
                    let free = [[1, 2], [0, 2], [0, 1]][i / 2];
                    let along = |axis: usize, value: f32| value - low[axis];
                    let (a0, a1) = (along(free[0], h[0]), along(free[0], h[2]));
                    let (b0, b1) = (along(free[1], h[1]), along(free[1], h[3]));
                    let u_first = u[free[0]] != 0.0;
                    if u_first { [a0, b0, a1, b1] } else { [b0, a0, b1, a1] }
                })
                .collect();
            self.sheet(at, u, v, &cut, cell, paints[i]);
        }
    }

    /// A box with its long side from `a` to `b`, `wide` across and `high` towards `up`.
    pub fn beam(&mut self, a: Vec3, b: Vec3, wide: f32, high: f32, up: Vec3, paint: Paint) {
        let along = (b - a).normalize();
        let side = along.cross(up).normalize_or(along.any_orthonormal_vector()) * wide * 0.5;
        let top = side.cross(along).normalize() * high * 0.5;
        self.hexahedron([a - side - top, a + side - top, a + side + top, a - side + top], b - a, paint);
    }

    /// Four corners pushed along `along`.
    fn hexahedron(&mut self, p: [Vec3; 4], along: Vec3, paint: Paint) {
        let q = p.map(|v| v + along);
        self.solid(&[p, q], paint);
    }

    /// A box between two corners.
    pub fn block(&mut self, a: Vec3, b: Vec3, paint: Paint) {
        let (a, b) = (a.min(b), a.max(b));
        // Seen looking along +z, the first ring runs against the clock from behind.
        let ring = |z| [vec3(a.x, a.y, z), vec3(b.x, a.y, z), vec3(b.x, b.y, z), vec3(a.x, b.y, z)];
        self.solid(&[ring(a.z), ring(b.z)], paint);
    }

    /// Flat skin over rings with the same number of corners, closed at both ends.
    pub fn solid<const N: usize>(&mut self, rings: &[[Vec3; N]], paint: Paint) {
        let rings: Vec<Vec<Vec3>> = rings.iter().map(|r| r.to_vec()).collect();
        self.loft(&rings, true, |_, _| paint);
    }

    /// The same with any number of corners. `paint` gets the ring and the side.
    pub fn loft(&mut self, rings: &[Vec<Vec3>], closed: bool, paint: impl Fn(usize, usize) -> Paint) {
        let n = rings[0].len();
        // Which way round the rings run decides which side is out.
        let center = |r: &Vec<Vec3>| r.iter().sum::<Vec3>() / n as f32;
        let area: Vec3 = (0..n).map(|i| (rings[0][i] - center(&rings[0])).cross(rings[0][(i + 1) % n] - center(&rings[0]))).sum();
        let area2: Vec3 = (0..n).map(|i| (rings[1][i] - center(&rings[1])).cross(rings[1][(i + 1) % n] - center(&rings[1]))).sum();
        let onward = (area + area2).dot(center(&rings[rings.len() - 1]) - center(&rings[0])) > 0.0;
        for (k, w) in rings.windows(2).enumerate() {
            for i in 0..n {
                let j = (i + 1) % n;
                let quad = [w[0][i], w[0][j], w[1][j], w[1][i]];
                self.sides(quad, onward, paint(k, i));
            }
        }
        if closed {
            let last = rings.len() - 1;
            let turn = |r: &Vec<Vec3>, keep: bool| if keep { r.clone() } else { r.iter().rev().copied().collect() };
            if area.length_squared() > 1e-9 {
                self.face(&turn(&rings[0], !onward), paint(0, n));
            }
            let end: Vec3 = (0..n).map(|i| (rings[last][i] - center(&rings[last])).cross(rings[last][(i + 1) % n] - center(&rings[last]))).sum();
            if end.length_squared() > 1e-9 {
                self.face(&turn(&rings[last], onward), paint(last, n));
            }
        }
    }

    /// Four corners that may be bent or have two that meet.
    fn sides(&mut self, q: [Vec3; 4], keep: bool, paint: Paint) {
        let q = if keep { q } else { [q[3], q[2], q[1], q[0]] };
        let normal = (q[2] - q[0]).cross(q[3] - q[1]).normalize_or_zero();
        if normal == Vec3::ZERO {
            return;
        }
        let first = self.corners.len() as u32;
        for p in q {
            self.corner(p, normal, paint);
        }
        self.triangles.push(([first, first + 1, first + 2], self.size));
        self.triangles.push(([first, first + 2, first + 3], self.size));
    }

    /// A round bar or pipe through points, smooth to the eye.
    pub fn pipe(&mut self, points: &[Vec3], radius: f32, sides: usize, paint: Paint) {
        self.tapered(&points.iter().map(|p| (*p, radius)).collect::<Vec<_>>(), sides, paint);
    }

    /// A smooth ball, cut into `round` pieces about its middle and half as many up.
    pub fn ball(&mut self, middle: Vec3, radius: f32, round: u32, paint: Paint) {
        let up_to = round / 2;
        let first = self.corners.len() as u32;
        for j in 0..=up_to {
            let (up, flat) = (j as f32 / up_to as f32 * std::f32::consts::PI).sin_cos();
            for i in 0..=round {
                let (s, c) = (i as f32 / round as f32 * std::f32::consts::TAU).sin_cos();
                let out = vec3(c * up, -flat, s * up);
                self.corner(middle + out * radius, out, paint);
            }
        }
        for j in 0..up_to {
            for i in 0..round {
                let a = first + j * (round + 1) + i;
                let b = a + round + 1;
                self.triangles.push(([a, b, b + 1], self.size));
                self.triangles.push(([a, b + 1, a + 1], self.size));
            }
        }
    }

    pub fn tapered(&mut self, points: &[(Vec3, f32)], sides: usize, paint: Paint) {
        let first = self.corners.len() as u32;
        let last = points.len() - 1;
        let mut side = (points[1].0 - points[0].0).normalize().any_orthonormal_vector();
        for (i, (p, r)) in points.iter().enumerate() {
            let along = (points[(i + 1).min(last)].0 - points[i.max(1) - 1].0).normalize();
            side = (side - along * side.dot(along)).normalize();
            let other = along.cross(side);
            for k in 0..=sides {
                let a = k as f32 / sides as f32 * std::f32::consts::TAU;
                let out = side * a.cos() + other * a.sin();
                self.corner(*p + out * *r, out, paint);
            }
        }
        let row = sides as u32 + 1;
        for i in 0..last as u32 {
            for k in 0..sides as u32 {
                let a = first + i * row + k;
                self.triangles.push(([a, a + 1, a + row + 1], self.size));
                self.triangles.push(([a, a + row + 1, a + row], self.size));
            }
        }
        for (i, back) in [(0, true), (last, false)] {
            let along = (points[(i + 1).min(last)].0 - points[i.max(1) - 1].0).normalize() * if back { -1.0 } else { 1.0 };
            let start = self.corners.len() as u32;
            for k in 0..sides {
                let from = self.corners[(first + i as u32 * row) as usize + k].pos;
                self.corner(from, along, paint);
            }
            for k in 1..sides as u32 - 1 {
                let t = if back { [start, start + k + 1, start + k] } else { [start, start + k, start + k + 1] };
                self.triangles.push((t, self.size));
            }
        }
    }
}

/// Corners of an ellipse-like shape around the z axis. `flat` near 0 is round, near 1 is a box.
pub fn ring(middle: Vec3, half: Vec2, sides: usize, flat: f32) -> Vec<Vec3> {
    (0..sides)
        .map(|i| {
            let a = (i as f32 + 0.5) / sides as f32 * std::f32::consts::TAU;
            let (s, c) = a.sin_cos();
            let square = 1.0 / c.abs().max(s.abs());
            let k = 1.0 + (square - 1.0) * flat;
            let p = vec2(c, s) * k * half;
            middle + vec3(p.x, p.y, 0.0)
        })
        .collect()
}

/// Numbers that look random and are the same every time.
pub struct Dice(pub u32);

impl Dice {
    /// 0 to 1.
    pub fn roll(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let mixed = (self.0 ^ self.0 >> 15).wrapping_mul(0x2c1b_3c6d);
        (mixed >> 8) as f32 / (1u32 << 24) as f32
    }

    pub fn between(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.roll()
    }
}
