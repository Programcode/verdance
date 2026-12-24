//! Turns what the ear is told, `State`, into samples. Everything is made here and now from noise, rings and simple waves, so
//! nothing repeats. It never allocates, locks or waits once made: it runs in the sound card's own callback.

use std::f32::consts::TAU;

use bytemuck::{Pod, Zeroable, bytes_of, bytes_of_mut, cast_slice, cast_slice_mut};

use super::beast::Beasts;
use super::creatures::Creatures;
use super::dsp::{BLOCK, Ceiling, Echo, Ears, Filter, Head, Level, Ring, Rng, Soft, Tuning, Wander, db, mix, smooth};
use super::strikes::{Bubbles, Craft, Drops, Feet, Thunder};

/// What the feet stand on, each 0 to 1.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct Ground {
    pub litter: f32,
    pub sand: f32,
    pub rock: f32,
    pub snow: f32,
    pub water: f32,
    pub metal: f32,
    /// The moon's dust, and the crust of the burning world.
    pub dust: f32,
    pub crust: f32,
}

/// A wave at one stretch of shore.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct Wave {
    /// Metres away. Far off when there is no sea.
    pub away: f32,
    /// Radians from north, clockwise.
    pub way: f32,
    /// Seconds since one broke on the edge, how tall it was, 0 to 1, and how tall the next one is.
    pub age: f32,
    pub tall: f32,
    pub next: f32,
}

/// Everything the mixer knows of the world. Plain numbers, so that they can cross to the sound card's thread one by one.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct State {
    /// 0 fades everything out.
    pub on: f32,
    /// 0 in the closed lander to 1 outside of it.
    pub out: f32,
    /// Air around, 1 at sea level, 0 in space.
    pub air: f32,
    /// Where the listener faces, radians from north, clockwise.
    pub heading: f32,
    /// Metres east and north on a map that stays put nearby.
    pub at: [f32; 2],
    /// Metres above the ground.
    pub above: f32,
    /// How high the sun stands: sine of the angle.
    pub sun: f32,
    /// 0 to 1: how hard air streams past the lander, how rough it is, how hard the engines work, how hot the hull still is.
    pub rush: f32,
    pub rough: f32,
    /// How deep in a cloud it is.
    pub cloud: f32,
    pub engine: f32,
    pub heat: f32,
    /// Metres to the lander, for someone outside.
    pub lander: f32,
    /// Wind at the left and the right, 0 calm to 1 a gust, more in a storm. How much of what is around is
    /// forest, how much is green at all, and how bare and high it is.
    pub gusts: [f32; 2],
    pub trees: f32,
    pub green: f32,
    pub bare: f32,
    pub rain: f32,
    /// Metres to the nearest fresh water, its way from north, and how fast it runs, 0 to 1.
    pub shore: f32,
    pub shore_way: f32,
    pub runs: f32,
    pub waves: [Wave; 3],
    pub ground: Ground,
    /// Aboard the great ship: 1 inside it, how large the room is, how hard its engines push, how fast the lift or the car goes,
    /// and which of the two it is.
    pub room: f32,
    pub hall: f32,
    pub thrust: f32,
    pub ride: f32,
    pub car: f32,
    /// How much the ground of the burning world shakes here.
    pub fire: f32,
    /// The two bowbacks: metres to each, their ways from north, and whether they drink.
    pub beast_away: [f32; 2],
    pub beast_way: [f32; 2],
    pub beast_drinks: [f32; 2],
    /// How hard the last step or landing was. 1 is ordinary.
    pub force: f32,
    /// Metres to the last stroke of lightning and which side of the head it was on.
    pub thunder: [f32; 2],
    /// Counted up whenever one happens. An odd number of doors means it is open.
    pub steps: u32,
    pub landings: u32,
    pub doors: u32,
    pub thunders: u32,
    /// Footfalls of each bowback.
    pub treads: [u32; 2],
}

/// The last few fields count, everything before them glides.
const COUNTS: usize = 6;

/// Wind over the ground, in the leaves, past the ears.
struct Wind {
    slow: [Wander; 2],
    quick: [Wander; 2],
    leaf: [[Filter; 2]; 2],
    leaf_loud: [[Level; 2]; 2],
    low: [Filter; 2],
    low_loud: [Level; 2],
    howl: [[Filter; 3]; 2],
    howl_loud: [Level; 2],
    bend: [Wander; 3],
}

/// Air past the hull.
struct Rush {
    shake: [Wander; 3],
    low: [Filter; 2],
    body: [Filter; 2],
    hiss: [[Filter; 2]; 2],
    levels: [[Level; 3]; 2],
    hull: [[Filter; 3]; 2],
}

/// The lander's two fans, or whatever pushes it where there is no air.
struct Engine {
    speed: f32,
    phase: [f32; 2],
    loud: [Level; 2],
    wash: [Filter; 2],
    wash_loud: [Level; 2],
    drift: [Wander; 2],
    /// Each harmonic of each fan comes and goes on its own.
    breath: [[Wander; HARMONICS]; 2],
    flutter: [Wander; 2],
}

const HARMONICS: usize = 6;

/// Air moving in ducts and a floor that gives with it: noise with a pitch, which wanders, swells and thins out by itself.
/// A tone that stood still would sound like the hum of the mains.
struct Drone {
    ears: [Filter; 2],
    both: Filter,
    loud: Level,
    drift: [Wander; 2],
}

impl Drone {
    /// `loud` is about how loud a steady tone would have to be to match it. `q` says how clear its pitch is.
    fn next(&mut self, hz: f32, q: f32, loud: f32, rng: &mut Rng, rate: f32, out: &mut Ears) {
        let dt = BLOCK as f32 / rate;
        let (bend, swell) = (self.drift[0].on(dt * 0.17, rng), self.drift[1].on(dt * 0.29, rng));
        let hz = hz * (1.0 + 0.045 * bend);
        let tuning = Tuning::new(hz, q, rate);
        // Sharper filters let less noise through.
        let fair = 1.22 * (rate * q / (std::f32::consts::PI * hz)).sqrt();
        let (ears, both) = (&mut self.ears, &mut self.both);
        self.loud.over(loud * fair * (1.0 + 0.45 * swell), |i, g| {
            let middle = both.band(rng.white(), &tuning);
            out.left[i] += (0.8 * middle + 0.6 * ears[0].band(rng.white(), &tuning)) * g;
            out.right[i] += (0.8 * middle + 0.6 * ears[1].band(rng.white(), &tuning)) * g;
        });
    }
}

/// Being inside something: pumps, vents and a floor that hums.
struct Hum {
    drones: [Drone; 6],
    drift: [Wander; 3],
    vent: [[Filter; 2]; 2],
    loud: [Level; 2],
    creak: [Ring; 3],
    wait: f32,
}

struct Water {
    brook: Bubbles,
    lap: Bubbles,
    bed: [Filter; 2],
    bed_loud: [Level; 2],
    swell: [Wander; 2],
    time: f32,
    every: f32,
    strength: f32,
}

/// One stretch of the surf: its roar, its wash up the sand, and far off only the low part of both.
struct Shore {
    roar: [Filter; 2],
    wash: [Filter; 2],
    loud: [Level; 2],
    head: Head,
}

pub struct Mixer {
    rate: f32,
    rng: Rng,
    now: State,
    fresh: bool,
    on: Level,
    creatures: Creatures,
    beasts: Beasts,
    wind: Wind,
    rush: Rush,
    engine: Engine,
    hum: Hum,
    water: Water,
    shores: [Shore; 3],
    feet: Feet,
    craft: Craft,
    thunder: Thunder,
    drops: Drops,
    fire: [Filter; 2],
    fire_loud: [Level; 2],
    fire_swell: [Wander; 2],
    lift: [Filter; 2],
    lift_loud: Level,
    lift_phase: f32,
    lift_way: f32,
    lift_drift: [Wander; 2],
    lift_joint: Ring,
    walls: [[Soft; 2]; 2],
    woods: Echo,
    halls: Echo,
    ceiling: Ceiling,
    steady: [Soft; 2],
    ready: Ears,
    used: usize,
}

impl Mixer {
    /// `rate` in samples a second.
    pub fn new(rate: f32) -> Self {
        let mut rng = Rng::new(5);
        let mut w = || Wander::new(&mut rng);
        let wind = Wind {
            slow: [w(), w()], quick: [w(), w()], leaf: Default::default(), leaf_loud: Default::default(), low: Default::default(), low_loud: Default::default(),
            howl: Default::default(), howl_loud: Default::default(), bend: [w(), w(), w()],
        };
        let rush = Rush { shake: [w(), w(), w()], low: Default::default(), body: Default::default(), hiss: Default::default(), levels: Default::default(), hull: Default::default() };
        let engine = Engine { speed: 0.0, phase: [0.0, 0.4], loud: Default::default(), wash: Default::default(), wash_loud: Default::default(), drift: [w(), w()], breath: std::array::from_fn(|_| std::array::from_fn(|_| w())), flutter: [w(), w()] };
        let drones = std::array::from_fn(|_| Drone { ears: Default::default(), both: Filter::default(), loud: Level::default(), drift: [w(), w()] });
        let hum = Hum { drones, drift: [w(), w(), w()], vent: Default::default(), loud: Default::default(), creak: Default::default(), wait: 20.0 };
        let water = Water { brook: Bubbles::new(), lap: Bubbles::new(), bed: Default::default(), bed_loud: Default::default(), swell: [w(), w()], time: 0.0, every: 3.0, strength: 0.5 };
        let shores = std::array::from_fn(|_| Shore { roar: Default::default(), wash: Default::default(), loud: Default::default(), head: Head::default() });
        let (fire_swell, lift_drift) = ([w(), w()], [w(), w()]);
        Self {
            rate, now: State::default(), fresh: true, on: Level::default(), creatures: Creatures::new(), beasts: Beasts::new(&mut rng), wind, rush, engine, hum, water, shores,
            feet: Feet::new(), craft: Craft::new(), thunder: Thunder::new(), drops: Drops::default(),
            fire: Default::default(), fire_loud: Default::default(), fire_swell,
            lift: Default::default(), lift_loud: Level::default(), lift_phase: 0.0, lift_way: 0.0, lift_drift, lift_joint: Ring::default(),
            walls: Default::default(),
            woods: Echo::new([23.0, 91.0], 1.5, 2_600.0, rate),
            halls: Echo::new([37.0, 190.0], 4.2, 1_900.0, rate),
            ceiling: Ceiling::default(), steady: Default::default(), ready: Ears::default(), used: BLOCK, rng,
        }
    }

    /// Fill any number of samples for both ears.
    pub fn fill(&mut self, told: &State, mut each: impl FnMut(f32, f32), samples: usize) {
        for _ in 0..samples {
            if self.used == BLOCK {
                self.ready = self.block(told);
                self.used = 0;
            }
            each(self.ready.left[self.used], self.ready.right[self.used]);
            self.used += 1;
        }
    }

    /// Follow what is told without a step. Frames of the game are much longer than a block.
    fn follow(&mut self, told: &State) {
        let ease = if self.fresh { 1.0 } else { 1.0 - (-(BLOCK as f32) / self.rate / 0.045).exp() };
        let before = self.now;
        self.now = *told;
        let gliding = size_of::<State>() / 4 - COUNTS;
        let (from, to): (&[f32], &mut [f32]) = (cast_slice(bytes_of(&before)), cast_slice_mut(bytes_of_mut(&mut self.now)));
        for (from, to) in from.iter().zip(to).take(gliding) {
            *to = from + (*to - from) * ease;
        }
        // Angles go the short way round, and what jumps on purpose jumps.
        let turn = |a: f32, b: f32| a + ((b - a + TAU * 1.5).rem_euclid(TAU) - TAU * 0.5) * ease;
        self.now.heading = turn(before.heading, told.heading);
        self.now.shore_way = turn(before.shore_way, told.shore_way);
        for (n, (b, t)) in self.now.waves.iter_mut().zip(before.waves.iter().zip(&told.waves)) {
            n.way = turn(b.way, t.way);
            (n.age, n.tall, n.next) = (t.age, t.tall, t.next);
        }
        for i in 0..2 {
            self.now.beast_way[i] = turn(before.beast_way[i], told.beast_way[i]);
        }
        self.now.thunder = told.thunder;
        self.now.force = told.force;
        if (told.at[0] - before.at[0]).hypot(told.at[1] - before.at[1]) > 500.0 {
            self.now.at = told.at;
        }
        self.fresh = false;
    }

    fn block(&mut self, told: &State) -> Ears {
        self.follow(told);
        let s = self.now;
        let rate = self.rate;
        // Faded out: rest until it is wanted again, and leave out what happened meanwhile.
        if told.on == 0.0 && self.on.now() < 1e-5 {
            self.feet.miss(&s);
            self.craft.miss(&s);
            self.thunder.miss(&s);
            return self.ceiling.pass(&Ears::default());
        }
        let mut outside = Ears::default();
        let mut inside = Ears::default();
        let mut woods = Ears::default();
        let mut halls = Ears::default();

        self.creatures.next(&s, rate, &mut outside, &mut woods);
        self.beasts.next(&s, &mut self.rng, rate, &mut outside, &mut woods);
        let gust = self.blow(&s, &mut outside);
        self.stream(&s, &mut inside);
        self.push(&s, &mut inside);
        self.whirr(&s, &mut inside, &mut halls);
        self.flow(&s, &mut outside, &mut woods);
        self.break_waves(&s, &mut outside);
        self.shake(&s, &mut inside);
        self.travel(&s, &mut inside);
        self.drops.next(&s, gust, &mut self.rng, rate, &mut outside, &mut inside);
        self.thunder.next(&s, &mut self.rng, rate, &mut outside, &mut woods);
        // Nothing out there is heard without air.
        let carried = smooth(0.0, 0.3, s.air);
        for x in [&mut outside.left, &mut outside.right, &mut woods.left, &mut woods.right].into_iter().flatten() {
            *x *= carried;
        }
        let mut steps = Ears::default();
        let mut bones = Ears::default();
        self.feet.next(&s, &mut self.rng, rate, &mut steps, &mut bones);
        self.craft.next(&s, &mut self.rng, rate, &mut inside, &mut outside);

        // Steps sound through the air there is, and through the boots.
        let (air, bone) = (s.air.max(s.room), 1.0 - s.air.max(s.room));
        for i in 0..BLOCK {
            let (l, r) = (steps.left[i] * air, steps.right[i] * air);
            let hall = s.room * mix(0.12, 0.55, s.hall);
            halls.left[i] += l * hall;
            halls.right[i] += r * hall;
            woods.left[i] += l * 0.10 * (1.0 - s.room);
            woods.right[i] += r * 0.10 * (1.0 - s.room);
            inside.left[i] += (l + bones.left[i] * bone) * s.out;
            inside.right[i] += (r + bones.right[i] * bone) * s.out;
        }
        self.woods.add(&woods, 0.8 * mix(0.35, 1.0, s.trees), &mut outside);
        self.halls.add(&halls, 0.7, &mut inside);

        // The world outside comes through the hull dull, quiet and from no side in particular, until the door opens.
        let open = s.out;
        let wide = mix(0.35, 1.0, open);
        let cut = Soft::factor((mix(300f32.ln(), 19_000f32.ln(), smooth(0.0, 1.0, open))).exp(), rate);
        let through = db(mix(-13.0, 0.0, smooth(0.0, 0.9, open)));
        let mut sum = Ears::default();
        for i in 0..BLOCK {
            let (l, r) = (outside.left[i], outside.right[i]);
            let (mid, side) = ((l + r) * 0.5, (l - r) * 0.5 * wide);
            for (ear, x) in [mid + side, mid - side].into_iter().enumerate() {
                let w = &mut self.walls[ear];
                let y = w[0].low(x, cut);
                let y = w[1].low(y, cut) * through;
                if ear == 0 { sum.left[i] = inside.left[i] + y } else { sum.right[i] = inside.right[i] + y }
            }
        }
        let floor = Soft::factor(18.0, rate);
        let mut all = Ears::default();
        let ease = (BLOCK as f32 / rate / 0.12).min(1.0);
        let on = self.on.now() + (told.on - self.on.now()) * ease;
        let on = if on < 1e-5 { 0.0 } else { on };
        let steady = &mut self.steady;
        self.on.over(on, |i, g| {
            all.left[i] = steady[0].high(sum.left[i], floor) * g;
            all.right[i] = steady[1].high(sum.right[i], floor) * g;
        });
        self.ceiling.pass(&all)
    }

    /// Wind. Returns how it swells, for the rain.
    fn blow(&mut self, s: &State, out: &mut Ears) -> f32 {
        let dt = BLOCK as f32 / self.rate;
        let (w, rng) = (&mut self.wind, &mut self.rng);
        let high = smooth(900.0, 60.0, s.above) * (1.0 - s.room);
        let mut swell = 0.0;
        let bends: [f32; 3] = std::array::from_fn(|i| w.bend[i].on(dt * [0.11, 0.07, 0.05][i], rng));
        for ear in 0..2 {
            let gust = (s.gusts[ear] + 0.16 * w.slow[ear].on(dt * 0.4, rng)).max(0.0);
            let flutter = 1.0 + 0.30 * w.quick[ear].on(dt * 7.0, rng);
            swell += gust * 0.5;
            // Leaves only speak up once they move, and then quickly.
            let blown = gust.powf(1.25) * flutter * s.air * high;
            let near = smooth(120.0, 25.0, s.above);
            let leaves = [0.037 * blown * s.trees * mix(0.5, 1.0, near), 0.021 * blown * s.trees * near];
            let tunings = [Tuning::new(mix(620.0, 980.0, gust.min(1.0)), 0.5, self.rate), Tuning::new(mix(2_500.0, 3_900.0, gust.min(1.0)), 0.55, self.rate)];
            // Someone in a gale turns an ear away.
            let past = 0.60 * (gust / (1.0 + 0.25 * (gust - 0.9).max(0.0))).powf(1.7) * s.air * high * mix(1.0, 0.22, s.trees) * flutter;
            let deep = Tuning::new(70.0 + 130.0 * gust.min(1.5), 0.6, self.rate);
            let howl = 0.24 * smooth(0.35, 1.0, gust) * s.bare * (1.0 - 0.8 * s.green) * s.air.sqrt() * high;
            let pipes: [Tuning; 3] = std::array::from_fn(|i| Tuning::new([270.0, 431.0, 688.0][i] * (0.32 * bends[i] + 0.25 * (gust - 0.4)).exp(), [4.0, 5.0, 6.0][i], self.rate));
            let out = if ear == 0 { &mut out.left } else { &mut out.right };
            let mut white = [0.0; BLOCK];
            white.iter_mut().for_each(|x| *x = rng.white());
            for k in 0..2 {
                w.leaf_loud[ear][k].over(leaves[k], |i, g| out[i] += w.leaf[ear][k].band(white[i], &tunings[k]) * g * 3.2);
            }
            w.low_loud[ear].over(past, |i, g| out[i] += w.low[ear].low(white[i], &deep) * g);
            w.howl_loud[ear].over(howl, |i, g| {
                let x: f32 = (0..3).map(|k| w.howl[ear][k].band(white[i], &pipes[k]) * [1.0, 0.7, 0.4][k]).sum();
                out[i] += x * g;
            });
        }
        swell * 2.0 - 0.8
    }

    /// Air past the hull: at first a thin breath, then a roar with weight, buffeting where the air is rough.
    fn stream(&mut self, s: &State, out: &mut Ears) {
        let dt = BLOCK as f32 / self.rate;
        let (w, rng) = (&mut self.rush, &mut self.rng);
        // Leaves room for the rain on the hull.
        let r = s.rush.clamp(0.0, 1.0) * (1.0 - 0.42 * s.rain);
        let shakes = [w.shake[0].on(dt * 1.1, rng), w.shake[1].on(dt * 4.7, rng), w.shake[2].on(dt * 9.0, rng)];
        let closed = 1.0 - s.out;
        for ear in 0..2 {
            let side = if ear == 0 { 1.0 } else { -1.0 };
            let buffet = 1.0 + 0.16 * shakes[0] + s.rough * (0.40 * shakes[1] + 0.22 * shakes[2] * side);
            let deep = 1.25 * r.min(0.90).powf(3.6) * buffet.max(0.1);
            let levels = [2.1 * deep, 0.50 * r.min(0.90).powf(3.0) * (1.0 + 0.1 * shakes[1] * s.rough), 0.060 * r.powf(1.25) * (1.0 - 0.35 * r)];
            let low = Tuning::new(48.0 + 95.0 * r, 0.7, self.rate);
            let body = Tuning::new((165.0f32.ln() + 0.95 * r + 0.07 * shakes[0]).exp(), 0.55, self.rate);
            // Inside a cloud droplets hiss on the hull, and everything else sounds from further off.
            let levels = [levels[0] * (1.0 - 0.15 * s.cloud), levels[1] * (1.0 - 0.35 * s.cloud), levels[2] + s.cloud * r * 0.030 * (1.0 + 0.5 * shakes[1])];
            let hiss = [Tuning::new(900.0 + 500.0 * r, 0.6, self.rate), Tuning::new(1_900.0 + 1_300.0 * r, 0.6, self.rate)];
            let hull = [Tuning::new(63.0, 7.0, self.rate), Tuning::new(97.0, 8.0, self.rate), Tuning::new(151.0, 9.0, self.rate)];
            let out = if ear == 0 { &mut out.left } else { &mut out.right };
            let mut white = [0.0; BLOCK];
            white.iter_mut().for_each(|x| *x = rng.white());
            w.levels[ear][0].over(levels[0] * closed, |i, g| {
                let x = w.low[ear].low(white[i], &low) * g;
                // The cabin answers.
                let ring: f32 = (0..3).map(|k| w.hull[ear][k].band(x, &hull[k])).sum();
                out[i] += x + ring * 0.7;
            });
            w.levels[ear][1].over(levels[1] * closed, |i, g| out[i] += w.body[ear].band(white[i], &body) * g);
            w.levels[ear][2].over(levels[2] * closed, |i, g| {
                let x = w.hiss[ear][0].high(white[i], &hiss[0]);
                out[i] += w.hiss[ear][1].low(x, &hiss[1]) * g;
            });
        }
    }

    fn push(&mut self, s: &State, out: &mut Ears) {
        let dt = BLOCK as f32 / self.rate;
        let (e, rng) = (&mut self.engine, &mut self.rng);
        // Fans take a moment to speed up and longer to run down.
        let to = s.engine.clamp(0.0, 1.0);
        let took = if to > e.speed { 0.7 } else { 1.9 };
        e.speed += (to - e.speed) * (1.0 - (-dt / took).exp());
        let v = e.speed;
        let turning = smooth(0.01, 0.16, v);
        let closed = 1.0 - s.out;
        let mut sound = [[0.0f32; BLOCK]; 2];
        for (fan, sound) in sound.iter_mut().enumerate() {
            let drift = e.drift[fan].on(dt * 0.33, rng);
            let flutter = e.flutter[fan].on(dt * 9.0, rng);
            let breath: [f32; HARMONICS] = std::array::from_fn(|k| 1.0 + 0.6 * e.breath[fan][k].on(dt * (0.4 + 0.23 * k as f32), rng));
            let hz = (34.0 + 62.0 * v.powf(0.8)) * [1.0, 1.007][fan] * (1.0 + 0.028 * drift + 0.003 * flutter);
            let step = hz / self.rate;
            // Without air nothing but the frame carries it here.
            let loud = 0.060 * turning * (0.22 + 0.78 * v) * closed * mix(0.16, 1.0, s.air.powf(0.4));
            // Brighter the harder they work.
            let bright = mix(0.42, 0.66, v);
            let phase = &mut e.phase[fan];
            e.loud[fan].over(loud, |i, g| {
                *phase = (*phase + step) % 1.0;
                let p = *phase * TAU;
                // Six harmonics from one sine and one cosine.
                let (s1, c1) = p.sin_cos();
                let (mut a, mut b, mut x, mut g2) = (s1, c1, s1 * breath[0], 1.0);
                for more in &breath[1..] {
                    (a, b) = (a * c1 + b * s1, b * c1 - a * s1);
                    g2 *= bright;
                    x += a * g2 * more;
                }
                sound[i] = x * g;
            });
            let wash = Tuning::new(mix(240.0, 520.0, v), 0.7, self.rate);
            let air = mix(0.15, 1.0, s.air.sqrt());
            e.wash_loud[fan].over(0.26 * v.powf(1.3) * turning * air * closed, |i, g| sound[i] += e.wash[fan].band(rng.white(), &wash) * g);
        }
        for i in 0..BLOCK {
            out.left[i] += sound[0][i] * 0.8 + sound[1][i] * 0.45;
            out.right[i] += sound[1][i] * 0.8 + sound[0][i] * 0.45;
        }
    }

    /// Life support in the lander, and the great ship around you: deeper, wider, never quite still.
    fn whirr(&mut self, s: &State, out: &mut Ears, halls: &mut Ears) {
        let dt = BLOCK as f32 / self.rate;
        let (h, rng) = (&mut self.hum, &mut self.rng);
        let cabin = (1.0 - s.out) * (1.0 - s.room);
        // Someone outside without air hears the fan in their own suit.
        let suit = s.out * (1.0 - s.air) * (1.0 - s.room);
        let ship = s.room;
        let drift: [f32; 3] = std::array::from_fn(|i| h.drift[i].on(dt * [0.09, 0.13, 0.21][i], rng));
        // Pitch, how clear it is, and how loud.
        let drones = [
            (47.0, 7.0, 0.0080 * cabin),
            (83.0, 11.0, 0.0050 * cabin),
            (137.0, 13.0, 0.0022 * cabin + 0.0013 * suit),
            (36.5 + 9.0 * s.thrust, 5.5, ship * (0.032 + 0.058 * s.thrust)),
            (57.0 + 14.0 * s.thrust, 6.0, ship * (0.021 + 0.040 * s.thrust)),
            (91.0 + 24.0 * s.thrust, 6.0, ship * (0.008 + 0.030 * s.thrust)),
        ];
        for (drone, (hz, q, loud)) in h.drones.iter_mut().zip(drones) {
            drone.next(hz, q, loud, rng, self.rate, out);
        }
        let vent = 0.019 * cabin + 0.010 * suit + ship * (0.030 + 0.03 * s.hall + 0.17 * s.thrust) * (1.0 + 0.2 * drift[0]);
        let tuning = [Tuning::new(mix(340.0, 190.0, ship) * (1.0 + 0.08 * drift[1]), 0.6, self.rate), Tuning::new(mix(900.0, 620.0, s.hall * ship), 0.6, self.rate)];
        for ear in 0..2 {
            let out = if ear == 0 { &mut out.left } else { &mut out.right };
            h.loud[ear].over(vent, |i, g| {
                let white = rng.white();
                out[i] += (h.vent[ear][0].band(white, &tuning[0]) + 0.16 * h.vent[ear][1].low(white, &tuning[1])) * g;
            });
        }
        // Something settles, somewhere far along the hull.
        if ship > 0.5 {
            h.wait -= dt;
            if h.wait < 0.0 {
                h.wait = rng.between(14.0, 55.0);
                let hz = rng.between(82.0, 150.0);
                let loud = rng.between(0.05, 0.13);
                for (k, ring) in h.creak.iter_mut().enumerate() {
                    ring.strike(hz * [1.0, 2.31, 3.9][k], [1.4, 0.9, 0.5][k], loud * [1.0, 0.4, 0.16][k], self.rate);
                }
            }
        }
        for i in 0..BLOCK {
            let x: f32 = h.creak.iter_mut().map(Ring::next).sum();
            halls.left[i] += x * ship * 0.5;
            halls.right[i] += x * ship * 0.4;
        }
    }

    /// Fresh water: a brook chatters, a slow river and a lake only lap at the bank.
    fn flow(&mut self, s: &State, out: &mut Ears, woods: &mut Ears) {
        let dt = BLOCK as f32 / self.rate;
        let (w, rng) = (&mut self.water, &mut self.rng);
        let away = s.shore.hypot(s.above * 0.8).max(1.5);
        let high = s.air * (1.0 - s.room);
        let near = high * (5.0 / (away + 3.5)).min(1.0) * smooth(260.0, 90.0, away);
        let turn = s.shore_way - s.heading;
        // Close by it is all around that side, from further off it comes from one place.
        let side = turn.sin() * smooth(0.5, 6.0, s.shore) * 0.9;
        let spread = mix(0.7, 0.15, smooth(2.0, 40.0, away));
        let swell = [w.swell[0].on(dt * 0.5, rng), w.swell[1].on(dt * 0.8, rng)];
        w.time += dt;
        if w.time > w.every {
            w.time = 0.0;
            w.every = rng.between(2.1, 5.2);
            w.strength = rng.between(0.35, 1.0);
        }
        let t = w.time / w.every;
        let lap = smooth(0.0, 0.18, t) * smooth(0.75, 0.2, t) * w.strength;
        if near > 0.002 {
            let mut wet = Ears::default();
            w.brook.next((22.0 + 150.0 * s.runs) * smooth(60.0, 12.0, away), 640.0, near * mix(0.055, 0.12, s.runs), side, spread, rng, self.rate, &mut wet);
            w.lap.next(lap * 46.0, 430.0, near * 0.13, side, spread, rng, self.rate, &mut wet);
            for i in 0..BLOCK {
                out.left[i] += wet.left[i];
                out.right[i] += wet.right[i];
                woods.left[i] += wet.left[i] * 0.12;
                woods.right[i] += wet.right[i] * 0.12;
            }
        }
        for ear in 0..2 {
            let to = if ear == 0 { -side } else { side };
            let bed = near * (0.020 + 0.16 * s.runs + 0.050 * lap) * (1.0 + 0.3 * swell[ear]) * (0.75 + 0.25 * to);
            let tuning = Tuning::new(mix(420.0, 700.0, s.runs) * (1.0 + 0.25 * lap), 0.5, self.rate);
            let out = if ear == 0 { &mut out.left } else { &mut out.right };
            w.bed_loud[ear].over(bed, |i, g| out[i] += w.bed[ear].band(rng.white(), &tuning) * g * 2.0);
        }
    }

    /// The sea on its shore, in step with the waves on screen: each rolls in, breaks, runs up hissing and drains away.
    fn break_waves(&mut self, s: &State, out: &mut Ears) {
        let rng = &mut self.rng;
        for (shore, wave) in self.shores.iter_mut().zip(&s.waves) {
            let away = wave.away.hypot(s.above).max(4.0);
            let heard = s.air * (1.0 - s.room) * smooth(3_500.0, 1_200.0, away);
            if heard < 0.001 {
                continue;
            }
            let near = 22.0 / (away + 14.0);
            // Counted from when it reaches the edge: it grows out at sea before that, which is the end of the last one's time.
            let beat = 9.5;
            let to_come = beat - wave.age;
            let roll = smooth(5.5, 1.2, to_come) * smooth(0.0, 0.5, to_come).max(0.55);
            let after = mix(0.55, 1.0, smooth(0.0, 0.4, wave.age)) * (-wave.age / 1.5).exp();
            let force = roll.max(after);
            let size = |tall: f32| mix(0.35, 1.0, tall);
            let roar = 0.11 + (roll * size(wave.next)).max(after * size(wave.tall));
            let up = smooth(0.0, 0.6, wave.age) * smooth(4.4, 1.6, wave.age);
            let back = smooth(2.6, 4.5, wave.age) * smooth(8.6, 5.5, wave.age);
            let wash = (0.03 + (up + 0.30 * back) * size(wave.tall)) * smooth(160.0, 12.0, away);
            // Air takes the top off with distance, and a breaking wave is darker than one that has broken.
            let far = 1.0 / (1.0 + away / 260.0);
            let deep = Tuning::new(mix(200.0, 540.0, force) * mix(0.45, 1.0, far), 0.55, self.rate);
            let foam = Tuning::new(mix(2_300.0, 3_700.0, up) * mix(0.4, 1.0, far), 0.5, self.rate);
            let mut sound = [0.0; BLOCK];
            let (roars, washes) = (&mut shore.roar, &mut shore.wash);
            shore.loud[0].over(0.34 * roar * heard * near.min(1.0).sqrt() * near.min(1.0).sqrt(), |i, g| {
                let x = roars[0].low(rng.white(), &deep);
                sound[i] += (x + 0.5 * roars[1].band(x, &deep)) * g;
            });
            shore.loud[1].over(0.085 * wash * heard * near.min(1.0), |i, g| {
                let x = washes[0].band(rng.white(), &foam);
                sound[i] += (x + 0.3 * washes[1].low(x, &foam)) * g;
            });
            let turn = wave.way - s.heading;
            let level = wave.away / away;
            shore.head.place(&sound, turn.sin() * level, turn.cos() * level, 1.0, out, self.rate);
        }
    }

    /// The burning world has no air. Its ground shakes, and boots and hull pass that on.
    fn shake(&mut self, s: &State, out: &mut Ears) {
        let dt = BLOCK as f32 / self.rate;
        let rng = &mut self.rng;
        let swell = [self.fire_swell[0].on(dt * 0.23, rng), self.fire_swell[1].on(dt * 1.7, rng)];
        let loud = s.fire * 1.5 * (0.68 + 0.32 * swell[0]).max(0.05) * (1.0 + 0.3 * swell[1]);
        let tuning = Tuning::new(44.0 + 16.0 * swell[0], 0.8, self.rate);
        for ear in 0..2 {
            let out = if ear == 0 { &mut out.left } else { &mut out.right };
            let filter = &mut self.fire[ear];
            self.fire_loud[ear].over(loud, |i, g| out[i] += filter.low(rng.white(), &tuning) * g);
        }
    }

    /// The great ship's lift and its car: a motor that sings with its speed, and the joints of the rail going by.
    fn travel(&mut self, s: &State, out: &mut Ears) {
        let dt = BLOCK as f32 / self.rate;
        let speed = s.ride;
        let step = (mix(41.0, 52.0, s.car) + speed * mix(9.5, 3.6, s.car)) / self.rate;
        let tuning = Tuning::new(180.0 + 22.0 * speed, 0.7, self.rate);
        let phase = &mut self.lift_phase;
        let hunt = 1.0 + 0.03 * self.lift_drift[0].on(dt * 0.8, &mut self.rng) + 0.004 * self.lift_drift[1].on(dt * 6.0, &mut self.rng);
        let step = step * hunt;
        let (filters, rng) = (&mut self.lift, &mut self.rng);
        self.lift_loud.over(smooth(0.0, 5.0, speed) * 0.036 + 0.0008 * speed, |i, g| {
            *phase = (*phase + step) % 1.0;
            let p = *phase * TAU;
            let x = p.sin() + 0.45 * (2.0 * p).sin() + 0.16 * (3.0 * p).sin() + 0.05 * (6.0 * p).sin();
            let white = rng.white();
            let a = filters[0].band(white, &tuning);
            let b = filters[1].band(-white, &tuning);
            out.left[i] += (x * 0.17 + a * 1.6) * g;
            out.right[i] += (x * 0.17 + b * 1.6) * g;
        });
        self.lift_way += speed * dt;
        if self.lift_way > 9.0 {
            self.lift_way -= 9.0;
            self.lift_joint.strike(92.0, 0.10, 0.035 * smooth(0.5, 9.0, speed), self.rate);
        }
        for i in 0..BLOCK {
            let x = self.lift_joint.next();
            out.left[i] += x;
            out.right[i] += x;
        }
    }
}
