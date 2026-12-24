//! Things that happen once: a step, a landing, the door, thunder, metal ticking as it cools. And drops and bubbles, which are
//! many of those.

use std::f32::consts::{PI, TAU};

use super::State;
use super::dsp::{BLOCK, Ears, Filter, Ring, Rng, Soft, Tuning, db, mix, smooth};

/// Bubbles closing under water, each a short note that rises a little (after van den Doel). Enough of them are a brook.
pub struct Bubbles {
    all: [Bubble; 28],
    wait: f32,
}

#[derive(Clone, Copy, Default)]
struct Bubble {
    phase: f32,
    step: f32,
    rise: f32,
    loud: f32,
    keep: f32,
    side: f32,
}

impl Bubbles {
    pub fn new() -> Self {
        Self { all: [Bubble::default(); 28], wait: 0.0 }
    }

    /// `rate` of them a second, around a pitch, spread this far to either side of `side`.
    pub fn next(&mut self, many: f32, pitch: f32, loud: f32, side: f32, spread: f32, rng: &mut Rng, rate: f32, out: &mut Ears) {
        self.wait -= BLOCK as f32 / rate;
        while self.wait < 0.0 && many > 0.05 {
            self.wait += rng.wait(many);
            let Some(b) = self.all.iter_mut().find(|b| b.loud < 1e-5) else { continue };
            // Big ones are rare, deep and loud.
            let hz = pitch * (rng.white() + rng.white()).mul_add(0.62, 0.0).exp();
            let fade = 0.043 * hz + 0.0014 * hz.powf(1.5);
            let size = (pitch / hz).powf(0.6);
            let loud = loud * size * rng.unit().powi(3);
            *b = Bubble { phase: 0.0, step: hz / rate, rise: 1.0 + 0.10 * fade * rng.unit() / rate, loud, keep: (-fade / rate).exp(), side: (side + spread * rng.white()).clamp(-1.0, 1.0) };
        }
        self.wait = self.wait.max(0.0);
        for b in self.all.iter_mut().filter(|b| b.loud >= 1e-5) {
            let (l, r) = ((0.5 - 0.45 * b.side).sqrt(), (0.5 + 0.45 * b.side).sqrt());
            for i in 0..BLOCK {
                b.phase += b.step;
                b.step *= b.rise;
                b.loud *= b.keep;
                let x = (b.phase * TAU).sin() * b.loud;
                out.left[i] += x * l;
                out.right[i] += x * r;
            }
            b.phase = b.phase.fract();
            if b.loud < 1e-5 {
                b.loud = 0.0;
            }
        }
    }
}

/// One foot coming down: the heel, then the ball of the foot, on whatever is there.
#[derive(Clone, Copy, Default)]
struct Step {
    time: f32,
    loud: f32,
    side: f32,
    /// Seconds from heel to toe.
    roll: f32,
    /// How each part differs from the last time.
    own: [f32; 3],
}

pub struct Feet {
    seen: Option<u32>,
    left: bool,
    steps: [Step; 3],
    thud: Ring,
    clank: [Ring; 3],
    grit: [Filter; 4],
    low: [Soft; 2],
    bubbles: Bubbles,
}

impl Feet {
    pub fn new() -> Self {
        Self { seen: None, left: false, steps: Default::default(), thud: Ring::default(), clank: Default::default(), grit: Default::default(), low: Default::default(), bubbles: Bubbles::new() }
    }

    pub fn miss(&mut self, s: &State) {
        self.seen = Some(s.steps);
    }

    /// `out` is what goes through the air, `bones` what comes up through the boots, which is all there is without air.
    pub fn next(&mut self, s: &State, rng: &mut Rng, rate: f32, out: &mut Ears, bones: &mut Ears) {
        let g = &s.ground;
        let dt = BLOCK as f32 / rate;
        if self.seen.is_some_and(|n| n != s.steps) {
            self.left = !self.left;
            self.steps.rotate_right(1);
            let force = s.force.clamp(0.2, 3.0);
            self.steps[0] = Step { time: 0.0, loud: force.sqrt() * rng.between(0.8, 1.12), side: if self.left { -0.22 } else { 0.22 }, roll: rng.between(0.09, 0.13) / force.sqrt(), own: std::array::from_fn(|_| rng.between(0.75, 1.3)) };
            let loud = self.steps[0].loud;
            let soft = g.litter + g.sand + g.snow + g.water;
            self.thud.strike(mix(74.0, 58.0, soft.min(1.0)) * self.steps[0].own[0].sqrt(), 0.09, 0.062 * loud * (1.0 - 0.45 * g.sand), rate);
            for (i, ring) in self.clank.iter_mut().enumerate() {
                let hz = [212.0, 391.0, 633.0][i] * mix(0.97, 1.03, rng.unit());
                ring.strike(hz, [0.22, 0.15, 0.10][i], g.metal * loud * [0.045, 0.026, 0.012][i] * self.steps[0].own[i], rate);
            }
        }
        self.seen = Some(s.steps);
        // What gives way under a foot: leaves crackle, sand sighs, snow creaks, rock scrapes.
        let kinds: [(f32, f32, f32, f32, f32); 4] = [
            // How much of it, its pitch, how sharply, how broken up into single cracks, how loud.
            (g.litter, 2_100.0, 0.7, 0.93, 0.12),
            (g.sand + 0.6 * g.dust, 1_500.0, 0.6, 0.35, 0.065),
            (g.snow, 1_050.0, 1.5, 0.80, 0.17),
            (g.rock + g.crust + 0.25 * g.metal, 3_000.0, 0.8, 0.90, 0.065),
        ];
        let mut wet = 0.0;
        for step in self.steps.iter_mut().filter(|s| s.time < 0.6 && s.loud > 0.0) {
            let t = step.time;
            step.time += dt;
            let press = |from: f32, up: f32, down: f32| smooth(from, from + up, t) * (-((t - from - up).max(0.0)) / down).exp();
            let heel = press(0.0, 0.012, 0.035 * step.own[0]);
            let toe = press(step.roll, 0.03, 0.055 * step.own[1]) * 0.75;
            wet += (press(0.0, 0.02, 0.07) + 0.7 * press(step.roll * 1.6, 0.05, 0.12)) * step.loud;
            let (l, r) = ((0.5 - step.side).sqrt(), (0.5 + step.side).sqrt());
            for (k, (share, hz, q, broken, loud)) in kinds.iter().enumerate() {
                if *share < 0.01 {
                    continue;
                }
                let tuning = Tuning::new(hz * step.own[2] * mix(1.1, 0.8, smooth(0.0, 0.2, t)), *q, rate);
                let body = (heel + toe) * step.loud * share * loud;
                let chance = mix(1.0, 0.02 + 0.10 * (heel + toe), *broken);
                let lift = mix(1.0, 2.4, *broken);
                for i in 0..BLOCK {
                    let x = if rng.unit() < chance { rng.white() * lift } else { 0.0 };
                    let x = self.grit[k].band(x, &tuning) * body;
                    out.left[i] += x * l;
                    out.right[i] += x * r;
                }
            }
        }
        let hush = Soft::factor(210.0, rate);
        for i in 0..BLOCK {
            let clank: f32 = self.clank.iter_mut().map(Ring::next).sum();
            let thud = self.thud.next();
            out.left[i] += thud + clank;
            out.right[i] += thud + clank;
            let dull = self.low[0].low(thud * 1.4 + clank * 2.0, hush);
            bones.left[i] += dull;
            bones.right[i] += dull;
        }
        let wet = wet * g.water;
        let splash = Tuning::new(900.0, 0.5, rate);
        if wet > 0.001 {
            for i in 0..BLOCK {
                let x = self.grit[2].band(rng.white(), &splash) * wet * 0.055;
                out.left[i] += x;
                out.right[i] += x;
            }
        }
        self.bubbles.next(wet * 170.0, 760.0, 0.11 * g.water, 0.0, 0.4, rng, rate, out);
    }
}

/// The lander's own sounds: its legs taking its weight, the door, metal ticking as it cools.
pub struct Craft {
    landings: Option<u32>,
    doors: Option<u32>,
    thump: [Ring; 4],
    puff: f32,
    /// Seconds since the door began to move, and whether it is opening.
    door: f32,
    opening: bool,
    latch: [Ring; 4],
    latched: bool,
    hiss: [Filter; 2],
    motor: f32,
    dust: [Filter; 2],
    ticks: [Ring; 2],
    wait: f32,
}

impl Craft {
    pub fn new() -> Self {
        Self {
            landings: None, doors: None, thump: Default::default(), puff: 0.0, door: 10.0, opening: false, latch: Default::default(), latched: true,
            hiss: Default::default(), motor: 0.0, dust: Default::default(), ticks: Default::default(), wait: 2.0,
        }
    }

    pub fn miss(&mut self, s: &State) {
        (self.landings, self.doors) = (Some(s.landings), Some(s.doors));
    }

    pub fn next(&mut self, s: &State, rng: &mut Rng, rate: f32, inside: &mut Ears, outside: &mut Ears) {
        let dt = BLOCK as f32 / rate;
        if self.landings.is_some_and(|n| n != s.landings) {
            let force = s.force.clamp(0.25, 2.0);
            for (i, ring) in self.thump.iter_mut().enumerate() {
                ring.strike([46.0, 73.0, 118.0, 187.0][i], [0.55, 0.38, 0.26, 0.16][i], [0.34, 0.20, 0.10, 0.045][i] * force, rate);
            }
            self.puff = force;
            self.wait = rng.between(2.5, 4.0);
        }
        self.landings = Some(s.landings);
        if self.doors.is_some_and(|n| n % 2 != s.doors % 2) {
            self.door = 0.0;
            self.opening = s.doors % 2 == 1;
            self.latched = false;
            if self.opening {
                self.knock(0.7, rng, rate);
                self.latched = true;
            }
        }
        self.doors = Some(s.doors);
        self.door += dt;
        // Closing ends with the latch, opening starts with it.
        if !self.latched && self.door > 1.15 {
            self.latched = true;
            self.knock(1.0, rng, rate);
        }
        // Gravel and dust under the feet of the legs.
        self.puff *= (-dt / 0.16).exp();
        let grit = Tuning::new(620.0, 0.6, rate);
        let seal = Tuning::new(if self.opening { 2_100.0 } else { 1_500.0 }, 0.7, rate);
        let t = self.door;
        let hiss = if self.opening { smooth(0.05, 0.10, t) * (-(t - 0.1).max(0.0) / 0.20).exp() } else { smooth(1.1, 1.2, t) * (-(t - 1.2).max(0.0) / 0.12).exp() } * 0.050;
        let moving = smooth(0.12, 0.3, t) * smooth(1.2, 0.95, t) * 0.016;
        let step = mix(118.0, 146.0, smooth(0.1, 0.6, t)) / rate;

        // Hot from the way down, metal shrinks tick by tick, ever slower.
        self.wait -= dt;
        if self.wait < 0.0 {
            self.wait = rng.wait(0.05 + 2.2 * s.heat);
            if s.heat > 0.03 {
                let hz = rng.between(1_300.0, 3_100.0);
                let loud = 0.020 * s.heat.sqrt() * rng.unit().powi(2);
                self.ticks[0].strike(hz, 0.045, loud, rate);
                self.ticks[1].strike(hz * 1.83, 0.022, loud * 0.5, rate);
            }
        }
        // Beside the lander outside, and nothing without air.
        let near = s.air * 0.6 / (1.0 + s.lander * 0.35);
        for i in 0..BLOCK {
            let thump: f32 = self.thump.iter_mut().map(Ring::next).sum();
            let latch: f32 = self.latch.iter_mut().map(Ring::next).sum();
            let dust = self.dust[0].low(rng.white(), &grit) * self.puff * 0.10;
            let air = self.hiss[0].band(rng.white(), &seal) * hiss;
            self.motor = (self.motor + step) % 1.0;
            let p = self.motor * TAU;
            let motor = (p.sin() + 0.5 * (p * 2.0).sin() + 0.22 * (p * 3.0).sin()) * moving;
            let ticks: f32 = self.ticks.iter_mut().map(Ring::next).sum();
            let own = thump + latch + air + motor + ticks;
            inside.left[i] += own + dust;
            inside.right[i] += own + dust * 0.8;
            let heard = (latch * 0.7 + air * 0.5 + motor * 0.7 + ticks) * near;
            outside.left[i] += heard;
            outside.right[i] += heard;
        }
    }

    fn knock(&mut self, loud: f32, rng: &mut Rng, rate: f32) {
        for (i, ring) in self.latch.iter_mut().enumerate() {
            ring.strike([148.0, 263.0, 441.0, 822.0][i] * rng.between(0.98, 1.02), [0.13, 0.10, 0.07, 0.035][i], [0.075, 0.05, 0.028, 0.010][i] * loud, rate);
        }
    }
}

const CRACKS: usize = 220;

/// Thunder: every bend of a stroke miles long gives off a crack of its own, and they arrive one after the other, the near
/// ones first (after Ribner and Roy). Air takes the high part away on the way, so from far off only the roll is left.
pub struct Thunder {
    seen: Option<u32>,
    next: usize,
    strokes: [Stroke; 3],
}

#[derive(Clone)]
struct Stroke {
    time: f32,
    end: f32,
    side: f32,
    /// When each crack arrives, how long it is, how loud, and from how far aside.
    cracks: Vec<[f32; 4]>,
    dull: [f32; 2],
    low: [[Soft; 3]; 2],
    /// The land rolls on between the claps.
    roll: [f32; 2],
    roll_low: [Filter; 2],
}

impl Thunder {
    pub fn new() -> Self {
        let empty = Stroke { time: 1.0, end: 0.0, side: 0.0, cracks: vec![[0.0; 4]; CRACKS], dull: [0.1; 2], low: Default::default(), roll: [0.0; 2], roll_low: Default::default() };
        Self { seen: None, next: 0, strokes: std::array::from_fn(|_| empty.clone()) }
    }

    pub fn miss(&mut self, s: &State) {
        self.seen = Some(s.thunders);
    }

    pub fn next(&mut self, s: &State, rng: &mut Rng, rate: f32, out: &mut Ears, echo: &mut Ears) {
        if self.seen.is_some_and(|n| n != s.thunders) {
            self.strokes[self.next].begin(s.thunder, rng, rate);
            self.next = (self.next + 1) % self.strokes.len();
        }
        self.seen = Some(s.thunders);
        for stroke in self.strokes.iter_mut().filter(|t| t.time < t.end) {
            stroke.next(rng, rate, out, echo);
        }
    }
}

impl Stroke {
    /// `far` in metres.
    fn begin(&mut self, [far, side]: [f32; 2], rng: &mut Rng, rate: f32) {
        let km = far / 1_000.0;
        self.time = 0.0;
        self.side = side;
        self.low = Default::default();
        self.roll = [0.0; 2];
        self.dull = [Soft::factor(5_200.0 / (0.5 + km * km * 0.55), rate), Soft::factor(900.0 / (0.6 + km * 0.42), rate)];
        // The stroke wanders on through the cloud, away from here or across.
        let long = rng.between(4.0, 9.0) + km * 0.35;
        let loud = 1.15 / (1.0 + km * 0.62);
        let mut claps = [0.0; 5];
        for c in &mut claps[1..] {
            *c = long * rng.unit().powf(1.5);
        }
        for (i, crack) in self.cracks.iter_mut().enumerate() {
            // Most come in a few claps where the stroke lies across the way to the ear. The rest fill the time between.
            let clap = claps[i % 5];
            let at = if i % 3 == 0 { long * rng.unit().powf(1.3) } else { clap + (rng.white() * rng.unit()).abs() * mix(0.10, 0.75, smooth(0.5, 6.0, km)) };
            let fade = (-at / (long * 0.42)).exp();
            let size = rng.unit().powi(2) * if i % 3 == 0 { 0.5 } else { 1.0 };
            *crack = [at, mix(0.006, 0.030, rng.unit()) * (1.0 + 0.30 * km), loud * fade * size * if rng.unit() < 0.5 { -1.0 } else { 1.0 }, rng.white()];
        }
        self.end = long + 3.0;
    }

    fn next(&mut self, rng: &mut Rng, rate: f32, out: &mut Ears, echo: &mut Ears) {
        let dt = 1.0 / rate;
        let mut ears = [[0.0f32; BLOCK]; 2];
        let (from, to) = (self.time, self.time + BLOCK as f32 * dt);
        for [at, long, loud, aside] in self.cracks.iter().filter(|c| c[0] < to && c[0] + c[1] > from) {
            let side = (self.side + aside * 0.5).clamp(-1.0, 1.0);
            let sides = [(0.5 - 0.35 * side).sqrt(), (0.5 + 0.35 * side).sqrt()];
            for i in 0..BLOCK {
                let t = (from + i as f32 * dt - at) / long;
                if (0.0..1.0).contains(&t) {
                    // Up at once, down through nothing, and back: the shape of any shock.
                    let x = (1.0 - 2.0 * t) * (t * PI).sin().powf(0.25) * loud;
                    ears[0][i] += x * sides[0];
                    ears[1][i] += x * sides[1];
                }
            }
        }
        self.time = to;
        for (ear, x) in ears.iter().enumerate() {
            let low = &mut self.low[ear];
            let (roll, roll_low) = (&mut self.roll[ear], &mut self.roll_low[ear]);
            let (gather, spend, deep_roll) = (Soft::factor(6.0, rate), Soft::factor(0.22, rate), Tuning::new(72.0, 0.6, rate));
            let (out, echo) = if ear == 0 { (&mut out.left, &mut echo.left) } else { (&mut out.right, &mut echo.right) };
            for i in 0..BLOCK {
                let y = low[0].low(x[i], self.dull[0]);
                let deep = low[1].low(y, self.dull[1]);
                let deep = low[2].low(deep, self.dull[1]);
                let heft = deep.abs();
                *roll += (heft - *roll) * if heft > *roll { gather } else { spend };
                let y = y * 0.35 + deep * 1.5 + roll_low.low(rng.white(), &deep_roll) * *roll * 14.0;
                out[i] += y;
                echo[i] += y * 0.4;
            }
        }
    }
}

/// Rain near by: every drop is a tick on something.
#[derive(Default)]
pub struct Drops {
    leaf: [[Filter; 2]; 2],
    hull: [[Filter; 3]; 2],
    far: [[Filter; 2]; 2],
}

impl Drops {
    /// `on_leaves` goes outside, `on_hull` is what someone in the lander hears.
    pub fn next(&mut self, s: &State, beat: f32, rng: &mut Rng, rate: f32, outside: &mut Ears, inside: &mut Ears) {
        if s.rain < 0.002 {
            return;
        }
        let rain = s.rain * s.air * (1.0 + 0.25 * beat);
        // Big leaves drum, open ground patters.
        let leaf = [Tuning::new(mix(3_600.0, 1_700.0, s.trees), 0.9, rate), Tuning::new(mix(6_800.0, 4_400.0, s.trees), 0.8, rate)];
        let hull = [Tuning::new(255.0, 5.0, rate), Tuning::new(470.0, 6.0, rate), Tuning::new(815.0, 7.0, rate)];
        let bed = [Tuning::new(1_300.0, 0.5, rate), Tuning::new(5_200.0, 0.5, rate)];
        let (many, on_hull) = (rain * 900.0 / rate, rain * (420.0 + 900.0 * s.rush) / rate);
        for ear in 0..2 {
            let (out, own) = if ear == 0 { (&mut outside.left, &mut inside.left) } else { (&mut outside.right, &mut inside.right) };
            for i in 0..BLOCK {
                let hit = |rng: &mut Rng, chance: f32| if rng.unit() < chance { rng.white() * rng.unit() * rng.unit() } else { 0.0 };
                let drop = hit(rng, many);
                let x = self.leaf[ear][0].band(drop, &leaf[0]) * 2.6 + self.leaf[ear][1].band(drop, &leaf[1]) * 0.7;
                let white = rng.white();
                let bed = self.far[ear][0].band(white, &bed[0]) * 0.045 + self.far[ear][1].band(white, &bed[1]) * 0.014;
                out[i] += x * rain.sqrt() * 0.36 + bed * rain;
                let knock = hit(rng, on_hull);
                let ring: f32 = (0..3).map(|k| self.hull[ear][k].band(knock, &hull[k]) * [3.2, 2.4, 1.2][k]).sum();
                own[i] += ring * db(-7.0 + 7.0 * s.rush) * (1.0 - s.out) * (1.0 - s.room);
            }
        }
    }
}
