//! Repeating surfaces: bark, moss, rock and rotten wood.

use super::paint::Canvas;
use super::util::*;
use glam::{Vec2, Vec3};

const LICHEN: Vec3 = Vec3::new(0.30, 0.33, 0.24);

/// Finroot bark: long cords that split and join, with cracked plates between them. About 2 m.
pub fn bark(s: u32) -> Canvas {
    Canvas::solid(|uv| {
        let warp = Vec2::new(
            tile_fbm(uv, (3, 2), 4, s) * 0.13,
            tile_fbm(uv, (4, 3), 3, s + 50) * 0.10,
        );
        let q = uv + warp;
        let cord = tile_fbm(q, (7, 1), 3, s + 1);
        let ridge = 1.0 - (cord * 3.4).abs().min(1.0);
        let fissure = smooth(0.72, 1.0, ridge);
        let (a, b, id) = tile_cells(q + warp * 0.4, (11, 7), s + 2);
        let plate = smooth(0.0, 0.16, b - a);
        let grain = tile_fbm(q, (48, 6), 3, s + 3);
        let fine = tile_fbm(uv, (90, 90), 2, s + 4);
        let h = 0.030 * (1.0 - fissure) + 0.010 * plate * (0.6 + 0.4 * id) + 0.007 * grain + 0.002 * fine;
        let tone = 0.55 + 0.30 * (1.0 - fissure) * plate + 0.5 * grain + 0.25 * (id - 0.5) + 0.3 * fine;
        let mut c = Vec3::new(0.105, 0.080, 0.055).lerp(Vec3::new(0.145, 0.125, 0.095), id) * tone;
        c = c.lerp(Vec3::new(0.022, 0.014, 0.009), fissure * 0.85);
        let l = smooth(0.16, 0.34, tile_fbm(uv, (5, 5), 5, s + 5)) * (1.0 - fissure);
        c = c.lerp(LICHEN * (0.55 + fine), l * 0.42);
        (c, h, 0.86 - 0.08 * plate)
    })
}

/// Lacewood bark: smooth and pale, ringed with pores. About 1 m.
pub fn bark_smooth(s: u32) -> Canvas {
    Canvas::solid(|uv| {
        let q = uv + Vec2::new(0.0, tile_fbm(uv, (3, 3), 3, s) * 0.05);
        let ring = tile_fbm(q, (2, 26), 3, s + 1);
        let (a, _, id) = tile_cells(q, (7, 38), s + 2);
        let pore = smooth(0.34, 0.12, a) * (id > 0.45) as u32 as f32;
        let blotch = tile_fbm(uv, (4, 4), 5, s + 3);
        let fine = tile_fbm(uv, (80, 80), 2, s + 4);
        let mut c = Vec3::new(0.16, 0.135, 0.10) * (1.0 + 0.5 * ring + 0.4 * fine);
        c = c.lerp(Vec3::new(0.26, 0.27, 0.21), smooth(0.06, 0.20, blotch) * 0.6);
        c = c.lerp(Vec3::new(0.075, 0.085, 0.045), smooth(-0.05, -0.25, blotch) * 0.6);
        c = c.lerp(Vec3::new(0.05, 0.034, 0.022), pore * 0.8);
        let h = 0.004 * ring + 0.005 * pore + 0.003 * blotch + 0.001 * fine;
        (c, h, 0.72 + 0.1 * pore)
    })
}

/// Tree fern trunk: scars of old fronds in a spiral, wrapped in fibres. About 0.7 m.
pub fn bark_fern(s: u32) -> Canvas {
    Canvas::solid(|uv| {
        let warp = tile_fbm(uv, (6, 6), 3, s) * 0.03;
        let q = (uv + warp) * Vec2::new(6.0, 5.0);
        // Two offset lattices make diamonds.
        let d = |o: f32| {
            let f = (q + o) - (q + o).floor() - 0.5;
            f.x.abs() * 1.05 + f.y.abs() * 0.95
        };
        let k = d(0.0).min(d(0.5));
        let scar = smooth(0.36, 0.22, k);
        let rim = smooth(0.10, 0.0, (k - 0.33).abs());
        let hair = tile_fbm(uv + warp, (70, 9), 3, s + 1);
        let mut c = Vec3::new(0.060, 0.036, 0.020) * (1.0 + 1.3 * hair);
        c = c.lerp(Vec3::new(0.105, 0.085, 0.055) * (1.0 + hair * 0.6), scar * 0.7);
        c = c.lerp(Vec3::new(0.02, 0.012, 0.007), rim * 0.5);
        (c, 0.02 * rim - 0.012 * scar + 0.016 * hair, 0.93)
    })
}

/// Cushions of tiny stars. About 0.8 m.
pub fn moss(s: u32) -> Canvas {
    Canvas::solid(|uv| {
        let warp = tile_fbm(uv, (8, 8), 3, s) * 0.05;
        let (a, b, id) = tile_cells(uv + warp, (9, 9), s + 1);
        let cushion = (1.0 - a * a).max(0.0) * smooth(0.0, 0.25, b - a);
        let (t, _, tid) = tile_cells(uv + warp * 0.3, (74, 74), s + 2);
        let star = (1.0 - t * 1.3).max(0.0);
        let mid = tile_fbm(uv, (22, 22), 4, s + 3);
        let h = 0.020 * cushion + 0.0085 * star * (0.6 + tid) + 0.010 * mid;
        let light = (0.25 + 0.45 * cushion + 0.75 * star * (0.5 + tid * 0.8) + 0.7 * mid).max(0.03);
        let old = tile_fbm(uv, (4, 4), 4, s + 4);
        let c = Vec3::new(0.014, 0.023, 0.006)
            .lerp(Vec3::new(0.070, 0.095, 0.018), light.min(1.3))
            .lerp(Vec3::new(0.085, 0.070, 0.026) * light, smooth(0.10, 0.35, old + 0.2 * (id - 0.5)) * 0.55);
        (c, h, 0.95)
    })
}

/// Weathered stone with fractures and lichen. About 2 m.
pub fn rock(s: u32) -> Canvas {
    Canvas::solid(|uv| {
        let warp = Vec2::new(tile_fbm(uv, (4, 4), 4, s), tile_fbm(uv, (4, 4), 4, s + 9)) * 0.12;
        let (a, b, id) = tile_cells(uv + warp, (4, 5), s + 1);
        let crack = smooth(0.05, 0.0, b - a);
        let base = tile_fbm(uv + warp * 0.5, (5, 5), 6, s + 2);
        let layerd = tile_fbm(uv + warp, (3, 18), 4, s + 3);
        let pit = tile_fbm(uv, (60, 60), 3, s + 4);
        let h = 0.05 * base + 0.012 * layerd - 0.02 * crack + 0.006 * pit + 0.012 * id;
        let mut c = Vec3::new(0.125, 0.118, 0.105)
            * (1.0 + 0.9 * base + 0.5 * layerd + 0.5 * pit + 0.25 * (id - 0.5));
        c = c.lerp(Vec3::new(0.10, 0.07, 0.045), smooth(0.05, 0.3, layerd) * 0.4);
        c *= 1.0 - 0.7 * crack;
        let (d, _, lid) = tile_cells(uv + warp * 0.3, (13, 13), s + 5);
        let l = smooth(0.42, 0.30, d + 0.3 * pit) * (lid > 0.62) as u32 as f32;
        c = c.lerp(LICHEN * (0.8 + pit), l * 0.6);
        (c, h, 0.88)
    })
}

/// Rotten wood along v: split fibres, dark and wet, with pale breaks. About 1 m.
pub fn wood(s: u32) -> Canvas {
    Canvas::solid(|uv| {
        let warp = Vec2::new(tile_fbm(uv, (3, 2), 4, s) * 0.08, 0.0);
        let fibre = tile_fbm(uv + warp, (34, 2), 4, s + 1);
        let split = smooth(0.16, 0.0, (tile_fbm(uv + warp, (9, 1), 3, s + 2) * 2.2).abs());
        let block = tile_fbm(uv + warp, (6, 14), 3, s + 3);
        let fine = tile_fbm(uv, (120, 40), 2, s + 4);
        let mut c = Vec3::new(0.095, 0.052, 0.026) * (1.0 + 1.1 * fibre + 0.6 * block + 0.4 * fine);
        c = c.lerp(Vec3::new(0.17, 0.12, 0.07), smooth(0.12, 0.35, fibre + block) * 0.6);
        c = c.lerp(Vec3::new(0.012, 0.008, 0.005), split * 0.85);
        (c, 0.018 * fibre - 0.03 * split + 0.006 * block, 0.88)
    })
}
