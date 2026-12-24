//! The sound card. Linux builds are for testing and stay silent: sound there would need system packages to build.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};

use bytemuck::Zeroable;

use super::{Ear, Here, State};

const FIELDS: usize = size_of::<State>() / 4;

/// The latest `State`, one number at a time. The mixer glides to every number on its own, so it does not matter if it reads
/// some of them a frame before the others, and nobody ever has to wait.
struct Told([AtomicU32; FIELDS]);

/// How the card is doing, for a tour's report.
#[derive(Default)]
struct Work {
    /// Microseconds of sound made, and microseconds that took. Then the longest share of its time a buffer needed, in
    /// thousandths, and buffers that came too late.
    played: AtomicU64,
    busy: AtomicU64,
    longest: AtomicU32,
    late: AtomicU32,
}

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
    work: Arc<Work>,
    ear: Ear,
    state: State,
    muted: bool,
    focused: bool,
}

impl Sound {
    /// Opens the sound card on a thread of its own. The game goes on, with or without one. `VERDANCE_SOUND=off` leaves the card
    /// alone, to see what sound costs.
    pub fn new(focused: bool) -> Self {
        let told = Arc::new(Told(std::array::from_fn(|_| AtomicU32::new(0))));
        let work = Arc::<Work>::default();
        #[cfg(not(target_os = "linux"))]
        if std::env::var_os("VERDANCE_SOUND").is_none_or(|it| it != "off") {
            let (told, work) = (told.clone(), work.clone());
            std::thread::Builder::new().name("sound".into()).spawn(move || card::keep_playing(&told, &work)).ok();
        }
        Self { told, work, ear: Ear::default(), state: State::zeroed(), muted: false, focused }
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

    pub fn report(&self) -> String {
        let (played, busy) = (self.work.played.load(Relaxed) as f64, self.work.busy.load(Relaxed) as f64);
        if played == 0.0 {
            return "sound: no card".into();
        }
        format!(
            "sound: {:.0} s played, {:.2} % of one core, {:.0} % of its time for the longest buffer, {} late",
            played / 1e6, busy / played * 100.0, self.work.longest.load(Relaxed) as f64 / 10.0, self.work.late.load(Relaxed)
        )
    }

    fn say(&mut self) {
        self.state.on = (!self.muted && self.focused) as u32 as f32;
        self.told.say(&self.state);
    }
}

#[cfg(not(target_os = "linux"))]
mod card {
    use std::sync::Arc;
    use std::sync::atomic::Ordering::Relaxed;
    use std::sync::mpsc::{RecvTimeoutError::Timeout, Sender, channel};
    use std::time::{Duration, Instant};

    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use cpal::{BufferSize, Error, ErrorKind, Stream, SupportedBufferSize};

    use super::super::Mixer;
    use super::{Told, Work};

    const BUFFER: u32 = 1024;

    /// Play for as long as the game runs. When the device goes away, look for another one.
    pub fn keep_playing(told: &Arc<Told>, work: &Arc<Work>) {
        let mut said = false;
        loop {
            let (send, lost) = channel();
            match open(told, work, send) {
                // Plays until the card says it is gone. The game's end takes this thread with it.
                Ok(_stream) => while lost.recv_timeout(Duration::from_secs(3_600)) == Err(Timeout) {},
                Err(e) if !std::mem::replace(&mut said, true) => eprintln!("There is no sound: {e}"),
                Err(_) => {}
            }
            std::thread::sleep(Duration::from_secs(2));
        }
    }

    fn open(told: &Arc<Told>, work: &Arc<Work>, lost: Sender<()>) -> Result<Stream, Error> {
        let device = cpal::default_host().default_output_device().ok_or(Error::new(ErrorKind::DeviceNotAvailable))?;
        let usual = device.default_output_config()?;
        let mut config = usual.config();
        // Nobody hears a delay of 20 ms, and it leaves a busy processor time to spare.
        if let SupportedBufferSize::Range { min, max } = *usual.buffer_size() {
            config.buffer_size = BufferSize::Fixed(BUFFER.clamp(min, max));
        }
        let ears = config.channels as usize;
        let mut mixer = Mixer::new(config.sample_rate as f32);
        let (told, work, trouble_work) = (told.clone(), work.clone(), work.clone());
        let rate = config.sample_rate as f64;
        let play = move |out: &mut [f32], _: &cpal::OutputCallbackInfo| {
            let start = Instant::now();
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
            let (took, long) = (start.elapsed().as_secs_f64() * 1e6, count as f64 / rate * 1e6);
            work.busy.fetch_add(took as u64, Relaxed);
            work.played.fetch_add(long as u64, Relaxed);
            work.longest.fetch_max((took / long.max(1.0) * 1e3) as u32, Relaxed);
        };
        let trouble = move |e: Error| {
            if e.kind() == ErrorKind::Xrun {
                trouble_work.late.fetch_add(1, Relaxed);
            }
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
