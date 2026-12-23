//! The species list.

use super::mesh::*;
use super::util::*;
use super::*;
use glam::Vec3;

/// Species data, builder and number of variants.
pub(super) fn species() -> Vec<(Species, Make, u32)> {
    let base = |name, kind| Species {
        name,
        kind,
        variants: Vec::new(),
        height: 0.0,
        radius: 0.0,
        trunk_radius: 0.0,
        scale: [0.8, 1.2],
        max_slope: 1.0,
        moisture: [0.0, 1.0],
        density: 100.0,
        clumping: 0.3,
        patch: 20.0,
        align: 0.0,
    };
    vec![
        (
            Species {
                trunk_radius: 1.6,
                scale: [0.85, 1.1],
                max_slope: 0.7,
                density: 26.0,
                clumping: 0.15,
                patch: 90.0,
                ..base("finroot", Kind::Canopy)
            },
            stand_in::<45, 12>,
            3,
        ),
        (
            Species {
                trunk_radius: 0.35,
                max_slope: 0.9,
                density: 90.0,
                clumping: 0.35,
                patch: 45.0,
                ..base("lacewood", Kind::Midstorey)
            },
            stand_in::<17, 5>,
            3,
        ),
        (
            Species {
                trunk_radius: 0.22,
                max_slope: 0.9,
                moisture: [0.45, 1.0],
                density: 70.0,
                clumping: 0.6,
                patch: 30.0,
                ..base("tree fern", Kind::TreeFern)
            },
            stand_in::<6, 3>,
            3,
        ),
        (
            Species {
                max_slope: 1.4,
                moisture: [0.3, 1.0],
                density: 2600.0,
                clumping: 0.5,
                patch: 9.0,
                align: 0.4,
                ..base("sword fern", Kind::Fern)
            },
            stand_in::<1, 1>,
            4,
        ),
        (
            Species {
                max_slope: 1.0,
                moisture: [0.4, 1.0],
                density: 1300.0,
                clumping: 0.65,
                patch: 12.0,
                align: 0.2,
                ..base("elephant leaf", Kind::Broadleaf)
            },
            stand_in::<2, 1>,
            4,
        ),
        (
            Species {
                density: 0.0,
                ..base("hanging vine", Kind::Vine)
            },
            stand_in_vine,
            4,
        ),
        (
            Species {
                max_slope: 2.0,
                moisture: [0.4, 1.0],
                density: 2200.0,
                clumping: 0.6,
                patch: 6.0,
                align: 1.0,
                ..base("moss clump", Kind::Moss)
            },
            stand_in::<0, 1>,
            3,
        ),
        (
            Species {
                max_slope: 1.2,
                density: 9000.0,
                clumping: 0.5,
                patch: 14.0,
                align: 0.5,
                ..base("forest grass", Kind::Grass)
            },
            stand_in::<0, 1>,
            4,
        ),
        (
            Species {
                trunk_radius: 0.5,
                max_slope: 0.5,
                density: 14.0,
                clumping: 0.2,
                patch: 40.0,
                align: 1.0,
                ..base("fallen log", Kind::Log)
            },
            stand_in::<1, 4>,
            3,
        ),
        (
            Species {
                trunk_radius: 0.9,
                scale: [0.4, 1.8],
                max_slope: 2.0,
                density: 45.0,
                clumping: 0.6,
                patch: 35.0,
                align: 0.7,
                ..base("mossy boulder", Kind::Boulder)
            },
            stand_in::<2, 2>,
            4,
        ),
        (
            Species {
                max_slope: 1.0,
                moisture: [0.35, 1.0],
                density: 160.0,
                clumping: 0.85,
                patch: 16.0,
                align: 0.2,
                ..base("ember crown", Kind::Accent)
            },
            stand_in::<1, 1>,
            3,
        ),
    ]
}

/// Rough shapes with the right size, until the real plant exists.
fn stand_in<const H: u32, const R: u32>(seed: u32) -> Built {
    let mut rng = Rng::new(seed, 1);
    let (h, r) = (H.max(1) as f32 * if H == 0 { 0.3 } else { 1.0 }, R as f32 * 0.8);
    let tree = H >= 6;
    let mut lods = Vec::new();
    for (k, count) in [160, 50, 14].into_iter().enumerate() {
        let mut b = Builder::default();
        if tree {
            let path: Vec<Knot> = (0..8)
                .map(|i| Knot {
                    p: Vec3::Y * (i as f32 / 7.0 * h * 0.85 - 1.0),
                    r: h * 0.03 * (1.2 - i as f32 / 7.0),
                    sway: 0.0,
                })
                .collect();
            b.tube(&path, 10 >> k, layer::BARK, 2.0, 0.0, |_| {});
        }
        for i in 0..count {
            let a = i as f32 * 2.4;
            let q = (i as f32 + 0.5) / count as f32;
            let out = around(a) * r * q.sqrt();
            let y = if tree { h * (0.72 + 0.25 * (1.0 - q)) } else { 0.0 };
            let size = (if tree { r * 0.35 } else { h * 0.7 }) * (1.0 + k as f32 * 0.7);
            let p = out * if tree { 1.0 } else { 0.4 } + Vec3::Y * y;
            let d = (around(a) + Vec3::Y * 0.6 + rng.dir() * 0.3).normalize();
            let phase = rng.f();
            b.ribbon(
                &[p, p + d * size],
                perp(d),
                |_| size * 0.4,
                0.0,
                FULL,
                1,
                |v, t, _| {
                    v.layer = if tree { layer::SPRAY } else { layer::BROAD };
                    v.flutter = t;
                    v.sway = 0.3 + 0.4 * t;
                    v.phase = phase;
                },
            );
        }
        lods.push((b, h * [2.0, 6.0, 18.0][k]));
    }
    let attach = if H >= 30 {
        (0..6).map(|i| around(i as f32) * r * 0.5 + Vec3::Y * h * 0.7).collect()
    } else {
        Vec::new()
    };
    Built { lods, attach }
}

fn stand_in_vine(seed: u32) -> Built {
    let mut rng = Rng::new(seed, 2);
    let len = rng.range(8.0, 22.0);
    let lods = [24usize, 10, 4]
        .into_iter()
        .map(|n| {
            let path: Vec<Knot> = (0..=n)
                .map(|i| {
                    let t = i as f32 / n as f32;
                    Knot {
                        p: Vec3::new((t * 5.0).sin() * 0.2, -t * len, (t * 4.0).cos() * 0.2),
                        r: 0.025,
                        sway: t,
                    }
                })
                .collect();
            let mut b = Builder::default();
            b.tube(&path, 3, layer::BARK_SMOOTH, 0.5, 0.3, |_| {});
            (b, 40.0)
        })
        .collect();
    Built { lods, attach: Vec::new() }
}
