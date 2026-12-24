//! Small tools to shape sound with. Nothing here allocates once it is made.

use std::f32::consts::{PI, TAU};

/// Sounds are worked out this many samples at a time. Levels glide from one block to the next.
pub const BLOCK: usize = 32;
pub type Block = [f32; BLOCK];

pub fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Decibels to a factor.
pub fn db(x: f32) -> f32 {
    10f32.powf(x / 20.0)
}

pub struct Rng(u32);

impl Rng {
    pub fn new(seed: u32) -> Self {
        Self(seed.wrapping_mul(0x9e37_79b9) | 1)
    }

    fn next(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0
    }

    /// White noise, -1 to 1.
    pub fn white(&mut self) -> f32 {
        self.next() as i32 as f32 * (1.0 / 2_147_483_648.0)
    }

    /// 0 to 1.
    pub fn unit(&mut self) -> f32 {
        (self.next() >> 8) as f32 * (1.0 / 16_777_216.0)
    }

    pub fn between(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.unit()
    }

    /// Seconds to the next of things that happen by chance, so many a second on average.
    pub fn wait(&mut self, rate: f32) -> f32 {
        -(self.unit() + 1e-7).ln() / rate.max(1e-6)
    }
}

/// A level that moves in a straight line through each block.
#[derive(Clone, Copy, Default)]
pub struct Level(f32);

impl Level {
    pub fn now(&self) -> f32 {
        self.0
    }

    /// Calls `each` with the place in the block and the level there.
    pub fn over(&mut self, to: f32, mut each: impl FnMut(usize, f32)) {
        let from = self.0;
        self.0 = to;
        // Nothing to hear.
        if from.abs() < 1e-7 && to.abs() < 1e-7 {
            return;
        }
        let step = (to - from) / BLOCK as f32;
        for i in 0..BLOCK {
            each(i, from + step * (i + 1) as f32);
        }
    }
}

/// One pole: a gentle slope.
#[derive(Clone, Copy, Default)]
pub struct Soft(f32);

impl Soft {
    pub fn factor(hz: f32, rate: f32) -> f32 {
        1.0 - (-TAU * hz.min(rate * 0.45) / rate).exp()
    }

    pub fn low(&mut self, x: f32, factor: f32) -> f32 {
        // The tiny number keeps the filter from ever crawling along the smallest floats, which is slow on some processors.
        self.0 += (x - self.0) * factor + 1e-18;
        self.0
    }

    pub fn high(&mut self, x: f32, factor: f32) -> f32 {
        x - self.low(x, factor)
    }
}

/// Where a two-pole filter sits, and how sharply.
#[derive(Clone, Copy)]
pub struct Tuning {
    k: f32,
    a1: f32,
    a2: f32,
    a3: f32,
}

impl Tuning {
    /// `q` 0.5 is broad, 10 rings.
    pub fn new(hz: f32, q: f32, rate: f32) -> Self {
        let g = (PI * (hz / rate).clamp(1e-5, 0.45)).tan();
        let k = 1.0 / q;
        let a1 = 1.0 / (1.0 + g * (g + k));
        Self { k, a1, a2: g * a1, a3: g * g * a1 }
    }
}

/// A two-pole filter that can be retuned while it runs (after Zavalishin and Simper).
#[derive(Clone, Copy, Default)]
pub struct Filter {
    a: f32,
    b: f32,
}

impl Filter {
    /// Low, band and high part of a sample. The band part is as loud as its input at the middle.
    pub fn split(&mut self, x: f32, t: &Tuning) -> [f32; 3] {
        let v3 = x - self.b + 1e-18;
        let v1 = t.a1 * self.a + t.a2 * v3;
        let v2 = self.b + t.a2 * self.a + t.a3 * v3;
        self.a = 2.0 * v1 - self.a;
        self.b = 2.0 * v2 - self.b;
        [v2, t.k * v1, x - t.k * v1 - v2]
    }

    pub fn low(&mut self, x: f32, t: &Tuning) -> f32 {
        self.split(x, t)[0]
    }

    pub fn band(&mut self, x: f32, t: &Tuning) -> f32 {
        self.split(x, t)[1]
    }

    pub fn high(&mut self, x: f32, t: &Tuning) -> f32 {
        self.split(x, t)[2]
    }
}

/// Wanders between -1 and 1 for ever without coming round again.
pub struct Wander {
    points: [f32; 4],
    at: f32,
}

impl Wander {
    pub fn new(rng: &mut Rng) -> Self {
        Self { points: std::array::from_fn(|_| rng.white()), at: rng.unit() }
    }

    /// Move on by so many turns: seconds times how many a second.
    pub fn on(&mut self, turns: f32, rng: &mut Rng) -> f32 {
        self.at += turns;
        while self.at >= 1.0 {
            self.at -= 1.0;
            self.points.rotate_left(1);
            self.points[3] = rng.white();
        }
        let [p, a, b, q] = self.points;
        let t = self.at;
        a + 0.5 * t * (b - p + t * (2.0 * p - 5.0 * a + 4.0 * b - q + t * (3.0 * (a - b) + q - p)))
    }
}

/// Something struck that rings and dies away.
#[derive(Clone, Copy, Default)]
pub struct Ring {
    re: f32,
    im: f32,
    turn: [f32; 2],
}

impl Ring {
    /// Strike it. `seconds` until it has lost 60 decibels.
    pub fn strike(&mut self, hz: f32, seconds: f32, loud: f32, rate: f32) {
        let keep = (-6.9 / (seconds * rate)).exp();
        let (s, c) = (TAU * hz / rate).sin_cos();
        self.turn = [c * keep, s * keep];
        self.re += loud;
    }

    pub fn next(&mut self) -> f32 {
        let (re, im) = (self.re, self.im);
        self.re = re * self.turn[0] - im * self.turn[1] + 1e-18;
        self.im = re * self.turn[1] + im * self.turn[0];
        self.im
    }
}

/// Two ears.
#[derive(Clone, Copy)]
pub struct Ears {
    pub left: Block,
    pub right: Block,
}

impl Default for Ears {
    fn default() -> Self {
        Self { left: [0.0; BLOCK], right: [0.0; BLOCK] }
    }
}

const NECK: usize = 128;

/// Puts one sound at a place round the head: it comes to the far ear later, quieter and duller.
#[derive(Clone)]
pub struct Head {
    past: [f32; NECK],
    at: usize,
    lag: [f32; 2],
    dull: [Soft; 2],
    gain: [Level; 2],
}

impl Default for Head {
    fn default() -> Self {
        Self { past: [0.0; NECK], at: 0, lag: [0.0; 2], dull: Default::default(), gain: Default::default() }
    }
}

impl Head {
    /// `side` is -1 at the left ear to 1 at the right. `front` is 1 ahead to -1 behind.
    pub fn place(&mut self, sound: &Block, side: f32, front: f32, loud: f32, out: &mut Ears, rate: f32) {
        let mut dry = [[0.0; BLOCK]; 2];
        for ear in 0..2 {
            // Turned away from the sound, -1, or towards it, 1.
            let to = if ear == 0 { -side } else { side };
            let lag = (0.000_33 * (1.0 - to) * rate).min((NECK - BLOCK) as f32 - 3.0);
            let from = self.lag[ear];
            self.lag[ear] = lag;
            let step = (lag - from) / BLOCK as f32;
            let behind = 1.0 - 0.35 * smooth(0.0, -1.0, front);
            let dull = Soft::factor(mix(2_600.0, 17_000.0, smooth(-1.0, 0.4, to)) * behind, rate);
            for i in 0..BLOCK {
                if ear == 0 {
                    self.past[(self.at + i) % NECK] = sound[i];
                }
                let lag = from + step * (i + 1) as f32;
                let whole = lag as usize;
                let part = lag - whole as f32;
                let old = |k: usize| self.past[(self.at + i + NECK * 2 - whole - k) % NECK];
                let x = old(0) + (old(1) - old(0)) * part;
                dry[ear][i] = self.dull[ear].low(x, dull);
            }
        }
        self.at = (self.at + BLOCK) % NECK;
        for (ear, dry) in dry.iter().enumerate() {
            let to = if ear == 0 { -side } else { side };
            let out = if ear == 0 { &mut out.left } else { &mut out.right };
            self.gain[ear].over(loud * (0.74 + 0.26 * to), |i, g| out[i] += dry[i] * g);
        }
    }
}

const LINES: usize = 8;
const LONGEST: usize = 16_384;

/// Sound thrown back by whatever stands around: eight delays that feed each other.
pub struct Echo {
    lines: Vec<f32>,
    at: usize,
    lengths: [usize; LINES],
    dull: [Soft; LINES],
    keep: [f32; LINES],
    factor: f32,
}

impl Echo {
    /// Milliseconds of the shortest and longest way, seconds to die away, and the pitch above which it dies sooner.
    pub fn new([short, long]: [f32; 2], seconds: f32, bright: f32, rate: f32) -> Self {
        let lengths: [usize; LINES] = std::array::from_fn(|i| {
            let ms = short * (long / short).powf((i as f32 + 0.37 * ((i * 5) % 3) as f32) / LINES as f32);
            ((ms * 0.001 * rate) as usize | 1).min(LONGEST - BLOCK)
        });
        let keep = lengths.map(|n| 10f32.powf(-3.0 * n as f32 / rate / seconds));
        Self { lines: vec![0.0; LINES * LONGEST], at: 0, lengths, dull: Default::default(), keep, factor: Soft::factor(bright, rate) }
    }

    pub fn add(&mut self, sent: &Ears, loud: f32, out: &mut Ears) {
        for i in 0..BLOCK {
            let mut v: [f32; LINES] = std::array::from_fn(|k| {
                let old = self.lines[k * LONGEST + (self.at + LONGEST - self.lengths[k]) % LONGEST];
                self.dull[k].low(old * self.keep[k], self.factor)
            });
            out.left[i] += (v[0] - v[2] + v[4] - v[6]) * 0.5 * loud;
            out.right[i] += (v[1] - v[3] + v[5] - v[7]) * 0.5 * loud;
            // Everything mixes with everything, and nothing is lost doing so.
            let sum = v.iter().sum::<f32>() * (2.0 / LINES as f32);
            for (k, v) in v.iter_mut().enumerate() {
                let new = if k % 2 == 0 { sent.left[i] } else { sent.right[i] };
                self.lines[k * LONGEST + self.at] = new + *v - sum;
            }
            self.at = (self.at + 1) % LONGEST;
        }
    }
}

/// Keeps the loudest moments under a ceiling. Each block waits until the next one is known, so nothing is ever cut off.
pub struct Ceiling {
    waiting: Ears,
    gain: f32,
    next: f32,
}

const CEILING: f32 = 0.6;

impl Default for Ceiling {
    fn default() -> Self {
        Self { waiting: Ears::default(), gain: 1.0, next: 1.0 }
    }
}

impl Ceiling {
    pub fn pass(&mut self, new: &Ears) -> Ears {
        let loudest = new.left.iter().chain(&new.right).fold(0.0f32, |a, b| a.max(b.abs()));
        let room = CEILING / loudest.max(CEILING);
        // Down at once, back up over a third of a second or so.
        let to = self.next.min(room);
        let mut out = std::mem::replace(&mut self.waiting, *new);
        for i in 0..BLOCK {
            let g = self.gain + (to - self.gain) * (i + 1) as f32 / BLOCK as f32;
            out.left[i] *= g;
            out.right[i] *= g;
        }
        self.gain = to;
        self.next = room.min(to + (1.0 - to) * 0.003);
        out
    }
}
