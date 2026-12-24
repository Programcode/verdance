// Draws plants: meshes up close, impostors further out.

struct Bin { first: u32, pad_a: u32, pad_b: u32, pad_c: u32 };

@group(2) @binding(0) var<uniform> view: View;
@group(2) @binding(1) var<storage, read> cells: array<Cell>;
@group(2) @binding(2) var<storage, read> plants: array<Plant>;
@group(2) @binding(3) var<storage, read> shapes: array<Shape>;
@group(2) @binding(4) var<storage, read> visible: array<u32>;
@group(2) @binding(5) var<uniform> bin: Bin;

@group(3) @binding(0) var albedo_map: texture_2d_array<f32>;
@group(3) @binding(1) var detail_map: texture_2d_array<f32>;
@group(3) @binding(2) var surface: sampler;
@group(3) @binding(3) var far_albedo: texture_2d_array<f32>;
@group(3) @binding(4) var far_detail: texture_2d_array<f32>;
@group(3) @binding(5) var far_sampler: sampler;

const MOSS_LAYER: u32 = 3u;
const MOSS_SCALE: f32 = 2.6;
// Radiance of a white leaf that glows fully.
const GLOW: f32 = 2.0;
const TAU: f32 = 6.2831853;
// Impostor views per side of an atlas page.
const VIEWS: f32 = 8.0;

struct Vertex {
    @location(0) pos: vec3f,
    @location(1) normal: vec4f,
    @location(2) uv: vec2f,
    @location(3) color: vec4f,
    // branch sway, leaf flutter, phase, texture layer
    @location(4) wind: vec4u,
};

struct Out {
    @builtin(position) clip: vec4f,
    @location(0) pos: vec3f,
    // w: moss
    @location(1) normal: vec4f,
    @location(2) uv: vec2f,
    // rgb tint, a: sky this point sees past its own plant
    @location(3) color: vec4f,
    @location(4) @interpolate(flat) layer: u32,
    @location(5) @interpolate(flat) fade: u32,
    // Sky left between the crowns above.
    @location(6) @interpolate(flat) sky: vec2f,
    // Flower colour, or white.
    @location(7) @interpolate(flat) bloom: vec3f,
};

struct Stand {
    plant: Plant,
    shape: Shape,
    fade: u32,
    // Base relative to the eye.
    base: vec3f,
    scale: f32,
    turn: mat3x3f,
    up: vec3f,
    tint: vec3f,
    sky: f32,
};

// Matches `plant_rotation` in src/forest/place.rs: tip +Y over to `up`, after turning by yaw.
fn plant_turn(up: vec3f, yaw: f32) -> mat3x3f {
    let k = 1.0 / max(1.0 + up.y, 1e-4);
    let x = vec3f(1.0 - k * up.x * up.x, -up.x, -k * up.x * up.z);
    let z = vec3f(-k * up.x * up.z, -up.z, 1.0 - k * up.z * up.z);
    let c = cos(yaw);
    let s = sin(yaw);
    return mat3x3f(x * c - z * s, up, x * s + z * c);
}

fn stand(instance: u32) -> Stand {
    var s: Stand;
    let entry = visible[visible[bin.first] + instance];
    s.plant = plants[entry & PLANT_MASK];
    s.fade = entry >> 21u;
    s.shape = shapes[plant_shape(s.plant)];
    s.base = cells[s.plant.cell].offset + s.plant.pos;
    s.scale = plant_scale(s.plant);
    s.up = unpack_oct(s.plant.up);
    s.turn = plant_turn(s.up, f32(s.plant.yaw_scale & 0xffffu) / 65536.0 * TAU);
    s.tint = unpack4x8unorm(s.plant.tint).rgb * (255.0 / 128.0);
    s.sky = f32((s.plant.shape_sky_random >> 12u) & 0xffu) / 255.0;
    if s.shape.dithers == 0u {
        // Small plants grow out of the ground instead of dithering in.
        let range = plant_range(s.plant, s.shape);
        s.scale *= (1.0 - smoothstep(range * 0.75, range, length(s.base))) * smoothstep(0.0, 1.0, cells[s.plant.cell].grown);
    }
    return s;
}

struct Wind {
    // Along the ground, unit length.
    dir: vec3f,
    // 0 calm to about 1 in a gust.
    gust: f32,
};

// Gusts roll across the valley, so trees far apart move at different times. All wavelengths
// divide the 4096 m wrap of `eye_wrapped`.
fn wind_at(pos: vec3f) -> Wind {
    let p = (pos + frame.eye_wrapped) * (TAU / 4096.0);
    let up = frame.eye_up;
    let along = normalize(cross(up, vec3f(0.31, 0.83, -0.46)));
    let a = sin(dot(p, vec3f(17.0, -11.0, 13.0)) - frame.time * 0.31);
    let b = sin(dot(p, vec3f(-41.0, 53.0, 37.0)) - frame.time * 0.83 + a * 1.3);
    let c = sin(dot(p, vec3f(131.0, 97.0, -113.0)) - frame.time * 1.9 + b);
    let across = cross(up, along);
    return Wind(normalize(along + across * 0.35 * b), clamp(0.42 + 0.3 * a + 0.2 * b + 0.08 * c, 0.05, 1.0) * (1.0 + frame.storm_here.w));
}

fn blow(local: vec3f, sway: f32, flutter: f32, phase: f32, normal: vec3f, s: Stand) -> vec3f {
    let dist = length(s.base);
    if dist > 700.0 {
        return vec3f(0.0);
    }
    let w = wind_at(s.base);
    let own = f32(s.plant.shape_sky_random >> 20u) / 4095.0 * TAU;
    let tall = s.shape.height * s.scale;
    let h = clamp(abs(local.y) / s.shape.height, 0.0, 1.2);
    // The whole trunk leans and slowly rocks back.
    let rock = sin(frame.time * (4.4 / sqrt(tall + 1.0)) + own);
    var move_by = w.dir * (h * h * tall * 0.016 * w.gust * (0.75 + 0.5 * rock));
    // Branches ride on top, each at its own moment.
    let t = frame.time * 1.7 + phase * TAU + own;
    let reach = min(tall * 0.05, 0.9) * sway * w.gust;
    move_by += (w.dir * sin(t) + s.up * 0.6 * sin(t * 1.31 + 1.0)) * reach * 0.55;
    // Leaves shiver, only where it can be seen.
    let near = saturate(1.0 - dist / 120.0);
    let shiver = sin(frame.time * 8.3 + phase * 40.0 + dot(local, vec3f(3.1, 2.3, 3.7)));
    move_by += normal * shiver * flutter * (0.02 + 0.05 * w.gust) * near * min(s.scale, 1.0);
    return move_by;
}

@vertex
fn vs(v: Vertex, @builtin(instance_index) instance: u32) -> Out {
    let s = stand(instance);
    let normal = s.turn * v.normal.xyz;
    var pos = s.base + s.turn * (v.pos * s.scale);
    let phase = f32(v.wind.z) / 255.0;
    pos += blow(v.pos, f32(v.wind.x) / 255.0, f32(v.wind.y) / 255.0, phase, normal, s);
    var out: Out;
    out.clip = view.view_proj * vec4f(pos, 1.0);
    out.pos = pos;
    out.normal = vec4f(normal, v.normal.w);
    out.uv = v.uv;
    let leaf = f32(v.wind.w >= 6u);
    let bloom = in_bloom(s.tint);
    let tint = select(s.tint, vec3f(1.0), bloom);
    out.bloom = select(vec3f(1.0), s.tint, bloom && leaf > 0.5);
    out.color = vec4f(v.color.rgb * 2.0 * mix(vec3f(1.0), tint, 0.35 + 0.65 * leaf), v.color.a);
    // Close by, `sky_open` knows the crowns above leaf by leaf. Further out these averages take over.
    let far = smoothstep(30.0, 110.0, length(s.base));
    let deep = select(1.0, depth_in_forest(v.pos.y / s.shape.height), s.shape.impostor >= 0);
    out.sky = vec2f(mix(max(s.sky, 0.55), s.sky * deep, far), max(s.shape.height - v.pos.y, 0.0) * s.scale + 1.0);
    out.layer = v.wind.w;
    out.fade = s.fade;
    return out;
}

// Changes every frame, so gathering frames turns the speckle into a smooth fade.
fn screen_noise(p: vec2f) -> f32 {
    return fract(52.9829189 * fract(dot(p, vec2f(0.06711056, 0.00583715)))
        + f32(frame.frame_index % 64u) * 0.618034);
}

// Two meshes that swap use the same noise from opposite ends, so together they leave no hole.
fn faded(fade: u32, p: vec2f) -> bool {
    let t = f32(fade >> 1u) / 511.0;
    let n = screen_noise(floor(p));
    return select(n >= t, n < t, (fade & 1u) == 1u);
}

// A tree in bloom, marked by a tint no green tree has, takes on the colour of its flowers.
fn in_bloom(tint: vec3f) -> bool {
    return tint.r > 1.9;
}

fn tinted(albedo: vec3f, tint: vec3f) -> vec3f {
    if in_bloom(tint) && tint.g < 0.2 {
        // Dead leaves on the forest floor, from dark and damp to dry.
        return dot(albedo, vec3f(0.3, 0.6, 0.1)) * vec3f(1.55, 0.90, 0.46) * (0.75 + tint.b);
    }
    if in_bloom(tint) {
        return dot(albedo, vec3f(0.3, 0.6, 0.1)) * tint * vec3f(2.6, 2.6, 2.0);
    }
    return albedo * tint;
}

// Low between the crowns the forest closes around a tree. `y` is the height within it, 0 to 1.
fn depth_in_forest(y: f32) -> f32 {
    return mix(0.3, 1.0, smoothstep(0.3, 0.85, y));
}

struct Surface {
    albedo: vec3f,
    normal: vec3f,
    roughness: f32,
    // Light let through, 0 for bark.
    through: f32,
    // Share of the sky this point sees past its own plant, and past the crowns above.
    crown: f32,
    sky: f32,
    // Metres from here to just above the plant's own top.
    rise: f32,
};

// Alpha is the share of the light that is ambient, which screen-space occlusion darkens.
fn shade(s: Surface, pos: vec3f, sun_reaches: f32) -> vec4f {
    let to_eye = -normalize(pos);
    let sun_dir = frame.sun_dir;
    let up = up_at(pos);
    // Look up from above this plant's own top: `crown` already counts its own leaves.
    let above = sky_open_fast(pos + up * s.rise, shadow_noise(pos));
    // Even deep in a crown, thin leaves let some light in from the sides.
    let open = mix(s.crown, 1.0, 0.22 * saturate(s.through * 2.0)) * min(s.sky, above);
    // Shadow maps lose the small gaps between leaves, so deep in a crown some sun goes missing.
    let sun = frame.sun_illuminance * mix(vec3f(1.0), warm_sun(), 1.0 - 0.85 * saturate(s.through * 2.0)) * sun_transmittance(pos) * sun_reaches * smoothstep(-0.25, 0.7, s.crown);
    let facing = dot(s.normal, sun_dir);
    let front = saturate(mix(facing, facing * 0.75 + 0.25, saturate(s.through * 2.0)));
    // Light through the leaf: a little yellower than what it reflects, strongest when looking
    // towards the sun.
    let into = saturate(dot(-to_eye, sun_dir));
    let glow = saturate(-facing * 0.7 + 0.3) * (0.55 + 2.6 * pow(into, 5.0));
    let leaf = s.albedo * vec3f(1.05, 1.35, 0.5) * s.through * glow;
    // Shaded leaves pass on light too, from the sky behind them and from sunlit leaves around.
    let passed = vec3f(0.9, 1.3, 0.35) * s.through;
    let sky = sky_irradiance(pos, s.normal) * open * (1.0 + passed);
    // Sunlit plants and ground around light each other up from below.
    let around = s.albedo * frame.sun_illuminance * sun_transmittance(pos) * vec3f(0.028, 0.036, 0.014)
        * (0.65 - 0.35 * dot(s.normal, up)) * (0.25 + 0.75 * open + 2.5 * passed) * saturate(dot(up, sun_dir) + 0.1);
    let half_way = normalize(to_eye + sun_dir);
    // Leaf cards share one bent normal, so a sharp highlight would light a whole card at once.
    let rough = max(s.roughness, 0.42 + 0.2 * step(0.01, s.through));
    let shine = exp2(10.0 * (1.0 - rough) + 1.0);
    let fresnel = 0.04 + 0.96 * pow(1.0 - saturate(dot(to_eye, half_way)), 5.0);
    let gloss = pow(saturate(dot(s.normal, half_way)), shine) * (shine + 8.0) / 25.13 * fresnel * saturate(facing) * open;
    // Waxy leaves seen at a slant mirror the sky, which gives some of them a cool sheen.
    let slant = pow(1.0 - abs(dot(s.normal, to_eye)), 3.0);
    let sheen = sky / 3.14159 * (0.03 + 0.3 * slant) * (1.0 - rough);
    let ambient = s.albedo / 3.14159 * (sky + glow_light(pos, s.normal)) + around + sheen;
    let color = ambient + (s.albedo * front + leaf) / 3.14159 * sun + sun * gloss;
    let weights = vec3f(0.25, 0.6, 0.15);
    // `crown` holds the shade between leaves already, so screen-space occlusion only adds a little.
    let share = dot(ambient, weights) / max(dot(color, weights), 1e-6);
    return vec4f(color, share * (1.0 - 0.7 * saturate(s.through * 2.0)));
}

// Bend `normal` by a tangent space normal map without stored tangents.
fn bumped(normal: vec3f, pos: vec3f, uv: vec2f, xy: vec2f) -> vec3f {
    let dp1 = dpdx(pos);
    let dp2 = dpdy(pos);
    let du1 = dpdx(uv);
    let du2 = dpdy(uv);
    let p1 = cross(dp2, normal);
    let p2 = cross(normal, dp1);
    let t = p1 * du1.x + p2 * du2.x;
    let b = p1 * du1.y + p2 * du2.y;
    let size = max(dot(t, t), dot(b, b));
    if size < 1e-20 {
        return normal;
    }
    let k = inverseSqrt(size);
    return normalize(normal + (t * xy.x + b * xy.y) * k);
}

@fragment
fn fs_solid(in: Out) -> @location(0) vec4f {
    var albedo = textureSample(albedo_map, surface, in.uv, in.layer).rgb;
    var detail = textureSample(detail_map, surface, in.uv, in.layer);
    let moss = textureSample(albedo_map, surface, in.uv * MOSS_SCALE, MOSS_LAYER).rgb;
    let moss_detail = textureSample(detail_map, surface, in.uv * MOSS_SCALE, MOSS_LAYER);
    if faded(in.fade, in.clip.xy) {
        discard;
    }
    // Moss starts in the crevices, where the bark is dark.
    let grown = smoothstep(0.35, 0.65, in.normal.w + (0.12 - dot(albedo, vec3f(0.33))) * 0.8);
    albedo = mix(albedo, moss, grown);
    detail = mix(detail, moss_detail, grown);
    let n = bumped(normalize(in.normal.xyz), in.pos, in.uv, detail.xy * 2.0 - 1.0);
    return shade(Surface(albedo * in.color.rgb, n, detail.z, 0.0, in.color.a, in.sky.x, in.sky.y), in.pos,
        shadow_at(in.pos, normalize(in.normal.xyz)) * cloud_shadow(in.pos));
}

@fragment
fn fs_leaf(in: Out) -> @location(0) vec4f {
    let albedo = textureSample(albedo_map, surface, in.uv, in.layer);
    let detail = textureSample(detail_map, surface, in.uv, in.layer);
    let n = bumped(normalize(in.normal.xyz), in.pos, in.uv, detail.xy * 2.0 - 1.0);
    // Someone who pushes through leaves does not get one flat across the eyes.
    let brushed = dot(in.pos, in.pos) < 1.7 && screen_noise(floor(in.clip.xy)) > smoothstep(0.55, 1.3, length(in.pos));
    if albedo.a < 0.5 || brushed || faded(in.fade, in.clip.xy) {
        discard;
    }
    // Leaves are too small for soft edges to show: one tap, a little towards the sun.
    let lit = shadow_fast(in.pos + frame.sun_dir * 0.12) * cloud_shadow(in.pos);
    var out = shade(Surface(tinted(albedo.rgb, in.bloom) * in.color.rgb, n, detail.z, 1.0 - detail.w, in.color.a, in.sky.x, in.sky.y), in.pos, lit);
    out += vec4f(albedo.rgb * in.color.rgb * max(in.normal.w, 0.0) * GLOW, 0.0);
    return out;
}

// Depth only, for shadows.
@fragment
fn fs_leaf_depth(in: Out) {
    let a = textureSample(albedo_map, surface, in.uv, in.layer).a;
    if a < 0.5 || faded(in.fade, in.clip.xy) {
        discard;
    }
}

// ---- Impostors ----------------------------------------------------------------------------

struct FarOut {
    @builtin(position) clip: vec4f,
    @location(0) pos: vec3f,
    // Position on each of the three nearest baked views, 0..1 within the view.
    @location(1) uv_a: vec2f,
    @location(2) uv_b: vec2f,
    @location(3) uv_c: vec2f,
    @location(4) @interpolate(flat) views: vec3u,
    @location(5) @interpolate(flat) weights: vec3f,
    @location(6) @interpolate(flat) turn_x: vec3f,
    @location(7) @interpolate(flat) turn_y: vec3f,
    @location(8) @interpolate(flat) turn_z: vec3f,
    @location(9) @interpolate(flat) tint: vec4f,
    @location(10) @interpolate(flat) layer_fade: vec2u,
    @location(11) @interpolate(flat) reach: f32,
    @location(12) up: f32,
};

// The upper half of all directions on a square, -1..1.
fn square_to_dir(e: vec2f) -> vec3f {
    let p = vec2f(e.x + e.y, e.x - e.y) * 0.5;
    return normalize(vec3f(p.x, 1.0 - abs(p.x) - abs(p.y), p.y));
}

fn dir_to_square(d: vec3f) -> vec2f {
    let v = vec3f(d.x, max(d.y, 0.0), d.z);
    let p = v.xz / (abs(v.x) + v.y + abs(v.z));
    return vec2f(p.x + p.y, p.x - p.y);
}

// Right and up of a baked view that looks at the plant from direction `d`.
fn view_axes(d: vec3f) -> mat2x3f {
    let right = normalize(cross(select(vec3f(0.0, 1.0, 0.0), vec3f(0.0, 0.0, -1.0), d.y > 0.999), d));
    return mat2x3f(right, cross(d, right));
}

fn on_view(id: vec2f, eye: vec3f, ray: vec3f) -> vec2f {
    let d = square_to_dir(id / (VIEWS - 1.0) * 2.0 - 1.0);
    let hit = eye + ray * (-dot(eye, d) / dot(ray, d));
    let axes = view_axes(d);
    return vec2f(dot(hit, axes[0]), -dot(hit, axes[1])) * 0.5 + 0.5;
}

@vertex
fn vs_far(@builtin(vertex_index) corner: u32, @builtin(instance_index) instance: u32) -> FarOut {
    let s = stand(instance);
    let reach = s.shape.reach * s.scale;
    let mid = s.base + s.up * (s.shape.middle * s.scale);
    let to_eye = select(normalize(-mid), view.toward.xyz, view.is_shadow == 1u);
    let side = normalize(cross(s.up + vec3f(1e-4, 0.0, 2e-4), to_eye));
    let q = vec2f(f32((0x32u >> corner) & 1u), f32((0x2cu >> corner) & 1u)) * 2.0 - 1.0;
    let pos = mid + (side * q.x + cross(to_eye, side) * q.y) * reach;

    // Plant space, in units of its reach, around its middle.
    let inverse = transpose(s.turn);
    // The sun is far from every tree. Seen from as near as the eye, a picture would be stretched past its own edge.
    let far = select(max(length(mid) / reach, 2.0), 200.0, view.is_shadow == 1u);
    let eye = inverse * (to_eye * far);
    let ray = inverse * ((pos - mid) / reach) - eye;
    let grid = clamp((dir_to_square(normalize(eye)) * 0.5 + 0.5) * (VIEWS - 1.0), vec2f(0.0), vec2f(VIEWS - 1.001));
    let cell = floor(grid);
    let f = grid - cell;
    let a = cell;
    let b = cell + select(vec2f(0.0, 1.0), vec2f(1.0, 0.0), f.x > f.y);
    let c = cell + 1.0;

    var out: FarOut;
    out.clip = view.view_proj * vec4f(pos, 1.0);
    out.pos = pos;
    out.uv_a = on_view(a, eye, ray);
    out.uv_b = on_view(b, eye, ray);
    out.uv_c = on_view(c, eye, ray);
    out.views = vec3u(u32(a.x + a.y * VIEWS), u32(b.x + b.y * VIEWS), u32(c.x + c.y * VIEWS));
    out.weights = vec3f(1.0 - max(f.x, f.y), abs(f.x - f.y), min(f.x, f.y));
    out.turn_x = s.turn[0];
    out.turn_y = s.turn[1];
    out.turn_z = s.turn[2];
    out.tint = vec4f(s.tint, s.sky);
    out.reach = reach;
    out.up = (dot(pos - s.base, s.up) / s.scale) / s.shape.height;
    out.layer_fade = vec2u(u32(max(s.shape.impostor, 0)), s.fade);
    return out;
}

struct Far { albedo: vec4f, detail: vec4f };

fn far_view(uv: vec2f, id: u32, layer: u32, weight: f32, dx: vec2f, dy: vec2f) -> Far {
    let at = (vec2f(f32(id % 8u), f32(id / 8u)) + clamp(uv, vec2f(0.004), vec2f(0.996))) / VIEWS;
    let albedo = textureSampleGrad(far_albedo, far_sampler, at, layer, dx, dy);
    let detail = textureSampleGrad(far_detail, far_sampler, at, layer, dx, dy);
    return Far(albedo * weight, detail * weight);
}

fn far_sample(in: FarOut) -> Far {
    let dx = dpdx(in.uv_a) / VIEWS;
    let dy = dpdy(in.uv_a) / VIEWS;
    let a = far_view(in.uv_a, in.views.x, in.layer_fade.x, in.weights.x, dx, dy);
    let b = far_view(in.uv_b, in.views.y, in.layer_fade.x, in.weights.y, dx, dy);
    let c = far_view(in.uv_c, in.views.z, in.layer_fade.x, in.weights.z, dx, dy);
    return Far(a.albedo + b.albedo + c.albedo, a.detail + b.detail + c.detail);
}

// Far crowns are a few pixels wide. Letting the noise decide around the edge keeps their
// coverage right on average instead of thinning them out.
fn far_misses(alpha: f32, in: FarOut) -> bool {
    let texels = max(length(dpdx(in.uv_a)), length(dpdy(in.uv_a))) * 96.0;
    let spread = saturate(texels * 0.5 - 0.25) * 0.35;
    return alpha < 0.45 + (screen_noise(floor(in.clip.xy) + 17.0) - 0.5) * spread;
}

@fragment
fn fs_far(in: FarOut) -> @location(0) vec4f {
    let s = far_sample(in);
    let gone = far_misses(s.albedo.a, in);
    if gone || faded(in.layer_fade.y, in.clip.xy) {
        discard;
    }
    // Both maps are stored multiplied by coverage.
    let albedo = s.albedo.rgb / s.albedo.a;
    let detail = s.detail / s.albedo.a;
    let e = detail.xy * 2.0 - 1.0;
    var local = vec3f(e.x, 1.0 - abs(e.x) - abs(e.y), e.y);
    if local.y < 0.0 {
        let k = select(vec2f(-1.0), vec2f(1.0), local.xz >= vec2f(0.0));
        let folded = (1.0 - abs(local.zx)) * k;
        local = vec3f(folded.x, local.y, folded.y);
    }
    let n = normalize(mat3x3f(in.turn_x, in.turn_y, in.turn_z) * local);
    // Shadow maps are too coarse out here for crown on crown, so height within the forest and
    // taller neighbours stand in for it.
    let deep = depth_in_forest(in.up) * in.tint.a;
    // Ask above the crown, or a low sun would put every tree in its neighbour's shade.
    let above = in.turn_y * (in.reach * 2.0 * (1.0 - saturate(in.up)) + 6.0) + frame.sun_dir * in.reach;
    let lit = shadow_fast(in.pos + above) * cloud_shadow(in.pos) * smoothstep(0.15, 0.95, deep);
    // A whole crown lets far less light through than one leaf, so it has a sunny and a dark side.
    return shade(Surface(tinted(albedo, in.tint.rgb), n, 0.75, detail.w * 0.35, detail.z, in.tint.a * depth_in_forest(in.up),
        in.reach * 2.0 * (1.0 - saturate(in.up)) + 1.0), in.pos, lit);
}

// In a shadow the nearest view alone is close enough.
@fragment
fn fs_far_depth(in: FarOut) {
    var uv = in.uv_a;
    var id = in.views.x;
    if in.weights.y > max(in.weights.x, in.weights.z) {
        uv = in.uv_b;
        id = in.views.y;
    } else if in.weights.z > in.weights.x {
        uv = in.uv_c;
        id = in.views.z;
    }
    let at = (vec2f(f32(id % 8u), f32(id / 8u)) + clamp(uv, vec2f(0.004), vec2f(0.996))) / VIEWS;
    let alpha = textureSampleGrad(far_albedo, far_sampler, at, in.layer_fade.x, dpdx(in.uv_a) / VIEWS, dpdy(in.uv_a) / VIEWS).a;
    if alpha < 0.45 || faded(in.layer_fade.y, in.clip.xy) {
        discard;
    }
}
