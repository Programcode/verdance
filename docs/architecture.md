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
    /// Sideways shift for drawn ground, so the summit horn can hang over. Zero everywhere else.
    pub fn overhang(&self, dir: DVec3, height: f64) -> DVec3;
}
pub struct Surface { pub height: f64, pub water: f64 /* water surface height, or f64::MIN */,
    pub rock: f32, pub snow: f32, pub sand: f32, pub forest: f32 /* 0..1 tree cover */, pub moisture: f32 }
pub struct Site { pub landmark: DVec3 /* unit dir of the summit */, pub landing: DVec3, pub valley: DVec3 }
```

Big shapes come from grids that rivers have cut: the globe at 10 km a cell, the country around the landmark at 400 m, the valley at 28 m, and the great snowy range south of it at 64 m. Finer grids are written back into coarser ones, so every distance shows the same place. Two more grids hold how dry the ground is, wet along every stream and driest on high ground, which decides where forest gives way to grass. Smaller shapes are computed per point. The grids are packed to about 23 MB under a name made from the code that shapes them. The downloads bring that file along. A game without one, or with one from other code, grows the grids on first run and keeps them in the user's cache folder (`VERDANCE_CACHE` overrides it). Finished plants, their meshes and leaf pictures, travel and are kept the same way in a file of about 46 MB (`src/flora/saved.rs`). `verdance planet` gets both ready and says where they came from. `cargo run --profile fast --example relief -- OUT_DIR` draws maps, views, silhouettes and timings without a graphics card.

The snowy range is the second place made for landing (`src/planet/peaks.rs`). Its land is lifted while rivers cut it until the two keep pace, which is what makes ridges branch. Then ice widens the high valleys and leaves lakes behind dams of rock, and rubble gathers under the faces. Gullies too small for the grid run straight down the slope they lie on. `Planet::haven` is the place to land: the shore of a lake with a sunlit wall across the water. From high up, aiming anywhere at the range means that lake. `Planet::pass` is a high saddle with room to land, chosen for its view, and `Planet::lakes` lists the lakes. Gullies, wind-packed snow and the stones in it are in `src/planet/high.rs`, which can change without shaping the planet again. `Planet::carved` says where mountains have ridges of their own. Everywhere else, and from space, `terrain.wgsl` paints them.

## Other bodies

`body::Bodies` lists everything there is to land on, and `Ground` is what each one can say about itself: height, surface, gravity, where to land and what to face there. Tiles, flight and collision go through that list. Its order is also the order of the ground pipelines in `src/terrain.rs`. The planet comes first, then the moon (`src/moon_ground.rs`), then a small burning world 75,000 km out (`src/ember.rs`).

Life climbs that range in belts: forest hung with moss, low bent trees, tussocks, cushions, bare rock. `Surface::climb` says how far up them a spot is, from its height, how far it lies sheltered in a gully, which side of the ridge the clouds come from, and noise. The ground's colours and the choice of plants both follow it, and it is 0 everywhere else. `Planet::meadow` is a level place by a brook where the trees end.

The moon is painted by the sky from far away and only becomes tiles from nine radii. The burning world is tiles from any distance: its six coarsest are always loaded and are drawn when they are in view, so the point of light in the jungle's sky is the world itself. It has no air. What hangs over it is smoke with a pass of its own (`src/smoke.rs`), which does not run anywhere else. Its light comes from the lake of fire (`ember_glow` in `atmosphere.wgsl`), and the sun is down where you land. The teeth of its crown lean: `overhang` bends them for drawing and `leaning` is the way back, so the rock you see is the rock that stops you. Its crust is cut into plates (`joints`), and the six rifts that run out from the lake follow plain waves (`rift_at`), which `smoke.wgsl` repeats to lay its banks over them.

## Precision

The GPU never sees world coordinates. Every object is uploaded as f32 relative to its own f64 origin, plus `(origin - camera) as f32` each frame. Shaders work in camera-relative space with world axes: the eye is at 0. Depth is reversed-Z with an infinite far plane (`Depth32Float`, clear 0, compare `Greater`).

## Frame

`renderer::Renderer` owns the passes and calls them in this order:

1. `shadow`: sun cascades, drawn by terrain, forest, lander, ship and props
2. opaque HDR (`Rgba16Float` + depth): terrain, forest, lander, ship, props. Alpha is the ambient share of a pixel's light
3. `light.draw_occlusion`: darkens the ambient share in crevices
4. `water`
5. `sky`: atmosphere and haze over the opaque image, using depth
6. `clouds`
7. `light.draw`: mist near the ground, lit through the shadow maps, and `smoke` near the burning world
8. `post`: temporal antialiasing, bloom, exposure, tone map, to the surface or a capture texture

Every pass is a plain struct with `new(&Gpu, &Globals, ...)`, an optional `update(...)`, and `draw(...)`. No render graph, no trait hierarchy.

Bind group 0 is the same for every pass and defined in `shaders/globals.wgsl`, prepended to each shader by `gpu::shader()`. It holds the frame uniform: matrices, sun direction and colour, planet centre relative to the eye, camera height, time, screen size.

Shadow maps are squares of fixed world size around the eye: 14 m, 70 m, 350 m and so on, moving up the ladder with altitude. Receivers bind `shadow.bind_group` as group 1, put `shadow::WGSL` in front of their shader and call `shadow_at(pos, normal)`, or `shadow_fast(pos)` for a single tap. Casters add `draw_shadow(pass, cascade)` with `shadow::CASTER_WGSL` and `caster.view_proj`. Both keep their own resources in group 2 and up.

Every frame is drawn with a subpixel shift, already part of `view_proj`, and gathered in `post`. The scene may be drawn smaller than the output (`src/quality.rs`, `VERDANCE_QUALITY=laptop|high`). On `laptop` the picture has at most as many pixels as 1440x900 and the scene three quarters of its width; `post` stretches it over larger windows, such as Retina ones, and the hints go on top at full size. `Governor` lowers the drawn size further when frames come late. `Renderer::render_still` averages several frames of one instant for clean pictures.

All light uses one scale: linear HDR where the sun at the top of the atmosphere has illuminance `SUN_ILLUMINANCE = 20.0` and exposure is applied only in `post`. Atmosphere functions used by other passes (`sun_transmittance`, `sky_irradiance`, `apply_haze`) live in `shaders/atmosphere.wgsl`.

## Your own objects

A program that uses the crate adds things to the scene through `renderer.props` (`src/props.rs`). Register each mesh once with `props.add(&gpu, &vertices, &indices)`, then fill `props.list` before every frame with a `Prop` for each object: mesh, f64 position in planet space, rotation, scale, tint, glow and, if it should light its surroundings, a small light. They are drawn, shadowed and hazed like the lander on every body. All instances of a mesh in view go in one draw call, and an empty list costs next to nothing. `examples/props.rs` is a complete program.

## The ship

A ship 1.8 km long hangs still over the landmark's coast, 620 km up. It is shaped in code: `src/ship/design.rs` puts it together with the tools in `build.rs`, on the ship's own axes, and lists the boxes that are solid. Sizes decide how far away a part is drawn.

To the player it is one more body, last in `Bodies::list`. Its "centre" lies one planet radius under its deck, so up is the same everywhere aboard and landing, climbing out and walking are the same code as on the ground. `Ground::hull` tells that a body has walls (`src/ship/hull.rs`): the lander is a ball kept out of boxes and a walker an upright post. Within 15 km the ship is the body that counts, and it slows whoever comes near.

It can go to the other worlds (`src/ship/voyage.rs`). The way from one to another is a function of time alone, `Course::pose`, about seventy seconds long. Aboard, nothing ever moves: walls, decks, feet and the lander in the bay are worked out as if the ship still lay at its first berth, and `Carry` takes what leaves `Player` (the eye, the lander) to where the ship really is. So a walker needs no code for it. The shadow maps near the ship stay with it too, and the picture filter has a second matrix for what goes along (`prev_near`). Under way the lander can leave the bay but not get further than 3 km from the ship. `Player::ship` tells the renderer everything the ship does, as one `ship::State`.

Lamps and the planet's light inside are worked out once, per corner of the shape (`lamps.rs`), beside the start and without holding it up. So a hundred lamps cost as much to draw as none. What comes in through the windows is kept apart from the lamps, because it changes with the world outside. Sunlight is live, through the shadow maps, which gather round the ship near it. The strongest lamps also go in the list of small lights, for the lander and props.

What moves aboard (`src/ship/moving.rs`) follows from the time alone: a tender that crosses to another craft and back, the crane in the bay, lamps along the cables whose light runs to the bow, a lamp in the hall that is about to give up. Each part has a place in one small table of transforms that the shader reads. `draw_frost` blows a little frost off the engines, only near the ship.

The lift and the car (`src/ship/lift.rs`) move when the player presses the button in them. The lift goes from the hall up through the roof and along a main cable to a platform at the bow tower, the car along the outside of the bridge to the helm, each in under a minute without a cut. On the way the walker stays in the cabin as it stands at the hall, and only the eye goes along.

At the helm the three worlds hang over a table. Looking at one and holding the button works like choosing a place from the lander, and sends the ship there. A bead of light over the table shows how far it has come.

## Sound

Everything is made as it is heard, from noise, rings and simple waves (`src/sound/`). There are no recordings and no loops.

`Ear` runs on the game's side, once a frame. It takes the eye, how the player sits or stands (`Stance`), the lander and the ship, asks the planet about a few spots around, and sums it all up in a `State`: some fifty plain numbers such as how hard the air streams past, how far the nearest water is, what the feet are on, how many steps there have been. So a scripted trip sounds like the same trip played. `Mixer` turns those numbers into samples, 32 at a time, on the sound card's thread. It must never allocate, lock or wait there, and a test counts allocations. `Sound` carries the numbers over one by one as atomics, and the mixer glides to them, so nothing clicks when places change.

- To add a sound that lasts, give `State` a number for how much of it there is and `Mixer` a part that makes it. To add one that happens, count it up in one of the last fields and strike it in `strikes.rs`.
- What moves on screen and makes a sound follows the same formula in both places: `gust` is `wind_at` of forest.wgsl, `breaker` is `surf` of surf.wgsl, and thunder comes from the strokes in `storm.rs`, as much later as the sound needs to get here.
- `out` in `State` is the door. Closed, everything outside comes through the hull dull and quiet. `air` takes away whatever air would carry. `room` is being inside the great ship.
- `Weather` (`src/weather.rs`) knows how thick the cloud is around a point, from small copies of the painted weather maps that come back from the graphics card once. It knows clouds, not single billows.
- `VERDANCE_SOUND=off` leaves the sound card alone. The `sound` job in `package.yml` flies the tour with and without it on a Mac and shows what sound costs.
- Linux builds have no sound card, because that would need system packages to build. They write files: `capture --sound FILE`.

## Running

```
cargo run --release                          fly it
cargo run --release -- tour                  watch the trip in a window, then print real frame times.
                                             VERDANCE_FRAMES=FILE also writes a line for every frame
cargo run --release -- tour --moon           the same for the trip to the moon and back, or --ember, --ship, --helm
cargo run --release -- capture --out DIR     fly the scripted trip without a window and write PNGs
      --shot NAME | --all-shots              named camera positions (see src/trip.rs)
      --moon, --ember                        the trip to the moon, or to the burning world, and back
      --ship                                 the trip to the ship, flown by hand, in, to its window and up its tower
      --helm                                 from its bay to the helm, and with the whole ship to another world
      --range                                still views of the snowy range: 100, 30 and 3 km up, on its saddle, by a lake, over and in the belts of life below, and three of the cliffs by the horn
      --sound FILE                           write what a trip sounds like as a WAV file instead, with any of the trips here
      --anywhere                             twelve spots all over the planet, from 120 km, 2 km and the ground
      --shot jungle-hall, jungle-gap, jungle-thick   inside the jungle, away from the landing
      --at SECONDS, --from S --to S          one moment, or part of the trip
      --size 960x540 --samples 2 --fps 2    size, frames averaged and rate (these are the defaults)
      --played                               a stand-in player presses the real controls, hints included
      --curious SEED                         a stand-in who knows nothing looks round for ten minutes; --at-lake starts it there
cargo run --release -- compare A B --out DIR what changed between two capture folders, worst first
```

The scripted trip has a fixed clock, so the same frame number is always the same camera, sun and wind. Named shots: `orbit`, `break` (the ridge through the clouds), `descent`, `approach`, `landing`, `canopy` (looking up beside the ridge), `walk`, `takeoff`. The camera is placed from the landing and the landmark, so it follows the site when the planet changes.

The trips to other bodies (`src/away_trip.rs`) are recorded once at start from a stand-in player pressing the real controls, so they show what a player gets. Named shots: `moonrise`, `crossing`, `moonfall`, `moonland`, `lookback`, and `emberfar`, `emberfall`, `emberland`, `emberback`.

A capture waits for terrain and plants to finish loading unless `--live-streaming` is given, which keeps loading on the clock to expose stalls and popping. It writes `metrics.json` beside the frames, including any camera jump, and `sheet.png` with frames from the whole run.

The ship trip (`src/ship_trip.rs`) is recorded the same way. Named shots: `shipfar`, `shipnear`, `bay`, `corridor`, `window`, `lift`, `cable`, `platform`. The trip with the ship (`--helm`) has `car`, `helm`, `globes`, `castoff`, `halfway`, `arriving`, `arrived`. `examples/ship.rs` looks at the ship from any place you give it.

`flight::Player` is the game's own movement: plain simulation on world positions with no drawing in it. The window, the tests and `--played` all run that same code. It keeps its positions relative to the nearest body (`src/body.rs`) and changes over halfway between them, far from anything that could show it. Speed follows the distance to the nearest ground. Near a body the view is held level. In space it floats free and settles level again on the way down.

`src/places.rs` lists the places worth flying to. To add one on the planet, add one line to `SPOTS`: its name, what to look at, where to set down, which side to come in from, how wide it is seen from above, and up to what height it is offered. The hint, the faint ring that closes round a place looked at roughly, what is said to someone on the ground, and the flight there all follow. `the_lander_gets_to_every_spot` flies to every line. Only places in sight count: `Player::can_see` looks along the line for hills and for the bodies themselves, and on foot leaves and the lander hide what is behind them.

`--curious` answers whether those places are found. The stand-in (`src/curious.rs`) sees only the drawn pictures. It turns to what stands out by brightness, colour or change, reads new lines, and presses only when a ring invites it. It writes when it set off and where to in `wander.json`. It shows what draws the eye, not what a person would make of it.

On foot, a program can move the player from outside: `player.throw(velocity)` sends them through the air, in metres per second in planet space, and `player.pull` scales how fast they come down (1 is normal, less glides). Trees and steep ground stop them on the way.

## Speed

```
cargo run --release -- bench                 frame times at every named shot and three moving stretches, pass by pass
      --through 0-214 --out FILE              fly a stretch twice as the game does, list the long frames, write every frame
      --cold SHOT                            take the longest frames of a shot apart. With --through, names the passes
      --steady MINUTES                       walk to and fro with the resolution drop working
gh workflow run package -f job=bench         the same on a hosted Mac. `base` also times another commit there
```

What Metal on the hosted Mac taught us. A real Mac has not been measured.

- **Memory that no frame has used for some seconds is put away.** The first pass that binds it again waits up to 0.3 s, even if it draws nothing. `Renderer::keep_at_hand` uses such things once in every frame. Anything big that can go undrawn for a while belongs there. Every mesh added to `props` is in it, listed or not. A program that draws with buffers or textures of its own has to use them in every frame itself.
- **A long frame that comes back at the same moment on both flights of `--through` is ours.** One that does not is most likely the shared machine: there even an empty hand-in sometimes waits 40 to 80 ms.
- **Only 16 bits of a draw's base vertex count.** Bind the buffer at an offset, or add the base to the indices. `examples/draw_offsets.rs` shows it.
- **Each pipeline takes the driver a while.** Set them up side by side with `gpu::both`. One that does not show from orbit goes in `Gpu::later`: it is made once the player has the controls, and until then its part is not drawn. `Renderer::new`, which captures and `bench` use, waits for all of them.
- **An array indexed in a loop is slow in a fragment shader.** Vectors and a `switch` saved up to 1 ms on the ground.

Medians there on `laptop`, in ms, December 2026: orbit 16, landing 26 and walking 25 in a 2880x1864 window. The ground is the dearest pass, 9 to 12. A start with planet and plants on disk takes about 4 s. Reading the ground textures from disk too would save 0.2 s of that for 19 MB, so they are still made at every start.

## Ownership

| Files | Area |
| --- | --- |
| `src/planet/` | planet |
| `src/terrain.rs`, `shaders/terrain.wgsl`, `src/water.rs`, `shaders/water.wgsl` | terrain |
| `src/sky.rs`, `shaders/atmosphere.wgsl`, `shaders/sky*.wgsl` | sky |
| `src/clouds.rs`, `shaders/clouds*.wgsl` | clouds |
| `src/flora/` | flora: plant meshes and leaf textures |
| `src/forest.rs`, `shaders/forest*.wgsl` | forest: placing and drawing plants |
| `src/life.rs`, `shaders/life.wgsl` | life: flocks, and motes, leaves and fireflies near the eye |
| `src/shadow.rs`, `src/light.rs`, `src/post.rs` and their shaders, `shaders/solid.wgsl` | light |
| `src/flight.rs`, `src/places.rs`, `src/hud.rs`, `src/curious.rs`, `src/pilot.rs`, `src/input.rs`, `src/trip.rs`, `src/away_trip.rs`, `src/capture.rs`, `src/app.rs` | flight |
| `src/ember.rs`, `src/smoke.rs`, `shaders/ember*.wgsl`, `shaders/smoke.wgsl` | the burning world |
| `src/ship/`, `src/ship_trip.rs`, `shaders/ship*.wgsl` | ship |
| `src/sound.rs`, `src/sound/`, `src/weather.rs` | sound |
| `src/gpu.rs`, `src/renderer.rs`, `src/props.rs`, `shaders/props*.wgsl`, `shaders/globals.wgsl`, `Cargo.toml`, `docs/` | shared, small edits only |
