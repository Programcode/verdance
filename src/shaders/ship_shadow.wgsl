struct Place { x: vec4f, y: vec4f, z: vec4f, panes: array<vec4f, 2>, failing: vec4f, beats: vec4f, drive: vec4f, movers: array<mat3x4f, 10> };
@group(2) @binding(0) var<uniform> place: Place;

@vertex
fn vs(@location(0) pos: vec3f, @location(3) finish: vec4u) -> @builtin(position) vec4f {
    let p = vec4f(vec4f(pos, 1.0) * place.movers[finish.w & 15u], 1.0);
    return caster.view_proj * vec4f(dot(place.x, p), dot(place.y, p), dot(place.z, p), 1.0);
}
