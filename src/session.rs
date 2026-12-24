//! How the game ran on this computer, in a small text file for whoever plays. Nothing is sent anywhere.
//!
//! `~/Library/Application Support/Verdance` on a Mac, `%LOCALAPPDATA%\Verdance` on Windows. `VERDANCE_SESSIONS` names
//! another folder. The newest ten are kept.

use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::mpsc::{Sender, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const KEPT: usize = 10;
/// Seconds between writes, which is also the most a crash can lose.
const EVERY: f64 = 15.0;
/// Longer than this is a closed lid or a dragged window, not a slow frame.
const BREAK_MS: f64 = 2000.0;
/// Each bucket holds times up to this many times longer than the one before, from a millisecond to `BREAK_MS`.
const WIDER: f64 = 1.015;
const BUCKETS: usize = 512;

/// Parts of the start: what, when it began and when it was done.
static START: Mutex<Vec<(String, Instant, Instant)>> = Mutex::new(Vec::new());
/// Seconds under which a part is not worth a line.
const SHORT: f64 = 0.05;

/// Do a part of the start and note how long it took.
pub fn timed<T>(name: &str, make: impl FnOnce() -> T) -> T {
    let began = Instant::now();
    let made = make();
    note(name, began);
    made
}

/// The same for something that is done now.
fn note(name: &str, began: Instant) {
    let took = began.elapsed().as_secs_f64();
    if took > 0.5 {
        eprintln!("  {name} {took:.1} s");
    }
    if took > SHORT {
        START.lock().unwrap().push((name.into(), began, Instant::now()));
    }
}

/// Note how long the graphics card is busy with what it was handed last. It does one thing after another, so its time begins
/// when it is done with what it was handed before.
pub fn note_card(queue: &wgpu::Queue, name: impl Fn() -> String + Send + 'static) {
    static FREE: Mutex<Option<Instant>> = Mutex::new(None);
    let handed = Instant::now();
    queue.on_submitted_work_done(move || {
        let mut free = FREE.lock().unwrap();
        note(&name(), free.map_or(handed, |free| free.max(handed)));
        *free = Some(Instant::now());
    });
}

/// Where someone is, such as `("moon", "on foot")`.
pub type Place = (&'static str, &'static str);

/// Counts frames by how long they took, so that hours take no more room than a second.
struct Tally {
    counts: Vec<u32>,
    frames: u32,
    missed: u32,
    worst: f64,
    /// Milliseconds our own work took in all.
    work: f64,
}

impl Tally {
    fn new() -> Self {
        Self { counts: vec![0; BUCKETS], frames: 0, missed: 0, worst: 0.0, work: 0.0 }
    }

    fn add(&mut self, ms: f64, work: f64, step: f64) {
        self.counts[((ms.max(1.0).ln() / WIDER.ln()) as usize).min(BUCKETS - 1)] += 1;
        self.frames += 1;
        self.missed += (ms > step * 1.5) as u32;
        self.worst = self.worst.max(ms);
        self.work += work;
    }

    /// The time this share of the frames stayed under.
    fn at(&self, share: f64) -> f64 {
        let mut left = (self.frames as f64 * share) as u32;
        for (i, n) in self.counts.iter().enumerate() {
            if left < *n {
                return WIDER.powf(i as f64 + 0.5);
            }
            left -= n;
        }
        self.worst
    }

    fn line(&self) -> String {
        let n = self.frames.max(1) as f64;
        format!(
            "{:>7} {:>8.1} {:>8.1} {:>8.1} {:>7.1}% {:>8.1}",
            self.frames, self.at(0.5), self.at(0.99), self.worst, 100.0 * self.missed as f64 / n, self.work / n
        )
    }
}

const COLUMNS: &str = " frames  typical  slow 1%    worst   missed  our work";

pub struct Session {
    began: Instant,
    head: String,
    /// Milliseconds the screen shows each picture for.
    step: f64,
    places: Vec<(Place, Tally)>,
    minute: Tally,
    /// Frames of this minute by place, to name it after the longest stay.
    stays: Vec<(Place, u32)>,
    minutes: String,
    /// The size drawn now, and every change of it.
    size: ((u32, u32), (u32, u32)),
    sizes: String,
    breaks: u32,
    written: f64,
    out: Option<(Sender<String>, JoinHandle<()>)>,
}

impl Session {
    /// `about` says what draws it, `hertz` how often the screen changes.
    pub fn new(began: Instant, about: &str, hertz: f64) -> Self {
        let head = format!("graphics    {about}\nscreen      {hertz:.0} pictures a second\n");
        let out = folder().map(|folder| {
            let (send, texts) = channel::<String>();
            let writer = std::thread::spawn(move || {
                let when = date(SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |t| t.as_secs()));
                make_room(&folder);
                let file = folder.join(format!("session {when}.txt").replace(':', "."));
                let head = format!(
                    "How Verdance ran on this computer. This file stays here: nothing is sent anywhere.\n\nstarted     {when} UTC\ngame        {}\ncomputer    {}\n",
                    option_env!("GITHUB_SHA").unwrap_or("own build"),
                    computer()
                );
                for text in texts {
                    if crate::planet::cache::write(&file, (head.clone() + &text).as_bytes()).is_err() {
                        return;
                    }
                }
            });
            (send, writer)
        });
        Self {
            began,
            head,
            step: 1e3 / hertz,
            places: Vec::new(),
            minute: Tally::new(),
            stays: Vec::new(),
            minutes: String::new(),
            size: Default::default(),
            sizes: String::new(),
            breaks: 0,
            written: 0.0,
            out,
        }
    }

    /// Note how long the start took to get this far.
    pub fn reached(&mut self, what: &str) {
        writeln!(self.head, "{what:<11} after {:.1} s", self.began.elapsed().as_secs_f64()).unwrap();
    }

    /// Take in a frame that was shown: how long it lasted and how much of that was our own work, in milliseconds.
    pub fn frame(&mut self, place: Place, ms: f64, work: f64, window: (u32, u32), drawn: (u32, u32)) {
        let now = self.began.elapsed().as_secs_f64();
        if (window, drawn) != self.size {
            self.size = (window, drawn);
            writeln!(self.sizes, "{:>8}  {}x{} in a window of {}x{}", clock(now), drawn.0, drawn.1, window.0, window.1).unwrap();
        }
        if ms > BREAK_MS {
            self.breaks += 1;
        } else {
            let k = self.places.iter().position(|(p, _)| *p == place).unwrap_or_else(|| {
                self.places.push((place, Tally::new()));
                self.places.len() - 1
            });
            self.places[k].1.add(ms, work, self.step);
            self.minute.add(ms, work, self.step);
            match self.stays.iter_mut().find(|(p, _)| *p == place) {
                Some((_, n)) => *n += 1,
                None => self.stays.push((place, 1)),
            }
        }
        if now - self.written < EVERY {
            return;
        }
        // A minute ends with the write that comes after it.
        if (now / 60.0) as u32 > (self.written / 60.0) as u32 {
            self.end_minute(now);
        }
        self.written = now;
        self.write(now);
    }

    fn end_minute(&mut self, now: f64) {
        let Some(((body, state), _)) = self.stays.iter().max_by_key(|(_, n)| *n) else { return };
        let ((w, h), heat) = (self.size.1, heat());
        writeln!(self.minutes, "{:>8} {}  {:>10}  {heat:<9} {body}, {state}", clock(now), self.minute.line(), format!("{w}x{h}")).unwrap();
        self.stays.clear();
        self.minute = Tally::new();
    }

    fn text(&self, now: f64) -> String {
        let mut out = format!("{}played      {} so far\n", self.head, clock(now));
        if self.breaks > 0 {
            writeln!(out, "breaks      {} of over {:.0} s, left out below", self.breaks, BREAK_MS / 1e3).unwrap();
        }
        writeln!(out, "\nTimes are milliseconds. Missed is the share of pictures that stayed for more than one turn of the screen.").unwrap();
        writeln!(out, "Our work is the processor's average.\n\n{:<28}{COLUMNS}", "place").unwrap();
        for ((body, state), tally) in &self.places {
            writeln!(out, "{:<28}{}", format!("{body}, {state}"), tally.line()).unwrap();
        }
        write!(out, "\n{:>8} {COLUMNS}  {:>10}  {:<9} mostly\n{}", "until", "drawn", "heat", self.minutes).unwrap();
        write!(out, "\nsize drawn, from\n{}", self.sizes).unwrap();
        writeln!(out, "\nThe start in parts, many of them side by side. Seconds. Those under {SHORT} are left out.\n{:<34}   from   took", "part").unwrap();
        for (what, began, done) in &*START.lock().unwrap() {
            let from = began.saturating_duration_since(self.began).as_secs_f64();
            writeln!(out, "{what:<34} {from:>6.2} {:>6.2}", (*done - *began).as_secs_f64()).unwrap();
        }
        out
    }

    fn write(&self, now: f64) {
        if let Some((out, _)) = &self.out {
            out.send(self.text(now)).ok();
        }
    }

    /// Write what is left and wait until it is there.
    pub fn finish(&mut self) {
        let now = self.began.elapsed().as_secs_f64();
        self.end_minute(now);
        self.write(now);
        if let Some((out, writer)) = self.out.take() {
            drop(out);
            writer.join().ok();
        }
    }
}

fn folder() -> Option<PathBuf> {
    let var = |v: &str| std::env::var_os(v).map(PathBuf::from);
    if let Some(own) = var("VERDANCE_SESSIONS") {
        return Some(own);
    }
    let base = if cfg!(windows) {
        var("LOCALAPPDATA")
    } else if cfg!(target_os = "macos") {
        var("HOME").map(|h| h.join("Library/Application Support"))
    } else {
        var("XDG_STATE_HOME").or_else(|| var("HOME").map(|h| h.join(".local/state")))
    };
    base.map(|b| b.join("Verdance"))
}

/// Remove the oldest, so that with the new one there are `KEPT`. Names sort by date.
fn make_room(folder: &Path) {
    let Ok(files) = std::fs::read_dir(folder) else { return };
    let ours = |name: &str| name.starts_with("session 20") && name.ends_with(".txt");
    let mut old: Vec<_> = files.flatten().map(|f| f.path()).filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(ours)).collect();
    old.sort();
    for file in &old[..old.len().saturating_sub(KEPT - 1)] {
        std::fs::remove_file(file).ok();
    }
}

/// Model, processor, memory and system. Never the name its owner gave it.
fn computer() -> String {
    let cores = std::thread::available_parallelism().map_or(0, |n| n.get());
    let mut about = vec![];
    if cfg!(target_os = "macos") {
        let ask = |what: &str| {
            let said = std::process::Command::new("/usr/sbin/sysctl").args(["-n", what]).output().ok()?;
            Some(String::from_utf8_lossy(&said.stdout).trim().to_string()).filter(|s| !s.is_empty())
        };
        about.extend(ask("hw.model"));
        about.extend(ask("machdep.cpu.brand_string"));
        about.extend(ask("hw.memsize").and_then(|b| b.parse::<u64>().ok()).map(|b| format!("{} GB", b >> 30)));
        about.extend(ask("kern.osproductversion").map(|v| format!("macOS {v}")));
    } else {
        about.push(std::env::consts::OS.to_string());
        about.extend(std::env::var("PROCESSOR_IDENTIFIER"));
    }
    about.push(format!("{cores} cores"));
    about.join(", ")
}

/// What the system says about its own temperature. A warm Mac slows itself down.
fn heat() -> String {
    #[cfg(target_os = "macos")]
    {
        let info = objc2_foundation::NSProcessInfo::processInfo();
        let state = ["cool", "warm", "hot", "very hot"].get(info.thermalState().0 as usize).copied().unwrap_or("unknown");
        if info.isLowPowerModeEnabled() { format!("{state}, saving power") } else { state.to_string() }
    }
    #[cfg(not(target_os = "macos"))]
    "unknown".to_string()
}

fn clock(seconds: f64) -> String {
    let s = seconds as u64;
    if s < 3600 { format!("{}:{:02}", s / 60, s % 60) } else { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) }
}

/// `2026-12-24 04:05:06` from seconds since 1970.
fn date(seconds: u64) -> String {
    // Years that begin in March end with the odd day out.
    let days = seconds / 86_400 + 719_468;
    let (era, day) = (days / 146_097, days % 146_097);
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let from_march = (5 * day + 2) / 153;
    let month = if from_march < 10 { from_march + 3 } else { from_march - 9 };
    let (year, day) = (year + era * 400 + (month <= 2) as u64, day - (153 * from_march + 2) / 5 + 1);
    let s = Duration::from_secs(seconds % 86_400).as_secs();
    format!("{year}-{month:02}-{day:02} {:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slow_frames_show_where_they_happened() {
        let mut tally = Tally::new();
        (0..900).for_each(|_| tally.add(16.7, 5.0, 16.7));
        (0..99).for_each(|_| tally.add(733.0, 5.0, 16.7));
        tally.add(1_990.0, 5.0, 16.7);
        let near = |share, ms: f64| (tally.at(share) / ms - 1.0).abs() < 0.01;
        assert!(near(0.5, 16.7) && near(0.99, 733.0) && near(1.0, 1_990.0));
        assert_eq!((tally.worst, tally.missed), (1_990.0, 100));
    }

    #[test]
    fn only_the_newest_ten_stay() {
        let folder = std::env::temp_dir().join(format!("verdance-sessions-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        // Leap days, the turn of a year and a century.
        let dates = [951_782_399, 951_782_400, 1_709_164_800, 1_735_689_599, 1_735_689_600].map(date);
        assert_eq!(dates, ["2000-02-28 23:59:59", "2000-02-29 00:00:00", "2024-02-29 00:00:00", "2024-12-31 23:59:59", "2025-01-01 00:00:00"]);
        let name = |n: u64| format!("session {}.txt", date(1_735_600_000 + n * 40_000)).replace(':', ".");
        (0..13).for_each(|n| std::fs::write(folder.join(name(n)), "").unwrap());
        std::fs::write(folder.join("notes of my own.txt"), "").unwrap();
        make_room(&folder);
        let mut left: Vec<_> = std::fs::read_dir(&folder).unwrap().map(|f| f.unwrap().file_name().into_string().unwrap()).collect();
        left.sort();
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(left, ["notes of my own.txt".to_string()].into_iter().chain((4..13).map(name)).collect::<Vec<_>>());
    }
}
