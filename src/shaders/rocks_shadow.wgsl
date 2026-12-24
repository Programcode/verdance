@vertex
fn rock_vs(s: Stone) -> @builtin(position) vec4f {
    return caster.view_proj * vec4f(s.at_size.xyz + turned_by(s.turn, s.pos) * s.at_size.w, 1.0);
}
