//! Rivers cutting land. Water runs from every cell to its lowest neighbour, gathers, and lowers the ground it crosses.

use rayon::prelude::*;

/// Marks a missing neighbour at the edge of a square.
pub const NONE: u32 = u32::MAX;

/// Which cells touch which, and how far apart they are in metres.
pub trait Mesh: Sync {
    fn len(&self) -> usize;
    fn neighbours(&self, i: usize) -> [u32; 8];
    fn distance(&self, i: usize, k: usize) -> f32;
    fn area(&self, i: usize) -> f32;
}

pub struct SquareMesh {
    pub n: usize,
    pub cell: f64,
}

pub const AROUND: [(i32, i32); 8] = [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (-1, 1), (1, -1), (-1, -1)];

impl Mesh for SquareMesh {
    fn len(&self) -> usize {
        self.n * self.n
    }
    fn neighbours(&self, i: usize) -> [u32; 8] {
        let n = self.n as i32;
        let (x, y) = (i as i32 % n, i as i32 / n);
        AROUND.map(|(dx, dy)| {
            let (a, b) = (x + dx, y + dy);
            if a < 0 || b < 0 || a >= n || b >= n { NONE } else { (b * n + a) as u32 }
        })
    }
    fn distance(&self, _: usize, k: usize) -> f32 {
        self.cell as f32 * if k < 4 { 1.0 } else { std::f32::consts::SQRT_2 }
    }
    fn area(&self, _: usize) -> f32 {
        (self.cell * self.cell) as f32
    }
}

/// A queue that hands out the smallest key first, for keys never smaller than the last one taken.
/// Water only ever climbs while filling, so this holds, and it is several times faster than a heap.
struct Rising {
    buckets: Vec<Vec<u64>>,
    last: u64,
}

impl Rising {
    fn new() -> Self {
        Self { buckets: vec![Vec::new(); 65], last: 0 }
    }

    fn push(&mut self, key: u64) {
        debug_assert!(key >= self.last);
        self.buckets[64 - (key ^ self.last).leading_zeros() as usize].push(key);
    }

    fn pop(&mut self) -> Option<u64> {
        if self.buckets[0].is_empty() {
            let i = self.buckets.iter().position(|b| !b.is_empty())?;
            let mut moved = std::mem::take(&mut self.buckets[i]);
            self.last = *moved.iter().min().unwrap();
            for key in moved.drain(..) {
                self.push(key);
            }
            // Keep the memory for the next round.
            self.buckets[i] = moved;
        }
        self.buckets[0].pop()
    }
}

/// Where water goes: cells ordered from outlets upstream, each with the neighbour it drains to.
pub struct Flow {
    pub order: Vec<u32>,
    pub to: Vec<u32>,
    pub run: Vec<f32>,
    /// Square metres draining through each cell.
    pub area: Vec<f32>,
}

/// Fills hollows so every cell drains to a `fixed` cell, then follows the steepest way down.
pub fn flow(mesh: &impl Mesh, height: &[f32], fixed: &[bool]) -> Flow {
    let len = mesh.len();
    let mut filled = vec![f32::INFINITY; len];
    let mut order = Vec::with_capacity(len);
    // Heights are never NaN, so their bits sort once negative numbers are flipped.
    let key = |h: f32, i: u32| {
        let b = h.to_bits();
        let b = if b >> 31 == 1 { !b } else { b | 0x8000_0000 };
        ((b as u64) << 32) | i as u64
    };
    let mut queue = Rising::new();
    // Only shores matter. The open sea and the insides of lakes drain nothing.
    let shores: Vec<u32> = (0..len)
        .into_par_iter()
        .filter(|&i| fixed[i] && mesh.neighbours(i).iter().any(|&j| j != NONE && !fixed[j as usize]))
        .map(|i| i as u32)
        .collect();
    for i in shores {
        filled[i as usize] = height[i as usize];
        queue.push(key(height[i as usize], i));
    }
    while let Some(k) = queue.pop() {
        let i = (k & 0xffff_ffff) as usize;
        order.push(i as u32);
        for j in mesh.neighbours(i) {
            if j != NONE && !fixed[j as usize] && filled[j as usize] == f32::INFINITY {
                let lift = filled[i] + (filled[i].abs() * 3e-7).max(1e-4);
                filled[j as usize] = height[j as usize].max(lift);
                queue.push(key(filled[j as usize], j));
            }
        }
    }
    let picked: Vec<(u32, f32)> = (0..len)
        .into_par_iter()
        .map(|i| {
            let mut best = (i as u32, 1.0, 0.0f32);
            if !fixed[i] {
                for (k, j) in mesh.neighbours(i).into_iter().enumerate() {
                    if j != NONE {
                        let d = mesh.distance(i, k);
                        let s = (filled[i] - filled[j as usize]) / d;
                        if s > best.2 {
                            best = (j, d, s);
                        }
                    }
                }
            }
            (best.0, best.1)
        })
        .collect();
    let (to, run): (Vec<u32>, Vec<f32>) = picked.into_iter().unzip();
    let mut area: Vec<f32> = (0..len).into_par_iter().map(|i| mesh.area(i)).collect();
    for &i in order.iter().rev() {
        let t = to[i as usize];
        if t != i {
            area[t as usize] += area[i as usize];
        }
    }
    Flow { order, to, run, area }
}

pub struct Rock<'a> {
    /// How easily each cell wears away. Around 1 for soil.
    pub softness: &'a [f32],
    /// Steepest slope each cell can hold (rise over run).
    pub steepest: &'a [f32],
    /// Metres of lift per step.
    pub uplift: &'a [f32],
}

/// How long and how hard rivers work on a grid.
pub struct Work {
    pub steps: usize,
    /// Lowering per step where one square kilometre drains down a slope of 1, in metres.
    pub strength: f32,
    /// Each step stands for this many. Coarse grids take small steps, fine ones only finish the job.
    pub pace: f32,
}

/// Water changes its course slowly, so it is traced again only every few steps.
const RETRACE: usize = 5;

/// Rivers cut, and `creep` (per cell, below 0.2) lets loose ground slump.
pub fn run(mesh: &impl Mesh, height: &mut Vec<f32>, fixed: &[bool], rock: &Rock, work: &Work, creep_by: Option<&(dyn Fn(usize) -> f32 + Sync)>) {
    let mut water = None;
    for step in 0..work.steps {
        if step % RETRACE == 0 {
            let f = flow(mesh, height, fixed);
            let bite: Vec<f32> = (0..mesh.len())
                .into_par_iter()
                .map(|i| if fixed[i] { 0.0 } else { work.pace * work.strength * rock.softness[i] * (f.area[i] * 1e-6).powf(0.45) / f.run[i] })
                .collect();
            water = Some((f, bite));
        }
        let (f, bite) = water.as_ref().unwrap();
        for &i in &f.order {
            let i = i as usize;
            let r = f.to[i] as usize;
            if fixed[i] || r == i {
                continue;
            }
            let base = height[r];
            let h = height[i] + rock.uplift[i] * work.pace;
            height[i] = if h <= base {
                // A hollow slowly fills with what the water carries.
                h + (base - h) * 0.5
            } else {
                let cut = (h + bite[i] * base) / (1.0 + bite[i]);
                cut.min(base + rock.steepest[i] * f.run[i])
            };
        }
        if let Some(by) = creep_by {
            creep(mesh, height, fixed, by);
        }
    }
}

/// Lets loose ground creep downhill, rounding crests and filling notches. `amount` below 0.2.
pub fn creep(mesh: &impl Mesh, height: &mut Vec<f32>, fixed: &[bool], amount: impl Fn(usize) -> f32 + Sync) {
    let old = &*height;
    let next = (0..old.len())
        .into_par_iter()
        .map(|i| {
            if fixed[i] {
                return old[i];
            }
            let mut pull = 0.0;
            for j in &mesh.neighbours(i)[..4] {
                if *j != NONE {
                    pull += old[*j as usize] - old[i];
                }
            }
            old[i] + pull * amount(i)
        })
        .collect();
    *height = next;
}
