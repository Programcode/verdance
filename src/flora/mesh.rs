//! Building blocks for plant geometry.

use super::util::*;
use super::{Mesh, Vertex};
use glam::{Vec2, Vec3};

#[derive(Clone, Copy)]
pub struct V {
    pub p: Vec3,
    pub n: Vec3,
    pub uv: Vec2,
    /// Linear, 1 leaves the texture as it is, up to 2.
    pub tint: Vec3,
    pub ao: f32,
    pub moss: f32,
    /// Own light, leaf layers only.
    pub glow: f32,
    pub sway: f32,
    pub flutter: f32,
    pub phase: f32,
    pub layer: u32,
}

impl Default for V {
    fn default() -> Self {
        V {
            p: Vec3::ZERO,
            n: Vec3::Y,
            uv: Vec2::ZERO,
            tint: Vec3::ONE,
            ao: 1.0,
            moss: 0.0,
            glow: 0.0,
            sway: 0.0,
            flutter: 0.0,
            phase: 0.0,
            layer: 0,
        }
    }
}

/// Part of a texture layer: corner and size in 0..1. v runs from the base of a leaf to its tip.
#[derive(Clone, Copy)]
pub struct Rect(pub f32, pub f32, pub f32, pub f32);

pub const FULL: Rect = Rect(0.0, 0.0, 1.0, 1.0);

impl Rect {
    pub fn at(self, u: f32, v: f32) -> Vec2 {
        Vec2::new(self.0 + self.2 * u, self.1 + self.3 * v)
    }
}

#[derive(Clone, Default)]
pub struct Builder {
    pub verts: Vec<V>,
    pub solid: Vec<u32>,
    pub cutout: Vec<u32>,
}

/// A point on a tube's centre line.
#[derive(Clone, Copy)]
pub struct Knot {
    pub p: Vec3,
    pub r: f32,
    pub sway: f32,
}

impl Builder {
    pub fn push(&mut self, v: V) -> u32 {
        self.verts.push(v);
        self.verts.len() as u32 - 1
    }

    pub fn append(&mut self, o: &Builder) {
        let base = self.verts.len() as u32;
        self.verts.extend_from_slice(&o.verts);
        self.solid.extend(o.solid.iter().map(|i| i + base));
        self.cutout.extend(o.cutout.iter().map(|i| i + base));
    }


    /// A grid of `cols + 1` by `rows + 1` vertices that were just pushed row by row.
    pub fn grid(&mut self, first: u32, cols: u32, rows: u32, cutout: bool) {
        let out = if cutout {
            &mut self.cutout
        } else {
            &mut self.solid
        };
        for r in 0..rows {
            for c in 0..cols {
                let a = first + r * (cols + 1) + c;
                let (b, d) = (a + 1, a + cols + 1);
                let e = d + 1;
                out.extend_from_slice(&[a, d, b, b, d, e]);
            }
        }
    }

    /// Round tube along `path`, `u` repeating around it. `look` fills in tint, moss and so on.
    pub fn tube(
        &mut self,
        path: &[Knot],
        sides: u32,
        layer: u32,
        tile: f32,
        phase: f32,
        look: impl Fn(&mut V),
    ) {
        if path.len() < 2 {
            return;
        }
        let first = self.verts.len() as u32;
        let widest = path.iter().fold(0.0f32, |a, k| a.max(k.r));
        let repeat = (widest * std::f32::consts::TAU / tile).round().max(1.0);
        let mut side = perp((path[1].p - path[0].p).normalize_or(Vec3::Y));
        let mut v = phase * 7.0;
        for (i, k) in path.iter().enumerate() {
            let a = path[i.saturating_sub(1)].p;
            let b = path[(i + 1).min(path.len() - 1)].p;
            let d = (b - a).normalize_or(Vec3::Y);
            side = (side - d * side.dot(d)).normalize_or(perp(d));
            let other = side.cross(d);
            if i > 0 {
                let r = (k.r + path[i - 1].r).max(0.004) * 0.5;
                v += k.p.distance(path[i - 1].p) * repeat / (r * std::f32::consts::TAU).max(tile * 0.12);
            }
            for s in 0..=sides {
                let t = s as f32 / sides as f32;
                let (sn, cs) = (t * std::f32::consts::TAU).sin_cos();
                let n = side * cs + other * sn;
                let mut vert = V {
                    p: k.p + n * k.r,
                    n,
                    uv: Vec2::new(t * repeat, v),
                    sway: k.sway,
                    phase,
                    layer,
                    ..V::default()
                };
                look(&mut vert);
                self.push(vert);
            }
        }
        self.grid(first, sides, path.len() as u32 - 1, false);
        // Close ends wide enough to look into.
        let end = path[path.len() - 1];
        if end.r > 0.015 {
            let rim = self.verts.len() as u32 - sides - 1;
            let d = (end.p - path[path.len() - 2].p).normalize_or(Vec3::Y);
            let mut hub = V { p: end.p + d * end.r * 0.5, n: d, ..self.verts[rim as usize] };
            hub.uv += Vec2::new(repeat * 0.5, 0.1);
            look(&mut hub);
            let hub = self.push(hub);
            for s in 0..sides {
                self.solid.extend_from_slice(&[rim + s, hub, rim + s + 1]);
            }
        }
    }

    /// A leaf surface that follows `spine`. `across` is the direction of its width at the base,
    /// `width(t)` its half width, `fold` lifts the edges (radians), `rect` where v runs base to tip.
    #[allow(clippy::too_many_arguments)]
    pub fn ribbon(
        &mut self,
        spine: &[Vec3],
        across: Vec3,
        width: impl Fn(f32) -> f32,
        fold: f32,
        rect: Rect,
        cols: u32,
        look: impl Fn(&mut V, f32, f32),
    ) {
        let first = self.verts.len() as u32;
        let n = spine.len();
        let mut side = across.normalize_or(Vec3::X);
        for (i, &p) in spine.iter().enumerate() {
            let d = (spine[(i + 1).min(n - 1)] - spine[i.saturating_sub(1)]).normalize_or(Vec3::Y);
            side = (side - d * side.dot(d)).normalize_or(perp(d));
            let up = side.cross(d);
            let t = i as f32 / (n - 1) as f32;
            for c in 0..=cols {
                let s = c as f32 / cols as f32 * 2.0 - 1.0;
                let w = width(t) * s;
                let lift = fold.sin() * w.abs();
                let mut v = V {
                    p: p + side * w * fold.cos() + up * lift,
                    n: (up - side * fold.sin() * s.signum() * (s != 0.0) as u32 as f32).normalize(),
                    uv: rect.at(c as f32 / cols as f32, t),
                    ..V::default()
                };
                look(&mut v, t, s);
                self.push(v);
            }
        }
        self.grid(first, cols, n as u32 - 1, true);
    }

    /// Darkens every vertex by how much foliage and wood stands between it and the sky.
    pub fn occlude(&mut self, cell: f32, strength: f32, ground: bool) {
        let Some((lo, hi)) = self.bounds() else { return };
        let lo = lo - cell;
        let dim = ((hi + cell - lo) / cell).ceil().max(Vec3::ONE);
        let (nx, ny, nz) = (dim.x as i32, dim.y as i32, dim.z as i32);
        let at = |x: i32, y: i32, z: i32| ((y * nz + z) * nx + x) as usize;
        let mut grid = vec![0.0f32; (nx * ny * nz) as usize];
        for t in self.cutout.chunks(3).chain(self.solid.chunks(3)) {
            let [a, b, c] = [t[0], t[1], t[2]].map(|i| self.verts[i as usize].p);
            let area = (b - a).cross(c - a).length() * 0.5;
            // Spread larger triangles over the cells they cross.
            let steps = ((area.sqrt() / cell).ceil() as i32).clamp(1, 6);
            let n = steps * (steps + 1) / 2;
            for u in 0..steps {
                for v in 0..steps - u {
                    let f = 1.0 / steps as f32;
                    let (s, t) = ((u as f32 + 0.33) * f, (v as f32 + 0.33) * f);
                    let q = ((a + (b - a) * s + (c - a) * t - lo) / cell).floor();
                    let (x, y, z) = (q.x as i32, q.y as i32, q.z as i32);
                    if x >= 0 && y >= 0 && z >= 0 && x < nx && y < ny && z < nz {
                        grid[at(x, y, z)] += 0.5 * area / n as f32 / (cell * cell);
                    }
                }
            }
        }
        // Up, and two rings around it.
        let mut dirs = vec![(Vec3::Y, 1.5)];
        for i in 0..6 {
            dirs.push(((around(i as f32 * 1.047) + Vec3::Y * 1.1).normalize(), 1.0));
            dirs.push(((around(i as f32 * 1.047 + 0.5) + Vec3::Y * 0.25).normalize(), 0.55));
        }
        let total: f32 = dirs.iter().map(|d| d.1).sum();
        for v in &mut self.verts {
            let start = (v.p + v.n * cell * 0.6 - lo) / cell;
            let mut sky = 0.0;
            for &(d, w) in &dirs {
                if ground && d.y < 0.3 && v.p.y < 0.0 {
                    continue;
                }
                let mut depth = 0.0;
                let mut q = start + d * 0.7;
                for _ in 0..64 {
                    let f = q.floor();
                    let (x, y, z) = (f.x as i32, f.y as i32, f.z as i32);
                    if x < 0 || y < 0 || z < 0 || x >= nx || y >= ny || z >= nz {
                        break;
                    }
                    depth += grid[at(x, y, z)];
                    q += d;
                }
                sky += w * (-depth * strength).exp();
            }
            v.ao *= sky / total;
        }
    }

    pub fn bounds(&self) -> Option<(Vec3, Vec3)> {
        let mut it = self.verts.iter();
        let first = it.next()?.p;
        Some(it.fold((first, first), |(a, b), v| (a.min(v.p), b.max(v.p))))
    }

    /// Normals of the solid part from its faces, welding vertices that share a place.
    pub fn smooth_solid(&mut self) {
        use std::collections::HashMap;
        let key = |p: Vec3| (p * 2048.0).round().as_ivec3();
        let mut sum: HashMap<glam::IVec3, Vec3> = HashMap::new();
        for t in self.solid.chunks(3) {
            let [a, b, c] = [t[0], t[1], t[2]].map(|i| self.verts[i as usize].p);
            let n = (b - a).cross(c - a);
            for p in [a, b, c] {
                *sum.entry(key(p)).or_default() += n;
            }
        }
        for &i in &self.solid {
            let v = &mut self.verts[i as usize];
            if let Some(n) = sum.get(&key(v.p)) {
                v.n = n.normalize_or(v.n);
            }
        }
    }

    /// Adds the mesh to the shared buffers.
    pub fn finish(&self, vertices: &mut Vec<Vertex>, indices: &mut Vec<u32>) -> Mesh {
        let base_vertex = vertices.len() as i32;
        let b = |x: f32| (x.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
        let s = |x: f32| (x.clamp(-1.0, 1.0) * 127.0).round() as i8;
        vertices.extend(self.verts.iter().map(|v| Vertex {
            pos: v.p.to_array(),
            normal: [s(v.n.x), s(v.n.y), s(v.n.z), s(if v.layer >= super::layer::FIRST_LEAF { v.glow } else { v.moss.max(0.0) })],
            uv: v.uv.to_array(),
            color: [
                b(v.tint.x * 0.5),
                b(v.tint.y * 0.5),
                b(v.tint.z * 0.5),
                b(v.ao),
            ],
            wind: [b(v.sway), b(v.flutter), b(v.phase.fract()), v.layer as u8],
        }));
        let start = indices.len() as u32;
        indices.extend_from_slice(&self.solid);
        let mid = indices.len() as u32;
        indices.extend_from_slice(&self.cutout);
        Mesh {
            base_vertex,
            solid: start..mid,
            cutout: mid..indices.len() as u32,
        }
    }
}
