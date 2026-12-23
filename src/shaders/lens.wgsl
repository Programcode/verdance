// What the screen-space passes in light.rs need beyond the frame uniform.
struct Lens {
    // World axes scaled to the screen edge: a pixel lies at
    // (forward + x * right + y * up) * distance, x and y in clip space. right.w: near plane.
    right: vec4f,
    up: vec4f,
    forward: vec4f,
    // Mist: floor height above sea, thickness, density per metre at the floor, reach. Metres.
    mist: vec4f,
    // How the mist floor climbs along world axes. w: steps along each ray.
    mist_slope: vec4f,
    // Occlusion slices, occlusion steps, mist brightness, unused.
    quality: vec4f,
}

fn gradient_noise(pixel: vec2f) -> f32 {
    let p = pixel + 5.588238 * f32(frame.frame_index % 64u);
    return fract(52.9829189 * fract(dot(p, vec2f(0.06711056, 0.00583715))));
}
