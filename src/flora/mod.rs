//! Procedural plants. Everything is built from a seed at startup, on the CPU, with no downloads.
//!
//! `Flora::build` returns one shared vertex and index buffer, two texture arrays and a species
//! list. This module knows nothing about wgpu or about where plants stand.
//!
//! Conventions
//! - Metres, y up, origin where the plant meets the ground (vines: where they are attached). Trunks and roots continue below y = 0
//!   so plants can stand on slopes. Front faces are counter-clockwise.
//! - A mesh has a `solid` index range (bark, rock: opaque, back faces may be culled) and a `cutout`
//!   range (leaves: alpha test at 0.5, two-sided).
//! - Texture layer = `Vertex::wind[3]`. Both arrays use the same layer numbers.
//! - There is no tangent. Build the tangent frame from the screen derivatives of position and uv.

mod arid;
mod giants;
mod ground;
mod leaves;
mod mesh;
mod paint;
mod plants;
mod saved;
mod textures;
mod tree;
pub(crate) mod util;

use bytemuck::{Pod, Zeroable};
use plants::species;
use rayon::prelude::*;
use std::ops::Range;

/// 32 bytes.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
pub struct Vertex {
    /// `Float32x3`
    pub pos: [f32; 3],
    /// `Snorm8x4`. xyz: shading normal, for tree leaves bent towards the outside of the crown.
    /// w: 0..1 how much moss covers the surface (blend towards `layer::MOSS`,
    /// sampled at `uv * layer::MOSS_SCALE`). On leaf layers w is glow instead: the leaf emits
    /// `albedo * tint * w * layer::GLOW`.
    pub normal: [i8; 4],
    /// `Float32x2`. Bark, moss and rock layers repeat; leaf layers stay inside 0..1.
    pub uv: [f32; 2],
    /// `Unorm8x4`. rgb: linear tint, multiply albedo by `rgb * 2`. a: how much sky the point sees.
    pub color: [u8; 4],
    /// `Uint8x4`. x: branch sway 0..255, y: leaf flutter 0..255, z: phase, w: texture layer.
    /// Trunk bend is not stored: it follows from `pos.y / Variant::height`.
    pub wind: [u8; 4],
}

/// RGBA8 texture array with full mip chains: `layers[layer][mip]`, `size >> mip` pixels square.
#[derive(Default)]
pub struct TextureArray {
    pub size: u32,
    pub layers: Vec<Vec<Vec<u8>>>,
}

#[derive(Default)]
pub struct Textures {
    /// `Rgba8UnormSrgb`. rgb albedo, a coverage. Mips keep the coverage of the top level at 0.5.
    pub albedo: TextureArray,
    /// `Rgba8Unorm`. rg: tangent normal xy (0.5 = flat), b: roughness, a: thickness, where 0 lets
    /// all light through the leaf and 1 none. Solid layers have a = 1. Half the size of `albedo`.
    pub detail: TextureArray,
}

#[derive(Clone, Debug, Default)]
pub struct Mesh {
    /// Ranges into `Flora::indices`, which point straight at `Flora::vertices`: the Mac runner's
    /// graphics driver keeps only 16 bits of a draw's base vertex. Either may be empty.
    pub solid: Range<u32>,
    pub cutout: Range<u32>,
}

impl Mesh {
    pub fn triangles(&self) -> u32 {
        (self.solid.len() + self.cutout.len()) as u32 / 3
    }
}

#[derive(Clone, Debug)]
pub struct Lod {
    /// Index into `Flora::meshes`.
    pub mesh: usize,
    /// Suggested distance in metres at which to switch to the next step, for scale 1.
    pub until: f32,
}

#[derive(Clone, Debug)]
pub struct Variant {
    /// Most detailed first, at least three.
    pub lods: Vec<Lod>,
    /// Under the big limbs, where vines and roots can hang. Empty for most plants.
    pub attach: Vec<[f32; 3]>,
    pub height: f32,
    /// Horizontal extent from the origin.
    pub radius: f32,
    /// Where the plant's own light comes from: position and reach in metres.
    pub lamps: Vec<[f32; 4]>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Canopy,
    Midstorey,
    TreeFern,
    Fern,
    Broadleaf,
    /// Man-high thicket.
    Shrub,
    /// Origin at the attach point, hanging down along -y.
    Vine,
    Moss,
    Grass,
    /// Small mixed leaves that hide bare soil, about a metre wide.
    Carpet,
    Log,
    Boulder,
    Accent,
    /// Pale luminous fungi for the darkest places: between roots, beside logs, under rocks.
    Fungus,
    /// Hero pieces up to 30 m long: root arches to walk under (variants 0, 1) and fallen giants
    /// (2, 3), lying along x. Leave room around them.
    Giant,
    /// Origin on the water surface: floating pads (variants 0, 1) and reeds for the shallows (2, 3).
    Water,
    /// A beard of moss for the trees that live in a cloud. Origin at the branch, hanging down along -y.
    Beard,
    /// A rare crimson tree hung with lanterns. One of these can carry a whole picture.
    Beacon,
    /// Dry country: a tall landmark, low scrub, plants that store water, stones no moss grows on, and dry grass.
    Pipes,
    Thorn,
    Keeper,
    Stone,
    Straw,
}

#[derive(Clone, Debug)]
pub struct Species {
    pub name: &'static str,
    pub kind: Kind,
    pub variants: Vec<Variant>,
    /// Largest variant at scale 1.
    pub height: f32,
    pub radius: f32,
    /// Solid core for spacing and collision, 0 if you can walk through it.
    pub trunk_radius: f32,
    /// Random uniform scale range.
    pub scale: [f32; 2],
    /// Steepest ground it accepts, as rise over run.
    pub max_slope: f32,
    /// Preferred `Surface::moisture` range.
    pub moisture: [f32; 2],
    /// Plants per hectare where `Surface::forest` is 1.
    pub density: f32,
    /// 0: evenly spread, 1: only in patches of about `patch` metres.
    pub clumping: f32,
    pub patch: f32,
    /// 0: grows straight up, 1: follows the ground normal.
    pub align: f32,
    /// What one of its lamps casts on a surface a metre away, on the scale where the sun is
    /// `SUN_ILLUMINANCE`. Black if it does not shine.
    pub light: [f32; 3],
}

#[derive(Default)]
pub struct Flora {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub meshes: Vec<Mesh>,
    pub textures: Textures,
    pub species: Vec<Species>,
}


/// Texture layers. Solid ones repeat.
pub mod layer {
    pub const BARK: u32 = 0;
    pub const BARK_SMOOTH: u32 = 1;
    pub const BARK_FERN: u32 = 2;
    pub const MOSS: u32 = 3;
    pub const ROCK: u32 = 4;
    pub const WOOD: u32 = 5;
    pub const SPRAY: u32 = 6;
    pub const CLUMP: u32 = 7;
    pub const SPRAY_FINE: u32 = 8;
    pub const CLUMP_FINE: u32 = 9;
    pub const FROND: u32 = 10;
    pub const PINNA: u32 = 11;
    pub const BROAD: u32 = 12;
    pub const GRASS: u32 = 13;
    pub const VINE: u32 = 14;
    pub const ACCENT: u32 = 15;
    pub const SPRAY_NARROW: u32 = 16;
    pub const CARPET: u32 = 17;
    pub const SPRAY_EMBER: u32 = 18;
    pub const FUNGUS: u32 = 19;
    pub const PAD: u32 = 20;
    pub const COUNT: u32 = 21;
    /// Where moss covers another surface, sample `MOSS` at uv times this.
    pub const MOSS_SCALE: f32 = 2.6;
    /// Radiance of a white leaf whose `normal.w` is 1.
    pub const GLOW: f32 = 2.0;
    /// Layers below this repeat and are opaque.
    pub const FIRST_LEAF: u32 = 6;
}

/// What a plant builder returns: one mesh per level of detail, most detailed first.
struct Built {
    lods: Vec<(mesh::Builder, f32)>,
    attach: Vec<glam::Vec3>,
    lamps: Vec<glam::Vec4>,
}

type Make = fn(seed: u32, variant: u32) -> Built;

impl Flora {
    /// Same seed, same plants.
    pub fn build(seed: u32) -> Flora {
        let mut flora = Flora::default();
        let list = species();
        let jobs: Vec<(usize, u32)> = (list.iter().enumerate())
            .flat_map(|(i, s)| (0..s.2).map(move |v| (i, v)))
            .collect();
        let (textures, built) = rayon::join(
            || textures::build(seed),
            || -> Vec<Built> {
                (jobs.par_iter())
                    .map(|&(i, v)| list[i].1(seed.wrapping_add(v * 101 + i as u32 * 7919), v))
                    .collect()
            },
        );
        flora.textures = textures;
        flora.species = list.into_iter().map(|s| s.0).collect();
        for ((i, _), b) in jobs.into_iter().zip(built) {
            let (lo, hi) = b.lods[0].0.bounds().unwrap_or_default();
            let radius = (b.lods[0].0.verts.iter())
                .fold(0.0f32, |r, v| r.max(v.p.x.hypot(v.p.z)));
            let mut lods = Vec::new();
            for (mesh, until) in &b.lods {
                flora.meshes.push(mesh.finish(&mut flora.vertices, &mut flora.indices));
                lods.push(Lod { mesh: flora.meshes.len() - 1, until: *until });
            }
            let height = if hi.y > 0.5 * -lo.y { hi.y } else { -lo.y };
            let s = &mut flora.species[i];
            s.height = s.height.max(height);
            s.radius = s.radius.max(radius);
            s.variants.push(Variant {
                lods,
                attach: b.attach.iter().map(|p| p.to_array()).collect(),
                height,
                radius,
                lamps: b.lamps.iter().map(|p| p.to_array()).collect(),
            });
        }
        flora
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the renderer relies on: every index lands on a vertex, leaves never sample outside
    /// their picture, and farther levels cost less.
    #[test]
    fn meshes_are_sound_and_repeatable() {
        let f = Flora::build(3);
        assert!(f.vertices.iter().all(|v| v.pos.iter().chain(&v.uv).all(|x| x.is_finite())));
        for s in &f.species {
            for v in &s.variants {
                assert!(v.lods.len() >= 3, "{}", s.name);
                let cost: Vec<u32> = v.lods.iter().map(|l| f.meshes[l.mesh].triangles()).collect();
                assert!(cost.windows(2).all(|w| w[0] > w[1]), "{} {cost:?}", s.name);
                for l in &v.lods {
                    let m = &f.meshes[l.mesh];
                    let at = |i: &u32| &f.vertices[*i as usize];
                    let range = |r: &Range<u32>| &f.indices[r.start as usize..r.end as usize];
                    assert!(range(&m.solid).iter().all(|i| (at(i).wind[3] as u32) < layer::FIRST_LEAF));
                    assert!(range(&m.cutout).iter().map(at).all(|v| {
                        (layer::FIRST_LEAF..layer::COUNT).contains(&(v.wind[3] as u32))
                            && v.uv.iter().all(|u| (-1e-4..=1.0001).contains(u))
                    }), "{}", s.name);
                }
            }
        }
        let g = Flora::build(3);
        assert_eq!(bytemuck::cast_slice::<_, u8>(&f.vertices), bytemuck::cast_slice::<_, u8>(&g.vertices));
    }

    /// Without this, distant crowns thin out until the trees look bare.
    #[test]
    fn leaves_keep_their_coverage_in_small_mips() {
        let t = textures::build(3);
        for l in layer::FIRST_LEAF..layer::COUNT {
            let share = |m: &Vec<u8>| {
                m.chunks(4).filter(|p| p[3] >= 128).count() as f32 / (m.len() / 4) as f32
            };
            let mips = &t.albedo.layers[l as usize];
            for m in &mips[1..7] {
                let (a, b) = (share(&mips[0]), share(m));
                assert!((a - b).abs() < 0.04, "layer {l}: {a} became {b}");
            }
        }
    }
}
