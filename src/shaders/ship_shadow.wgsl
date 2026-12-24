struct Place { x: vec4f, y: vec4f, z: vec4f };
@group(2) @binding(0) var<uniform> place: Place;

@vertex
fn vs(@location(0) pos: vec3f) -> @builtin(position) vec4f {
    let p = vec4f(pos, 1.0);
    return caster.view_proj * vec4f(dot(place.x, p), dot(place.y, p), dot(place.z, p), 1.0);
}
