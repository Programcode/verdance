//! Trees: a branching skeleton grown towards light, a buttressed trunk, and foliage.

use super::mesh::*;
use super::plants::{ember_rosette, fern_rosette, lantern};
use super::util::*;
use super::{Built, layer};
use glam::Vec3;

/// A pillow of leaves the branches grow into.
#[derive(Clone, Copy)]
struct Cloud {
    c: Vec3,
    /// Horizontal and vertical radius.
    r: f32,
    h: f32,
}

struct Node {
    p: Vec3,
    parent: usize,
    r: f32,
    /// Distance to the farthest tip above, in nodes.
    reach: u32,
    main: Option<usize>,
}

struct Tree {
    nodes: Vec<Node>,
    clouds: Vec<Cloud>,
    /// Direction and distance beyond which branches have lost their leaves.
    dead: Option<(Vec3, f32)>,
    center: Vec3,
    /// Colour of the crown, and of its youngest leaves.
    tone: Vec3,
    flush: Vec3,
    /// Trunk radius where sway starts to fade in.
    thick: f32,
}

/// Space colonization: every point of light pulls its nearest branch tip until a branch arrives.
fn grow(start: &[Vec3], clouds: &[Cloud], step: f32, per_cloud: usize, rng: &mut Rng) -> Vec<Node> {
    let mut nodes: Vec<Node> = Vec::new();
    for (i, &p) in start.iter().enumerate() {
        nodes.push(Node { p, parent: i.saturating_sub(1), r: 0.0, reach: 0, main: None });
    }
    let mut lights: Vec<Vec3> = Vec::new();
    for c in clouds {
        let n = (per_cloud as f32 * (c.r / 3.5).powi(2)).max(8.0) as usize;
        for _ in 0..n {
            let q = rng.in_sphere();
            lights.push(c.c + Vec3::new(q.x * c.r, q.y * c.h, q.z * c.r));
        }
    }
    let mut near: Vec<(usize, f32)> = vec![(0, f32::MAX); lights.len()];
    let mut fresh = 0;
    for _ in 0..220 {
        for (l, n) in lights.iter().zip(&mut near) {
            for (i, node) in nodes.iter().enumerate().skip(fresh) {
                let d = node.p.distance_squared(*l);
                if d < n.1 {
                    *n = (i, d);
                }
            }
        }
        fresh = nodes.len();
        let kill = (step * 1.4).powi(2);
        let mut i = 0;
        while i < lights.len() {
            if near[i].1 < kill {
                lights.swap_remove(i);
                near.swap_remove(i);
            } else {
                i += 1;
            }
        }
        if lights.is_empty() {
            break;
        }
        let mut pull: Vec<(usize, Vec3)> = Vec::new();
        let mut slot = vec![usize::MAX; nodes.len()];
        for (l, n) in lights.iter().zip(&near) {
            if slot[n.0] == usize::MAX {
                slot[n.0] = pull.len();
                pull.push((n.0, Vec3::ZERO));
            }
            // Nearer lights pull harder, so branches do not march in parallel.
            pull[slot[n.0]].1 += (*l - nodes[n.0].p) / n.1.max(0.01);
        }
        for (i, d) in pull {
            let from = &nodes[i];
            let old = (from.p - nodes[from.parent].p).normalize_or(Vec3::Y);
            let d = d.normalize_or(Vec3::Y) + old * 0.55 + rng.dir() * 0.22 + Vec3::Y * 0.08;
            let p = from.p + d.normalize() * step;
            nodes.push(Node { p, parent: i, r: 0.0, reach: 0, main: None });
        }
        if nodes.len() > 6000 {
            break;
        }
    }
    nodes
}

/// Branch radii from the tips down, and which child carries each branch on.
fn thicken(nodes: &mut [Node], tip: f32, power: f32) {
    let mut sum = vec![0.0f32; nodes.len()];
    let mut best = vec![0.0f32; nodes.len()];
    for i in (1..nodes.len()).rev() {
        nodes[i].r = if sum[i] == 0.0 { tip } else { sum[i].powf(1.0 / power) };
        let (r, p, reach) = (nodes[i].r, nodes[i].parent, nodes[i].reach);
        sum[p] += r.powf(power);
        nodes[p].reach = nodes[p].reach.max(reach + 1);
        if r > best[p] {
            best[p] = r;
            nodes[p].main = Some(i);
        }
    }
    nodes[0].r = nodes[1].r;
    for _ in 0..2 {
        for i in 1..nodes.len() {
            if let Some(m) = nodes[i].main {
                let q = (nodes[nodes[i].parent].p + nodes[m].p) * 0.5;
                nodes[i].p = nodes[i].p.lerp(q, 0.5);
            }
        }
    }
}

impl Tree {
    fn sway(&self, r: f32) -> f32 {
        (0.75 * (1.0 - (r / self.thick).min(1.0)).powi(2)).max(0.0)
    }

    fn is_dead(&self, p: Vec3) -> bool {
        self.dead.is_some_and(|(way, from)| {
            let c = self.nearest(p).c - self.center;
            c.with_y(0.0).dot(way) > from
        })
    }

    /// Tubes for every branch thicker than `min`. `skip` thins out the knots.
    fn wood(&self, b: &mut Builder, min: f32, skip: usize, sides: u32, bark: u32, moss: f32) {
        let mut starts = vec![0usize];
        for (i, n) in self.nodes.iter().enumerate().skip(1) {
            if self.nodes[n.parent].main != Some(i) {
                starts.push(i);
            }
        }
        for s in starts {
            if self.nodes[s].r < min {
                continue;
            }
            let mut path = Vec::new();
            if s != 0 {
                let p = &self.nodes[self.nodes[s].parent];
                path.push(Knot { p: p.p, r: self.nodes[s].r.min(p.r) * 1.15, sway: self.sway(p.r) });
            }
            let mut at = Some(s);
            let mut k = 0;
            while let Some(i) = at {
                let n = &self.nodes[i];
                let last = n.main.is_none_or(|m| self.nodes[m].r < min);
                if k % skip == 0 || last {
                    path.push(Knot { p: n.p, r: n.r, sway: self.sway(n.r) });
                }
                k += 1;
                at = if last { None } else { n.main };
            }
            if path.len() < 2 {
                continue;
            }
            let end = path.len() - 1;
            path[end].r *= 0.4;
            let r = path[0].r;
            let n = ((sides as f32 * (r / self.thick).powf(0.45)).round() as u32).clamp(3, sides);
            let phase = (s as f32 * 0.618).fract();
            // Dead wood loses its bark and bleaches.
            let bare = r < self.thick * 0.8 && self.is_dead(path[end].p);
            b.tube(&path, n, if bare { layer::BARK_SMOOTH } else { bark }, 2.0, phase, |v| {
                if bare {
                    v.tint = Vec3::new(1.45, 1.4, 1.3);
                    return;
                }
                let top = smooth(0.1, 0.75, v.n.y + 0.4 * noise3(v.p * 0.8, 9));
                v.moss = top * moss * smooth(0.02, 0.12, r);
            });
        }
    }

    /// Leaf cards near the branch ends.
    #[allow(clippy::too_many_arguments)]
    fn leaves(&self, b: &mut Builder, rng: &mut Rng, count: usize, size: f32, tex: u32, segments: usize, flat: f32) {
        let tips: Vec<usize> = (1..self.nodes.len())
            .filter(|&i| self.nodes[i].reach <= 2 && !self.is_dead(self.nodes[i].p))
            .collect();
        for k in 0..count {
            // Spread evenly over the tips first, then again with new angles.
            let i = tips[(k * 7919 + k / tips.len() * 13) % tips.len()];
            let n = &self.nodes[i];
            let before = self.nodes[n.parent].p;
            let along = (n.p - before).normalize_or(Vec3::Y);
            let at = before.lerp(n.p, rng.f()) + rng.in_sphere() * Vec3::new(0.55, 0.3, 0.55) * size;
            let cloud = self.nearest(at);
            // Larger cards start further in, so the outline stays put.
            let at = at.lerp(cloud.c, (0.10 * (size / cloud.r * 3.0 - 0.9)).clamp(0.0, 0.4));
            let out = (at - cloud.c) / Vec3::new(cloud.r, cloud.h, cloud.r);
            let away = (at - self.center).normalize_or(Vec3::Y);
            let mut d = along * 0.6 + out * 0.5 + rng.dir() * 0.95;
            d.y = d.y * flat - 0.05;
            let d = d.normalize_or(Vec3::X);
            let s = size * rng.range(0.75, 1.2);
            let lean = (Vec3::Y + rng.dir() * 0.75 + away * 0.25).normalize();
            let across = d.cross(lean).normalize_or(perp(d));
            let face = across.cross(d);
            let droop = rng.range(0.05, 0.28);
            let spine: Vec<Vec3> = (0..=segments)
                .map(|j| {
                    let t = j as f32 / segments as f32;
                    at + d * s * (t - 0.06) - face * s * droop * t * t
                })
                .collect();
            let soft = (out * 0.75 + away * 0.55 + Vec3::Y * 0.35).normalize_or(Vec3::Y);
            let phase = rng.f();
            let young = smooth(0.55, 1.05, out.y * 0.5 + away.y * 0.4 + rng.f() * 0.5);
            let tone = rng.range(0.82, 1.16);
            let tint = self.tone * Vec3::splat(tone).lerp(self.flush, young * 0.55);
            let sway = self.sway(n.r);
            b.ribbon(&spine, across, |_| s * 0.5, 0.0, FULL, 1, |v, t, _| {
                v.n = (v.n * if tex == layer::SPRAY || tex == layer::SPRAY_FINE { 0.45 } else { 0.22 } + soft).normalize_or(soft);
                v.layer = tex;
                v.tint = tint;
                v.sway = (sway + 0.12 * t).min(1.0);
                v.flutter = 0.25 + 0.75 * t;
                v.phase = phase;
            });
        }
    }

    fn nearest(&self, p: Vec3) -> Cloud {
        let score = |c: &Cloud| {
            let d = (p - c.c) / Vec3::new(c.r, c.h, c.r);
            d.length_squared()
        };
        *self.clouds.iter().min_by(|a, b| score(a).total_cmp(&score(b))).unwrap()
    }
}

struct Fin {
    angle: f32,
    out: f32,
    top: f32,
    thick: f32,
    wave: f32,
}

/// The lower trunk: a round core with thin board roots flaring out of it.
struct Buttress {
    fins: Vec<Fin>,
    core: f32,
    lean: Vec3,
    seed: u32,
    top: f32,
}

impl Buttress {
    fn axis(&self, y: f32) -> Vec3 {
        let t = (y / self.top).clamp(0.0, 1.0);
        let w = noise3(Vec3::new(y * 0.09, 1.5, 0.0), self.seed) * t;
        let u = noise3(Vec3::new(y * 0.09, 7.5, 0.0), self.seed) * t;
        self.lean * t * t + Vec3::new(w, 0.0, u) * 0.9 + Vec3::Y * y
    }

    fn radius(&self, y: f32) -> f32 {
        let t = (y / self.top).clamp(0.0, 1.0);
        self.core * (1.0 - 0.38 * t.powf(0.8)) + 0.25 * self.core * (-y.max(0.0) * 0.6).exp()
    }

    /// Point of the cross-section at height `y`, `s` = -1..1 across fin `k`.
    fn point(&self, k: usize, s: f32, y: f32) -> Vec3 {
        let f = &self.fins[k];
        let n = self.fins.len() as f32;
        let core = self.radius(y);
        let rise = (1.0 - (y.max(0.0) / f.top)).clamp(0.0, 1.0);
        let ext = f.out * rise.powf(2.3) + 0.35 * core * rise.powf(0.8);
        let share = std::f32::consts::PI / n;
        // On the round trunk.
        let a = f.angle + s * share;
        let round = around(a) * core;
        // On the board: run out along it and thin towards the rim.
        let u = 1.0 - s.abs();
        let run = core * 0.86 + (ext + core * 0.14) * smooth(0.0, 0.85, u).powf(0.9);
        let half = f.thick * mix(1.0, 0.62, u) * smooth(1.0, 0.86, u).max(0.0).sqrt()
            + core * share * 0.95 * (1.0 - smooth(0.0, 0.35, u));
        let bend = f.wave * ((run - core).max(0.0) * 0.9 + f.angle * 3.0).sin() * smooth(core, core + 1.5, run);
        let (r, l) = (around(f.angle), around(f.angle + std::f32::consts::FRAC_PI_2));
        let board = r * run + l * (half * s.signum() * (s != 0.0) as u32 as f32 + bend);
        let k = smooth(0.0, 0.30, ext / core);
        let p = round.lerp(board, k);
        let bump = 1.0 + 0.05 * noise3(Vec3::new(p.x * 1.1, y * 0.35, p.z * 1.1), self.seed + 4);
        p * bump + self.axis(y)
    }

    fn mesh(&self, b: &mut Builder, half_cols: usize, rows: usize, moss: f32) {
        let mut part = Builder::default();
        let n = self.fins.len();
        let ys: Vec<f32> = (0..=rows)
            .map(|i| {
                let t = i as f32 / rows as f32;
                -1.6 + (self.top + 1.6) * (0.35 * t + 0.65 * t * t)
            })
            .collect();
        let around_top = std::f32::consts::TAU * self.radius(self.top * 0.5) / 2.0;
        let share = around_top.round().max(1.0) / n as f32;
        for k in 0..n {
            let first = part.verts.len() as u32;
            for &y in &ys {
                let cols: Vec<f32> = (0..=half_cols * 2)
                    .map(|i| {
                        // More columns near the rim, where the board turns.
                        let s = i as f32 / half_cols as f32 - 1.0;
                        s.signum() * s.abs().powf(0.9)
                    })
                    .collect();
                let mut pts: Vec<Vec3> = cols.iter().map(|&s| self.point(k, s, y)).collect();
                // Neighbouring fins share their edge.
                let last = pts.len() - 1;
                pts[0] = (pts[0] + self.point((k + n - 1) % n, 1.0, y)) * 0.5;
                pts[last] = (pts[last] + self.point((k + 1) % n, -1.0, y)) * 0.5;
                let mut arc = vec![0.0f32; pts.len()];
                for i in 1..pts.len() {
                    arc[i] = arc[i - 1] + pts[i].distance(pts[i - 1]);
                }
                let total = arc[last];
                let stretch = (total / 2.0 / share).max(1.15) / 1.15;
                for (i, p) in pts.iter().enumerate() {
                    let u = (arc[i] / total - 0.5) * share * stretch;
                    let wet = smooth(9.0, 0.5, y + 4.0 * noise3(*p * 0.35, self.seed + 6));
                    let patch = smooth(-0.15, 0.45, fbm3(*p * 0.55, 4, self.seed + 5));
                    part.push(V {
                        p: *p,
                        uv: glam::Vec2::new((k as f32 + 0.5) * share + u, y / 2.0),
                        moss: moss * (wet * (0.35 + 0.65 * patch) + 0.75 * patch * smooth(22.0, 6.0, y)).min(1.0),
                        layer: layer::BARK,
                        tint: Vec3::splat(mix(0.72, 1.0, smooth(-0.5, 4.0, y))),
                        ..V::default()
                    });
                }
            }
            part.grid(first, half_cols as u32 * 2, rows as u32, false);
        }
        part.smooth_solid();
        b.append(&part);
    }
}

const YOUNG: Vec3 = Vec3::new(1.55, 1.38, 0.95);

/// The giant: board roots like fins, a clean trunk, and a wide crown made of leaf clouds.
pub fn finroot(seed: u32, variant: u32) -> Built {
    let mut rng = Rng::new(seed, 10);
    // Height, crown radius and clear trunk as shares of it, and how far the rim droops.
    let ((lo, hi), wide, clear, droop, tone, flush) = match variant % 7 {
        0 => ((40.0, 48.0), 0.38, 0.57, 0.50, Vec3::ONE, YOUNG),
        // The umbrella.
        1 => ((36.0, 41.0), 0.52, 0.66, 0.30, Vec3::new(1.12, 1.06, 0.95), YOUNG),
        // Stands above the rest.
        2 => ((51.0, 56.0), 0.32, 0.60, 0.60, Vec3::new(0.78, 0.86, 0.95), YOUNG),
        // New leaves come out copper.
        3 => ((40.0, 45.0), 0.43, 0.60, 0.42, Vec3::new(1.08, 0.94, 0.85), Vec3::new(1.95, 0.92, 0.70)),
        4 => ((42.0, 50.0), 0.40, 0.55, 0.45, Vec3::new(0.86, 0.92, 0.80), YOUNG),
        // Split into a high lobe and a low one.
        5 => ((42.0, 48.0), 0.50, 0.50, 0.35, Vec3::new(1.05, 1.02, 0.85), YOUNG),
        // Half dead: bare branches on one side.
        _ => ((44.0, 50.0), 0.42, 0.54, 0.40, Vec3::new(0.95, 0.92, 0.80), YOUNG),
    };
    let height = rng.range(lo, hi);
    let spread = height * wide * rng.range(0.96, 1.04);
    let base = height * clear * rng.range(0.97, 1.03);
    let n = 5 + rng.below(3);
    let turn = rng.angle();
    let trunk = Buttress {
        fins: (0..n)
            .map(|i| Fin {
                angle: turn + (i as f32 + rng.signed() * 0.22) / n as f32 * std::f32::consts::TAU,
                out: rng.range(1.8, 4.2),
                top: rng.range(5.0, 10.5),
                thick: rng.range(0.13, 0.22),
                wave: rng.signed() * 0.45,
            })
            .collect(),
        core: height * rng.range(0.020, 0.025),
        lean: around(rng.angle()) * rng.range(0.3, 2.2),
        seed,
        top: base,
    };
    let foot = trunk.axis(base);
    let lopsided = around(rng.angle());

    // Clouds on a broad dome, a few lower ones hanging out to the sides.
    let mut clouds: Vec<Cloud> = Vec::new();
    let dome = height - base;
    let mut tries = 0;
    let want = 24 + rng.below(5);
    while clouds.len() < want && tries < 900 {
        tries += 1;
        let low = clouds.len() >= want - 4;
        let q = if low { rng.range(0.55, 0.95) } else { rng.f().sqrt() };
        let r = spread * mix(0.33, 0.27, q) * rng.range(0.85, 1.15);
        let y = if low {
            rng.range(0.15, 0.42)
        } else {
            (1.0 - q.powf(2.2) * droop) * rng.range(0.82, 1.0) - 0.06
        };
        let mut c = foot.with_y(0.0) * 0.8 + around(rng.angle()) * q * (spread - r * 0.6) + Vec3::Y * (base + dome * y);
        if variant % 7 == 5 {
            let side = (c - foot).dot(lopsided);
            if (-0.30 * spread..0.06 * spread).contains(&side) {
                continue;
            }
            // The far lobe hangs lower and reaches further.
            c += if side < 0.0 { lopsided * -0.12 * spread - Vec3::Y * dome * 0.42 } else { Vec3::Y * dome * 0.06 };
        }
        let gap = |o: &Cloud| ((o.c - c) * Vec3::new(1.0, 1.7, 1.0)).length() / (o.r + r);
        if clouds.iter().all(|o| gap(o) > 0.60) {
            clouds.push(Cloud { c, r, h: r * rng.range(0.36, 0.5) });
        }
    }
    let start: Vec<Vec3> = (0..4).map(|i| trunk.axis(base - 3.0 + i as f32)).collect();
    let mut nodes = grow(&start, &clouds, 0.78, 105, &mut rng);
    thicken(&mut nodes, 0.018, 2.3);
    let own = nodes[1].r;
    let fit = trunk.radius(base) * 0.99 / own;
    for n in &mut nodes {
        let k = smooth(0.0, 1.0, n.r / own);
        n.r *= mix(1.0, fit, k);
    }
    let center = clouds.iter().map(|c| c.c).sum::<Vec3>() / clouds.len() as f32 - Vec3::Y * dome * 0.35;
    let dead = (variant % 7 == 6).then_some((lopsided, 0.10 * spread));
    let tree = Tree { nodes, clouds, dead, center, tone, flush, thick: trunk.radius(base) };
    // Bare branches need their twigs further out, leaves hide them on the others.
    let twigs = if dead.is_some() { [0.018, 0.045, 0.11] } else { [0.030, 0.10, 0.24] };

    let mut lods = Vec::new();
    for lod in 0..3 {
        let mut b = Builder::default();
        let mut rng = Rng::new(seed, 20 + lod);
        match lod {
            0 => {
                trunk.mesh(&mut b, 6, 30, 1.0);
                tree.wood(&mut b, twigs[0], 2, 14, layer::BARK, 0.9);
                surface_roots(&mut b, &trunk, seed);
                tree.leaves(&mut b, &mut rng, if dead.is_some() { 7500 } else { 13500 }, 1.12, layer::SPRAY, 1, 0.55);
                dress(&mut b, &trunk, &tree, seed, 1);
            }
            1 => {
                trunk.mesh(&mut b, 3, 10, 1.0);
                tree.wood(&mut b, twigs[1], 3, 7, layer::BARK, 0.9);
                tree.leaves(&mut b, &mut rng, if dead.is_some() { 3100 } else { 5600 }, 1.50, layer::CLUMP, 1, 0.65);
                dress(&mut b, &trunk, &tree, seed, 3);
            }
            _ => {
                trunk.mesh(&mut b, 1, 5, 1.0);
                tree.wood(&mut b, twigs[2], 6, 4, layer::BARK, 0.9);
                tree.leaves(&mut b, &mut rng, if dead.is_some() { 420 } else { 760 }, 3.2, layer::CLUMP, 1, 0.75);
            }
        }
        b.occlude(1.0, [0.42, 0.45, 0.62][lod as usize], true);
        lods.push((b, [55.0, 130.0, 300.0][lod as usize]));
    }

    // Undersides of the big limbs, away from the trunk.
    let mut spots: Vec<Vec3> = Vec::new();
    for n in &tree.nodes {
        let out = (n.p - tree.center).with_y(0.0).length();
        if n.r > 0.07 && n.r < 0.32 && out > 3.0 && spots.iter().all(|s| s.distance(n.p) > 4.5) {
            spots.push(n.p - Vec3::Y * n.r * 0.6);
        }
    }
    spots.sort_by_key(|p| hash(p.x.to_bits() ^ seed));
    spots.truncate(8);
    Built { lods, attach: spots, lamps: Vec::new() }
}

/// Roots that leave the board roots and snake over the ground.
fn surface_roots(b: &mut Builder, t: &Buttress, seed: u32) {
    let mut rng = Rng::new(seed, 31);
    for f in &t.fins {
        for branch in 0..2 {
            let len = rng.range(2.5, 6.0);
            let mut a = f.angle + branch as f32 * rng.signed() * 0.6;
            let mut p = around(f.angle) * (t.core + f.out * 0.80) + Vec3::Y * 0.12;
            let r = rng.range(0.14, 0.26) * (1.0 - 0.35 * branch as f32);
            let mut path = Vec::new();
            for i in 0..=9 {
                let k = i as f32 / 9.0;
                let y = 0.10 * (1.0 - k) + 0.10 * noise3(p * 0.9, seed + 3) - 0.34 * k * k;
                path.push(Knot { p: p.with_y(y), r: r * (1.0 - 0.75 * k), sway: 0.0 });
                a += rng.signed() * 0.38;
                p += around(a) * len / 9.0;
            }
            b.tube(&path, 6, layer::BARK, 2.0, rng.f(), |v| {
                v.moss = smooth(0.0, 0.7, v.n.y + 0.5 * noise3(v.p * 1.3, seed)) * 0.95;
                v.tint = Vec3::splat(0.85);
            });
        }
    }
}

/// Climbers on the trunk, ferns and ember crowns on the limbs, hair hanging under them.
fn dress(b: &mut Builder, t: &Buttress, tree: &Tree, seed: u32, thin: usize) {
    let mut rng = Rng::new(seed, 32);
    let wide = (thin as f32).sqrt();
    // Climbers keep to one or two sides.
    let sides = [rng.below(t.fins.len()), rng.below(t.fins.len())];
    for i in 0..84 {
        let k = sides[i % 2];
        let s0 = rng.signed() * 0.98;
        let y0 = rng.range(-0.2, 1.0) * rng.range(2.0, 15.0);
        let len = rng.range(1.6, 3.4);
        let (lean, phase, tone) = (rng.signed() * 0.25, rng.f(), rng.range(0.7, 1.15));
        if i % thin != 0 {
            continue;
        }
        let half = 0.42 * len * 0.4 * wide;
        let first = b.verts.len() as u32;
        for r in 0..=4 {
            let v = r as f32 / 4.0;
            let y = y0 + v * len;
            let mid = t.axis(y);
            for c in 0..=2 {
                let x = c as f32 - 1.0;
                let core = t.radius(y).max(0.3) * std::f32::consts::PI / t.fins.len() as f32;
                let s = (s0 + lean * v + x * half / core * 0.6).clamp(-1.0, 1.0);
                let p = t.point(k, s, y);
                let out = (p - mid).with_y(0.0).normalize_or(Vec3::X);
                let lift = 0.07 + 0.10 * (1.0 - x.abs());
                b.push(V {
                    p: p + out * lift,
                    n: (out + Vec3::Y * 0.35).normalize(),
                    uv: Rect(0.0, 0.0, 0.5, 1.0).at(c as f32 * 0.5, v),
                    tint: Vec3::splat(tone),
                    flutter: 0.35,
                    phase,
                    layer: layer::VINE,
                    ..V::default()
                });
            }
        }
        b.grid(first, 2, 4, true);
    }
    // Bracket fungi step up a side the climbers leave free.
    let mut face = rng.below(t.fins.len());
    while sides.contains(&face) && t.fins.len() > 2 {
        face = (face + 1) % t.fins.len();
    }
    let mut y = rng.range(1.2, 2.5);
    for i in 0..15 {
        let (s, r, seed) = (rng.signed() * 0.85, rng.range(0.22, 0.75) * mix(1.0, 0.55, i as f32 / 15.0), rng.u32() >> 16);
        let p = t.point(face, s, y);
        let out = p - t.axis(y);
        y += rng.range(0.35, 1.3);
        if thin == 1 || i % 2 == 0 {
            super::giants::bracket(b, seed, p, out, r, if thin == 1 { 11 } else { 5 });
        }
    }
    // Gardens on the limbs.
    let mut sites: Vec<(Vec3, f32)> = Vec::new();
    for n in &tree.nodes {
        if n.r > 0.13 && sites.iter().all(|s| s.0.distance(n.p) > 1.7) {
            sites.push((n.p, n.r));
        }
    }
    for (i, &(p, r)) in sites.iter().enumerate() {
        let h = hash(seed ^ (i as u32 * 77));
        if h % 100 > 62 {
            continue;
        }
        let at = p + Vec3::Y * r * 0.8;
        if h % 9 == 0 {
            ember_rosette(b, h, at, 0.75, if thin == 1 { 9 } else { 5 }, 2 / thin.min(2));
        } else {
            let n = if thin == 1 { 8 } else { 4 };
            fern_rosette(b, h, at, rng.range(0.7, 1.35), n, if thin == 1 { 3 } else { 1 });
        }
    }
    // Lianas slung from limb to limb.
    let limbs: Vec<&Node> = tree.nodes.iter().filter(|n| n.r > 0.06 && n.r < 0.3).collect();
    let mut slung = 0;
    for _ in 0..200 {
        if limbs.is_empty() || slung == 4 {
            break;
        }
        let (a, c) = (limbs[rng.below(limbs.len())].p, limbs[rng.below(limbs.len())].p);
        let gap = a.distance(c);
        if !(6.0..15.0).contains(&gap) || (a.y - c.y).abs() > gap * 0.45 {
            continue;
        }
        slung += 1;
        let (sag, r, phase) = (gap * rng.range(0.25, 0.6), rng.range(0.025, 0.055), rng.f());
        let rows = [18, 6][(thin > 1) as usize];
        let at = |t: f32| {
            let wave = Vec3::new((t * 17.0 + phase * 9.0).sin(), 0.0, (t * 13.0).cos()) * 0.12;
            a.lerp(c, t) + (wave - Vec3::Y * sag) * 4.0 * t * (1.0 - t)
        };
        let path: Vec<Knot> = (0..=rows)
            .map(|i| {
                let t = i as f32 / rows as f32;
                Knot { p: at(t), r: r * wide.sqrt(), sway: 0.25 + 1.6 * t * (1.0 - t) }
            })
            .collect();
        b.tube(&path, if thin == 1 { 5 } else { 3 }, layer::BARK, 1.0, phase, |v| {
            v.moss = smooth(0.0, 0.8, v.n.y + noise3(v.p, seed)) * 0.9;
        });
        for i in (0..9).step_by(thin) {
            let t = rng.range(0.12, 0.88);
            let top = at(t);
            let len = rng.range(0.5, 1.5);
            let side = around(rng.angle());
            let hair = i % 3 == 0;
            let spine = [top, top - Vec3::Y * len];
            let rect = Rect(if hair { 0.5 } else { 0.0 }, 0.0, 0.5, 1.0);
            b.ribbon(&spine, side, |_| len * 0.2 * wide, 0.0, rect, 1, |v, k, _| {
                v.n = (v.n * 0.6 + Vec3::Y * 0.5).normalize();
                v.layer = layer::VINE;
                v.sway = 0.25 + 1.6 * t * (1.0 - t) + 0.2 * k;
                v.flutter = 0.7 * k;
                v.phase = phase + 0.1 * i as f32;
            });
        }
    }
    // Moss hair under the limbs.
    for (i, n) in tree.nodes.iter().enumerate() {
        let h = hash(seed ^ (i as u32).wrapping_mul(131));
        if n.r < 0.05 || n.r > 0.35 || h % 100 > 22 || i % thin != 0 {
            continue;
        }
        let along = (n.p - tree.nodes[n.parent].p).with_y(0.0).normalize_or(Vec3::X);
        let len = 0.8 + (h >> 8 & 255) as f32 / 255.0 * 2.2;
        let top = n.p - Vec3::Y * n.r * 0.7;
        let phase = (h >> 16 & 255) as f32 / 255.0;
        let sway = tree.sway(n.r);
        let spine = [top, top - Vec3::Y * len * 0.5, top - Vec3::Y * len];
        b.ribbon(&spine, along, |_| len * 0.26 * wide, 0.0, Rect(0.5, 0.0, 0.5, 1.0), 1, |v, t, _| {
            v.n = (v.n * 0.3 + Vec3::Y * 0.6 + (n.p - tree.center).normalize_or(Vec3::X) * 0.5).normalize();
            v.layer = layer::VINE;
            v.sway = (sway + 0.4 * t).min(1.0);
            v.flutter = t * 0.8;
            v.phase = phase;
        });
    }
}

/// Mid-storey: slender leaning stems carrying flat trays of lace-like leaves.
pub fn lacewood(seed: u32, _variant: u32) -> Built {
    let mut rng = Rng::new(seed, 10);
    let height = rng.range(11.0, 19.0);
    let spread = height * rng.range(0.28, 0.36);
    let lean = around(rng.angle()) * height * rng.range(0.04, 0.16);
    let stem_top = height * 0.42;
    let bend = rng.angle();
    let axis = |y: f32| {
        let t = y / height;
        lean * t * t + around(bend + t * 3.0) * 0.35 * (t * 5.0).sin() + Vec3::Y * y
    };
    let mut clouds: Vec<Cloud> = Vec::new();
    let want = 9 + rng.below(4);
    let mut a = rng.angle();
    for i in 0..want {
        let t = i as f32 / (want - 1) as f32;
        a += 2.4 + rng.signed() * 0.4;
        let y = mix(0.46, 0.97, t);
        let q = mix(0.85, 0.15, t.powf(1.6)) * rng.range(0.7, 1.1);
        let r = spread * mix(0.50, 0.42, t) * rng.range(0.85, 1.15);
        let c = axis(height * y).with_y(0.0) + around(a) * spread * q + Vec3::Y * height * y;
        clouds.push(Cloud { c, r, h: r * 0.24 });
    }
    let n = (stem_top / 0.5) as usize;
    let start: Vec<Vec3> = (0..=n).map(|i| axis(-1.0 + (stem_top + 1.0) * i as f32 / n as f32)).collect();
    let mut nodes = grow(&start, &clouds, 0.5, 190, &mut rng);
    thicken(&mut nodes, 0.010, 2.2);
    let r0 = height * rng.range(0.011, 0.016);
    let fit = r0 / nodes[1].r;
    for n in &mut nodes {
        n.r *= mix(1.0, fit, smooth(0.0, 0.12, n.r));
        n.r *= 1.0 + 0.9 * (-n.p.y.max(0.0) * 1.8).exp() * (n.p.y < 3.0) as u32 as f32;
    }
    let center = clouds.iter().map(|c| c.c).sum::<Vec3>() / want as f32 - Vec3::Y * height * 0.18;
    let tree = Tree { nodes, clouds, dead: None, center, tone: Vec3::ONE, flush: YOUNG, thick: r0 };
    let mut lods = Vec::new();
    for lod in 0..3u32 {
        let mut b = Builder::default();
        let mut rng = Rng::new(seed, 20 + lod);
        match lod {
            0 => {
                tree.wood(&mut b, 0.0125, 1, 10, layer::BARK_SMOOTH, 0.8);
                tree.leaves(&mut b, &mut rng, 2300, 0.92, layer::SPRAY_FINE, 2, 0.35);
            }
            1 => {
                tree.wood(&mut b, 0.03, 3, 6, layer::BARK_SMOOTH, 0.8);
                tree.leaves(&mut b, &mut rng, 800, 1.25, layer::CLUMP_FINE, 1, 0.4);
            }
            _ => {
                tree.wood(&mut b, 0.07, 6, 4, layer::BARK_SMOOTH, 0.8);
                tree.leaves(&mut b, &mut rng, 220, 2.05, layer::CLUMP_FINE, 1, 0.5);
            }
        }
        for v in &mut b.verts {
            if v.layer == layer::BARK_SMOOTH {
                v.moss = v.moss.max(smooth(2.5, 0.2, v.p.y + noise3(v.p * 1.5, seed)) * 0.8);
            }
        }
        b.occlude(0.6, 0.38, true);
        lods.push((b, [24.0, 70.0, 180.0][lod as usize]));
    }
    Built { lods, attach: Vec::new(), lamps: Vec::new() }
}

/// Crimson crown on a twisted stem, open enough to see through, with lanterns on long threads.
pub fn beacon(seed: u32, _variant: u32) -> Built {
    let mut rng = Rng::new(seed, 10);
    let height = rng.range(9.0, 12.5);
    let spread = height * rng.range(0.44, 0.52);
    let bend = rng.angle();
    let axis = |y: f32| {
        let t = y / height;
        around(bend) * height * 0.16 * (t * 4.2).sin() + around(bend + 1.7) * height * 0.07 * (t * 7.0).sin() + Vec3::Y * y
    };
    let want = 11;
    let clouds: Vec<Cloud> = (0..want)
        .map(|i| {
            let t = i as f32 / (want - 1) as f32;
            let a = i as f32 * 2.3999 + rng.signed() * 0.4;
            let q = mix(0.95, 0.1, t.powf(1.8)) * rng.range(0.8, 1.05);
            let r = spread * rng.range(0.34, 0.44);
            let c = axis(height * 0.5) .with_y(0.0) + around(a) * spread * q + Vec3::Y * height * mix(0.58, 0.95, t);
            Cloud { c, r, h: r * 0.22 }
        })
        .collect();
    let stem = height * 0.40;
    let n = (stem / 0.35) as usize;
    let start: Vec<Vec3> = (0..=n).map(|i| axis(-0.8 + (stem + 0.8) * i as f32 / n as f32)).collect();
    let mut nodes = grow(&start, &clouds, 0.38, 260, &mut rng);
    thicken(&mut nodes, 0.010, 2.1);
    let r0 = height * 0.024;
    let fit = r0 / nodes[1].r;
    for n in &mut nodes {
        n.r *= mix(1.0, fit, smooth(0.0, 0.16, n.r));
        n.r *= 1.0 + 1.3 * (-n.p.y.max(0.0) * 1.6).exp() * (n.p.y < 3.0) as u32 as f32;
    }
    let center = clouds.iter().map(|c| c.c).sum::<Vec3>() / want as f32 - Vec3::Y * height * 0.15;
    let tree = Tree { nodes, clouds, dead: None, center, tone: Vec3::ONE, flush: Vec3::new(1.7, 1.5, 1.0), thick: r0 };
    // Lanterns hang from twigs near the rim, never two close together.
    let mut hooks: Vec<Vec3> = Vec::new();
    for n in &tree.nodes {
        let spaced = hooks.iter().all(|h| h.distance(n.p) > 1.15);
        if n.reach <= 3 && spaced && hash(n.p.x.to_bits() ^ seed) % 100 < 45 && hooks.len() < 22 {
            hooks.push(n.p);
        }
    }
    let mut lamps = Vec::new();
    let mut lods = Vec::new();
    for lod in 0..3usize {
        let mut b = Builder::default();
        let mut rng = Rng::new(seed, 20 + lod as u32);
        let (min, skip, sides) = [(0.011, 1, 10), (0.03, 3, 6), (0.06, 6, 4)][lod];
        tree.wood(&mut b, min, skip, sides, layer::BARK, 0.35);
        for v in &mut b.verts {
            v.tint = Vec3::new(0.55, 0.42, 0.42);
        }
        let (count, size) = [(3000, 0.78), (950, 1.15), (230, 2.1)][lod];
        tree.leaves(&mut b, &mut rng, count, size, layer::SPRAY_EMBER, 1, 0.45);
        b.occlude(0.5, 0.40, true);
        let mut rng = Rng::new(seed, 30);
        for (i, &h) in hooks.iter().enumerate() {
            let (drop, r, phase) = (rng.range(0.5, 1.9), rng.range(0.085, 0.14), rng.f());
            let top = h - Vec3::Y * drop;
            if lod < 2 {
                let k = |p, r| Knot { p, r, sway: 0.5 };
                b.tube(&[k(h, 0.005), k(top, 0.004)], 3, layer::BARK_SMOOTH, 0.5, phase, |v| v.tint = Vec3::new(0.4, 0.13, 0.09));
            }
            lantern(&mut b, top, r, [10, 6, 4][lod], [7, 4, 2][lod], 0.5, phase);
            if lod == 0 && i % 3 == 0 {
                lamps.push((top - Vec3::Y * r).extend(4.5));
            }
        }
        lods.push((b, [22.0, 65.0, 170.0][lod]));
    }
    Built { lods, attach: Vec::new(), lamps }
}
