struct Tile { offset: vec3f, pad: f32 };
@group(2) @binding(0) var<uniform> tile: Tile;

struct Vertex {
    @location(0) pos: vec3f,
    @location(1) normal: vec3f,
    // rock, snow, sand, forest
    @location(2) cover: vec4f,
};
struct Out {
    @builtin(position) clip: vec4f,
    @location(0) pos: vec3f,
    @location(1) normal: vec3f,
    @location(2) cover: vec4f,
};

@vertex
fn vs(v: Vertex) -> Out {
    let pos = v.pos + tile.offset;
    return Out(frame.view_proj * vec4f(pos, 1.0), pos, v.normal, v.cover);
}

@fragment
fn fs(in: Out) -> @location(0) vec4f {
    let n = normalize(in.normal);
    let up = up_at(in.pos);
    var albedo = mix(vec3f(0.16, 0.15, 0.08), vec3f(0.035, 0.07, 0.02), in.cover.w);
    albedo = mix(albedo, vec3f(0.42, 0.34, 0.22), in.cover.z);
    albedo = mix(albedo, vec3f(0.23, 0.2, 0.18), max(in.cover.x, smoothstep(0.85, 0.7, dot(n, up))));
    albedo = mix(albedo, vec3f(0.85), in.cover.y);
    let h = length(in.pos - frame.planet_center) - frame.planet_radius;
    albedo = select(albedo, vec3f(0.01, 0.03, 0.05), h <= 0.5);
    let sun = max(dot(n, frame.sun_dir), 0.0) * frame.sun_illuminance * sun_transmittance(in.pos)
        * shadow_at(in.pos, n) * cloud_shadow(in.pos);
    let sky = sky_irradiance(in.pos, n);
    // Alpha: the ambient share of this pixel's light, which is all that occlusion darkens.
    return vec4f(albedo / 3.14159 * (sun + sky), luminance(sky) / max(luminance(sun + sky), 1e-6));
}
