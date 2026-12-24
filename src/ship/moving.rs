//! What moves about the ship without anyone's help. Everything follows from the time alone, so there is nothing to keep.

use std::f64::consts::PI;

use glam::{DAffine3, DQuat, DVec3, dvec3};

use super::hull::Solid;
use super::{State, design, lift};

/// Parts that move as one. Their shape is made where they rest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Mover {
    Still,
    Cabin,
    Gate,
    Crane,
    /// The winch and hook that hang from the crane.
    Crab,
    Tender,
    Car,
    CarGate,
    /// The ship's wheel at the helm.
    Wheel,
    /// The bead of light over the table there, that stands for the ship.
    Bead,
}

pub const COUNT: usize = 10;

/// The tender's place under the end of the boom, and where it waits beside the craft it visits.
pub const DOCK: DVec3 = dvec3(171.0, -4.0, -142.0);
const VISIT: DVec3 = dvec3(146.0, 66.0, 214.0);

/// Seconds: tied up, turning round, crossing, waiting there. Then the same way back.
const TIED: f64 = 88.0;
const TURN: f64 = 16.0;
const CROSS: f64 = 95.0;
const WAIT: f64 = 34.0;
const ROUND: f64 = TIED + 2.0 * (2.0 * TURN + CROSS) + WAIT - 2.0 * TURN;
/// Casts off as the trip to the ship stands at the window.
const CAST_OFF: f64 = 186.0;

fn ease(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * t * (t * (6.0 * t - 15.0) + 10.0)
}

/// Where the tender is and which way it points: 0 as it lies at the boom, 1 the other way.
fn tender(time: f64) -> DAffine3 {
    let t = (time - CAST_OFF).rem_euclid(ROUND);
    let out = ease((t - TURN * 0.6) / CROSS);
    let turned = ease(t / TURN);
    let back_from = TURN * 0.6 + CROSS + WAIT;
    let home = ease((t - back_from - TURN * 0.6) / CROSS);
    let turned_back = ease((t - back_from) / TURN);
    let along = out - home;
    // It drops clear of the boom first and swings a little wide.
    let clear = ease(t / (TURN * 0.8)) * (1.0 - ease((t - back_from - CROSS) / (TURN * 0.6)));
    let way = VISIT - DOCK;
    let place = DOCK + way * along + dvec3(26.0, 0.0, 0.0) * (along * PI).sin() - DVec3::Y * 7.0 * clear * (1.0 - along);
    // Nose up a little while it climbs, nose down on the way back.
    let climb = (along * PI).sin() * 0.16 * if t < back_from { 1.0 } else { -1.0 };
    let turn = DQuat::from_rotation_y(PI * (turned + turned_back)) * DQuat::from_rotation_x(climb);
    DAffine3::from_rotation_translation(turn, place)
}

/// The tender as something to bump into, where it lies at the boom.
fn tender_box() -> Solid {
    let half = dvec3(5.0, 3.0, 9.2);
    Solid { low: DOCK - half, high: DOCK + half }
}

/// Metres from a place on the ship's own axes to the tender.
pub fn tender_gap(place: DVec3, time: f64) -> f64 {
    let still = DAffine3::from_translation(DOCK) * tender(time).inverse();
    tender_box().distance(still.transform_point3(place))
}

/// Move a ball out of the tender, which may have come to it.
pub fn keep_off_tender(place: DVec3, radius: f64, time: f64) -> DVec3 {
    let now = tender(time) * DAffine3::from_translation(-DOCK);
    let own = now.inverse().transform_point3(place);
    let out = tender_box().push(own, radius);
    if out == own { place } else { now.transform_point3(out) }
}

/// Back and forth between 0 and 1, with a rest at both ends.
fn shuttle(time: f64, round: f64, rest: f64) -> f64 {
    let t = (time / round).rem_euclid(1.0) * 2.0;
    let one = |t: f64| ease((t - rest) / (1.0 - rest));
    if t < 1.0 { one(t) } else { 1.0 - one(t - 1.0) }
}

/// Where every part is, on the ship's own axes, from where it was made.
pub fn places(time: f64, state: &State) -> [DAffine3; COUNT] {
    let cabins = [lift::LIFT, lift::CAR].map(|i| lift::offset(i, state.lifts[i]));
    let gates = [lift::LIFT, lift::CAR].map(|i| cabins[i] - DVec3::Y * 1.16 * (1.0 - lift::gate(i, state.lifts[i])));
    let crane = dvec3(36.0 * shuttle(time, 110.0, 0.25), 0.0, 0.0);
    let crab = crane + dvec3(0.0, 0.0, 9.0 * shuttle(time + 20.0, 74.0, 0.4));
    let sway = 0.012 * (time * 0.55).sin();
    let hang = dvec3(10.5, 19.9, -6.8);
    // A turn about a place that stays where it is.
    let about = |place: DVec3, turn: DQuat| DAffine3::from_rotation_translation(turn, place) * DAffine3::from_translation(-place);
    let hub = design::HUB.as_dvec3();
    [
        DAffine3::IDENTITY,
        DAffine3::from_translation(cabins[0]),
        DAffine3::from_translation(gates[0]),
        DAffine3::from_translation(crane),
        DAffine3::from_translation(crab) * about(hang, DQuat::from_rotation_x(sway)),
        tender(time) * DAffine3::from_translation(-DOCK),
        DAffine3::from_translation(cabins[1]),
        DAffine3::from_translation(gates[1]),
        about(hub, DQuat::from_rotation_z(state.wheel)),
        DAffine3::from_translation(design::bead(state.from, state.to, state.along) - design::bead(0, 0, 0.0)),
    ]
}

/// How bright the lamp in the hall is that is about to give up, 0 to 1: steady for a while, then a few stutters.
pub fn failing(time: f64) -> f32 {
    let t = time.rem_euclid(8.7);
    let hum = 1.0 - 0.05 * (0.5 + 0.5 * (time * 9.0).sin()) as f32;
    if t > 1.9 {
        return hum;
    }
    // Six times a second at most.
    let n = (time * 6.0).floor();
    let dice = (n * 12.9898).sin() * 43_758.545;
    if dice - dice.floor() < 0.55 { 0.10 } else { hum }
}

/// 0 to 1: how far through its round everything that beats together is. The shader makes waves of it.
pub fn beat(time: f64, round: f64) -> f32 {
    (time.rem_euclid(round) / round) as f32
}

