//! The little that is ever written on screen: a ring on the place you aim at,
//! and one line naming the button, until you have shown you know it.

use ab_glyph::{Font, FontRef, PxScale, ScaleFont, VariableFont};
use bytemuck::{Pod, Zeroable};
use glam::{DVec3, Vec2, vec2};

use crate::flight::{Aim, Hint, Player};
use crate::gpu::Gpu;
use crate::input::Device;
use crate::view::View;

/// Hint picture size in pixels, drawn for a 1080 line screen.
const PLATE: (u32, u32) = (768, 64);
/// Taller screens get the same line written up to this many times as large.
const FINEST: f32 = 2.0;
/// A hint stays away once its action has been done this often.
const LEARNED: u32 = 2;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Uniform {
    size: [f32; 2],
    /// Middle of the ring in pixels.
    ring: [f32; 2],
    ring_alpha: f32,
    /// 0 to 1 as the button is held.
    fill: f32,
    hint_alpha: f32,
    /// Screen pixels per design pixel.
    scale: f32,
    /// Plate pixels per design pixel.
    fine: f32,
    unused: [f32; 3],
}

pub struct Hud {
    pipeline: wgpu::RenderPipeline,
    uniform: wgpu::Buffer,
    texture: wgpu::Texture,
    bind_group: wgpu::BindGroup,
    font: FontRef<'static>,
    written: Option<(Hint, Device)>,
    fine: f32,
    noted: Option<&'static str>,
    /// How long the current hint has been wanted.
    waited: f64,
    done: [u32; Hint::COUNT],
    last: Option<Hint>,
    ring: Vec2,
    ring_alpha: f32,
    hint_alpha: f32,
}

impl Hud {
    pub fn new(gpu: &Gpu, format: wgpu::TextureFormat) -> Self {
        let device = &gpu.device;
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("hud"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/hud.wgsl").into()),
        });
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("hud"),
            size: size_of::<Uniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("hint"),
            size: wgpu::Extent3d { width: PLATE.0 * FINEST as u32, height: PLATE.1 * FINEST as u32, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("hud"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("hud"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&texture.create_view(&Default::default())),
                },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&sampler) },
            ],
        });
        let mut font = FontRef::try_from_slice(include_bytes!("../assets/fonts/Nunito.ttf")).unwrap();
        font.set_variation(b"wght", 600.0);
        Self {
            pipeline,
            uniform,
            texture,
            bind_group,
            font,
            written: None,
            fine: 1.0,
            noted: None,
            waited: 0.0,
            done: [0; Hint::COUNT],
            last: None,
            ring: Vec2::ZERO,
            ring_alpha: 0.0,
            hint_alpha: 0.0,
        }
    }

    /// Decide what to show. Call once a frame, before `draw`.
    pub fn update(&mut self, gpu: &Gpu, player: &Player, view: &View, size: (u32, u32), device: Device, dt: f64) {
        let hint = player.hint();
        if hint != self.last {
            // A hint that went away because its action was done counts as learned.
            if let Some(old) = self.last
                && player.just_did(old)
            {
                self.done[old as usize] += 1;
            }
            self.waited = 0.0;
            self.last = hint;
        }
        self.waited += dt;
        let ease = 1.0 - (-dt / 0.18).exp() as f32;

        let place = match player.aim() {
            Some(Aim::Place(p) | Aim::Across { center: p, .. }) => project(view, p, size),
            Some(Aim::Orbit) => Some(vec2(size.0 as f32, size.1 as f32) * 0.5),
            None => None,
        };
        if let Some(p) = place {
            self.ring = p;
        }
        self.ring_alpha += (if place.is_some() { 1.0 } else { 0.0 } - self.ring_alpha) * ease;

        let patience = if matches!(hint, Some(Hint::StepOut)) { 2.0 } else { 0.4 };
        let show = hint.filter(|h| {
            self.waited > patience && (self.done[*h as usize] < LEARNED || matches!(h, Hint::TooSteep | Hint::Water))
        });
        // Fade the old line out before writing a new one.
        let wanted = show.map(|h| (h, device));
        if wanted.is_some() && wanted != self.written && self.hint_alpha < 0.03 {
            self.written = wanted;
            let (hint, device) = wanted.unwrap();
            self.write_words(gpu, words(hint, device), device, size);
        }
        let target = if wanted.is_some() && wanted == self.written { 1.0 } else { 0.0 };
        self.hint_alpha += (target - self.hint_alpha) * ease;

        let uniform = Uniform {
            size: [size.0 as f32, size.1 as f32],
            ring: self.ring.to_array(),
            ring_alpha: self.ring_alpha,
            fill: player.hold() as f32,
            hint_alpha: self.hint_alpha,
            scale: size.1 as f32 / 1080.0,
            fine: self.fine,
            unused: [0.0; 3],
        };
        gpu.queue.write_buffer(&self.uniform, 0, bytemuck::bytes_of(&uniform));
    }

    pub fn draw(&self, gpu: &Gpu, output: &wgpu::TextureView) {
        if self.ring_alpha < 0.01 && self.hint_alpha < 0.01 {
            return;
        }
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        {
            let mut pass = crate::renderer::color_pass(&mut encoder, "hud", output, wgpu::LoadOp::Load);
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.bind_group, &[]);
            pass.draw(0..6, 0..2);
        }
        gpu.queue.submit([encoder.finish()]);
    }

    /// One plain line with no button, for while things load. None fades it out.
    pub fn note(&mut self, gpu: &Gpu, text: Option<&'static str>, size: (u32, u32), dt: f64) {
        if let Some(text) = text
            && self.noted != Some(text)
        {
            self.noted = Some(text);
            self.written = None;
            self.write_words(gpu, ("", "", text), Device::Keyboard, size);
        }
        self.ring_alpha = 0.0;
        self.hint_alpha += (if text.is_some() { 0.8 } else { 0.0 } - self.hint_alpha) * (1.0 - (-dt / 0.5).exp()) as f32;
        let uniform = Uniform {
            size: [size.0 as f32, size.1 as f32],
            ring: [0.0; 2],
            ring_alpha: 0.0,
            fill: 0.0,
            hint_alpha: self.hint_alpha,
            scale: size.1 as f32 / 1080.0,
            fine: self.fine,
            unused: [0.0; 3],
        };
        gpu.queue.write_buffer(&self.uniform, 0, bytemuck::bytes_of(&uniform));
    }

    /// Draw one line into the texture: words, with the button in an outline.
    fn write_words(&mut self, gpu: &Gpu, (before, button, after): (&str, &str, &str), device: Device, size: (u32, u32)) {
        let k = (size.1 as f32 / 1080.0).clamp(1.0, FINEST);
        self.fine = k;
        let plate = (PLATE.0 * FINEST as u32, PLATE.1 * FINEST as u32);
        let font = self.font.as_scaled(PxScale::from(34.0 * k));
        let width = |s: &str| s.chars().map(|c| font.h_advance(font.glyph_id(c))).sum::<f32>();
        let pad = if button.is_empty() { 0.0 } else { 13.0 * k };
        let gap = if button.is_empty() { 0.0 } else { 10.0 * k };
        let box_width = if button.is_empty() { 0.0 } else { (width(button) + pad * 2.0).max(42.0 * k) };
        let lead = if before.is_empty() { 0.0 } else { width(before) + gap };
        let whole = lead + box_width + gap + width(after);
        let start = ((PLATE.0 as f32 * k - whole) * 0.5).round();
        let mut pixels = vec![0u8; (plate.0 * plate.1) as usize];
        let mut put = |x: i32, y: i32, v: f32| {
            if (0..plate.0 as i32).contains(&x) && (0..plate.1 as i32).contains(&y) {
                let p = &mut pixels[(y as u32 * plate.0 + x as u32) as usize];
                *p = (*p).max((v.clamp(0.0, 1.0) * 255.0) as u8);
            }
        };
        let text = |s: &str, mut x: f32, put: &mut dyn FnMut(i32, i32, f32)| {
            for c in s.chars() {
                let mut glyph = font.scaled_glyph(c);
                glyph.position = ab_glyph::point(x, 43.0 * k);
                x += font.h_advance(glyph.id);
                if let Some(outline) = font.outline_glyph(glyph) {
                    let b = outline.px_bounds();
                    outline.draw(|gx, gy, v| put(gx as i32 + b.min.x as i32, gy as i32 + b.min.y as i32, v));
                }
            }
        };
        text(before, start, &mut put);
        text(after, start + lead + box_width + gap, &mut put);
        if !button.is_empty() {
            let left = start + lead;
            text(button, left + (box_width - width(button)) * 0.5, &mut put);
            // Round for a controller face button, rounded box for a key.
            let half = vec2(box_width * 0.5, 21.0 * k);
            let radius = if device == Device::Controller { 21.0 } else { 9.0 } * k;
            let middle = vec2(left + half.x, 32.0 * k);
            for y in 0..plate.1 as i32 {
                for x in left as i32 - 2..(left + box_width) as i32 + 3 {
                    let q = (vec2(x as f32 + 0.5, y as f32 + 0.5) - middle).abs() - half + radius;
                    let d = q.max(Vec2::ZERO).length() + q.x.max(q.y).min(0.0) - radius;
                    put(x, y, k + 0.5 - (d + 1.2 * k).abs());
                }
            }
        }
        gpu.queue.write_texture(
            self.texture.as_image_copy(),
            &pixels,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(plate.0), rows_per_image: None },
            self.texture.size(),
        );
    }
}

fn words(hint: Hint, device: Device) -> (&'static str, &'static str, &'static str) {
    let pad = device == Device::Controller;
    let act = if pad { "A" } else { "E" };
    match hint {
        Hint::SetCourse => ("Hold", act, "to fly here"),
        Hint::ReturnToOrbit => ("Hold", act, "to return to orbit"),
        Hint::StepOut => ("", act, "Step out"),
        Hint::GetIn => ("", act, "Get in"),
        Hint::LiftOff => ("", if pad { "RT" } else { "Space" }, "Lift off"),
        Hint::TooSteep => ("", "", "Too steep to land"),
        Hint::Water => ("", "", "Find dry ground to land"),
        Hint::TakeLift => ("", act, "Take the lift"),
    }
}

fn project(view: &View, place: DVec3, size: (u32, u32)) -> Option<Vec2> {
    let local = view.rotation.inverse() * (place - view.eye);
    if local.z >= 0.0 {
        return None;
    }
    let half = vec2(size.0 as f32, size.1 as f32) * 0.5;
    let pixels = half.y / (view.fov_y * 0.5).tan() / -local.z as f32;
    Some(half + vec2(local.x as f32, -local.y as f32) * pixels)
}
