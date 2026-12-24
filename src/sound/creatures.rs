//! Whatever lives in the forest and can be heard: callers with a voice and a place of their own, and small things that sing
//! in the leaves. They are made up. Nobody has seen most of them.
//!
//! Each caller has a phrase of its own that it keeps to, a little different every time, and moves on now and then. Lengths,
//! slurs, wavering and overtones follow what measuring recordings of forest birds shows: nearly pure whistles with overtones
//! 35 to 50 decibels down, pitch that wavers by a few tenths of a percent, notes that swell unevenly, and an echo from the trees.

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
    /// A long level note, then a few that tremble. Low in the undergrowth.
    Whistler,
    /// Two or three slow notes that sink.
    Sinker,
    /// A run of short notes that quicken or slow down.
    Runner,
    /// Low and round: two short, one long, one after it.
    Cooer,
    /// Tiny and quick, high up.
    Chipper,
    /// Goes on for a while in short slurs, no two next to each other alike.
    Slurrer,
    /// By the water, once the sun is low.
    Popper,
    /// One of the great winged animals, far off.
    Giant,
}

/// Who lives here.
const CAST: [Kind; 16] = [
    Kind::Whistler, Kind::Whistler, Kind::Sinker, Kind::Sinker, Kind::Sinker, Kind::Runner, Kind::Runner, Kind::Cooer, Kind::Cooer,
    Kind::Chipper, Kind::Chipper, Kind::Slurrer, Kind::Slurrer, Kind::Popper, Kind::Popper, Kind::Giant,
];

struct Caller {
    kind: Kind,
    /// Metres east and north on the same map as `State::at`, and above the listener.
    place: [f32; 2],
    up: f32,
    /// Its own pitch, and what its phrase is made from.
    tune: f32,
    phrase: u32,
    /// How often it will still say it before a longer rest.
    again: u32,
    waver: [Wander; 3],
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

impl Caller {
    fn new(kind: Kind, rng: &mut Rng) -> Self {
        let mut caller = Self {
            kind,
            place: [0.0; 2],
            up: 0.0,
            tune: rng.between(-0.10, 0.10).exp(),
            phrase: (rng.unit() * 1e6) as u32,
            again: 0,
            waver: std::array::from_fn(|_| Wander::new(rng)),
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
            Kind::Whistler => (60.0, 240.0, 1.0),
            Kind::Sinker => (40.0, 170.0, 2.0),
            Kind::Cooer => (50.0, 200.0, 24.0),
            Kind::Runner => (35.0, 150.0, 5.0),
            Kind::Popper => (14.0, 70.0, 0.0),
            Kind::Chipper => (22.0, 90.0, 18.0),
            Kind::Slurrer => (45.0, 180.0, 20.0),
        };
        let (way, away) = (rng.unit() * TAU, mix(near, far, rng.unit().sqrt()));
        self.place = [at[0] + way.sin() * away, at[1] + way.cos() * away];
        self.up = up * rng.between(0.5, 1.3);
    }

    /// Say its phrase again, almost as before, and settle when to say it next.
    fn compose(&mut self, rng: &mut Rng) {
        self.count = 0;
        self.now = 0;
        self.time = 0.0;
        // What makes the phrase its own comes out the same every time.
        let own = &mut Rng::new(self.phrase);
        let tune = self.tune * rng.between(0.994, 1.006);
        let pace = rng.between(0.96, 1.05);
        let mut at = 0.0;
        let mut say = |notes: &mut [Note; NOTES], long: f32, hz: [f32; 3], loud: f32, gap: f32| {
            if self.count < NOTES {
                notes[self.count] = Note { at, long: long * pace, hz: hz.map(|f| f * tune), loud };
                self.count += 1;
                at += (long + gap) * pace;
            }
        };
        let n = &mut self.notes;
        // Seconds to the next time in the same bout, how often in a bout, and seconds between bouts.
        let (soon, times, later) = match self.kind {
            Kind::Whistler => {
                let hz = 1_190.0;
                say(n, own.between(0.8, 1.2), [hz * 0.985, hz, hz * 1.004], 0.9, own.between(0.12, 0.3));
                let step = own.between(1.0, 1.07);
                for _ in 0..1 + (own.unit() * 2.0) as usize {
                    say(n, own.between(0.5, 0.95), [hz * step * 0.99, hz * step, hz * step * 0.995], 1.0, own.between(0.10, 0.25));
                }
                ([7.0, 13.0], 3.0, [35.0, 90.0])
            }
            Kind::Sinker => {
                let hz = own.between(1_900.0, 2_450.0);
                let gap = own.between(0.6, 0.95);
                say(n, 0.165, [hz * 1.02, hz, hz * 0.975], 0.8, gap);
                if own.unit() < 0.5 {
                    say(n, 0.20, [hz * 1.02, hz * 0.99, hz * 0.95], 0.9, gap);
                }
                say(n, 0.335, [hz * 1.02, hz * 0.985, hz * 0.885], 1.0, 0.0);
                ([6.0, 9.5], 5.0, [25.0, 80.0])
            }
            Kind::Runner => {
                let count = 7 + (own.unit() * 6.0) as usize;
                let (from, to) = (own.between(1_850.0, 2_200.0), own.between(1_750.0, 2_550.0));
                let (first, last) = if to > from { (0.17, 0.07) } else { (0.08, 0.17) };
                for i in 0..count {
                    let t = i as f32 / (count - 1) as f32;
                    let hz = mix(from, to, t) * rng.between(0.993, 1.007);
                    say(n, 0.075, [hz * 0.965, hz * 1.02, hz * 0.955], smooth(-0.3, 0.45, t) * mix(1.0, 0.75, t) * rng.between(0.8, 1.0), mix(first, last, t) * rng.between(0.96, 1.04));
                }
                ([9.0, 16.0], 3.0, [30.0, 95.0])
            }
            Kind::Cooer => {
                let hz = 640.0;
                if own.unit() < 0.6 {
                    say(n, 0.08, [hz * 0.93, hz * 1.03, hz * 1.02], 0.5, own.between(0.14, 0.2));
                }
                say(n, 0.075, [hz * 0.86, hz * 1.07, hz * 1.05], 0.6, own.between(0.16, 0.24));
                say(n, own.between(0.22, 0.34), [hz * 0.95, hz, hz * 0.91], 1.0, 0.11);
                say(n, 0.14, [hz * 0.90, hz * 0.895, hz * 0.87], 0.4, 0.0);
                ([2.7, 3.6], 5.0, [30.0, 90.0])
            }
            Kind::Chipper => {
                let hz = own.between(3_300.0, 4_300.0);
                for _ in 0..1 + (rng.unit() * 2.0) as usize {
                    say(n, 0.045, [hz * 1.16, hz * 1.05, hz * 0.84], rng.between(0.5, 1.0), rng.between(0.11, 0.3));
                }
                ([1.0, 4.0], 5.0, [15.0, 50.0])
            }
            Kind::Slurrer => {
                for _ in 0..6 + (rng.unit() * 8.0) as usize {
                    // A few slurs of its own, in any order.
                    let pick = &mut Rng::new(self.phrase.wrapping_add(1 + (rng.unit() * 5.0) as u32 * 977));
                    let hz = pick.between(1_620.0, 1_980.0);
                    say(n, pick.between(0.17, 0.36), [hz * pick.between(0.93, 1.09), hz, hz * pick.between(0.93, 1.07)], pick.between(0.55, 1.0), rng.between(0.34, 0.55));
                }
                ([1.5, 5.0], 3.0, [40.0, 110.0])
            }
            Kind::Popper => {
                for _ in 0..1 + (rng.unit() * 2.0) as usize {
                    say(n, 0.07, [820.0, 990.0, 1_160.0], rng.between(0.6, 1.0), rng.between(0.17, 0.26));
                }
                ([1.4, 4.5], 8.0, [10.0, 40.0])
            }
            Kind::Giant => {
                let long = rng.between(1.7, 2.7);
                say(n, long, [310.0, 372.0, 238.0], 1.0, 0.0);
                ([9.0, 16.0], 1.6, [70.0, 170.0])
            }
        };
        self.again = if self.again == 0 { (rng.unit() * times) as u32 + 1 } else { self.again - 1 };
        let [a, b] = if self.again == 0 { later } else { soon };
        self.wait = rng.between(a, b);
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
            // Between bouts one may fly on.
            if self.again == 0 && rng.unit() < 0.4 {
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
            Kind::Chipper | Kind::Runner | Kind::Sinker | Kind::Slurrer => smooth(-0.10, 0.08, s.sun),
            _ => smooth(-0.35, 0.05, s.sun) * 0.8 + 0.2,
        };
        let (own, [second, third], tremble, reach) = match self.kind {
            Kind::Whistler => (0.075, [0.012, 0.010], 0.5, 60.0),
            Kind::Sinker => (0.062, [0.009, 0.004], 0.0, 50.0),
            Kind::Runner => (0.050, [0.012, 0.006], 0.0, 45.0),
            Kind::Cooer => (0.085, [0.020, 0.010], 0.0, 60.0),
            Kind::Chipper => (0.026, [0.010, 0.0], 0.0, 30.0),
            Kind::Slurrer => (0.048, [0.008, 0.010], 0.0, 50.0),
            Kind::Popper => (0.032, [0.05, 0.0], 0.0, 25.0),
            Kind::Giant => (0.13, [0.16, 0.05], 0.12, 110.0),
        };
        let up = self.up - s.above;
        let away = flat.hypot(up).max(6.0);
        // Never a hard edge: every note swells and fades.
        // Loudest a little after the middle, and never quite even.
        let swell = (t.powf(1.15) * std::f32::consts::PI).sin().max(0.0).powf(0.9);
        let mut waver = |i: usize, rate: f32| self.waver[i].on(dt * rate, rng);
        let uneven = [waver(0, 38.0), waver(1, 17.0), waver(2, 2.6)];
        self.tremble = (self.tremble + dt * 7.6 * self.tune * (1.0 + 0.3 * uneven[2])) % 1.0;
        let tremble = 1.0 - tremble * smooth(0.25, 0.7, t) * (0.5 + 0.5 * (self.tremble * TAU).sin());
        // Air on the move between the trees lets far voices come and go.
        let air = 1.0 + 0.17 * uneven[1] + 0.45 * uneven[2] * smooth(25.0, 140.0, away);
        let loud = 1.4 * own * awake * swell * tremble * air.max(0.1) * note.loud * reach / (away + reach * 0.4) * if self.kind == Kind::Giant { smooth(0.0, 0.5, ear.life) } else { ear.life };
        let [a, b, c] = note.hz.map(f32::ln);
        // Quickly to the second point, slowly on to the third, wavering.
        let hz = if t < 0.35 { mix(a, b, (t / 0.35 * std::f32::consts::FRAC_PI_2).sin()) } else { mix(b, c, smooth(0.2, 1.05, t)) };
        let hz = (hz + 0.0042 * uneven[0]).exp();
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
        let direct = mix(0.9, 0.32, smooth(20.0, 150.0, away));
        self.head.place(&sound, turn.sin() * level, turn.cos() * level, direct, out, ear.rate);
        let sent = 0.16 + 0.62 * smooth(10.0, 150.0, away);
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
    /// How hard it sings this chirp.
    force: f32,
    waver: Wander,
    loud: Level,
    head: Head,
}

impl Singer {
    fn new(i: usize, rng: &mut Rng) -> Self {
        let on_and_on = i % 3 == 0;
        Self {
            way: rng.unit() * TAU,
            away: rng.between(14.0, 60.0),
            hz: if on_and_on { rng.between(2_500.0, 3_300.0) } else { rng.between(3_300.0, 4_700.0) },
            pulse: if on_and_on { rng.between(38.0, 56.0) } else { rng.between(24.0, 36.0) },
            each: 3 + (rng.unit() * 3.0) as u32,
            every: if on_and_on { 0.0 } else { rng.between(0.36, 0.85) },
            time: rng.unit(),
            turn: rng.between(0.0, 25.0),
            sings: rng.unit() < 0.6,
            awake: 0.0,
            phase: 0.0,
            force: 1.0,
            waver: Wander::new(rng),
            loud: Level::default(),
            head: Head::default(),
        }
    }

    fn next(&mut self, s: &State, ear: &Listening, rng: &mut Rng, out: &mut Ears, echo: &mut Ears) {
        self.turn -= ear.dt;
        if self.turn < 0.0 {
            self.sings = !self.sings;
            self.turn = if self.sings { rng.between(8.0, 50.0) } else { rng.between(4.0, 26.0) };
            if self.sings && self.awake < 0.01 {
                self.way = rng.unit() * TAU;
                self.away = rng.between(14.0, 60.0);
            }
        }
        self.awake += (self.sings as u32 as f32 - self.awake) * (ear.dt / 1.4).min(1.0);
        self.time += ear.dt;
        let every = if self.every > 0.0 { self.every } else { f32::MAX };
        if self.time > every {
            self.time -= every * rng.between(0.93, 1.08);
            self.force = rng.between(0.55, 1.0);
        }
        let n = self.time * self.pulse;
        let t = n.fract();
        let on = (self.every == 0.0 || (n as u32) < self.each) as u32 as f32;
        let beat = on * smooth(0.0, 0.25, t) * smooth(0.75, 0.35, t);
        // More of them as the light goes, and softer by day.
        let dusk = mix(0.35, 1.0, smooth(0.5, 0.0, s.sun));
        // Those that never pause come and go.
        let waver = self.waver.on(ear.dt * 0.8, rng);
        let own = if self.every == 0.0 { 0.014 * (1.0 + 0.7 * waver) } else { 0.050 * self.force };
        let loud = own * self.awake * beat * dusk * ear.small * 9.0 / (self.away + 5.0);
        let step = self.hz * (1.0 + 0.006 * waver) / ear.rate;
        let mut sound = [0.0; BLOCK];
        let phase = &mut self.phase;
        self.loud.over(loud, |i, g| {
            *phase = (*phase + step) % 1.0;
            sound[i] = (*phase * TAU).sin() * g;
        });
        let turn = self.way - s.heading;
        self.head.place(&sound, turn.sin(), turn.cos(), 0.8, out, ear.rate);
        for i in 0..BLOCK {
            echo.left[i] += sound[i] * 0.35;
            echo.right[i] += sound[i] * 0.35;
        }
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
        let singers = (0..6).map(|i| Singer::new(i, &mut rng)).collect();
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
            c.next(s, &ear, &mut self.rng, out, echo);
        }
        for c in &mut self.buzzers {
            c.next(s, &ear, &mut self.rng, out, echo);
        }
    }
}
