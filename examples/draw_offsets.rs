//! Does this graphics driver honour the offsets a draw can carry? Prints a table.
//! Every vertex and instance holds its own number, and each case draws the numbers it was given.

use verdance::gpu::Gpu;
use wgpu::util::DeviceExt;

const SHADER: &str = "
struct Out { @builtin(position) clip: vec4f, @location(0) @interpolate(flat) seen: vec4u };
@vertex fn vs(@location(0) v: u32, @location(1) i: u32, @builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> Out {
    let c = v % 3u;
    let p = vec2f(f32((c << 1u) & 2u), f32(c & 2u)) * 2.0 - 1.0;
    // Which triangle this vertex belongs to, by the buffer and by the built-in.
    return Out(vec4f(p, 0.0, 1.0), vec4u(v / 3u, i, vi / 3u, ii));
}
@fragment fn fs(o: Out) -> @location(0) vec4u { return o.seen; }";

fn main() {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let gpu = Gpu::new(&instance, None);
    let device = &gpu.device;
    println!("missing: {:?}", wgpu::DownlevelFlags::all() - gpu.adapter.get_downlevel_capabilities().flags);
    println!("indirect first instance: {}", gpu.adapter.features().contains(wgpu::Features::INDIRECT_FIRST_INSTANCE));
    println!("timestamps: {:?}", gpu.adapter.features() & (wgpu::Features::TIMESTAMP_QUERY | wgpu::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS));
    let numbers: Vec<u32> = (0..300_000).collect();
    let buffer = |contents: &[u8], usage| device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: None, contents, usage });
    let vertices = buffer(bytemuck::cast_slice(&numbers), wgpu::BufferUsages::VERTEX);
    let short = buffer(bytemuck::cast_slice(&[0u16, 1, 2, 0]), wgpu::BufferUsages::INDEX);
    let long = buffer(bytemuck::cast_slice(&[0u32, 1, 2]), wgpu::BufferUsages::INDEX);
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: None, source: wgpu::ShaderSource::Wgsl(SHADER.into()) });
    let layout = |step_mode, attributes| Some(wgpu::VertexBufferLayout { array_stride: 4, step_mode, attributes });
    let format = wgpu::TextureFormat::Rgba32Uint;
    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: None,
        layout: None,
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs"),
            compilation_options: Default::default(),
            buffers: &[
                layout(wgpu::VertexStepMode::Vertex, &wgpu::vertex_attr_array![0 => Uint32]),
                layout(wgpu::VertexStepMode::Instance, &wgpu::vertex_attr_array![1 => Uint32]),
            ],
        },
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState { module: &module, entry_point: Some("fs"), compilation_options: Default::default(), targets: &[Some(format.into())] }),
        multiview_mask: None,
        cache: None,
    });
    println!("{:<44} {:>22} {:>26}", "draw", "want triangle, instance", "got, then the built-ins");
    for indirect in [false, true] {
        for wide in [false, true] {
            for (base, first) in [(0u32, 0u32), (6, 0), (0, 5), (6, 5), (90_000, 0), (90_000, 5)] {
                let view = gpu.target("seen", (1, 1), format);
                let args = buffer(bytemuck::cast_slice(&[3u32, 1, 0, base, first]), wgpu::BufferUsages::INDIRECT);
                let read = device.create_buffer(&wgpu::BufferDescriptor { label: None, size: 256, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
                let mut encoder = device.create_command_encoder(&Default::default());
                {
                    let mut pass = verdance::renderer::color_pass(&mut encoder, "draw", &view, wgpu::LoadOp::Clear(wgpu::Color { r: 777.0, g: 777.0, b: 0.0, a: 0.0 }));
                    pass.set_pipeline(&pipeline);
                    pass.set_vertex_buffer(0, vertices.slice(..));
                    pass.set_vertex_buffer(1, vertices.slice(..));
                    if wide { pass.set_index_buffer(long.slice(..), wgpu::IndexFormat::Uint32) } else { pass.set_index_buffer(short.slice(..), wgpu::IndexFormat::Uint16) }
                    if indirect { pass.draw_indexed_indirect(&args, 0) } else { pass.draw_indexed(0..3, base as i32, first..first + 1) }
                }
                encoder.copy_texture_to_buffer(view.texture().as_image_copy(), wgpu::TexelCopyBufferInfo { buffer: &read, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(256), rows_per_image: None } }, view.texture().size());
                gpu.queue.submit([encoder.finish()]);
                read.map_async(wgpu::MapMode::Read, .., |r| r.unwrap());
                device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
                let data = read.get_mapped_range(..).unwrap();
                let got: [u32; 4] = bytemuck::pod_read_unaligned(&data[..16]);
                let name = format!("{} {} base vertex {base}, first instance {first}", if indirect { "indirect" } else { "direct" }, if wide { "u32" } else { "u16" });
                let ok = got[..2] == [base / 3, first];
                println!("{name:<44} {:>22} {:>26} {}", format!("{}, {first}", base / 3), format!("{got:?}"), if ok { "" } else { "WRONG" });
            }
        }
    }
}
