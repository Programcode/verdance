//! The little that is ever written on screen: a ring on the place you aim at, a fainter one closing in on a place you
//! have never been to as you look towards it, and one line naming the button, until you have shown you know it.

#[allow(unused_imports)] use crate::gpu::Salted as _;
use std::sync::mpsc::{Receiver, channel};

use ab_glyph::{Font, FontRef, PxScale, ScaleFont, VariableFont};
use bytemuck::{Pod, Zeroable};
use glam::{DVec3, Vec2, vec2};

use crate::body::Bodies;
use crate::flight::{Aim, Hint, Player};
use crate::gpu::Gpu;
use crate::input::Device;
use crate::places::Place;
use crate::view::View;

/// Hint picture size in pixels, drawn for a 1080 line screen.
const PLATE: (u32, u32) = (768, 64);
/// Taller screens get the same line written up to this many times as large.
const FINEST: f32 = 2.0;
/// A hint stays away once its action has been done this often.
const LEARNED: u32 = 2;
/// A place is noticed from this far off the middle of the view, radians.
const NOTICE: f64 = 0.75;
/// Plain ground and the way to orbit are offered only to someone who keeps looking at them this long, seconds.
const LINGER: f64 = 2.5;
/// The time a flight takes is shown this long, seconds.
const TOLD: f64 = 5.0;
/// Radius of a ring round something small, for a 1080 line screen.
const RING: f32 = 19.0;
/// Seconds from one ripple to the next.
const RIPPLE: f64 = 2.4;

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
    /// How far the second ring has closed in, 0 to 1, and how clearly it shows.
    near: f32,
    lure: [f32; 2],
    /// Light added in the middle of it.
    glow: [f32; 3],
    lure_alpha: f32,
    /// Radius of both rings, design pixels.
    ring_wide: f32,
    lure_wide: f32,
    /// 0 to 1 as a ripple closes in on the second.
    ripple: f32,
    unused: f32,
}

/// One line: words, a button in an outline, more words.
#[derive(Clone, PartialEq)]
struct Line {
    before: String,
    button: &'static str,
    after: String,
}

pub struct Hud {
    pipeline: wgpu::RenderPipeline,
    uniform: wgpu::Buffer,
    texture: wgpu::Texture,
    bind_group: wgpu::BindGroup,
    font: FontRef<'static>,
    written: Option<(Line, Device)>,
    fine: f32,
    noted: Option<&'static str>,
    /// How long the current hint has been wanted.
    waited: f64,
    /// How long nothing but plain ground or sky has been in the middle.
    lingered: f64,
    done: [u32; Hint::COUNT],
    last: Option<Hint>,
    ring: Vec2,
    ring_alpha: f32,
    hint_alpha: f32,
    /// The place being noticed, how strongly, and where it is on the screen.
    lure: Option<Place>,
    lure_at: Vec2,
    lure_near: f32,
    lure_alpha: f32,
    ring_wide: f32,
    lure_wide: f32,
    ripple: f64,
    /// The flight under way: seconds since it began, how long it takes once that is worked out, and until when to say so.
    flight: f64,
    lasts: Option<f64>,
    working: Option<Receiver<f64>>,
    tell_until: f64,
    /// How often each place has been offered to someone on the ground.
    offered: [u32; Place::COUNT],
    offering: Option<Place>,
    /// Wait for the length of a flight instead of showing it when it is ready. For pictures.
    pub patient: bool,
}

impl Hud {
    pub fn new(gpu: &Gpu, format: wgpu::TextureFormat) -> Self {
        let device = &gpu.device;
        let module = device.shad(wgpu::ShaderModuleDescriptor {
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
            lingered: 0.0,
            done: [0; Hint::COUNT],
            last: None,
            ring: Vec2::ZERO,
            ring_alpha: 0.0,
            hint_alpha: 0.0,
            lure: None,
            lure_at: Vec2::ZERO,
            lure_near: 0.0,
            lure_alpha: 0.0,
            ring_wide: RING,
            lure_wide: RING,
            ripple: 0.0,
            flight: 0.0,
            lasts: None,
            working: None,
            tell_until: 0.0,
            offered: [0; Place::COUNT],
            offering: None,
            patient: false,
        }
    }

    /// Decide what to show. Call once a frame, before `draw`.
    #[allow(clippy::too_many_arguments)]
    pub fn update(&mut self, gpu: &Gpu, bodies: &Bodies, player: &Player, view: &View, size: (u32, u32), device: Device, dt: f64) {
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
        let sight = player.aimed_sight();
        if place.is_some() {
            let wide = sight.map_or(RING, |s| around(s.wide, view));
            self.ring_wide += (wide - self.ring_wide) * if self.ring_alpha < 0.05 { 1.0 } else { ease };
        }
        // Any ground will do to land on. Once that is known, or beside a real place, it is no reason to call.
        let named = player.aimed_at().is_some();
        self.lingered = if place.is_some() && !named { self.lingered + dt } else { 0.0 };
        let known = hint.is_some_and(|h| self.done[h as usize] >= LEARNED);
        let plain = !named && player.hold() == 0.0 && (known || self.holds_back());
        let clear = if place.is_none() { 0.0 } else if plain { 0.22 } else { 1.0 };
        self.ring_alpha += (clear - self.ring_alpha) * ease;
        self.notice(player, view, size, dt);
        self.time_flight(bodies, player, dt);

        if player.wish() != self.offering {
            if let Some(place) = self.offering {
                self.offered[place.index()] += 1;
            }
            self.offering = player.wish();
        }

        // Fade the old line out before writing a new one.
        let wanted = self.line(player, device).map(|line| (line, device));
        if wanted.is_some() && wanted != self.written && self.hint_alpha < 0.03 {
            self.written = wanted.clone();
            let (line, device) = wanted.clone().unwrap();
            self.write_words(gpu, &line, device, size);
        }
        let target = if wanted.is_some() && wanted == self.written { 1.0 } else { 0.0 };
        self.hint_alpha += (target - self.hint_alpha) * ease;
        gpu.queue.write_buffer(&self.uniform, 0, bytemuck::bytes_of(&self.uniform(player.hold() as f32, size)));
    }

    fn uniform(&self, fill: f32, size: (u32, u32)) -> Uniform {
        // The two that are only a point of light in the sky burn a little brighter when looked towards.
        let glow = match self.lure {
            Some(Place::Ship) => [1.0, 0.55, 0.20],
            Some(Place::Ember) => [1.0, 0.36, 0.12],
            _ => [0.0; 3],
        };
        Uniform {
            size: [size.0 as f32, size.1 as f32],
            ring: self.ring.to_array(),
            ring_alpha: self.ring_alpha,
            fill,
            hint_alpha: self.hint_alpha,
            scale: size.1 as f32 / 1080.0,
            fine: self.fine,
            near: self.lure_near,
            lure: self.lure_at.to_array(),
            glow,
            lure_alpha: self.lure_alpha,
            ring_wide: self.ring_wide,
            lure_wide: self.lure_wide,
            ripple: self.ripple as f32,
            unused: 0.0,
        }
    }

    /// Someone looking roughly at a place they have never been to sees a faint ring close in on it.
    fn notice(&mut self, player: &Player, view: &View, size: (u32, u32), dt: f64) {
        let look = view.rotation * DVec3::NEG_Z;
        let off = |at: DVec3| look.angle_between(at - view.eye);
        let aimed = player.aimed_at();
        let near = player.unvisited().filter(|s| Some(s.place) != aimed).min_by(|a, b| off(a.at).total_cmp(&off(b.at)));
        // Once the crosshair is on one, its own ring is enough.
        let near = near.filter(|s| aimed.is_none_or(|a| player.has_been(a)) && off(s.at) < NOTICE).copied();
        // On the ground it only marks what the words are about.
        let near = near.or_else(|| player.wished_sight().filter(|s| self.offered[s.place.index()] < LEARNED));
        let place = near.map(|s| s.place);
        let mut shown = 0.0;
        if place == self.lure || self.lure_alpha < 0.02 {
            self.lure = place.or(self.lure);
            if let Some(s) = near
                && let Some(p) = project(view, s.at, size)
            {
                let t = (1.0 - off(s.at) / NOTICE).clamp(0.0, 1.0) as f32;
                self.lure_at = p;
                self.lure_wide = around(s.wide, view);
                self.lure_near = t;
                shown = (0.3 + t * 1.8).min(1.0);
            }
        }
        self.ripple = if self.lure_alpha < 0.02 { 0.0 } else { (self.ripple + dt / RIPPLE).fract() };
        self.lure_alpha += (shown - self.lure_alpha) * (1.0 - (-dt / 0.35).exp()) as f32;
    }

    /// Work out how long a flight takes, on the side, and say so once and whenever the button is pressed on the way.
    fn time_flight(&mut self, bodies: &Bodies, player: &Player, dt: f64) {
        if !player.on_course() {
            (self.flight, self.lasts, self.working, self.tell_until) = (0.0, None, None, 0.0);
            return;
        }
        if self.flight == 0.0 {
            let (send, receive) = channel();
            let (player, bodies) = (player.clone(), bodies.clone());
            std::thread::spawn(move || send.send(player.time_left(&bodies)).ok());
            if self.patient {
                self.lasts = receive.recv().ok();
            } else {
                self.working = Some(receive);
            }
            self.tell_until = 1.5 + TOLD;
        }
        self.flight += dt;
        if let Some(time) = self.working.as_ref().and_then(|r| r.try_recv().ok()) {
            (self.lasts, self.working) = (Some(time), None);
        }
        if player.asks() && self.flight > 2.0 {
            self.tell_until = self.flight + TOLD;
        }
    }

    /// Whether plain ground and sky keep quiet: while a real place is being pointed out, and for someone who has flown
    /// before, until they have looked for a while.
    fn holds_back(&self) -> bool {
        self.lure_alpha > 0.15 || self.done[Hint::SetCourse as usize] > 0 && self.lingered < LINGER
    }

    /// The one thing worth saying now.
    fn line(&self, player: &Player, device: Device) -> Option<Line> {
        let pad = device == Device::Controller;
        let (act, lift) = if pad { ("A", "RT") } else { ("E", "Space") };
        let line = |before: &str, button, after: &str| Some(Line { before: before.into(), button, after: after.into() });
        if player.on_course() {
            let left = self.lasts? - self.flight;
            let place = player.bound_for()?.name();
            let said = (1.5..self.tell_until).contains(&self.flight) && left > 8.0;
            return if said { line("", "", &format!("{}, {}", begin(place), how_long(left))) } else { None };
        }
        let learned = |hint: Hint| self.done[hint as usize] >= LEARNED;
        let hint = player.hint();
        // From the ground: that a place in the sky can be flown to, and that the lander is the way.
        if let Some(place) = player.wish().filter(|p| self.offered[p.index()] < LEARNED) {
            let there = place.fly_there();
            return match hint {
                Some(Hint::LiftOff | Hint::StepOut) => line("", lift, &format!("Lift off to {there}")),
                Some(Hint::GetIn) => line("", act, &format!("Get in to {there}")),
                _ => line("", "", &format!("The lander can {there}")),
            };
        }
        let hint = hint?;
        if self.waited < if hint == Hint::StepOut { 2.0 } else { 0.4 } {
            return None;
        }
        match (hint, player.aimed_at()) {
            (Hint::SetCourse, Some(place)) if !learned(hint) || !player.has_been(place) || player.walking() => {
                line("Hold", act, &format!("for {}", place.name()))
            }
            // Someone who knows the button still likes to know what they are looking at.
            (Hint::SetCourse, Some(place)) => line("", "", &begin(place.name())),
            (Hint::TooSteep, _) => line("", "", "Too steep to land"),
            (Hint::Water, _) => line("", "", "Find dry ground to land"),
            _ if learned(hint) => None,
            (Hint::SetCourse | Hint::ReturnToOrbit, None) if self.holds_back() => None,
            (Hint::SetCourse, None) => line("Hold", act, "to fly here"),
            (Hint::ReturnToOrbit, _) => line("Hold", act, "to return to orbit"),
            (Hint::StepOut, _) => line("", act, "Step out"),
            (Hint::GetIn, _) => line("", act, "Get in"),
            (Hint::LiftOff, _) => line("", lift, "Lift off"),
            (Hint::TakeLift, _) => line("", act, "Take the lift"),
        }
    }

    /// The hint that can be read right now.
    pub fn says(&self) -> Option<(Hint, String)> {
        let (line, _) = self.written.as_ref().filter(|_| self.hint_alpha > 0.5)?;
        Some((self.last?, format!("{} [{}] {}", line.before, line.button, line.after)))
    }

    /// Whether something in the middle of the screen asks to be chosen.
    pub fn invites(&self) -> bool {
        self.ring_alpha > 0.5
    }

    pub fn draw(&self, gpu: &Gpu, output: &wgpu::TextureView) {
        if self.ring_alpha < 0.01 && self.hint_alpha < 0.01 && self.lure_alpha < 0.01 {
            return;
        }
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        {
            let mut pass = crate::renderer::color_pass(&mut encoder, "hud", output, wgpu::LoadOp::Load);
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.bind_group, &[]);
            pass.draw(0..6, 0..3);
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
            self.write_words(gpu, &Line { before: String::new(), button: "", after: text.into() }, Device::Keyboard, size);
        }
        (self.ring_alpha, self.lure_alpha) = (0.0, 0.0);
        self.hint_alpha += (if text.is_some() { 0.8 } else { 0.0 } - self.hint_alpha) * (1.0 - (-dt / 0.5).exp()) as f32;
        gpu.queue.write_buffer(&self.uniform, 0, bytemuck::bytes_of(&self.uniform(0.0, size)));
    }

    /// Draw one line into the texture: words, with the button in an outline.
    fn write_words(&mut self, gpu: &Gpu, line: &Line, device: Device, size: (u32, u32)) {
        let (before, button, after) = (line.before.as_str(), line.button, line.after.as_str());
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

/// With a capital, for the start of a line.
fn begin(words: &str) -> String {
    let mut letters = words.chars();
    letters.next().map_or(String::new(), |first| first.to_uppercase().chain(letters).collect())
}

/// Roughly, the way people say it.
fn how_long(seconds: f64) -> String {
    match (seconds / 60.0).round() as u32 {
        _ if seconds < 25.0 => "almost there".into(),
        _ if seconds < 45.0 => "half a minute".into(),
        0 | 1 => "a minute".into(),
        minutes => format!("{minutes} minutes"),
    }
}

/// Radius of a ring that goes round something this wide, design pixels.
fn around(wide: f64, view: &View) -> f32 {
    let edge = (wide.tan() / (view.fov_y as f64 * 0.5).tan() * 540.0) as f32;
    if edge > 8.0 { (edge + 9.0).max(RING) } else { RING }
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
