struct Pose {
    rows: array<vec4f, 3>,
};
@group(2) @binding(0) var<uniform> pose: Pose;

struct Hull {
    @builtin(position) clip: vec4f,
    @location(0) pos: vec3f,
    @location(1) normal: vec3f,
    @location(2) paint: vec4f,
    @location(3) finish: vec3f,
    @location(4) own: vec3f,
};

fn turn(v: vec3f) -> vec3f {
    return vec3f(dot(pose.rows[0].xyz, v), dot(pose.rows[1].xyz, v), dot(pose.rows[2].xyz, v));
}

@vertex
fn vs(@location(0) pos: vec3f, @location(1) normal: vec3f, @location(2) paint: vec4f, @location(3) finish: vec3f) -> Hull {
    let world = turn(pos) + vec3f(pose.rows[0].w, pose.rows[1].w, pose.rows[2].w);
    return Hull(frame.view_proj * vec4f(world, 1.0), world, turn(normal), paint, finish, pos);
}

fn grain(p: vec3f) -> f32 {
    let c = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let h = vec4f(hash12(c.xy + c.z * 17.0), hash12(c.xy + vec2f(1.0, 0.0) + c.z * 17.0),
        hash12(c.xy + vec2f(0.0, 1.0) + c.z * 17.0), hash12(c.xy + 1.0 + c.z * 17.0));
    let k = vec4f(hash12(c.xy + (c.z + 1.0) * 17.0), hash12(c.xy + vec2f(1.0, 0.0) + (c.z + 1.0) * 17.0),
        hash12(c.xy + vec2f(0.0, 1.0) + (c.z + 1.0) * 17.0), hash12(c.xy + 1.0 + (c.z + 1.0) * 17.0));
    let a = mix(mix(h.x, h.y, u.x), mix(h.z, h.w, u.x), u.y);
    let b = mix(mix(k.x, k.y, u.x), mix(k.z, k.w, u.x), u.y);
    return mix(a, b, u.z);
}

@fragment
fn fs(in: Hull) -> @location(0) vec4f {
    let v = -normalize(in.pos);
    var n = normalize(in.normal);
    // Surfaces are open sheets, so face whoever looks.
    n *= sign(dot(n, v) + 1e-4);
    let up = up_at(in.pos);
    // Dust and mud climb from the feet, paint is rubbed thin in patches.
    let rough_spots = grain(in.own * 5.0) * 0.6 + grain(in.own * 19.0) * 0.4;
    let mud = (1.0 - smoothstep(0.1, 1.5, in.own.y + (rough_spots - 0.5) * 0.9)) * in.finish.y;
    let worn = smoothstep(0.62, 0.74, rough_spots) * in.finish.y * (1.0 - in.finish.x);
    var color = mix(in.paint.rgb, in.paint.rgb * 0.45 + 0.05, worn * 0.7);
    color = mix(color, vec3f(0.13, 0.095, 0.055), mud * 0.85);
    let rough = clamp(mix(in.paint.a, 0.9, max(mud, worn * 0.5)), 0.05, 1.0);
    let metal = in.finish.x * (1.0 - mud);

    // Undersides sit in their own shade.
    let open = 0.45 + 0.55 * saturate(dot(n, up) * 0.5 + 0.5 + in.own.y * 0.12);
    return solid_light(in.pos, n, v, color, rough, metal, in.paint.rgb * in.finish.z, open, 1.0, vec3f(0.0));
}
