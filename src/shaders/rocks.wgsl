// Placing boulders. Shared by their picture and their shadow.

struct Stone {
    @location(0) pos: vec3f,
    @location(1) normal: vec3f,
    // Middle relative to the eye, and metres across.
    @location(2) at_size: vec4f,
    // Quaternion.
    @location(3) turn: vec4f,
};

fn turned_by(q: vec4f, v: vec3f) -> vec3f {
    return v + 2.0 * cross(q.xyz, cross(q.xyz, v) + q.w * v);
}
