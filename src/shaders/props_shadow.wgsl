@vertex
fn vs(@location(0) pos: vec3f, @location(4) x: vec4f, @location(5) y: vec4f, @location(6) z: vec4f) -> @builtin(position) vec4f {
    let p = vec4f(pos, 1.0);
    return caster.view_proj * vec4f(dot(x, p), dot(y, p), dot(z, p), 1.0);
}
