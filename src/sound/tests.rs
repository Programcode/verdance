use super::mix::Wave;
use super::*;

const FRAME: usize = 800;

fn play(mixer: &mut Mixer, state: &State, seconds: f32) -> Vec<[f32; 2]> {
    let mut out = Vec::new();
    mixer.fill(state, |l, r| out.push([l, r]), (seconds * RATE as f32) as usize);
    out
}

fn loudness(sound: &[[f32; 2]]) -> f32 {
    let power = sound.iter().flatten().map(|x| x * x).sum::<f32>() / (sound.len() * 2) as f32;
    10.0 * (power + 1e-14).log10()
}

/// Everything at once, louder than any place in the world.
fn din() -> State {
    let wave = Wave { away: 8.0, way: 1.0, age: 0.5, tall: 1.0, next: 1.0 };
    State {
        on: 1.0, air: 1.0, rush: 1.0, rough: 1.0, engine: 1.0, heat: 1.0, gusts: [2.5; 2], trees: 1.0, bare: 1.0, rain: 1.0, shore: 0.5, runs: 1.0, waves: [wave; 3],
        thrust: 1.0, ride: 14.0, fire: 1.0, force: 3.0, thunder: [500.0, -0.5], ..Default::default()
    }
}

/// Whatever happens, no sample goes over the ceiling and nothing breaks.
#[test]
fn it_never_clips() {
    let mut mixer = Mixer::new(RATE as f32);
    let mut peak = 0.0f32;
    for i in 0..1_200u32 {
        let state = State { out: (i / 200 % 2) as f32, room: (i / 300 % 2) as f32, steps: i / 12, landings: i / 100, doors: i / 90, thunders: i / 80, ..din() };
        mixer.fill(&state, |l, r| peak = peak.max(l.abs()).max(r.abs()).max(if (l + r).is_finite() { 0.0 } else { 9.0 }), FRAME);
    }
    println!("loudest sample {peak:.3}");
    assert!(peak > 0.3 && peak <= 0.601, "{peak}");
}

/// Going from one place to another at once, as after a jump of the camera, must not click: between two samples the sound
/// moves no further than it does anyway in either place.
#[test]
fn places_change_without_a_click() {
    let cabin = State { on: 1.0, rush: 0.8, engine: 0.7, force: 1.0, ..Default::default() };
    let lake = State { on: 1.0, out: 1.0, air: 1.0, trees: 0.8, above: 1.7, shore: 4.0, gusts: [0.5; 2], sun: 0.3, force: 1.0, ..Default::default() };
    let moon = State { on: 1.0, out: 1.0, ..Default::default() };
    let hall = State { on: 1.0, out: 1.0, room: 1.0, hall: 1.0, ..Default::default() };
    let off = State { on: 0.0, ..lake };
    let step = |s: &[[f32; 2]]| s.windows(2).map(|w| (w[1][0] - w[0][0]).abs()).fold(0.0f32, f32::max);
    let places = [cabin, lake, moon, cabin, hall, lake, off, lake];
    let mut mixer = Mixer::new(RATE as f32);
    let mut before = step(&play(&mut mixer, &places[0], 3.0));
    for (i, place) in places.iter().enumerate().skip(1) {
        let change = step(&play(&mut mixer, place, 0.3));
        let after = step(&play(&mut mixer, place, 2.7));
        assert!(change < 1.5 * before.max(after) + 0.004, "from place {} on the sound jumps by {change}, and by {before} and {after} otherwise", i - 1);
        before = after;
    }
}

/// Without air there is nothing but the suit, however much goes on outside.
#[test]
fn space_is_silent() {
    let there = State { out: 1.0, air: 0.0, rush: 0.0, engine: 0.0, room: 0.0, fire: 0.0, ride: 0.0, thrust: 0.0, heat: 0.0, above: 1.7, ..din() };
    let suit = loudness(&play(&mut Mixer::new(RATE as f32), &State { on: 1.0, out: 1.0, ..Default::default() }, 6.0));
    let mut mixer = Mixer::new(RATE as f32);
    play(&mut mixer, &there, 1.0);
    let loud = loudness(&play(&mut mixer, &State { thunders: 1, ..there }, 6.0));
    println!("the suit alone {suit:.1} dB, with a storm behind it {loud:.1} dB");
    assert!(suit < -45.0 && loud < suit + 1.0);
}

/// Off means off, and what happened meanwhile is not caught up on.
#[test]
fn silence_when_it_is_off() {
    let mut mixer = Mixer::new(RATE as f32);
    play(&mut mixer, &din(), 1.0);
    let off = State { on: 0.0, steps: 5, landings: 3, ..din() };
    play(&mut mixer, &off, 1.5);
    assert!(play(&mut mixer, &off, 1.0).iter().flatten().all(|x| *x == 0.0));
}

/// The trip's arc: silence, air, roar, quiet before touchdown, one landing, the door, steps, the door again.
#[test]
fn the_way_down_has_its_arc() {
    use crate::flight::test_bodies;
    use crate::trip::Trip;
    let bodies = test_bodies();
    let trip = Trip::new(&bodies.planet);
    let s = states(&trip, bodies, None, 0.0, 172.0);
    let at = |seconds: f64| s[(seconds * FRAMES as f64) as usize];
    let roar = (0..99).max_by(|a, b| at(*a as f64).rush.total_cmp(&at(*b as f64).rush)).unwrap();
    println!("the air is loudest {roar} s into it, {:.2}", at(roar as f64).rush);
    assert!(at(3.0).rush < 0.01 && at(3.0).air < 1e-6, "there is air in space");
    assert!((35..70).contains(&roar) && at(roar as f64).rush > 0.8);
    assert!(at(99.0).rush < 0.35 && at(99.0).engine > 0.3);
    assert_eq!((at(99.0).landings, at(104.0).landings), (0, 1));
    assert_eq!((at(107.0).doors, at(112.0).doors, at(165.0).doors, at(169.9).doors), (0, 1, 1, 2));
    assert!(at(112.0).trees > 0.3, "no trees by the landing: {}", at(112.0).trees);
    assert!(at(130.0).steps > 15 && at(134.0).steps == at(130.0).steps, "steps {} and {}", at(130.0).steps, at(134.0).steps);
}
