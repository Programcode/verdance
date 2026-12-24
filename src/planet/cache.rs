//! Keeps the slow results (rivers cutting land takes a while) on disk between runs. The packaged game brings them along.

use super::pack::{self, Layer};
use crate::flora::Flora;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Instant;

/// Set once the planet has to be made rather than read back, so the window can say so.
pub static SHAPING: AtomicBool = AtomicBool::new(false);
/// Set when the planet came with the game.
pub static BROUGHT: AtomicBool = AtomicBool::new(false);

/// The code that shapes the grids. A change to any of it makes new grids, so a changed planet is never mixed with an old one.
const CODE: &[&str] = &[
    include_str!("erosion.rs"),
    include_str!("globe.rs"),
    include_str!("grid.rs"),
    include_str!("local.rs"),
    include_str!("noise.rs"),
    include_str!("pack.rs"),
    include_str!("peaks.rs"),
    include_str!("region.rs"),
    include_str!("site.rs"),
];

/// What a file made by this code is called.
pub fn name(what: &str, seed: u32, code: &[&str]) -> String {
    let key = code.iter().flat_map(|c| c.bytes()).fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
    format!("{what}-{seed}-{key:016x}")
}

pub fn folder() -> Option<PathBuf> {
    let var = |v: &str| std::env::var_os(v).map(PathBuf::from);
    if let Some(d) = var("VERDANCE_CACHE") {
        return Some(d);
    }
    let base = if cfg!(windows) {
        var("LOCALAPPDATA")
    } else if cfg!(target_os = "macos") {
        var("HOME").map(|h| h.join("Library/Caches"))
    } else {
        var("XDG_CACHE_HOME").or_else(|| var("HOME").map(|h| h.join(".cache")))
    };
    base.map(|b| b.join("verdance"))
}

/// Where a packaged game keeps what it brought: beside the program, or in the Mac app's Resources.
fn brought() -> impl Iterator<Item = PathBuf> {
    let program = std::env::current_exe().and_then(|p| p.canonicalize()).ok();
    program.into_iter().flat_map(|p| [p.with_file_name(""), p.with_file_name("../Resources")])
}

/// The file of this name if `unpack` can make sense of it, and whether it came with the game.
pub fn find<T>(name: &str, unpack: impl Fn(&[u8]) -> Option<T>) -> Option<(T, bool)> {
    let read = |f: PathBuf| unpack(&std::fs::read(f.join(name)).ok()?);
    brought().find_map(read).map(|t| (t, true)).or_else(|| folder().and_then(read).map(|t| (t, false)))
}

/// Writes beside it and renames, so another copy of the game never reads half a file.
pub fn write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let temp = path.with_extension(format!("{}.part", std::process::id()));
    std::fs::create_dir_all(path.parent().unwrap())?;
    std::fs::write(&temp, bytes).and_then(|()| std::fs::rename(&temp, path)).inspect_err(|_| {
        let _ = std::fs::remove_file(&temp);
    })
}

/// Keeps a file for the next run, in place of older ones of its kind.
pub fn replace(what: &str, name: &str, bytes: &[u8]) {
    let Some(folder) = folder() else { return };
    for old in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
        if old.file_name().to_string_lossy().starts_with(&format!("{what}-")) {
            let _ = std::fs::remove_file(old.path());
        }
    }
    if let Err(e) = write(&folder.join(name), bytes) {
        eprintln!("could not keep the {what}: {e}");
    }
}

fn sum(bytes: &[u8]) -> [u8; 4] {
    let mut sum = flate2::Crc::new();
    sum.update(bytes);
    sum.sum().to_le_bytes()
}

/// Bytes with a checksum behind them, for a file that `unseal` reads.
pub fn seal(mut bytes: Vec<u8>) -> Vec<u8> {
    bytes.extend(sum(&bytes));
    bytes
}

/// Nothing if they are damaged or not `long` any more.
pub fn unseal(file: &[u8], long: usize) -> Option<Vec<u8>> {
    let (bytes, end) = file.split_last_chunk::<4>()?;
    (bytes.len() == long && sum(bytes) == *end).then(|| bytes.to_vec())
}

/// Reads the grids the game came with or kept earlier, or makes and keeps them.
pub fn keep(seed: u32, layers: &[Layer], make: impl FnOnce() -> Vec<f32>) -> Vec<f32> {
    let name = name("planet", seed, CODE) + ".grids";
    if let Some((grids, brought)) = find(&name, |bytes| pack::unpack(bytes, layers)) {
        BROUGHT.store(brought, Relaxed);
        return grids;
    }
    eprintln!("Shaping the planet. This happens once.");
    let started = Instant::now();
    SHAPING.store(true, Relaxed);
    let mut data = make();
    pack::round(&mut data, layers);
    eprintln!("  took {:.1} s", started.elapsed().as_secs_f32());
    if let Some(folder) = folder()
        && let Err(e) = write(&folder.join(&name), &pack::pack(&mut data, layers))
    {
        eprintln!("  could not keep it: {e}");
    }
    data
}

/// `verdance planet`: gets the planet and its plants ready and says where they came from. Packaging runs it with
/// `VERDANCE_CACHE` set to the game's own folder to put them there, and again with `--brought`, which fails unless the game
/// finds both.
pub fn run(args: &[String]) {
    let from = |brought: bool, made: bool| if brought { "it came with the game" } else if made { "shaped now" } else { "kept from an earlier start" };
    let started = Instant::now();
    super::Planet::new(1);
    let planet = BROUGHT.load(Relaxed);
    println!("planet ready in {:.2} s: {}", started.elapsed().as_secs_f32(), from(planet, SHAPING.load(Relaxed)));
    let started = Instant::now();
    let found = Flora::load(1).map(|(_, brought)| brought);
    if found.is_none() {
        Flora::build(1).save(1);
    }
    println!("plants ready in {:.2} s: {}", started.elapsed().as_secs_f32(), from(found == Some(true), found.is_none()));
    if args.iter().any(|a| a == "--brought") && !(planet && found == Some(true)) {
        eprintln!("This game did not bring everything along.");
        std::process::exit(1);
    }
}
