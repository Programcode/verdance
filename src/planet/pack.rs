//! Packs the grids small enough to ship. Heights need centimetres, not all 32 bits: each value becomes whole steps, and only
//! its difference from what its neighbours suggest is kept, squeezed with zlib.

use flate2::{Compression, read::ZlibDecoder, write::ZlibEncoder};
use rayon::prelude::*;
use std::io::{Read, Write};

/// A run of values in rows of `width`, kept to the nearest `step`.
#[derive(Clone, Copy)]
pub struct Layer {
    pub width: usize,
    pub rows: usize,
    pub step: f32,
}

/// Rows packed together. Blocks do not need each other, so all cores can work at once.
const BLOCK: usize = 128;

fn blocks(layers: &[Layer]) -> Vec<(Layer, usize)> {
    layers.iter().flat_map(|&l| (0..l.rows).step_by(BLOCK).map(move |y| (l, l.width * BLOCK.min(l.rows - y)))).collect()
}

/// Cuts `data` into the blocks' own pieces.
fn pieces<'a>(mut data: &'a mut [f32], blocks: &[(Layer, usize)]) -> Vec<(Layer, &'a mut [f32])> {
    let mut out = Vec::with_capacity(blocks.len());
    for &(layer, len) in blocks {
        let (piece, rest) = data.split_at_mut(len);
        out.push((layer, piece));
        data = rest;
    }
    out
}

/// Rounds every value to what packing keeps, so a planet made here and one read back are the same to the last bit.
pub fn round(data: &mut [f32], layers: &[Layer]) {
    pieces(data, &blocks(layers)).into_par_iter().for_each(|(l, piece)| piece.iter_mut().for_each(|v| *v = (*v / l.step).round() * l.step));
}

/// What the cells to the left, below and between them suggest for this one.
fn guess(done: &[i32], i: usize, width: usize) -> i32 {
    match (i % width, i / width) {
        (0, 0) => 0,
        (_, 0) => done[i - 1],
        (0, _) => done[i - width],
        _ => done[i - 1] + done[i - width] - done[i - width - 1],
    }
}

pub fn pack(data: &mut [f32], layers: &[Layer]) -> Vec<u8> {
    let packed: Vec<Vec<u8>> = pieces(data, &blocks(layers))
        .into_par_iter()
        .map(|(l, piece)| {
            let whole: Vec<i32> = piece.iter().map(|v| (v / l.step).round() as i32).collect();
            // The low bytes of all values first, then the middle ones, then the high ones, which are nearly all 0.
            let mut bytes = vec![0u8; whole.len() * 3];
            for (i, v) in whole.iter().enumerate() {
                let off = v - guess(&whole, i, l.width);
                let off = ((off << 1) ^ (off >> 31)) as u32;
                assert!(off < 1 << 24, "a step of the planet too tall to pack");
                for b in 0..3 {
                    bytes[b * whole.len() + i] = (off >> (8 * b)) as u8;
                }
            }
            let mut z = ZlibEncoder::new(Vec::new(), Compression::new(6));
            z.write_all(&bytes).unwrap();
            z.finish().unwrap()
        })
        .collect();
    packed.iter().flat_map(|p| (p.len() as u32).to_le_bytes()).chain(packed.iter().flatten().copied()).collect()
}

/// Nothing if the bytes are damaged or cut short.
pub fn unpack(mut bytes: &[u8], layers: &[Layer]) -> Option<Vec<f32>> {
    let blocks = blocks(layers);
    let mut data = vec![0.0f32; blocks.iter().map(|b| b.1).sum()];
    let lengths: Vec<usize> = bytes.split_off(..blocks.len() * 4)?.chunks_exact(4).map(|l| u32::from_le_bytes(l.try_into().unwrap()) as usize).collect();
    let packed: Vec<&[u8]> = lengths.into_iter().map(|l| bytes.split_off(..l)).collect::<Option<_>>()?;
    if !bytes.is_empty() {
        return None;
    }
    pieces(&mut data, &blocks).into_par_iter().zip(packed).try_for_each(|((l, piece), packed)| {
        let n = piece.len();
        let mut bytes = Vec::with_capacity(n * 3 + 1);
        ZlibDecoder::new(packed).read_to_end(&mut bytes).ok()?;
        let (low, middle, high) = (bytes.get(..n)?, bytes.get(n..2 * n)?, bytes.get(2 * n..3 * n)?);
        let mut whole = vec![0i32; n];
        for i in 0..n {
            let off = low[i] as u32 | (middle[i] as u32) << 8 | (high[i] as u32) << 16;
            whole[i] = guess(&whole, i, l.width).wrapping_add((off >> 1) as i32 ^ -((off & 1) as i32));
            piece[i] = whole[i] as f32 * l.step;
        }
        Some(())
    })?;
    Some(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shipped_planet_is_the_one_that_was_shaped() {
        let layers = [Layer { width: 300, rows: 200, step: 0.125 }, Layer { width: 64, rows: 6 * 64, step: 1.0 / 512.0 }];
        let mut data: Vec<f32> = (0..300 * 200 + 64 * 6 * 64).map(|i| ((i as f32 * 0.37).sin() * 500.0) * ((i % 7) as f32 - 3.0)).collect();
        round(&mut data, &layers);
        let packed = pack(&mut data, &layers);
        assert!(unpack(&packed, &layers).unwrap() == data);
        // A broken download must be noticed, not flown over.
        assert!(unpack(&packed[..packed.len() - 1], &layers).is_none());
        let mut broken = packed.clone();
        broken[packed.len() / 2] ^= 4;
        assert!(unpack(&broken, &layers).is_none());
    }
}
