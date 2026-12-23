struct Tile { offset: vec3f, pad: f32 };
@group(2) @binding(0) var<uniform> tile: Tile;

@vertex
fn vs(@location(0) pos: vec3f) -> @builtin(position) vec4f {
    return caster.view_proj * vec4f(pos + tile.offset, 1.0);
}
