//! How much cloud there is at a place, for whoever is not on the graphics card. The weather is painted there once at the
//! start, see clouds_weather.wgsl. Smaller copies of the same maps come back here a moment later.

use std::sync::{Arc, OnceLock};

use glam::{DVec2, DVec3, dvec2};

use crate::clouds::SITE_REACH;
use crate::gpu::Gpu;
use crate::planet::{PLANET_RADIUS, Site, east_north_up};
use crate::storm;

/// Which copy of each map comes back, and how many texels it has along a side: the globe, the landmark's, the storm's.
const COPIES: [(u32, u32); 3] = [(2, 256), (1, 1024), (1, 512)];

pub struct Weather {
    site: [DVec3; 3],
    storm: [DVec3; 3],
    /// Cover, height, thin high cloud and raggedness for each texel, a map at a time. Empty until it has arrived.
    maps: [OnceLock<Vec<[u8; 4]>>; 3],
}

fn smooth(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The weather without a game around it. None without a graphics card, or a program that stands in for one.
pub fn now(site: &Site) -> Option<Arc<Weather>> {
    let instance = crate::gpu::instance();
    pollster::block_on(instance.request_adapter(&Default::default())).ok()?;
    let gpu = Gpu::new(&instance, None);
    let (_, weather) = crate::clouds::paint_weather(&gpu, site);
    gpu.device.poll(wgpu::PollType::wait_indefinitely()).ok()?;
    Some(weather)
}

impl Weather {
    /// Hand in what paints the maps, and have copies sent back once that is done. Nobody waits for them.
    pub fn read(gpu: &Gpu, mut encoder: wgpu::CommandEncoder, maps: &[wgpu::Texture; 3], site: &Site) -> Arc<Self> {
        let axes = |dir: DVec3| {
            let (east, north, up) = east_north_up(dir);
            [up, east, north]
        };
        let weather = Arc::new(Self { site: axes(site.landmark), storm: axes(storm::middle()), maps: Default::default() });
        let copies: Vec<_> = (maps.iter().zip(COPIES))
            .map(|(map, (level, size))| {
                let layers = map.depth_or_array_layers();
                let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("weather copy"),
                    size: (size * size * 4 * layers) as u64,
                    usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                    mapped_at_creation: false,
                });
                encoder.copy_texture_to_buffer(
                    wgpu::TexelCopyTextureInfo { mip_level: level, ..map.as_image_copy() },
                    wgpu::TexelCopyBufferInfo { buffer: &buffer, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(size * 4), rows_per_image: Some(size) } },
                    wgpu::Extent3d { width: size, height: size, depth_or_array_layers: layers },
                );
                buffer
            })
            .collect();
        gpu.queue.submit([encoder.finish()]);
        for (i, buffer) in copies.into_iter().enumerate() {
            let (weather, whole) = (weather.clone(), buffer.clone());
            buffer.slice(..).map_async(wgpu::MapMode::Read, move |ready| {
                if ready.is_ok()
                    && let Ok(bytes) = whole.slice(..).get_mapped_range()
                {
                    weather.maps[i].set(bytemuck::cast_slice(&bytes).to_vec()).ok();
                }
            });
        }
        weather
    }

    /// Cover and height of the clouds over a place given by its direction, and whether that is the great storm's.
    fn over(&self, dir: DVec3) -> Option<([f64; 4], f64)> {
        let flat = |axes: &[DVec3; 3], reach: f64| dvec2(dir.dot(axes[1]), dir.dot(axes[2])) * PLANET_RADIUS / reach;
        let inside = |p: DVec2| p.x.abs().max(p.y.abs()) < 0.9;
        let near = flat(&self.site, SITE_REACH);
        if dir.dot(self.site[0]) > 0.9 && inside(near) {
            return Some((self.texel(1, 0, near * 0.5 + 0.5)?, 0.0));
        }
        let near = flat(&self.storm, storm::REACH);
        if dir.dot(self.storm[0]) > 0.998 && inside(near) {
            return Some((self.texel(2, 0, near * 0.5 + 0.5)?, 1.0));
        }
        // The faces of a cube map, as every graphics card has them.
        let a = dir.abs();
        let (face, s, t, m) = if a.x >= a.y && a.x >= a.z {
            if dir.x > 0.0 { (0, -dir.z, -dir.y, a.x) } else { (1, dir.z, -dir.y, a.x) }
        } else if a.y >= a.z {
            if dir.y > 0.0 { (2, dir.x, dir.z, a.y) } else { (3, dir.x, -dir.z, a.y) }
        } else if dir.z > 0.0 {
            (4, dir.x, -dir.y, a.z)
        } else {
            (5, -dir.x, -dir.y, a.z)
        };
        Some((self.texel(0, face, dvec2(s, t) / m * 0.5 + 0.5)?, 0.0))
    }

    /// Between the four texels around a place on a map, 0 to 1 along each side.
    fn texel(&self, map: usize, layer: usize, at: DVec2) -> Option<[f64; 4]> {
        let (size, texels) = (COPIES[map].1 as usize, self.maps[map].get()?);
        let p = (at * size as f64 - 0.5).clamp(DVec2::ZERO, DVec2::splat(size as f64 - 1.001));
        let (x, y, f) = (p.x as usize, p.y as usize, p.fract());
        let get = |x: usize, y: usize, c: usize| texels[layer * size * size + y * size + x][c] as f64 / 255.0;
        Some(std::array::from_fn(|c| {
            let row = |y: usize| get(x, y, c) + (get(x + 1, y, c) - get(x, y, c)) * f.x;
            row(y) + (row(y + 1) - row(y)) * f.y
        }))
    }

    /// 0 in clear air to 1 deep in a cloud. The layer is the one `envelope` in clouds_field.wgsl gives. Single billows are
    /// too fine for this.
    pub fn thick(&self, eye: DVec3) -> f64 {
        let high = eye.length() - PLANET_RADIUS;
        if !(1_000.0..14_000.0).contains(&high) {
            return 0.0;
        }
        let Some(([cover, heap, _, ragged], stormy)) = self.over(eye.normalize()) else { return 0.0 };
        let base = 1_450.0 + 250.0 * ragged;
        let top = base + 550.0 + 1_950.0 * smooth(0.1, 0.65, heap) + 4_600.0 * smooth(0.62, 1.0, heap) + 3_600.0 * smooth(0.86, 1.0, heap);
        let base = base + stormy * 900.0 * ragged;
        let y = (high - base) / (top - base);
        if !(0.0..1.0).contains(&y) {
            return 0.0;
        }
        let there = cover * smooth(0.0, 0.09, y) * (1.0 - y * y).sqrt();
        smooth(0.25, 0.75, there)
    }
}
