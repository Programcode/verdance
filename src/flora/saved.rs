//! Packs finished plants into a file, because painting their leaves takes seconds and reading them back does not.
//! It holds every byte as it was. The packaged game brings one along.

use super::{Flora, Lod, Mesh, TextureArray, Variant, Vertex, layer, plants, textures::SIZE};
use crate::planet::cache;
use bytemuck::Zeroable;
use flate2::{Compression, read::ZlibDecoder, write::ZlibEncoder};
use rayon::prelude::*;
use std::io::{Read, Write};

/// The code that makes the plants. A change to any of it makes new ones.
const CODE: &[&str] = &[
    include_str!("arid.rs"),
    include_str!("giants.rs"),
    include_str!("ground.rs"),
    include_str!("leaves.rs"),
    include_str!("mesh.rs"),
    include_str!("mod.rs"),
    include_str!("paint.rs"),
    include_str!("plants.rs"),
    include_str!("saved.rs"),
    include_str!("textures.rs"),
    include_str!("tree.rs"),
    include_str!("util.rs"),
];

impl Flora {
    /// The plants the game came with or an earlier run saved, and whether they came with it.
    pub fn load(seed: u32) -> Option<(Flora, bool)> {
        cache::find(&cache::name("plants", seed, CODE), unpack)
    }

    /// Save these for the next run, in place of older ones.
    pub fn save(mut self, seed: u32) {
        let Some(folder) = cache::folder() else { return };
        for old in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
            if old.file_name().to_string_lossy().starts_with("plants-") {
                let _ = std::fs::remove_file(old.path());
            }
        }
        if let Err(e) = cache::write(&folder.join(cache::name("plants", seed, CODE)), &pack(&mut self)) {
            eprintln!("could not keep the plants: {e}");
        }
    }
}

/// Bytes in records of `size`, in rows of `width` records.
struct Block<'a> {
    bytes: &'a mut [u8],
    size: usize,
    width: usize,
}

/// The bulk of the plants. Blocks do not need each other, so all cores can work at once.
fn blocks(f: &mut Flora) -> Vec<Block<'_>> {
    const LONG: usize = 1 << 16;
    let mut out = Vec::new();
    for v in f.vertices.chunks_mut(LONG) {
        out.push(Block { size: size_of::<Vertex>(), width: LONG, bytes: bytemuck::cast_slice_mut(v) });
    }
    for i in f.indices.chunks_mut(LONG * 8) {
        out.push(Block { size: 4, width: LONG * 8, bytes: bytemuck::cast_slice_mut(i) });
    }
    for array in [&mut f.textures.albedo, &mut f.textures.detail] {
        let size = array.size as usize;
        for mips in &mut array.layers {
            out.extend(mips.iter_mut().enumerate().map(|(m, bytes)| Block { size: 4, width: size >> m, bytes }));
        }
    }
    out
}

impl Block<'_> {
    /// Goes through the bytes, the first ones of all records and then the second ones, and so on. `change` gets each with
    /// what the ones to the left, below and between them suggest for it.
    fn walk(self, mut change: impl FnMut(&mut u8, u8) -> u8) {
        let row = self.width * self.size;
        let mut below = vec![0u8; self.width];
        for first in 0..self.size {
            below.fill(0);
            for line in self.bytes.chunks_mut(row) {
                let (mut left, mut corner) = (0, 0);
                for (v, below) in line[first..].iter_mut().step_by(self.size).zip(&mut below) {
                    let guess = (left + *below as i32 - corner).clamp(0, 255) as u8;
                    corner = *below as i32;
                    *below = change(v, guess);
                    left = *below as i32;
                }
            }
        }
    }
}

fn squeeze(bytes: &[u8]) -> Vec<u8> {
    let mut z = ZlibEncoder::new(Vec::new(), Compression::new(6));
    z.write_all(bytes).unwrap();
    z.finish().unwrap()
}

/// Notices damage by the checksum zlib adds.
fn swell(packed: &[u8]) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    ZlibDecoder::new(packed).read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

/// The outline and then the blocks it tells of, each behind its length.
fn pack(f: &mut Flora) -> Vec<u8> {
    let outline = squeeze(bytemuck::cast_slice(&outline(f)));
    let packed: Vec<Vec<u8>> = (blocks(f).into_par_iter())
        .map(|b| {
            let mut apart = Vec::with_capacity(b.bytes.len());
            b.walk(|v, guess| {
                apart.push(v.wrapping_sub(guess));
                *v
            });
            squeeze(&apart)
        })
        .collect();
    let mut file = Vec::new();
    for part in [&outline].into_iter().chain(&packed) {
        file.extend((part.len() as u32).to_le_bytes());
        file.extend(part);
    }
    file
}

/// Nothing if the bytes are damaged or cut short.
fn unpack(mut bytes: &[u8]) -> Option<Flora> {
    let mut part = || {
        let len = bytes.split_off(..4)?.try_into().unwrap();
        bytes.split_off(..u32::from_le_bytes(len) as usize)
    };
    let outline = swell(part()?)?;
    let mut f = from_outline(outline.chunks_exact(4).map(|w| u32::from_le_bytes(w.try_into().unwrap())).collect());
    let blocks = blocks(&mut f);
    let packed: Vec<&[u8]> = blocks.iter().map(|_| part()).collect::<Option<_>>()?;
    if !bytes.is_empty() {
        return None;
    }
    blocks.into_par_iter().zip(packed).try_for_each(|(b, packed)| {
        let apart = swell(packed)?;
        if apart.len() != b.bytes.len() {
            return None;
        }
        let mut apart = apart.into_iter();
        b.walk(|v, guess| {
            *v = apart.next().unwrap_or(0).wrapping_add(guess);
            *v
        });
        Some(())
    })?;
    Some(f)
}

/// Everything but the bulk, as 32-bit words. What `species` says stays in the code.
fn outline(f: &Flora) -> Vec<u32> {
    let mut w = vec![f.vertices.len() as u32, f.indices.len() as u32, f.meshes.len() as u32];
    for m in &f.meshes {
        w.extend([m.solid.start, m.solid.end, m.cutout.start, m.cutout.end]);
    }
    for s in &f.species {
        w.extend([s.height.to_bits(), s.radius.to_bits(), s.variants.len() as u32]);
        for v in &s.variants {
            w.extend([v.height.to_bits(), v.radius.to_bits()]);
            w.extend([v.lods.len(), v.attach.len(), v.lamps.len()].map(|n| n as u32));
            w.extend(v.lods.iter().flat_map(|l| [l.mesh as u32, l.until.to_bits()]));
            w.extend(v.attach.iter().flatten().chain(v.lamps.iter().flatten()).map(|x| x.to_bits()));
        }
    }
    w
}

/// The plants with room for the bulk.
fn from_outline(words: Vec<u32>) -> Flora {
    let mut f = Flora { species: plants::species().into_iter().map(|s| s.0).collect(), ..Default::default() };
    let mut words = words.into_iter();
    let mut int = || words.next().unwrap_or(0);
    let (vertices, indices, meshes) = (int(), int(), int());
    f.meshes = (0..meshes).map(|_| Mesh { solid: int()..int(), cutout: int()..int() }).collect();
    let mut real = || f32::from_bits(int());
    for s in &mut f.species {
        (s.height, s.radius) = (real(), real());
        for _ in 0..real().to_bits() {
            let (height, radius) = (real(), real());
            let [lods, attach, lamps] = [real().to_bits(), real().to_bits(), real().to_bits()];
            s.variants.push(Variant {
                lods: (0..lods).map(|_| Lod { mesh: real().to_bits() as usize, until: real() }).collect(),
                attach: (0..attach).map(|_| [real(), real(), real()]).collect(),
                height,
                radius,
                lamps: (0..lamps).map(|_| [real(), real(), real(), real()]).collect(),
            });
        }
    }
    f.vertices = vec![Vertex::zeroed(); vertices as usize];
    f.indices = vec![0; indices as usize];
    let array = |size: usize| TextureArray {
        size: size as u32,
        layers: (0..layer::COUNT).map(|_| (0..=size.ilog2()).map(|m| vec![0; (size >> m).pow(2) * 4]).collect()).collect(),
    };
    f.textures.albedo = array(SIZE);
    f.textures.detail = array(SIZE / 2);
    f
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plants_come_back_as_they_were() {
        let mut f = Flora::build(3);
        let mut file = pack(&mut f);
        let g = unpack(&file).unwrap();
        assert_eq!(format!("{:?} {:?}", f.meshes, f.species), format!("{:?} {:?}", g.meshes, g.species));
        assert!(f.indices == g.indices && f.textures.albedo.layers == g.textures.albedo.layers && f.textures.detail.layers == g.textures.detail.layers);
        assert_eq!(bytemuck::cast_slice::<_, u8>(&f.vertices), bytemuck::cast_slice::<_, u8>(&g.vertices));
        // A broken download must be noticed.
        assert!(unpack(&file[..file.len() - 1]).is_none());
        for at in [2, 9, 40, file.len() / 2] {
            file[at] ^= 4;
            assert!(unpack(&file).is_none(), "damage at {at}");
            file[at] ^= 4;
        }
    }
}
