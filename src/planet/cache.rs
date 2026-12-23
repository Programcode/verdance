//! Keeps the slow results (rivers cutting land takes the better part of a minute) on disk between runs.

use std::io::{Read, Write};
use std::path::PathBuf;

/// Raise when anything that shapes the grids changes.
const VERSION: u32 = 1;

pub struct Cache {
    folder: Option<PathBuf>,
    seed: u32,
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

impl Cache {
    pub fn new(seed: u32) -> Self {
        Self { folder: folder(), seed }
    }

    pub fn get(&self, name: &str, len: usize, make: impl FnOnce() -> Vec<f32>) -> Vec<f32> {
        let path = self.folder.as_ref().map(|f| f.join(format!("{name}-{}-v{VERSION}.f32", self.seed)));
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
        eprintln!("Shaping the planet: {name}. This happens once.");
        let started = std::time::Instant::now();
        let data = make();
        assert_eq!(data.len(), len);
        eprintln!("  {name} took {:.1} s", started.elapsed().as_secs_f32());
        if let Some(path) = &path {
            // Write beside it and rename, so another copy of the game never reads half a file.
            let temp = path.with_extension(format!("{}.part", std::process::id()));
            let write = || -> std::io::Result<()> {
                std::fs::create_dir_all(path.parent().unwrap())?;
                std::fs::File::create(&temp)?.write_all(bytemuck::cast_slice(&data))?;
                std::fs::rename(&temp, path)
            };
            if let Err(e) = write() {
                eprintln!("  could not keep {name}: {e}");
                let _ = std::fs::remove_file(&temp);
            }
        }
        data
    }
}
