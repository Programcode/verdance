# Architecture

One Rust crate, a library plus the `verdance` binary. Native wgpu, WGSL, no engine framework. Keep it small.

## World

- Units are metres. The planet is a sphere of radius `PLANET_RADIUS = 6_371_000.0` centred on the origin. World positions are `glam::DVec3` (f64). "Up" at a point is its normalized position.
- `planet::Planet` is the only source of terrain truth. Rendering, collision and plant placement all ask it, so the ridge seen from orbit is the ridge you stand beside. It is pure CPU code, deterministic, `Send + Sync`, and shared as `Arc<Planet>`.
- Sea level is height 0.
- Local tangent directions at a point come from `planet::east_north_up(dir)`.

```rust
impl Planet {
    pub fn new(seed: u32) -> Self;
    /// Metres above sea level along unit direction `dir`. `min_wavelength` in metres drops detail finer than that, 0 means everything.
    pub fn height(&self, dir: DVec3, min_wavelength: f64) -> f64;
    /// Height plus what the ground is made of.
    pub fn surface(&self, dir: DVec3, min_wavelength: f64) -> Surface;
    pub fn site(&self) -> &Site; // landmark, landing spot, valley, river
}
pub struct Surface { pub height: f64, pub water: f64 /* water surface height, or f64::MIN */,
    pub rock: f32, pub snow: f32, pub sand: f32, pub forest: f32 /* 0..1 tree cover */, pub moisture: f32 }
pub struct Site { pub landmark: DVec3 /* unit dir of the summit */, pub landing: DVec3, pub valley: DVec3 }
```

## Precision

The GPU never sees world coordinates. Every object is uploaded as f32 relative to its own f64 origin, plus `(origin - camera) as f32` each frame. Shaders work in camera-relative space with world axes: the eye is at 0. Depth is reversed-Z with an infinite far plane (`Depth32Float`, clear 0, compare `Greater`).

## Frame

`renderer::Renderer` owns the passes and calls them in this order:

1. `shadow`: sun cascades, drawn by terrain and forest
2. opaque HDR (`Rgba16Float` + depth): terrain, forest
3. `water`
4. `sky`: atmosphere and haze over the opaque image, using depth
5. `clouds`
6. `light`: sun shafts and mist near the ground
7. `post`: bloom, exposure, tone map, to the surface or a capture texture

Every pass is a plain struct with `new(&Gpu, &Globals, ...)`, an optional `update(...)`, and `draw(...)`. No render graph, no trait hierarchy.

Bind group 0 is the same for every pass and defined in `shaders/globals.wgsl`, prepended to each shader by `gpu::shader()`. It holds the frame uniform: matrices, sun direction and colour, planet centre relative to the eye, camera height, time, screen size.

All light uses one scale: linear HDR where the sun at the top of the atmosphere has illuminance `SUN_ILLUMINANCE = 20.0` and exposure is applied only in `post`. Atmosphere functions used by other passes (`sun_transmittance`, `sky_irradiance`, `apply_haze`) live in `shaders/atmosphere.wgsl`.

## Running

```
cargo run --release                          fly it
cargo run --release -- capture --out DIR     fly the scripted trip without a window and write PNGs
      --shot NAME                            one named camera position (see src/trip.rs)
      --size 1280x720 --fps 2                frame size and rate
```

The scripted trip has a fixed clock, so the same frame number is always the same camera, sun and wind. Named shots: `orbit`, `break` (the ridge through the clouds), `descent`, `approach`, `landing`, `canopy` (looking up beside the ridge), `walk`, `takeoff`.

A capture waits for terrain and plants to finish loading unless `--live-streaming` is given, which keeps loading on the clock to expose stalls and popping. It writes `metrics.json` beside the frames.

## Ownership

| Files | Area |
| --- | --- |
| `src/planet/` | planet |
| `src/terrain.rs`, `shaders/terrain.wgsl`, `src/water.rs`, `shaders/water.wgsl` | terrain |
| `src/sky.rs`, `shaders/atmosphere.wgsl`, `shaders/sky*.wgsl` | sky |
| `src/clouds.rs`, `shaders/clouds*.wgsl` | clouds |
| `src/flora/` | flora: plant meshes and leaf textures |
| `src/forest.rs`, `shaders/forest*.wgsl` | forest: placing and drawing plants |
| `src/shadow.rs`, `src/light.rs`, `src/post.rs` and their shaders | light |
| `src/flight.rs`, `src/input.rs`, `src/trip.rs`, `src/capture.rs`, `src/app.rs` | flight |
| `src/gpu.rs`, `src/renderer.rs`, `shaders/globals.wgsl`, `Cargo.toml`, `docs/` | shared, small edits only |
