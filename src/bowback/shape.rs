//! What a bowback looks like: a few round bones melted into one skin.
//!
//! Plan space is metres, x to its left, y up, z the way it walks, with the ground at y = 0. The skin is the surface of
//! a distance field, so limbs grow out of the body without seams, and every point of it knows which bones it hangs on.

use glam::{Affine3A, Mat3, Quat, Vec3, vec3};
use rayon::prelude::*;

use crate::flora::util::{Rng, fbm3};
use crate::props::Vertex;

/// A straight piece of the skeleton from `a` to `b`. `side` says which way its left points.
#[derive(Clone, Copy, Debug)]
pub struct Bone {
    pub a: Vec3,
    pub b: Vec3,
    pub side: Vec3,
}

impl Bone {
    fn frame(&self) -> Mat3 {
        let along = (self.b - self.a).normalize_or(Vec3::Z);
        let up = along.cross(self.side).normalize_or(Vec3::Y);
        Mat3::from_cols(up.cross(along), up, along)
    }

    /// The move that takes this bone, at rest, to where `now` has it. Bones never stretch.
    fn carry(&self, now: &Bone) -> Affine3A {
        let turn = now.frame() * self.frame().transpose();
        Affine3A::from_mat3_translation(turn, now.a - turn * self.a)
    }
}

/// A leg at rest: hip, knee, ankle, and the middle of its sole.
#[derive(Clone, Copy, Debug)]
pub struct Leg {
    pub hip: Vec3,
    pub knee: Vec3,
    pub ankle: Vec3,
    pub sole: Vec3,
    /// Thickness at each of the first three.
    pub thick: [f32; 3],
    /// Grows from the front end of the back, not from the hind end.
    pub front: bool,
}

/// Bones in this order: back, neck, tail, head, then three for every leg.
#[derive(Clone, Debug)]
pub struct Plan {
    /// Joints with the thickness there, from the hind end to the shoulders.
    pub back: Vec<(Vec3, f32)>,
    pub neck: Vec<(Vec3, f32)>,
    pub tail: Vec<(Vec3, f32)>,
    pub legs: Vec<Leg>,
    /// Half height of the face.
    pub face: f32,
    /// Flat round growths on the back: joint they sit on, offset from it, and radius.
    pub plates: Vec<(usize, Vec3, f32)>,
    /// Longest strand of moss.
    pub moss: f32,
}

/// The three that were tried.
pub const PLANS: [(&str, fn() -> Plan); 3] = [("arch", Plan::arch), ("table", Plan::table), ("tower", Plan::tower)];

fn leg(x: f32, hip: (f32, f32), knee: (f32, f32), foot: f32, spread: f32, thick: [f32; 3], front: bool) -> [Leg; 2] {
    [1.0, -1.0].map(|s| Leg {
        hip: vec3(s * x, hip.0, hip.1),
        knee: vec3(s * (x + spread * 0.75), knee.0, knee.1),
        ankle: vec3(s * (x + spread), 0.42, foot),
        sole: vec3(s * (x + spread), 0.0, foot),
        thick,
        front,
    })
}

impl Plan {
    /// A bridge of a back that comes down in a long neck and a long tail: standing still it is one more arch of roots.
    pub fn arch() -> Self {
        Self {
            back: vec![(vec3(0.0, 4.95, -2.7), 0.50), (vec3(0.0, 6.45, -1.85), 0.45), (vec3(0.0, 7.25, -0.35), 0.40), (vec3(0.0, 7.10, 1.25), 0.44), (vec3(0.0, 6.15, 2.55), 0.52)],
            // It goes on where the back leaves off, a little steeper with every joint.
            neck: vec![(vec3(0.0, 6.15, 2.55), 0.50), (vec3(0.0, 5.56, 3.30), 0.38), (vec3(0.0, 4.93, 4.00), 0.29), (vec3(0.0, 4.25, 4.67), 0.23), (vec3(0.0, 3.52, 5.28), 0.19), (vec3(0.0, 2.75, 5.84), 0.17)],
            // A stump of a tail. What trails from it is moss.
            tail: vec![(vec3(0.0, 4.95, -2.7), 0.42), (vec3(0.0, 4.25, -3.25), 0.27), (vec3(0.0, 3.60, -3.55), 0.12)],
            legs: [
                leg(0.42, (5.55, 2.45), (2.75, 2.25), 2.6, 0.62, [0.40, 0.185, 0.125], true),
                leg(0.42, (4.95, -2.6), (2.6, -2.25), -2.85, 0.62, [0.42, 0.20, 0.13], false),
            ].concat(),
            face: 0.95,
            plates: Vec::new(),
            moss: 2.7,
        }
    }

    /// A round table on six short legs, with its face under the rim.
    pub fn table() -> Self {
        Self {
            back: vec![(vec3(0.0, 2.9, -1.9), 0.8), (vec3(0.0, 3.25, 0.0), 0.95), (vec3(0.0, 2.9, 1.9), 0.8)],
            neck: vec![(vec3(0.0, 2.9, 1.9), 0.6), (vec3(0.0, 2.5, 2.9), 0.40), (vec3(0.0, 2.2, 3.7), 0.30)],
            tail: vec![(vec3(0.0, 2.9, -1.9), 0.5), (vec3(0.0, 2.3, -3.0), 0.25), (vec3(0.0, 1.7, -3.8), 0.10)],
            legs: [
                leg(0.75, (2.7, 1.9), (1.5, 2.1), 2.0, 0.35, [0.48, 0.32, 0.26], true),
                leg(0.85, (2.8, 0.0), (1.5, 0.2), 0.0, 0.45, [0.48, 0.32, 0.26], false),
                leg(0.75, (2.7, -1.9), (1.5, -1.7), -2.1, 0.35, [0.48, 0.32, 0.26], false),
            ].concat(),
            face: 0.62,
            plates: vec![(1, vec3(0.0, 0.85, 0.2), 3.1), (2, vec3(0.0, 0.75, 0.3), 1.7), (0, vec3(0.0, 0.6, -0.3), 1.9)],
            moss: 1.0,
        }
    }

    /// Shoulders on stilts, a back that falls away behind, and a neck that goes on up.
    pub fn tower() -> Self {
        Self {
            back: vec![(vec3(0.0, 2.6, -2.0), 0.50), (vec3(0.0, 3.5, -0.9), 0.62), (vec3(0.0, 4.5, 0.2), 0.70), (vec3(0.0, 5.2, 1.1), 0.62)],
            neck: vec![(vec3(0.0, 5.2, 1.1), 0.50), (vec3(0.0, 6.3, 1.65), 0.32), (vec3(0.0, 7.5, 1.85), 0.24), (vec3(0.0, 8.5, 2.2), 0.20)],
            tail: vec![(vec3(0.0, 2.6, -2.0), 0.35), (vec3(0.0, 2.0, -2.9), 0.18), (vec3(0.0, 1.5, -3.5), 0.07)],
            legs: [
                leg(0.5, (4.9, 1.0), (2.5, 1.35), 1.2, 0.35, [0.46, 0.22, 0.16], true),
                leg(0.45, (2.6, -1.9), (1.4, -1.6), -2.1, 0.3, [0.42, 0.24, 0.17], false),
            ].concat(),
            face: 0.62,
            plates: Vec::new(),
            moss: 1.1,
        }
    }

    pub fn head(&self) -> usize {
        self.back.len() - 1 + self.neck.len() - 1 + self.tail.len() - 1
    }

    /// The skeleton as it stands at rest.
    pub fn rest(&self) -> Vec<Bone> {
        let chain = |joints: &[(Vec3, f32)]| joints.windows(2).map(|w| Bone { a: w[0].0, b: w[1].0, side: Vec3::X }).collect::<Vec<_>>();
        let mut out = [chain(&self.back), chain(&self.neck), chain(&self.tail)].concat();
        let top = self.neck.last().unwrap().0;
        // The head bone points where the face looks.
        out.push(Bone { a: top, b: top + Vec3::Z * 0.5, side: Vec3::X });
        for l in &self.legs {
            out.push(Bone { a: l.hip, b: l.knee, side: Vec3::X });
            out.push(Bone { a: l.knee, b: l.ankle, side: Vec3::X });
            out.push(Bone { a: l.sole, b: l.sole + Vec3::Z * 0.4, side: Vec3::X });
        }
        out
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Paint {
    Hide,
    Face,
    Foot,
}

/// A rounded stick, flattened by `flat` along `flat.0` if that is not zero.
struct Stick {
    a: Vec3,
    b: Vec3,
    ra: f32,
    rb: f32,
    flat: (Vec3, f32),
    bone: usize,
    paint: Paint,
}

impl Stick {
    fn distance(&self, p: Vec3) -> f32 {
        let ab = self.b - self.a;
        let mut q = p - self.a;
        let squeeze = self.flat.1;
        if squeeze > 0.0 {
            q += self.flat.0 * q.dot(self.flat.0) * (1.0 / squeeze - 1.0);
        }
        let t = (q.dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0);
        let d = (q - ab * t).length() - (self.ra + (self.rb - self.ra) * t);
        // Squeezed space is steeper. Keep the slope near one where it matters, across the thin side.
        if squeeze > 0.0 { d * (0.35 + 0.65 * squeeze) } else { d }
    }
}

fn sticks(plan: &Plan) -> Vec<Stick> {
    let mut out = Vec::new();
    let mut bone = 0;
    for chain in [&plan.back, &plan.neck, &plan.tail] {
        // One sweeping curve through the joints, in short pieces.
        let joint = |i: isize| chain[i.clamp(0, chain.len() as isize - 1) as usize];
        for i in 0..chain.len() as isize - 1 {
            let (p, q, r, s) = (joint(i - 1), joint(i), joint(i + 1), joint(i + 2));
            let at = |t: f32| {
                let blend = |a: Vec3, b: Vec3, c: Vec3, d: Vec3| b + ((c - a) * t + (a * 2.0 - b * 5.0 + c * 4.0 - d) * t * t + (b * 3.0 - a - c * 3.0 + d) * t * t * t) * 0.5;
                blend(p.0, q.0, r.0, s.0).extend(q.1 + (r.1 - q.1) * t)
            };
            for k in 0..3 {
                let (a, b) = (at(k as f32 / 3.0), at((k + 1) as f32 / 3.0));
                out.push(Stick { a: a.truncate(), b: b.truncate(), ra: a.w, rb: b.w, flat: (Vec3::X, 0.0), bone, paint: Paint::Hide });
            }
            bone += 1;
        }
    }
    let head = plan.head();
    let (top, f) = (plan.neck.last().unwrap().0, plan.face);
    // A long head that hangs from the end of the neck like a seed pod. Its upper side is one bare pale shell from the
    // crown to the lip, with a ridge over each eye. The jaw below it is hide again.
    let mut bit = |a: Vec3, b: Vec3, ra: f32, rb: f32, narrow: f32, paint| out.push(Stick { a: top + a * f, b: top + b * f, ra: ra * f, rb: rb * f, flat: (Vec3::X, narrow), bone: head, paint });
    bit(vec3(0.0, 0.20, 0.10), vec3(0.0, 0.12, 0.42), 0.34, 0.31, 0.0, Paint::Face);
    bit(vec3(0.0, 0.10, 0.42), vec3(0.0, -0.42, 0.88), 0.29, 0.19, 0.0, Paint::Face);
    bit(vec3(0.0, -0.42, 0.88), vec3(0.0, -0.88, 1.10), 0.19, 0.135, 0.0, Paint::Face);
    for side in [1.0, -1.0] {
        bit(vec3(side * 0.13, 0.27, 0.66), vec3(side * 0.31, 0.20, 0.32), 0.075, 0.095, 0.0, Paint::Face);
    }
    bit(vec3(0.0, 0.0, -0.10), vec3(0.0, 0.10, 0.12), 0.21, 0.335, 0.0, Paint::Hide);
    bit(vec3(0.0, -0.06, 0.20), vec3(0.0, -0.82, 0.90), 0.27, 0.115, 0.0, Paint::Hide);
    bone = head + 1;
    for l in &plan.legs {
        let [hip, knee, ankle] = l.thick;
        out.push(Stick { a: l.hip, b: l.knee, ra: hip, rb: knee, flat: (Vec3::X, 0.0), bone, paint: Paint::Hide });
        // A knob of a knee, then a shank that thins and widens again like the foot of a tree.
        out.push(Stick { a: l.knee + Vec3::Z * 0.05, b: l.knee.lerp(l.ankle, 0.08), ra: knee * 1.08, rb: knee, flat: (Vec3::X, 0.0), bone: bone + 1, paint: Paint::Hide });
        out.push(Stick { a: l.knee, b: l.ankle, ra: knee * 0.92, rb: ankle, flat: (Vec3::X, 0.0), bone: bone + 1, paint: Paint::Hide });
        out.push(Stick { a: l.ankle, b: l.sole + Vec3::Y * 0.14, ra: ankle * 1.05, rb: ankle * 1.5, flat: (Vec3::X, 0.0), bone: bone + 2, paint: Paint::Foot });
        // Toes that spread like roots, three to the front and two behind.
        for (turn, long) in [(-0.95f32, 0.72), (-0.1, 0.95), (0.8, 0.80), (2.3, 0.55), (-2.4, 0.60)] {
            let to = vec3(turn.sin(), 0.0, turn.cos());
            let high = l.sole + Vec3::Y * 0.27 + to * 0.06;
            let low = l.sole + Vec3::Y * 0.09 + to * long * 0.55;
            out.push(Stick { a: high, b: low, ra: ankle * 0.85, rb: 0.085, flat: (Vec3::X, 0.0), bone: bone + 2, paint: Paint::Foot });
            out.push(Stick { a: low, b: l.sole + Vec3::Y * 0.02 + to * long, ra: 0.085, rb: 0.05, flat: (Vec3::X, 0.0), bone: bone + 2, paint: Paint::Foot });
        }
        bone += 3;
    }
    for &(joint, offset, r) in &plan.plates {
        let at = plan.back[joint].0 + offset;
        out.push(Stick { a: at, b: at + Vec3::Z * 0.01, ra: r, rb: r, flat: (Vec3::Y, 0.13), bone: joint.min(plan.back.len() - 2), paint: Paint::Hide });
    }
    out
}

/// How far neighbouring bones melt together, metres.
const MELT: f32 = 0.13;
const CRISP: f32 = 0.045;

/// Distance to sticks that run into each other over `soft` metres, from the distance to each.
fn melt(all: impl Iterator<Item = f32>, soft: f32) -> f32 {
    let (mut sum, mut least) = (0.0, f32::MAX);
    for d in all {
        least = least.min(d);
        sum += (-d / soft).exp();
    }
    // Far off the sum runs dry.
    if least > 9.0 * soft { least } else { -soft * sum.ln() }
}

struct Field(Vec<Stick>);

impl Field {
    fn at(&self, p: Vec3) -> f32 {
        melt(self.0.iter().filter(|s| s.paint != Paint::Face).map(|s| s.distance(p)), MELT)
    }

    /// The same for the bare part of its head.
    fn shell(&self, p: Vec3) -> f32 {
        melt(self.0.iter().filter(|s| s.paint == Paint::Face).map(|s| s.distance(p)), CRISP)
    }

    fn slope(&self, p: Vec3, face: bool) -> Vec3 {
        let e = 0.02;
        let at = |p: Vec3| if face { self.shell(p) } else { self.at(p) };
        let d = |v: Vec3| at(p + v * e) - at(p - v * e);
        vec3(d(Vec3::X), d(Vec3::Y), d(Vec3::Z)).normalize_or(Vec3::Y)
    }

    /// The bones a point hangs on with their shares, and how much of it is foot.
    fn hold(&self, p: Vec3) -> ([(usize, f32); 3], f32) {
        let all: Vec<(usize, f32, Paint)> = self.0.iter().filter(|s| s.paint != Paint::Face).map(|s| (s.bone, s.distance(p), s.paint)).collect();
        let least = all.iter().map(|s| s.1).fold(f32::MAX, f32::min);
        let mut bones: Vec<(usize, f32)> = Vec::new();
        let (mut foot, mut total) = (0.0, 0.0);
        for (bone, d, paint) in all {
            let w = (-(d - least) / 0.16).exp();
            total += w;
            foot += w * (paint == Paint::Foot) as u32 as f32;
            match bones.iter_mut().find(|b| b.0 == bone) {
                Some(b) => b.1 = b.1.max(w),
                None => bones.push((bone, w)),
            }
        }
        bones.sort_by(|a, b| b.1.total_cmp(&a.1));
        bones.resize(3, (0, 0.0));
        let sum: f32 = bones.iter().map(|b| b.1).sum();
        ([0, 1, 2].map(|i| (bones[i].0, bones[i].1 / sum)), foot / total)
    }
}

/// A corner of the skin at rest.
#[derive(Clone, Copy, Debug)]
struct Point {
    vertex: Vertex,
    hold: [(usize, f32); 3],
    /// Metres below where its strand of moss is rooted, 0 for skin.
    hang: f32,
    /// Which joint of the back or neck its strand trails after.
    trail: usize,
    /// How far from the face its light lies, in metres along the body.
    along: f32,
}

/// How brightly it shines: a little all the time, and in slow waves from its face down its sides when something moves it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Shine {
    pub calm: f32,
    pub stir: f32,
    /// Seconds.
    pub clock: f32,
}

impl Shine {
    fn at(&self, along: f32) -> f32 {
        let wave = (0.5 + 0.5 * (along * 0.75 - self.clock * 2.1).cos()).powi(3);
        self.calm + self.stir * (0.25 + 1.5 * wave)
    }
}

/// An animal's body, ready to be bent.
pub struct Skin {
    pub plan: Plan,
    rest: Vec<Bone>,
    points: Vec<Point>,
    pub indices: Vec<u32>,
}

impl Skin {
    /// `fine` is the size of a patch of skin in metres.
    pub fn new(plan: Plan, fine: f32, seed: u32) -> Self {
        let field = Field(sticks(&plan));
        let rest = plan.rest();
        // The face is small and looked at most: finer, and a skin of its own.
        let (mut places, mut indices) = wrap(&field, &|s| s.paint != Paint::Face, MELT, fine);
        let (face, more) = wrap(&field, &|s| s.paint == Paint::Face, CRISP, fine * 0.30);
        let first = places.len() as u32;
        places.extend(face);
        indices.extend(more.iter().map(|i| i + first));
        let mut points: Vec<Point> = places.par_iter().enumerate().map(|(i, &p)| paint(&field, &plan, p, i >= first as usize, seed)).collect();
        moss(&field, &plan, fine, seed, &mut points, &mut indices);
        lights(&field, &plan, seed, &mut points, &mut indices);
        eyes(&field, &plan, fine, &mut points, &mut indices);
        Self { plan, rest, points, indices }
    }

    pub fn triangles(&self) -> usize {
        self.indices.len() / 3
    }

    pub fn len(&self) -> usize {
        self.points.len()
    }

    pub fn is_empty(&self) -> bool {
        self.points.is_empty()
    }

    /// Every vertex with the skeleton as `pose` has it. `drag` says for each joint of back, neck and tail how far
    /// what hangs there lags behind, metres.
    pub fn bend(&self, pose: &[Bone], drag: &[Vec3], shine: &Shine, out: &mut Vec<Vertex>) {
        let moves: Vec<Affine3A> = self.rest.iter().zip(pose).map(|(r, p)| r.carry(p)).collect();
        self.points.par_iter().with_min_len(2000).map(|p| {
            let (mut pos, mut normal) = (Vec3::ZERO, Vec3::ZERO);
            for (bone, share) in p.hold.iter().filter(|h| h.1 > 0.0) {
                pos += moves[*bone].transform_point3(p.vertex.pos) * *share;
                normal += moves[*bone].transform_vector3(p.vertex.normal) * *share;
            }
            if p.hang > 0.0 {
                // Down is down however the body turns, and long strands swing further.
                pos += drag.get(p.trail).copied().unwrap_or_default() * (p.hang * p.hang).min(3.0) * 0.32 - Vec3::Y * p.hang;
            }
            let glow = if p.vertex.glow > 0.0 { p.vertex.glow * shine.at(p.along) } else { 0.0 };
            Vertex { pos, normal: normal.normalize_or(Vec3::Y), glow, ..p.vertex }
        }).collect_into_vec(out);
    }
}

/// Colours of one spot of skin.
fn paint(field: &Field, plan: &Plan, p: Vec3, face: bool, seed: u32) -> Point {
    let mut n = field.slope(p, face);
    let (mut hold, foot) = field.hold(p);
    if face {
        hold = [(plan.head(), 1.0), (0, 0.0), (0, 0.0)];
    }
    let face = face as u32 as f32;
    // Folds that run round the limbs, like bark.
    let folds = fbm3(p * vec3(2.2, 5.5, 2.2), 3, seed + 3);
    let bump = |v: Vec3| fbm3((p + v) * vec3(5.0, 9.0, 5.0), 3, seed + 5);
    let e = 0.05;
    let tilt = vec3(bump(Vec3::X * e), bump(Vec3::Y * e), bump(Vec3::Z * e)) - Vec3::splat(bump(Vec3::ZERO));
    n = (n - tilt * 1.4 * (1.0 - 0.85 * face)).normalize_or(Vec3::Y);
    let hide = vec3(0.060, 0.048, 0.036) * (1.0 + 1.3 * folds) + vec3(0.02, 0.018, 0.012);
    // Moss has settled wherever rain does.
    let green = smooth(0.15, 0.65, n.y + 0.9 * fbm3(p * 1.3, 3, seed + 7)) * (1.0 - face) * smooth(1.2, 2.4, p.y);
    let mut color = hide.lerp(vec3(0.080, 0.130, 0.022) * (1.0 + folds), green);
    color = color.lerp(vec3(0.030, 0.026, 0.022), foot * smooth(0.7, 0.2, p.y));
    let mut rough = 0.62 + 0.3 * green - 0.2 * foot;
    if face > 0.0 {
        let top = plan.neck.last().unwrap().0;
        let q = (p - top) / plan.face;
        // Pale and worn, darker in the hollows round the eyes and down towards the lip, with moss creeping in from behind.
        let eye = [1.0, -1.0].iter().map(|s| q.distance(vec3(s * 0.27, 0.10, 0.60))).fold(f32::MAX, f32::min);
        let worn = 1.0 + 0.9 * fbm3(p * vec3(9.0, 3.0, 5.0), 4, seed + 9);
        let cracks = smooth(0.05, 0.0, fbm3(p * vec3(6.0, 2.2, 3.5), 3, seed + 11).abs());
        let mut pale = vec3(0.36, 0.31, 0.22) * worn * (1.0 - 0.35 * cracks);
        pale = pale.lerp(vec3(0.085, 0.062, 0.042), 0.75 * smooth(-0.35, -0.95, q.y));
        pale = pale.lerp(vec3(0.030, 0.021, 0.015), 0.85 * smooth(0.25, 0.10, eye));
        // It ends unevenly at the back of the head.
        let bare = smooth(0.10, 0.24, q.z - 0.25 * q.y.min(0.0) + 0.45 * fbm3(p * 3.5, 3, seed + 13));
        let hood = hide.lerp(vec3(0.080, 0.130, 0.022) * (1.0 + folds), smooth(0.1, 0.6, n.y + 0.5 * folds));
        color = hood.lerp(pale, bare);
        rough = 0.85 - 0.30 * bare;
    }
    // The face has a faint light of its own, like the pale things that grow in the deepest shade.
    let glow = 0.06 * face * smooth(0.05, 0.25, color.x);
    Point { vertex: Vertex { pos: p, normal: n, color: color.max(Vec3::splat(0.004)).into(), rough, metal: 0.0, glow }, hold, hang: 0.0, trail: 0, along: 0.0 }
}

/// Strands that hang from its back, neck and tail, longest under the middle.
fn moss(field: &Field, plan: &Plan, fine: f32, seed: u32, points: &mut Vec<Point>, indices: &mut Vec<u32>) {
    let mut rng = Rng::new(seed, 71);
    let chains = [(&plan.back, 0, 1.0), (&plan.neck, plan.back.len(), 0.26), (&plan.tail, plan.back.len() + plan.neck.len(), 0.85)];
    for (joints, first, share) in chains {
        for (i, w) in joints.windows(2).enumerate() {
            let long = w[0].0.distance(w[1].0);
            let many = if share > 0.5 && first > 0 { 110.0 } else { 60.0 };
            for _ in 0..(long * many * (0.09 / fine).min(1.0)) as usize {
                let t = if many > 60.0 { rng.f().sqrt() } else { rng.f() };
                let axis = w[0].0.lerp(w[1].0, t);
                let along = (w[1].0 - w[0].0).normalize();
                // Mostly from the flanks, some from below.
                let turn = rng.range(-2.4, 2.4);
                let out = Quat::from_axis_angle(along, turn) * (Vec3::NEG_Y - along * -along.y).normalize_or(Vec3::X);
                let mut at = axis;
                for _ in 0..24 {
                    let d = field.at(at);
                    if d > -0.03 {
                        break;
                    }
                    at -= out * d * 0.8;
                }
                let far = (i as f32 + t) / (joints.len() - 1) as f32;
                let middle = match first {
                    0 => 1.0 - (far * 2.0 - 1.0).powi(2) * 0.75,
                    // The tail runs out in its longest strands.
                    _ if share > 0.5 => 0.35 + 0.65 * far,
                    _ => 1.0 - 0.6 * far,
                };
                let drop = plan.moss * share * middle * rng.range(0.25, 1.0) * (1.0 - 0.45 * out.y.max(0.0));
                let wide = rng.range(0.025, 0.07) * (fine / 0.09).max(1.0);
                let across = (vec3(rng.signed(), 0.0, rng.signed())).normalize_or(Vec3::X);
                let face = across.cross(Vec3::Y);
                let shade = rng.range(0.55, 1.25);
                let (hold, _) = field.hold(at);
                let steps = 4;
                let base = points.len() as u32;
                for k in 0..=steps {
                    let s = k as f32 / steps as f32;
                    let half = across * wide * (1.0 - 0.75 * s * s) * 0.5;
                    let color = vec3(0.065, 0.105, 0.022).lerp(vec3(0.17, 0.19, 0.055), s) * shade;
                    for side in [1.0, -1.0] {
                        let vertex = Vertex { pos: at + half * side, normal: (face + out * 0.8 + Vec3::Y * 0.3).normalize(), color: color.into(), rough: 0.9, metal: 0.0, glow: 0.0 };
                        points.push(Point { vertex, hold, hang: (drop * s).max(1e-4), trail: first + i + (t > 0.5) as usize, along: 0.0 });
                    }
                    if k < steps {
                        let a = base + 2 * k;
                        indices.extend([a, a + 1, a + 2, a + 2, a + 1, a + 3]);
                    }
                }
            }
        }
    }
}

/// Small pale lights scattered down its neck and sides, like the fungi it walks among: a few large, most tiny.
fn lights(field: &Field, plan: &Plan, seed: u32, points: &mut Vec<Point>, indices: &mut Vec<u32>) {
    let mut rng = Rng::new(seed, 72);
    let path: Vec<Vec3> = plan.neck.iter().rev().skip(1).chain(plan.back.iter().rev().skip(1)).map(|j| j.0).collect();
    let long: f32 = path.windows(2).map(|w| w[0].distance(w[1])).sum();
    for side in [1.0f32, -1.0] {
        let mut gone = rng.range(0.2, 0.7);
        while gone < long * 0.8 {
            let mut left = gone;
            let mut spot = (path[0], Vec3::Z);
            for w in path.windows(2) {
                let l = w[0].distance(w[1]);
                spot = (w[0].lerp(w[1], (left / l).min(1.0)), (w[1] - w[0]) / l);
                if left <= l {
                    break;
                }
                left -= l;
            }
            let big = rng.f().powi(4);
            let out = (Vec3::X * side + spot.1.cross(Vec3::X) * 0.75 * rng.signed()).normalize();
            let mut at = spot.0;
            for _ in 0..24 {
                at -= out * field.at(at) * 0.8;
            }
            let n = field.slope(at, false);
            let (u, v) = n.any_orthonormal_pair();
            let r = 0.014 + 0.050 * big;
            let bright = rng.range(0.25, 1.0) * (0.6 + 0.8 * big);
            let (hold, _) = field.hold(at);
            let base = points.len() as u32;
            let mut put = |pos: Vec3, normal: Vec3, glow: f32| {
                points.push(Point { vertex: Vertex { pos, normal, color: [0.25, 0.85, 0.72], rough: 0.4, metal: 0.0, glow }, hold, hang: 0.0, trail: 0, along: gone })
            };
            put(at + n * (0.008 + 0.35 * r), n, 2.0 * bright);
            for i in 0..7 {
                let a = i as f32 / 7.0 * std::f32::consts::TAU;
                let d = u * a.cos() + v * a.sin() * 1.4;
                put(at + d * r - n * 0.004, (n + d).normalize(), 0.8 * bright);
                indices.extend([base, base + 1 + i, base + 1 + (i + 1) % 7]);
            }
            // Clusters with bare stretches between them.
            gone += if rng.chance(0.62) { rng.range(0.06, 0.22) } else { rng.range(0.4, 1.3) };
        }
    }
}

/// Two dark wet balls under the brows. They sit at the sides, as in most calm animals, so it has to turn its head to you.
/// Heavy lids close them by a third. The iris is brown round a lying pupil, and kindles a little when something stirs it.
fn eyes(field: &Field, plan: &Plan, fine: f32, points: &mut Vec<Point>, indices: &mut Vec<u32>) {
    let (top, f) = (plan.neck.last().unwrap().0, plan.face);
    let hold = [(plan.head(), 1.0), (0, 0.0), (0, 0.0)];
    let (rings, spokes) = if fine < 0.15 { (20u32, 34u32) } else { (6, 12) };
    for side in [1.0f32, -1.0] {
        let look = vec3(side * 0.72, -0.05, 0.70).normalize();
        let r = 0.118 * f;
        // Bedded in the face where it curves away.
        let mut at = top + vec3(0.0, 0.10, 0.36) * f + look * 1.2;
        for _ in 0..40 {
            at -= look * field.shell(at) * 0.7;
        }
        let middle = at - look * r * 0.42;
        let (u, v) = (Vec3::Y.cross(look).normalize(), look.cross(Vec3::Y.cross(look)).normalize());
        let base = points.len() as u32;
        for i in 0..=rings {
            // Only the front of the ball shows.
            let a = i as f32 / rings as f32 * 1.75;
            for k in 0..spokes {
                let b = k as f32 / spokes as f32 * std::f32::consts::TAU;
                let (x, y) = (b.cos() * a.sin(), b.sin() * a.sin());
                let n = look * a.cos() + u * x + v * y;
                // The upper lid hangs lower at the outer corner.
                let lid = smooth(0.0, 0.10, y - 0.30 + 0.35 * x * x).max(smooth(0.0, 0.10, -y - 0.52 + 0.45 * x * x));
                let iris = smooth(0.66, 0.52, a) * smooth(0.8, 1.25, (x / 0.36).hypot(y / 0.17));
                let color = vec3(0.007, 0.005, 0.004).lerp(vec3(0.115, 0.058, 0.018), iris).lerp(vec3(0.105, 0.082, 0.055), lid);
                let vertex = Vertex { pos: middle + n * r * (1.0 + 0.13 * lid), normal: n, color: color.into(), rough: 0.07 + 0.7 * lid, metal: 0.0, glow: 0.5 * iris * (1.0 - lid) };
                points.push(Point { vertex, hold, hang: 0.0, trail: 0, along: 0.0 });
                if i < rings {
                    let (p, q) = (base + i * spokes + k, base + i * spokes + (k + 1) % spokes);
                    indices.extend([p, q, p + spokes, p + spokes, q, q + spokes]);
                }
            }
        }
    }
}

fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Wrap the zero surface of a field in triangles, about `h` metres each: one point per cube the surface passes
/// through, in the middle of where it crosses the cube's edges, then a patch across every edge that it cuts.
fn wrap(field: &Field, which: &(dyn Fn(&Stick) -> bool + Sync), soft: f32, h: f32) -> (Vec<Vec3>, Vec<u32>) {
    let some: Vec<&Stick> = field.0.iter().filter(|s| which(s)).collect();
    let (mut lo, mut hi) = (Vec3::MAX, Vec3::MIN);
    for s in &some {
        let r = Vec3::splat(s.ra.max(s.rb) + 0.3);
        lo = lo.min(s.a.min(s.b) - r);
        hi = hi.max(s.a.max(s.b) + r);
    }
    let n = ((hi - lo) / h).ceil().as_uvec3() + 1;
    let (nx, ny, nz) = (n.x as usize, n.y as usize, n.z as usize);
    let at = |x: usize, y: usize, z: usize| lo + vec3(x as f32, y as f32, z as f32) * h;
    let mut values = vec![0.0f32; nx * ny * nz];
    values.par_chunks_mut(nx * ny).enumerate().for_each(|(z, sheet)| {
        for y in 0..ny {
            let mut x = 0;
            while x < nx {
                let d = melt(some.iter().map(|s| s.distance(at(x, y, z))), soft);
                sheet[y * nx + x] = d;
                // Far from the skin the next few must be outside, or inside, as well.
                let skip = ((d.abs() / h) as usize).saturating_sub(2).min(nx - 1 - x);
                (1..=skip).for_each(|k| sheet[y * nx + x + k] = d);
                x += skip + 1;
            }
        }
    });
    let id = |x: usize, y: usize, z: usize| z * nx * ny + y * nx + x;
    const NONE: u32 = u32::MAX;
    let mut cube = vec![NONE; values.len()];
    let mut points = Vec::new();
    let corner = |c: usize| (c & 1, c >> 1 & 1, c >> 2);
    for z in 0..nz - 1 {
        for y in 0..ny - 1 {
            for x in 0..nx - 1 {
                let v: [f32; 8] = std::array::from_fn(|c| {
                    let (i, j, k) = corner(c);
                    values[id(x + i, y + j, z + k)]
                });
                let inside = v.iter().filter(|d| **d < 0.0).count();
                if inside == 0 || inside == 8 {
                    continue;
                }
                let (mut sum, mut cuts) = (Vec3::ZERO, 0.0);
                for a in 0..8usize {
                    for axis in [1usize, 2, 4] {
                        let b = a | axis;
                        if a & axis == 0 && (v[a] < 0.0) != (v[b] < 0.0) {
                            let place = |c: usize| {
                                let (i, j, k) = corner(c);
                                vec3(i as f32, j as f32, k as f32)
                            };
                            sum += place(a).lerp(place(b), v[a] / (v[a] - v[b]));
                            cuts += 1.0;
                        }
                    }
                }
                cube[id(x, y, z)] = points.len() as u32;
                points.push(at(x, y, z) + sum / cuts * h);
            }
        }
    }
    let mut indices = Vec::new();
    for z in 1..nz - 1 {
        for y in 1..ny - 1 {
            for x in 1..nx - 1 {
                let here = values[id(x, y, z)] < 0.0;
                let mut patch = |there: bool, around: [usize; 4]| {
                    if here != there {
                        let c = around.map(|i| cube[i]);
                        if c.iter().all(|i| *i != NONE) {
                            let c = if here { c } else { [c[3], c[2], c[1], c[0]] };
                            indices.extend([c[0], c[1], c[2], c[0], c[2], c[3]]);
                        }
                    }
                };
                patch(values[id(x + 1, y, z)] < 0.0, [id(x, y - 1, z - 1), id(x, y, z - 1), id(x, y, z), id(x, y - 1, z)]);
                patch(values[id(x, y + 1, z)] < 0.0, [id(x - 1, y, z - 1), id(x - 1, y, z), id(x, y, z), id(x, y, z - 1)]);
                patch(values[id(x, y, z + 1)] < 0.0, [id(x - 1, y - 1, z), id(x, y - 1, z), id(x, y, z), id(x - 1, y, z)]);
            }
        }
    }
    (points, indices)
}
