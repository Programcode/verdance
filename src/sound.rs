//! Everything there is to hear, made as it is heard. There are no recordings.
//!
//! `Ear` looks at the world on the game's side and sums up what there is to hear in a `State`, a handful of numbers. `Mixer`
//! turns those into sound on the sound card's own thread. `Sound` ties the two together and carries the numbers across, one
//! by one, so neither side ever waits for the other. `track` makes the sound of a scripted trip without any device.

mod beast;
mod creatures;
mod dsp;
mod ear;
mod mix;
mod output;
mod strikes;
#[cfg(test)]
mod tests;

use std::io::Write;
use std::path::Path;

pub use ear::{Ear, Here, Stance};
pub use mix::{Mixer, State};
pub use output::Sound;

use crate::body::Bodies;
use crate::trip::Script;
use crate::weather::Weather;

/// The rate sound is written to files at.
const RATE: u32 = 48_000;
/// Times a second the ear listens there, as in the game.
const FRAMES: u32 = 60;

/// What the ear tells the mixer during part of a scripted trip, sixty times a second. It listens for a while before that,
/// so that the first moment sounds like the middle of something.
pub fn states(trip: &dyn Script, bodies: &Bodies, clouds: Option<&Weather>, from: f64, to: f64) -> Vec<State> {
    let dt = 1.0 / FRAMES as f64;
    let mut ear = Ear::default();
    let before = 3 * FRAMES as i64;
    let count = ((to.min(trip.duration()) - from) * FRAMES as f64) as i64;
    let all = (-before..count).map(|i| {
        let time = (from + i as f64 * dt).max(0.0);
        let view = trip.view(time);
        let here = Here { bodies, view: &view, stance: trip.stance(time), lander: trip.lander(time).map(|l| l.0), ship: trip.ship(time), clouds, beasts: None };
        ear.hear(&here, dt)
    });
    all.skip(before as usize).collect()
}

/// Write what that sounds like as a WAV file.
pub fn track(states: &[State], path: &Path) -> std::io::Result<()> {
    let mut mixer = Mixer::new(RATE as f32);
    let mut sound: Vec<[f32; 2]> = Vec::with_capacity(states.len() * (RATE / FRAMES) as usize);
    for state in states {
        mixer.fill(state, |l, r| sound.push([l, r]), (RATE / FRAMES) as usize);
    }
    write(&sound, path)
}

/// Two ears of plain floating point numbers.
fn write(sound: &[[f32; 2]], path: &Path) -> std::io::Result<()> {
    const FRAME: u32 = 8;
    let long = sound.len() as u32 * FRAME;
    let mut file = std::io::BufWriter::new(std::fs::File::create(path)?);
    file.write_all(b"RIFF")?;
    file.write_all(&(36 + long).to_le_bytes())?;
    file.write_all(b"WAVEfmt ")?;
    file.write_all(&16u32.to_le_bytes())?;
    // Floating point, two ears.
    file.write_all(&[3, 0, 2, 0])?;
    file.write_all(&RATE.to_le_bytes())?;
    file.write_all(&(RATE * FRAME).to_le_bytes())?;
    file.write_all(&[FRAME as u8, 0, 32, 0])?;
    file.write_all(b"data")?;
    file.write_all(&long.to_le_bytes())?;
    file.write_all(bytemuck::cast_slice(sound))?;
    file.flush()
}
