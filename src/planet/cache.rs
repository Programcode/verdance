//! Keeps the slow results (rivers cutting land takes a while) on disk between runs. The packaged game brings them along.

use super::pack::{self, Layer};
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
    include_str!("region.rs"),
    include_str!("site.rs"),
];

fn name(seed: u32) -> String {
    let key = CODE.iter().flat_map(|c| c.bytes()).fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
    format!("planet-{seed}-{key:016x}.grids")
}

fn folder() -> Option<PathBuf> {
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

fn read(path: &Path, layers: &[Layer]) -> Option<Vec<f32>> {
    pack::unpack(&std::fs::read(path).ok()?, layers)
}

/// Writes beside it and renames, so another copy of the game never reads half a file.
fn write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let temp = path.with_extension(format!("{}.part", std::process::id()));
    std::fs::create_dir_all(path.parent().unwrap())?;
    std::fs::write(&temp, bytes).and_then(|()| std::fs::rename(&temp, path)).inspect_err(|_| {
        let _ = std::fs::remove_file(&temp);
    })
}

/// Reads the grids the game came with or kept earlier, or makes and keeps them.
pub fn keep(seed: u32, layers: &[Layer], make: impl FnOnce() -> Vec<f32>) -> Vec<f32> {
    let name = name(seed);
    if let Some(grids) = brought().find_map(|f| read(&f.join(&name), layers)) {
        BROUGHT.store(true, Relaxed);
        return grids;
    }
    if let Some(grids) = folder().and_then(|f| read(&f.join(&name), layers)) {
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

/// `verdance planet`: gets the planet ready and says where it came from. Packaging runs it with `VERDANCE_CACHE` set to the
/// game's own folder to put the planet there, and again with `--brought`, which fails unless the game finds it.
pub fn run(args: &[String]) {
    let started = Instant::now();
    super::Planet::new(1);
    let took = started.elapsed().as_secs_f32();
    let from = match (BROUGHT.load(Relaxed), SHAPING.load(Relaxed)) {
        (true, _) => "it came with the game",
        (_, true) => "shaped now",
        _ => "kept from an earlier start",
    };
    println!("planet ready in {took:.2} s: {from}");
    if args.iter().any(|a| a == "--brought") && !BROUGHT.load(Relaxed) {
        eprintln!("This game did not bring its planet along.");
        std::process::exit(1);
    }
}
