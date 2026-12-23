//! Draws without a window and writes PNGs. Rough stand-in: named shots only.

use std::path::PathBuf;
use std::sync::Arc;

use crate::gpu::Gpu;
use crate::planet::Planet;
use crate::renderer::Renderer;
use crate::trip;

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

pub fn run(args: &[String]) {
    let mut out = PathBuf::from("captures");
    let mut size = (1280, 720);
    let mut shots: Vec<String> = Vec::new();
    let mut args = args.iter();
    while let Some(a) = args.next() {
        let mut value = || args.next().unwrap_or_else(|| panic!("{a} needs a value")).clone();
        match a.as_str() {
            "--out" => out = value().into(),
            "--shot" => shots.push(value()),
            "--size" => {
                let v = value();
                let (w, h) = v.split_once('x').expect("--size looks like 1280x720");
                size = (w.parse().unwrap(), h.parse().unwrap());
            }
            other => panic!("unknown option {other}"),
        }
    }
    if shots.is_empty() {
        shots = trip::SHOTS.map(String::from).to_vec();
    }
    std::fs::create_dir_all(&out).expect("could not create the output folder");
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let gpu = Gpu::new(&instance, None);
    let planet = Arc::new(Planet::new(1));
    let mut renderer = Renderer::new(&gpu, planet.clone(), size, FORMAT);
    for name in shots {
        let view = trip::shot(&planet, &name).unwrap_or_else(|| panic!("no shot called {name}"));
        let start = std::time::Instant::now();
        while !renderer.stream(&gpu, &view) {}
        let loaded = start.elapsed();
        let image = render_image(&gpu, &mut renderer, &view, size);
        image.save(out.join(format!("{name}.png"))).expect("could not write the picture");
        println!("{name}: loaded in {loaded:.1?}, drawn in {:.1?}", start.elapsed() - loaded);
    }
}

pub fn render_image(gpu: &Gpu, renderer: &mut Renderer, view: &crate::view::View, size: (u32, u32)) -> image::RgbaImage {
    let extent = wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 };
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("capture"),
        size: extent,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    renderer.render(gpu, view, &texture.create_view(&Default::default()));
    let stride = (size.0 * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("readback"),
        size: (stride * size.1) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(stride), rows_per_image: None },
        },
        extent,
    );
    gpu.queue.submit([encoder.finish()]);
    buffer.map_async(wgpu::MapMode::Read, .., |r| r.expect("could not read the picture back"));
    gpu.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    let data = buffer.get_mapped_range(..).unwrap();
    let pixels = data.chunks(stride as usize).flat_map(|r| &r[..size.0 as usize * 4]).copied().collect();
    image::RgbaImage::from_raw(size.0, size.1, pixels).unwrap()
}
