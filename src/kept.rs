//! Textures the graphics card paints the same at every start, kept on disk after the first.

use crate::gpu::Gpu;
use crate::planet::cache;
use crate::session::timed;

/// Bytes in a texel. Nothing with more is kept yet.
const TEXEL: u32 = 4;

/// One size of one texture.
struct Level<'a> {
    texture: &'a wgpu::Texture,
    mip: u32,
    size: wgpu::Extent3d,
}

impl Level<'_> {
    fn place(&self) -> wgpu::TexelCopyTextureInfo<'_> {
        wgpu::TexelCopyTextureInfo { mip_level: self.mip, ..self.texture.as_image_copy() }
    }

    fn row(&self) -> usize {
        (self.size.width * TEXEL) as usize
    }

    fn rows(&self) -> usize {
        (self.size.height * self.size.depth_or_array_layers) as usize
    }

    /// Rows are further apart when the card hands them back.
    fn step(&self) -> usize {
        self.row().next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as usize)
    }

    fn layout(&self, offset: usize, step: usize) -> wgpu::TexelCopyBufferLayout {
        wgpu::TexelCopyBufferLayout { offset: offset as u64, bytes_per_row: Some(step as u32), rows_per_image: Some(self.size.height) }
    }
}

/// Fill `textures` from the file an earlier start kept, or with `paint`, and then keep what it painted. They have to allow
/// copies both ways. A change to any of `code` paints anew.
pub fn painted(gpu: &Gpu, what: &str, code: &[&str], textures: &[&wgpu::Texture], paint: impl FnOnce()) {
    let levels: Vec<Level<'_>> = (textures.iter())
        .flat_map(|t| {
            assert_eq!(t.format().block_copy_size(None), Some(TEXEL));
            (0..t.mip_level_count()).map(|mip| Level { texture: t, mip, size: t.size().mip_level_size(mip, t.dimension()) })
        })
        .collect();
    let name = cache::name(what, 1, code);
    let long = levels.iter().map(|l| l.row() * l.rows()).sum();
    if let Some((bytes, _)) = timed(&format!("reading the {what}"), || cache::find(&name, |file| cache::unseal(file, long))) {
        let mut bytes = &bytes[..];
        for l in &levels {
            let (data, rest) = bytes.split_at(l.row() * l.rows());
            gpu.queue.write_texture(l.place(), data, l.layout(0, l.row()), l.size);
            bytes = rest;
        }
        return;
    }
    paint();
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("to keep"),
        size: levels.iter().map(|l| l.step() * l.rows()).sum::<usize>() as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    let mut offset = 0;
    for l in &levels {
        let to = wgpu::TexelCopyBufferInfo { buffer: &buffer, layout: l.layout(offset, l.step()) };
        encoder.copy_texture_to_buffer(l.place(), to, l.size);
        offset += l.step() * l.rows();
    }
    gpu.queue.submit([encoder.finish()]);
    let shapes: Vec<_> = levels.iter().map(|l| (l.row(), l.step(), l.rows())).collect();
    let (what, own) = (what.to_string(), buffer.clone());
    buffer.map_async(wgpu::MapMode::Read, .., move |done| {
        if done.is_err() {
            return;
        }
        std::thread::spawn(move || {
            let Ok(data) = own.get_mapped_range(..) else { return };
            let (mut bytes, mut data) = (Vec::with_capacity(long + 4), &data[..]);
            for (row, step, rows) in shapes {
                let (level, rest) = data.split_at(step * rows);
                level.chunks_exact(step).for_each(|line| bytes.extend_from_slice(&line[..row]));
                data = rest;
            }
            cache::replace(&what, &name, &cache::seal(bytes));
        });
    });
}
