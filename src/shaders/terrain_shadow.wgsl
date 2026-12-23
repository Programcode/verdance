@vertex
fn vs(@location(0) pos: vec4f, @location(1) coarse: vec3f, tile: Tile) -> @builtin(position) vec4f {
    return caster.view_proj * vec4f(place(tile, pos.xyz, coarse).pos, 1.0);
}
