// Light on paint, stone and metal, for the lander and props. Needs shadow.wgsl in front.
//
// `v` points to the eye. `given` is light the surface gives off itself. `open` is its own shade from the sky, `sky` the
// share of the sky that what stands around leaves free, and `lamps` the light of glows nearby.
fn solid_light(pos: vec3f, n: vec3f, v: vec3f, color: vec3f, rough: f32, metal: f32, given: vec3f, open: f32, sky: f32, lamps: vec3f) -> vec4f {
    let up = up_at(pos);
    let l = frame.sun_dir;
    let h = normalize(l + v);
    let nl = saturate(dot(n, l));
    let nv = saturate(dot(n, v)) + 1e-3;
    let nh = saturate(dot(n, h));
    let a2 = pow(rough, 4.0);
    let d = a2 / (3.14159 * pow(nh * nh * (a2 - 1.0) + 1.0, 2.0));
    let k = rough * rough * 0.5;
    let vis = 0.25 / ((nl * (1.0 - k) + k) * (nv * (1.0 - k) + k));
    let f0 = mix(vec3f(0.04), color, metal);
    let fresnel = f0 + (1.0 - f0) * pow(1.0 - saturate(dot(h, v)), 5.0);
    let sun = frame.sun_illuminance * sun_transmittance(pos) * shadow_at(pos, n) * cloud_shadow(pos);
    let direct = sun * nl * (color * (1.0 - metal) / 3.14159 + fresnel * d * vis);

    let mirror = reflect(-v, n);
    let rim = f0 + (max(vec3f(1.0 - rough), f0) - f0) * pow(max(1.0 - nv, 0.0), 5.0);
    let around = open * (color * (1.0 - metal) * sky_irradiance(pos, n) + rim * sky_irradiance(pos, mirror)) / 3.14159 * sky
        + color * (1.0 - metal) / 3.14159 * lamps;
    // Glass and clean paint mirror the sky itself.
    let above = smoothstep(-0.05, 0.1, dot(mirror, up));
    let shine = rim * (sky_radiance(mirror) - sky_irradiance(pos, mirror) / 3.14159) * above * (1.0 - smoothstep(0.05, 0.35, rough)) * sky;
    let total = direct + around + shine + given;
    let luma = vec3f(0.3, 0.6, 0.1);
    return vec4f(total, dot(around, luma) / max(dot(total, luma), 1e-6));
}
