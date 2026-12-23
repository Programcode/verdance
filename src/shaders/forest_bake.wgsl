// Draws a plant from 64 directions into its page of the impostor atlas.
// Joined after forest.wgsl for the texture bindings and view directions.

struct Bake {
    // Which view, and the plant's bounds.
    id: vec2f,
    middle: f32,
    reach: f32,
};
@group(2) @binding(9) var<uniform> bake: Bake;

struct BakeOut {
    @builtin(position) clip: vec4f,
    @location(0) normal: vec4f,
    @location(1) uv: vec2f,
    @location(2) color: vec4f,
    @location(3) @interpolate(flat) layer: u32,
};

@vertex
fn vs_bake(v: Vertex) -> BakeOut {
    let d = square_to_dir(bake.id / (VIEWS - 1.0) * 2.0 - 1.0);
    let axes = view_axes(d);
    let p = (v.pos - vec3f(0.0, bake.middle, 0.0)) / bake.reach;
    var out: BakeOut;
    out.clip = vec4f(dot(p, axes[0]), dot(p, axes[1]), dot(p, d) * 0.5 + 0.5, 1.0);
    out.normal = v.normal;
    out.uv = v.uv;
    out.color = vec4f(v.color.rgb * 2.0, v.color.a);
    out.layer = v.wind.w;
    return out;
}

struct BakeTargets {
    @location(0) albedo: vec4f,
    @location(1) detail: vec4f,
};

@fragment
fn fs_bake(in: BakeOut) -> BakeTargets {
    var albedo = textureSample(albedo_map, surface, in.uv, in.layer);
    let detail = textureSample(detail_map, surface, in.uv, in.layer);
    let moss = textureSample(albedo_map, surface, in.uv * MOSS_SCALE, MOSS_LAYER).rgb;
    if in.layer >= 6u {
        if albedo.a < 0.5 {
            discard;
        }
    } else {
        albedo = vec4f(mix(albedo.rgb, moss, smoothstep(0.35, 0.65, in.normal.w)), 1.0);
    }
    let n = normalize(in.normal.xyz);
    var e = n.xz / (abs(n.x) + abs(n.y) + abs(n.z));
    if n.y < 0.0 {
        e = (1.0 - abs(e.yx)) * select(vec2f(-1.0), vec2f(1.0), e >= vec2f(0.0));
    }
    let through = select(0.0, 1.0 - detail.w, in.layer >= 6u);
    return BakeTargets(vec4f(albedo.rgb * in.color.rgb, 1.0), vec4f(e * 0.5 + 0.5, in.color.a, through));
}
