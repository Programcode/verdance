//! The sound card. Linux builds are for testing and stay silent: sound there would need system packages to build.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use bytemuck::Zeroable;

use super::{Ear, Here, State};

const FIELDS: usize = size_of::<State>() / 4;

/// The latest `State`, one number at a time. The mixer glides to every number on its own, so it does not matter if it reads
/// some of them a frame before the others, and nobody ever has to wait.
struct Told([AtomicU32; FIELDS]);

impl Told {
    fn say(&self, state: &State) {
        let numbers: &[u32; FIELDS] = bytemuck::cast_ref(state);
        self.0.iter().zip(numbers).for_each(|(to, from)| to.store(*from, Relaxed));
    }

    #[cfg_attr(target_os = "linux", allow(dead_code))]
    fn read(&self) -> State {
        let mut state = State::zeroed();
        let numbers: &mut [u32; FIELDS] = bytemuck::cast_mut(&mut state);
        self.0.iter().zip(numbers).for_each(|(from, to)| *to = from.load(Relaxed));
        state
    }
}

/// What the game holds on to.
pub struct Sound {
    told: Arc<Told>,
    ear: Ear,
    state: State,
    muted: bool,
    focused: bool,
}

impl Sound {
    /// Opens the sound card on a thread of its own. The game goes on, with or without one.
    pub fn new(focused: bool) -> Self {
        let told = Arc::new(Told(std::array::from_fn(|_| AtomicU32::new(0))));
        #[cfg(not(target_os = "linux"))]
        {
            let told = told.clone();
            std::thread::Builder::new().name("sound".into()).spawn(move || card::keep_playing(&told)).ok();
        }
        Self { told, ear: Ear::default(), state: State::zeroed(), muted: false, focused }
    }

    /// Listen to one frame of the game that lasted `dt` seconds.
    pub fn hear(&mut self, here: &Here, dt: f64) {
        self.state = self.ear.hear(here, dt);
        self.say();
    }

    /// Off, or on again.
    pub fn toggle(&mut self) {
        self.muted = !self.muted;
        self.say();
    }

    /// Whether the window is the one in use. It is silent while another one is.
    pub fn focus(&mut self, focused: bool) {
        self.focused = focused;
        self.say();
    }

    fn say(&mut self) {
        self.state.on = (!self.muted && self.focused) as u32 as f32;
        self.told.say(&self.state);
    }
}

#[cfg(not(target_os = "linux"))]
mod card {
    use std::sync::Arc;
    use std::sync::mpsc::{Sender, channel};
    use std::time::Duration;

    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use cpal::{Error, ErrorKind, Stream};

    use super::super::Mixer;
    use super::Told;

    /// Play for as long as the game runs. When the device goes away, look for another one.
    pub fn keep_playing(told: &Arc<Told>) {
        let mut said = false;
        loop {
            let (send, lost) = channel();
            match open(told, send) {
                // Plays until the card says it is gone. The game's end takes this thread with it.
                Ok(_stream) => while lost.recv_timeout(Duration::from_secs(3_600)) == Err(std::sync::mpsc::RecvTimeoutError::Timeout) {},
                Err(e) if !std::mem::replace(&mut said, true) => eprintln!("There is no sound: {e}"),
                Err(_) => {}
            }
            std::thread::sleep(Duration::from_secs(2));
        }
    }

    fn open(told: &Arc<Told>, lost: Sender<()>) -> Result<Stream, Error> {
        let device = cpal::default_host().default_output_device().ok_or(Error::new(ErrorKind::DeviceNotAvailable))?;
        let config = device.default_output_config()?.config();
        let ears = config.channels as usize;
        let mut mixer = Mixer::new(config.sample_rate as f32);
        let told = told.clone();
        let play = move |out: &mut [f32], _: &cpal::OutputCallbackInfo| {
            let state = told.read();
            let mut frames = out.chunks_exact_mut(ears);
            let count = frames.len();
            let each = |l, r| {
                let Some(frame) = frames.next() else { return };
                frame.fill(0.0);
                match frame {
                    [one] => *one = (l + r) * 0.5,
                    [left, right, ..] => (*left, *right) = (l, r),
                    [] => {}
                }
            };
            mixer.fill(&state, each, count);
        };
        let trouble = move |e: Error| {
            // A late buffer or a new pair of headphones is no reason to start over.
            if !matches!(e.kind(), ErrorKind::Xrun | ErrorKind::DeviceChanged | ErrorKind::RealtimeDenied) {
                lost.send(()).ok();
            }
        };
        let stream = device.build_output_stream(config, play, trouble, None)?;
        stream.play()?;
        Ok(stream)
    }
}
