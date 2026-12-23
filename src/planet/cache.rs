//! Keeps the slow results (rivers cutting land takes a while) on disk between runs.

use std::io::{Read, Write};
use std::path::PathBuf;

/// Set once the planet has to be made rather than read back, so the window can say so.
pub static SHAPING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The code that shapes the grids. A change to any of it makes new grids, so a changed planet is never mixed with an old one.
const CODE: &[&str] = &[
    include_str!("erosion.rs"),
    include_str!("globe.rs"),
    include_str!("grid.rs"),
    include_str!("local.rs"),
    include_str!("noise.rs"),
    include_str!("region.rs"),
    include_str!("site.rs"),
];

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

/// Reads the kept grids, or makes and keeps them.
pub fn keep(seed: u32, len: usize, make: impl FnOnce() -> Vec<f32>) -> Vec<f32> {
    let key = CODE.iter().flat_map(|c| c.bytes()).fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
    let path = folder().map(|f| f.join(format!("planet-{seed}-{key:016x}.f32")));
    if let Some(path) = &path {
        let mut data = vec![0.0f32; len];
        let read = std::fs::File::open(path).and_then(|mut f| {
            f.read_exact(bytemuck::cast_slice_mut(&mut data))?;
            Ok(f.read(&mut [0u8])? == 0)
        });
        if matches!(read, Ok(true)) {
            return data;
        }
    }
    eprintln!("Shaping the planet. This happens once.");
    let started = std::time::Instant::now();
    SHAPING.store(true, std::sync::atomic::Ordering::Relaxed);
    let data = make();
    assert_eq!(data.len(), len);
    eprintln!("  took {:.1} s", started.elapsed().as_secs_f32());
    if let Some(path) = &path {
        // Write beside it and rename, so another copy of the game never reads half a file.
        let temp = path.with_extension(format!("{}.part", std::process::id()));
        let write = || -> std::io::Result<()> {
            std::fs::create_dir_all(path.parent().unwrap())?;
            std::fs::File::create(&temp)?.write_all(bytemuck::cast_slice(&data))?;
            std::fs::rename(&temp, path)
        };
        if let Err(e) = write() {
            eprintln!("  could not keep it: {e}");
            let _ = std::fs::remove_file(&temp);
        }
    }
    data
}
