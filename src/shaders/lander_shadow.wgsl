struct Pose {
    rows: array<vec4f, 3>,
};
@group(2) @binding(0) var<uniform> pose: Pose;

@vertex
fn vs(@location(0) pos: vec3f) -> @builtin(position) vec4f {
    let p = vec4f(pos, 1.0);
    return caster.view_proj * vec4f(dot(pose.rows[0], p), dot(pose.rows[1], p), dot(pose.rows[2], p), 1.0);
}
