//! The bowbacks, see `bowback`: many tons set down with care, a slow breath, water going down a long throat, and once in a
//! long while one very low call. Never a threat: nothing here starts suddenly but the ground giving under a foot.

use std::f32::consts::TAU;

use super::State;
use super::dsp::{BLOCK, Ears, Filter, Head, Level, Ring, Rng, Soft, Tuning, Wander, mix, smooth};
use super::strikes::Bubbles;

struct Beast {
    treads: Option<u32>,
    /// Seconds since a foot came down, and how hard.
    step: f32,
    force: f32,
    thump: [Ring; 3],
    ground: [Soft; 2],
    litter: Filter,
    /// Seconds into a breath, and how long this one is.
    breath: f32,
    long: f32,
    air: [Filter; 2],
    air_loud: Level,
    gulps: Bubbles,
    /// Seconds until it calls, and into the call.
    wait: f32,
    call: f32,
    phase: f32,
    waver: [Wander; 2],
    voice: Level,
    throat: [Filter; 2],
    far: [Soft; 2],
    head: Head,
}

pub struct Beasts([Beast; 2]);

const CALL: f32 = 4.6;

impl Beasts {
    pub fn new(rng: &mut Rng) -> Self {
        Self([0.0, 1.0].map(|i| Beast {
            treads: None, step: 9.0, force: 1.0, thump: Default::default(), ground: Default::default(), litter: Filter::default(), breath: 4.0 * i, long: 8.5, air: Default::default(), air_loud: Level::default(),
            gulps: Bubbles::new(), wait: 50.0 + 70.0 * i, call: CALL, phase: 0.0, waver: [Wander::new(rng), Wander::new(rng)], voice: Level::default(), throat: Default::default(), far: Default::default(), head: Head::default(),
        }))
    }

    pub fn next(&mut self, s: &State, rng: &mut Rng, rate: f32, out: &mut Ears, echo: &mut Ears) {
        for (i, beast) in self.0.iter_mut().enumerate() {
            let away = s.beast_away[i];
            if away > 600.0 || s.air < 0.1 {
                beast.treads = None;
                continue;
            }
            beast.next(s, away, s.beast_way[i], s.beast_drinks[i], s.treads[i], rng, rate, out, echo);
        }
    }
}

impl Beast {
    #[allow(clippy::too_many_arguments)]
    fn next(&mut self, s: &State, away: f32, way: f32, drinks: f32, treads: u32, rng: &mut Rng, rate: f32, out: &mut Ears, echo: &mut Ears) {
        let dt = BLOCK as f32 / rate;
        let mut sound = [0.0; BLOCK];
        let near = |reach: f32| (reach / (away + reach)).powi(2) * 4.0;

        // Weight coming down slowly: the ground more than the foot.
        if self.treads.is_some_and(|n| n != treads) {
            self.step = 0.0;
            self.force = rng.between(0.7, 1.1);
            for (k, ring) in self.thump.iter_mut().enumerate() {
                let hz = [31.0, 49.0, 76.0][k] * rng.between(0.95, 1.05);
                ring.strike(hz, [0.55, 0.38, 0.22][k], [0.085, 0.060, 0.026][k] * self.force * near(16.0), rate);
            }
        }
        self.treads = Some(treads);
        self.step += dt;
        let press = smooth(0.0, 0.07, self.step) * (-(self.step - 0.07).max(0.0) / 0.16).exp() * self.force;
        let litter = Tuning::new(mix(760.0, 420.0, smooth(0.0, 0.4, self.step)), 0.6, rate);
        let crush = 0.075 * press * near(9.0);

        // In, a rest, out, a longer rest.
        self.breath += dt;
        if self.breath > self.long {
            self.breath = 0.0;
            self.long = rng.between(7.5, 11.0);
        }
        let t = self.breath;
        let inward = smooth(0.0, 0.9, t) * smooth(2.3, 1.5, t);
        let outward = smooth(2.9, 3.5, t) * smooth(6.6, 3.9, t);
        let breath = (0.45 * inward + outward) * 0.14 * near(5.0) * (1.0 - 0.9 * drinks);
        let nose = [Tuning::new(mix(210.0, 330.0, inward), 1.3, rate), Tuning::new(mix(520.0, 760.0, inward), 1.0, rate)];
        // Earth and roots take the edge off.
        let earth = Soft::factor(95.0, rate);
        for x in &mut sound {
            let thump = self.thump.iter_mut().map(Ring::next).sum::<f32>() * 1.7;
            let thump = self.ground[0].low(thump, earth);
            *x += self.ground[1].low(thump, earth);
            if crush > 1e-6 {
                *x += self.litter.band(rng.white() * if rng.unit() < 0.35 { 1.6 } else { 0.3 }, &litter) * crush;
            }
        }
        let air = &mut self.air;
        self.air_loud.over(breath, |i, g| {
            let white = rng.white();
            sound[i] += (air[0].band(white, &nose[0]) + 0.35 * air[1].band(white, &nose[1])) * g;
        });

        // Once in a long while.
        self.wait -= dt;
        if self.wait < 0.0 {
            self.wait = rng.between(110.0, 260.0);
            self.call = 0.0;
        }
        let t = self.call / CALL;
        self.call += dt;
        let swell = smooth(0.0, 0.30, t) * smooth(1.0, 0.55, t);
        let bend = self.waver[0].on(dt * 1.3, rng) * 0.012 + self.waver[1].on(dt * 9.0, rng) * 0.004;
        let hz = mix(mix(56.0, 71.0, smooth(0.0, 0.42, t)), 49.0, smooth(0.42, 1.0, t)) * (1.0 + bend);
        // Its mouth stays shut: a round low hum with a throat behind it.
        let throat = [Tuning::new(mix(120.0, 185.0, swell), 2.0, rate), Tuning::new(340.0, 1.6, rate)];
        let step = hz / rate;
        let (phase, filters) = (&mut self.phase, &mut self.throat);
        self.voice.over(if t < 1.0 { 0.105 * swell * near(45.0).min(1.6) } else { 0.0 }, |i, g| {
            *phase = (*phase + step) % 1.0;
            let p = *phase * TAU;
            // A soft pulse, the way a big throat closes once in every wave.
            let pulse = (1.0 + p.cos()) * 0.5;
            let buzz = pulse * pulse * pulse - 0.31;
            let x = 0.5 * p.sin() + 0.9 * filters[0].band(buzz, &throat[0]) + 0.35 * filters[1].band(buzz, &throat[1]);
            sound[i] += x * g;
        });

        let turn = way - s.heading;
        let dull = Soft::factor(5_500.0 / (1.0 + away / 45.0), rate);
        for x in &mut sound {
            *x = self.far[0].low(*x, dull);
        }
        self.head.place(&sound, turn.sin() * 0.9, turn.cos(), s.air, out, rate);
        let sent = (0.12 + 0.5 * smooth(10.0, 180.0, away)) * s.air;
        for i in 0..BLOCK {
            echo.left[i] += sound[i] * sent;
            echo.right[i] += sound[i] * sent;
        }
        // Long swallows.
        let sip = drinks * smooth(0.55, 0.75, (self.breath * 0.62).fract()) * smooth(1.0, 0.85, (self.breath * 0.62).fract());
        self.gulps.next(sip * 85.0, 330.0, 0.15 * near(5.0) * s.air, turn.sin() * 0.9, 0.08, rng, rate, out);
    }
}
