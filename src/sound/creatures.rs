//! Whatever lives in the forest and can be heard: callers with a voice and a place of their own, and small things that sing
//! in the leaves. They are made up. Nobody has seen most of them.
//!
//! Each caller keeps its voice, answers its own kind, moves now and then, and never says anything twice in quite the same way.

use std::f32::consts::TAU;

use super::State;
use super::dsp::{BLOCK, Ears, Filter, Head, Level, Rng, Soft, Tuning, Wander, mix, smooth};

/// One note of a call. The pitch goes through three points.
#[derive(Clone, Copy, Default)]
struct Note {
    /// Seconds from the start of the call, and how long it lasts.
    at: f32,
    long: f32,
    hz: [f32; 3],
    loud: f32,
}

const NOTES: usize = 18;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// Long pure notes that tremble towards the end.
    Whistler,
    /// Many short notes, falling and slowing down.
    Runner,
    /// Low, round and patient.
    Cooer,
    /// Tiny and quick, high up.
    Chipper,
    /// A few notes of a tune.
    Fluter,
    /// By the water, once the sun is low.
    Popper,
    /// One of the great winged animals, far off.
    Giant,
}

/// Who lives here.
const CAST: [Kind; 22] = [
    Kind::Whistler, Kind::Whistler, Kind::Runner, Kind::Runner, Kind::Cooer, Kind::Cooer, Kind::Cooer, Kind::Chipper, Kind::Chipper,
    Kind::Chipper, Kind::Chipper, Kind::Chipper, Kind::Fluter, Kind::Fluter, Kind::Fluter, Kind::Fluter, Kind::Runner, Kind::Whistler, Kind::Cooer,
    Kind::Popper, Kind::Popper, Kind::Giant,
];

struct Caller {
    kind: Kind,
    /// Metres east and north on the same map as `State::at`, and above the listener.
    place: [f32; 2],
    up: f32,
    /// Its own pitch.
    tune: f32,
    /// Seconds until it calls, and into the call.
    wait: f32,
    time: f32,
    notes: [Note; NOTES],
    count: usize,
    now: usize,
    phase: f32,
    tremble: f32,
    loud: Level,
    far: Soft,
    head: Head,
}

/// Steps of a scale without any sour pair, as factors.
const SCALE: [f32; 7] = [1.0, 9.0 / 8.0, 5.0 / 4.0, 3.0 / 2.0, 5.0 / 3.0, 2.0, 9.0 / 4.0];

impl Caller {
    fn new(kind: Kind, rng: &mut Rng) -> Self {
        let mut caller = Self {
            kind,
            place: [0.0; 2],
            up: 0.0,
            tune: rng.between(-0.14, 0.14).exp(),
            wait: rng.between(0.0, 14.0),
            time: 0.0,
            notes: Default::default(),
            count: 0,
            now: 0,
            phase: 0.0,
            tremble: rng.unit(),
            loud: Level::default(),
            far: Soft::default(),
            head: Head::default(),
        };
        caller.settle([0.0; 2], rng);
        caller
    }

    /// Somewhere around the listener.
    fn settle(&mut self, at: [f32; 2], rng: &mut Rng) {
        let (near, far, up) = match self.kind {
            Kind::Giant => (350.0, 900.0, 120.0),
            Kind::Whistler => (45.0, 190.0, 2.0),
            Kind::Cooer => (35.0, 150.0, 22.0),
            Kind::Runner => (22.0, 110.0, 4.0),
            Kind::Popper => (14.0, 70.0, 0.0),
            Kind::Chipper => (12.0, 60.0, 16.0),
            Kind::Fluter => (30.0, 120.0, 18.0),
        };
        let (way, away) = (rng.unit() * TAU, mix(near, far, rng.unit().sqrt()));
        self.place = [at[0] + way.sin() * away, at[1] + way.cos() * away];
        self.up = up * rng.between(0.5, 1.3);
    }

    /// Think of something to say, and when to say the next thing.
    fn compose(&mut self, rng: &mut Rng) {
        self.count = 0;
        self.now = 0;
        self.time = 0.0;
        let tune = self.tune * rng.between(0.985, 1.015);
        let mut at = 0.0;
        let mut say = |notes: &mut [Note; NOTES], long: f32, hz: [f32; 3], loud: f32, gap: f32| {
            if self.count < NOTES {
                notes[self.count] = Note { at, long, hz: hz.map(|f| f * tune), loud };
                self.count += 1;
                at += long + gap;
            }
        };
        let n = &mut self.notes;
        let wait = match self.kind {
            Kind::Whistler => {
                let count = 1 + (rng.unit() * 3.0) as usize;
                for i in 0..count {
                    let hz = 1_180.0 * [1.0, 1.06, 1.0][i];
                    say(n, rng.between(0.75, 1.25), [hz * 0.985, hz, hz * 0.99], [0.8, 1.0, 0.9][i], rng.between(0.25, 0.5));
                }
                (14.0, 48.0)
            }
            Kind::Runner => {
                let count = 7 + (rng.unit() * 9.0) as usize;
                for i in 0..count {
                    let t = i as f32 / count as f32;
                    let hz = mix(2_350.0, 1_620.0, t.powf(0.8));
                    say(n, mix(0.055, 0.10, t), [hz * 0.94, hz * 1.04, hz * 0.90], smooth(-0.15, 0.35, t) * mix(1.0, 0.55, t), mix(0.055, 0.14, t * t) * rng.between(0.94, 1.06));
                }
                (11.0, 38.0)
            }
            Kind::Cooer => {
                let count = 3 + (rng.unit() * 5.0) as usize;
                for i in 0..count {
                    let hz = 520.0 * mix(1.0, 0.93, i as f32 / count as f32);
                    say(n, rng.between(0.19, 0.25), [hz * 0.93, hz * 1.04, hz * 0.94], if i == 0 { 0.6 } else { 1.0 }, rng.between(0.32, 0.38));
                }
                (18.0, 60.0)
            }
            Kind::Chipper => {
                for _ in 0..2 + (rng.unit() * 4.0) as usize {
                    let hz = 4_100.0 * rng.between(0.88, 1.12);
                    say(n, rng.between(0.035, 0.075), [hz * 1.22, hz, hz * rng.between(0.74, 1.05)], rng.between(0.5, 1.0), rng.between(0.05, 0.16));
                }
                (4.0, 19.0)
            }
            Kind::Fluter => {
                let count = 3 + (rng.unit() * 4.0) as usize;
                let mut step = (rng.unit() * 4.0) as usize;
                for i in 0..count {
                    let hz = 1_330.0 * SCALE[step];
                    let last = i + 1 == count;
                    let slide = rng.between(0.97, 1.03);
                    say(n, if last { rng.between(0.4, 0.7) } else { rng.between(0.12, 0.30) }, [hz * slide, hz, hz * if last { 0.97 } else { 1.0 }], rng.between(0.65, 1.0), rng.between(0.04, 0.12));
                    step = (step as i32 + [-2, -1, 1, 2, 3][(rng.unit() * 5.0) as usize]).clamp(0, 6) as usize;
                }
                (9.0, 34.0)
            }
            Kind::Popper => {
                for _ in 0..1 + (rng.unit() * 3.0) as usize {
                    say(n, 0.075, [780.0, 1_010.0, 1_240.0], rng.between(0.6, 1.0), rng.between(0.16, 0.24));
                }
                (1.2, 7.0)
            }
            Kind::Giant => {
                let long = rng.between(1.5, 2.6);
                say(n, long, [390.0, 520.0, 300.0], 1.0, rng.between(0.3, 0.8));
                if rng.unit() < 0.4 {
                    say(n, long * 0.8, [360.0, 470.0, 280.0], 0.6, 0.0);
                }
                (32.0, 95.0)
            }
        };
        self.wait = rng.between(wait.0, wait.1);
    }

    fn next(&mut self, s: &State, ear: &Listening, rng: &mut Rng, out: &mut Ears, echo: &mut Ears) {
        let dt = ear.dt;
        let singing = self.now < self.count;
        let (east, north) = (self.place[0] - s.at[0], self.place[1] - s.at[1]);
        let flat = east.hypot(north);
        if !singing {
            self.wait -= dt;
            if flat > if self.kind == Kind::Giant { 1_500.0 } else { 260.0 } {
                self.settle(s.at, rng);
            }
            // Finish what was said last: the far ear hears it later.
            if self.wait > 0.0 {
                return;
            }
            // Now and then one flies on.
            if rng.unit() < 0.3 {
                self.settle(s.at, rng);
            }
            self.compose(rng);
            return;
        }
        let note = self.notes[self.now];
        let t = (self.time - note.at) / note.long;
        self.time += dt;
        if t >= 1.0 {
            self.now += 1;
        }
        let t = t.clamp(0.0, 1.0);
        let awake = match self.kind {
            Kind::Popper => smooth(0.45, 0.05, s.sun) * smooth(140.0, 30.0, s.shore),
            Kind::Chipper | Kind::Runner | Kind::Fluter => smooth(-0.10, 0.08, s.sun),
            _ => smooth(-0.35, 0.05, s.sun) * 0.8 + 0.2,
        };
        let (own, [second, third], tremble, reach) = match self.kind {
            Kind::Whistler => (0.11, [0.03, 0.01], 0.45, 60.0),
            Kind::Runner => (0.075, [0.06, 0.02], 0.0, 40.0),
            Kind::Cooer => (0.085, [0.16, 0.05], 0.0, 50.0),
            Kind::Chipper => (0.036, [0.02, 0.0], 0.0, 25.0),
            Kind::Fluter => (0.088, [0.09, 0.03], 0.12, 40.0),
            Kind::Popper => (0.05, [0.12, 0.0], 0.0, 25.0),
            Kind::Giant => (0.42, [0.42, 0.22], 0.10, 110.0),
        };
        let up = self.up - s.above;
        let away = flat.hypot(up).max(6.0);
        // Never a hard edge: every note swells and fades.
        let swell = (t.powf(0.7) * std::f32::consts::PI).sin().max(0.0).powf(1.3);
        self.tremble = (self.tremble + dt * 11.0 * self.tune) % 1.0;
        let tremble = 1.0 - tremble * smooth(0.25, 0.7, t) * (0.5 + 0.5 * (self.tremble * TAU).sin());
        let loud = own * awake * swell * tremble * note.loud * reach / (away + reach * 0.4) * if self.kind == Kind::Giant { smooth(0.0, 0.5, ear.life) } else { ear.life };
        let [a, b, c] = note.hz.map(f32::ln);
        // Through all three points.
        let hz = if t < 0.5 { mix(a, b, smooth(0.0, 1.0, t * 2.0)) } else { mix(b, c, smooth(0.0, 1.0, t * 2.0 - 1.0)) }.exp();
        let step = hz / ear.rate;
        let mut sound = [0.0; BLOCK];
        // Leaves take the top off whatever comes from far away.
        let dull = Soft::factor(9_000.0 / (1.0 + away / 90.0), ear.rate);
        let (phase, far) = (&mut self.phase, &mut self.far);
        self.loud.over(loud, |i, g| {
            *phase += step;
            *phase -= phase.floor();
            let p = *phase * TAU;
            sound[i] = far.low((p.sin() + second * (p * 2.0).sin() + third * (p * 3.0).sin()) * g, dull);
        });
        let turn = east.atan2(north) - s.heading;
        let level = flat / away;
        // From far off more of it comes by way of the trees.
        let direct = mix(1.0, 0.45, smooth(20.0, 160.0, away));
        self.head.place(&sound, turn.sin() * level, turn.cos() * level, direct, out, ear.rate);
        let sent = 0.10 + 0.55 * smooth(10.0, 160.0, away);
        for i in 0..BLOCK {
            echo.left[i] += sound[i] * sent;
            echo.right[i] += sound[i] * sent;
        }
    }
}

/// Small things that rub or drum, one pulse after the other.
struct Singer {
    way: f32,
    away: f32,
    hz: f32,
    /// Pulses a second, how many in a chirp, and seconds from one chirp to the next. No gap for those that go on and on.
    pulse: f32,
    each: u32,
    every: f32,
    time: f32,
    /// Seconds until it stops or starts, and which of them it does.
    turn: f32,
    sings: bool,
    awake: f32,
    phase: f32,
    loud: Level,
    head: Head,
}

impl Singer {
    fn new(i: usize, rng: &mut Rng) -> Self {
        let on_and_on = i % 3 == 0;
        Self {
            way: rng.unit() * TAU,
            away: rng.between(6.0, 45.0),
            hz: if on_and_on { rng.between(2_500.0, 3_300.0) } else { rng.between(3_300.0, 4_700.0) },
            pulse: if on_and_on { rng.between(38.0, 56.0) } else { rng.between(24.0, 36.0) },
            each: 3 + (rng.unit() * 3.0) as u32,
            every: if on_and_on { 0.0 } else { rng.between(0.36, 0.85) },
            time: rng.unit(),
            turn: rng.between(0.0, 25.0),
            sings: rng.unit() < 0.6,
            awake: 0.0,
            phase: 0.0,
            loud: Level::default(),
            head: Head::default(),
        }
    }

    fn next(&mut self, s: &State, ear: &Listening, rng: &mut Rng, out: &mut Ears) {
        self.turn -= ear.dt;
        if self.turn < 0.0 {
            self.sings = !self.sings;
            self.turn = if self.sings { rng.between(8.0, 50.0) } else { rng.between(4.0, 26.0) };
            if self.sings && self.awake < 0.01 {
                self.way = rng.unit() * TAU;
                self.away = rng.between(6.0, 45.0);
            }
        }
        self.awake += (self.sings as u32 as f32 - self.awake) * (ear.dt / 1.4).min(1.0);
        self.time += ear.dt;
        let every = if self.every > 0.0 { self.every } else { f32::MAX };
        if self.time > every {
            self.time -= every * rng.between(0.96, 1.04);
        }
        let n = self.time * self.pulse;
        let t = n.fract();
        let on = (self.every == 0.0 || (n as u32) < self.each) as u32 as f32;
        let beat = on * smooth(0.0, 0.25, t) * smooth(0.75, 0.35, t);
        // More of them as the light goes, and softer by day.
        let dusk = mix(0.35, 1.0, smooth(0.5, 0.0, s.sun));
        // Those that never pause are further off, and come and go.
        let own = if self.every == 0.0 { 0.011 * (1.0 + 0.5 * (self.time * 0.41 + self.way).sin()) } else { 0.034 };
        let loud = own * self.awake * beat * dusk * ear.small * 9.0 / (self.away + 5.0);
        let step = self.hz * (1.0 + 0.004 * (self.time * 0.9 + self.way).sin()) / ear.rate;
        let mut sound = [0.0; BLOCK];
        let phase = &mut self.phase;
        self.loud.over(loud, |i, g| {
            *phase = (*phase + step) % 1.0;
            sound[i] = (*phase * TAU).sin() * g;
        });
        let turn = self.way - s.heading;
        self.head.place(&sound, turn.sin(), turn.cos(), 1.0, out, ear.rate);
    }
}

/// Buzzing from high in the trees that swells and sinks again.
struct Buzzer {
    way: f32,
    hz: f32,
    rub: f32,
    time: f32,
    long: f32,
    wait: f32,
    phase: f32,
    loud: Level,
    bands: [Filter; 2],
    head: Head,
}

impl Buzzer {
    fn new(rng: &mut Rng) -> Self {
        Self { way: rng.unit() * TAU, hz: rng.between(3_400.0, 5_000.0), rub: rng.between(95.0, 150.0), time: 0.0, long: 0.0, wait: rng.between(2.0, 26.0), phase: 0.0, loud: Level::default(), bands: Default::default(), head: Head::default() }
    }

    fn next(&mut self, s: &State, ear: &Listening, rng: &mut Rng, out: &mut Ears, echo: &mut Ears) {
        if self.time >= self.long {
            self.wait -= ear.dt;
            if self.wait > 0.0 {
                return;
            }
            self.way = rng.unit() * TAU;
            self.time = 0.0;
            self.long = rng.between(7.0, 17.0);
            self.wait = rng.between(9.0, 45.0);
        }
        self.time += ear.dt;
        let t = (self.time / self.long).min(1.0);
        let swell = smooth(0.0, 0.45, t) * smooth(1.0, 0.7, t);
        let loud = 0.055 * swell * smooth(0.02, 0.3, s.sun) * ear.life;
        let tuning = Tuning::new(self.hz * mix(0.94, 1.0, swell), 6.0, ear.rate);
        let step = self.rub * mix(0.8, 1.0, swell) / ear.rate;
        let mut sound = [0.0; BLOCK];
        let (phase, bands) = (&mut self.phase, &mut self.bands);
        self.loud.over(loud, |i, g| {
            *phase = (*phase + step) % 1.0;
            let click = (1.0 - *phase * 2.4).max(0.0);
            let x = bands[0].band(rng.white() * click * click, &tuning);
            sound[i] = bands[1].band(x, &tuning) * g;
        });
        let turn = self.way - s.heading;
        self.head.place(&sound, turn.sin() * 0.85, turn.cos() * 0.85, 0.7, out, ear.rate);
        for i in 0..BLOCK {
            echo.left[i] += sound[i] * 0.5;
            echo.right[i] += sound[i] * 0.5;
        }
    }
}

/// What all of them need to know.
struct Listening {
    rate: f32,
    dt: f32,
    /// How much lives around here.
    life: f32,
    /// The same for whatever sings in the grass as well.
    small: f32,
}

pub struct Creatures {
    rng: Rng,
    /// Thousands of small ones too far off to tell apart.
    many: [Filter; 2],
    many_loud: [Level; 2],
    many_swell: [Wander; 2],
    callers: Vec<Caller>,
    singers: Vec<Singer>,
    buzzers: Vec<Buzzer>,
}

impl Creatures {
    pub fn new() -> Self {
        let mut rng = Rng::new(77);
        let callers = CAST.iter().map(|k| Caller::new(*k, &mut rng)).collect();
        let singers = (0..9).map(|i| Singer::new(i, &mut rng)).collect();
        let buzzers = (0..2).map(|_| Buzzer::new(&mut rng)).collect();
        let many_swell = [Wander::new(&mut rng), Wander::new(&mut rng)];
        Self { rng, many: Default::default(), many_loud: Default::default(), many_swell, callers, singers, buzzers }
    }

    pub fn next(&mut self, s: &State, rate: f32, out: &mut Ears, echo: &mut Ears) {
        // Nothing carries up from the trees to a lander high above them, and most keep still in the rain.
        let carries = 1.7 * smooth(420.0, 60.0, s.above) * s.air * (1.0 - 0.8 * s.rain);
        let (life, small) = (carries * s.trees, carries * s.trees.max(0.5 * s.green));
        if small < 0.001 {
            return;
        }
        let dt = BLOCK as f32 / rate;
        for ear in 0..2 {
            let swell = 1.0 + 0.35 * self.many_swell[ear].on(dt * 0.13, &mut self.rng);
            let tuning = Tuning::new(5_600.0 + 500.0 * (swell - 1.0), 1.6, rate);
            let out = if ear == 0 { &mut out.left } else { &mut out.right };
            let (filter, rng) = (&mut self.many[ear], &mut self.rng);
            self.many_loud[ear].over(0.0115 * small * swell, |i, g| out[i] += filter.band(rng.white(), &tuning) * g);
        }
        let ear = Listening { rate, dt, life, small };
        for c in &mut self.callers {
            c.next(s, &ear, &mut self.rng, out, echo);
        }
        for c in &mut self.singers {
            c.next(s, &ear, &mut self.rng, out);
        }
        for c in &mut self.buzzers {
            c.next(s, &ear, &mut self.rng, out, echo);
        }
    }
}
