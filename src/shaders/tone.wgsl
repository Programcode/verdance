// Light to picture: bloom, exposure, a filmic curve and a gentle grade.
@group(1) @binding(0) var hdr_tex: texture_2d<f32>;
@group(1) @binding(1) var bloom_tex: texture_2d<f32>;
@group(1) @binding(2) var linear_clamp: sampler;
@group(1) @binding(3) var<storage, read> exposure: array<f32, 4>;

// AgX after Troy Sobotka, with Benjamin Wrensch's fit of the curve (MIT).
fn filmic(color: vec3f) -> vec3f {
    let inset = mat3x3f(
        0.842479062253094, 0.0423282422610123, 0.0423756549057051,
        0.0784335999999992, 0.878468636469772, 0.0784336,
        0.0792237451477643, 0.0791661274605434, 0.879142973793104);
    let outset = mat3x3f(
        1.19687900512017, -0.0528968517574562, -0.0529716355144438,
        -0.0980208811401368, 1.15190312990417, -0.0980434501171241,
        -0.0990297440797205, -0.0989611768448433, 1.15107367264116);
    let x = saturate((log2(max(inset * color, vec3f(1e-10))) + 12.47393) / 16.5);
    let x2 = x * x;
    let x4 = x2 * x2;
    var v = 15.5 * x4 * x2 - 40.14 * x4 * x + 31.96 * x4 - 6.868 * x2 * x + 0.4298 * x2 + 0.1191 * x - 0.00232;
    // Grade in display space. The sun brings its own warmth (`warm_sun`), so this only turns
    // the brightest light gold. Middle tones keep their true colour, blue stays blue, and
    // shade is quieter and leans blue-green.
    let l = dot(v, vec3f(0.2126, 0.7152, 0.0722));
    let lean = (v.r - v.b) / max(max(v.r, v.b), 1e-4);
    // Gold belongs to the ground. It fades from 4 km up to 65 km, and from above the air
    // clouds and snow are white with a trace of warmth.
    let high = smoothstep(12.0, 16.0, log2(max(frame.eye_height, 1.0)));
    // Around the great storm there is no gold: its cloud is white above and blue-grey below. Under it, what light
    // gets in stays warm.
    let cold = frame.storm.w * (1.0 - smoothstep(2.5e5, 5.0e5, length(frame.storm.xyz))) * (1.0 - frame.storm_here.x);
    let gold = mix(vec3f(1.0), mix(vec3f(1.1, 1.0, 0.82), vec3f(1.0, 1.01, 1.03), cold), smoothstep(0.42, 0.7, l));
    let warm = mix(gold, mix(vec3f(1.09, 1.08, 1.065), vec3f(1.11, 1.06, 0.99), smoothstep(0.0, 0.3, lean)), high);
    let bright = mix(vec3f(0.95, 1.0, 1.05), warm, smoothstep(-0.32, 0.02, lean));
    let shade = 1.0 - smoothstep(0.1, 0.5, l);
    v = mix(v, vec3f(l), 0.22 * shade * (1.0 - high));
    v *= mix(mix(vec3f(0.84, 1.0, 1.2), vec3f(0.86, 1.0, 1.08), high), bright, 1.0 - shade);
    // More contrast than AgX has by itself, rolling off to a clean white.
    // In the dark it works on brightness alone, or the weaker colours vanish and leaves turn neon.
    let steep = pow(max(v, vec3f(0.0)), vec3f(1.42)) * 1.38;
    // Shade on the ground stays open enough to look into; space keeps its black.
    let even = max(v, vec3f(0.0)) * pow(max(l, 1e-4), mix(0.2, 0.34, high)) * mix(1.14, 1.28, high);
    v = mix(even, steep, smoothstep(0.1, 0.45, l));
    let v2 = v * v;
    v = v / sqrt(sqrt(1.0 + v2 * v2));
    let g = dot(v, vec3f(0.2126, 0.7152, 0.0722));
    // Only the sky and true reds and oranges, like flowers, get stronger. Leaves would turn neon.
    let most = max(v.r, max(v.g, v.b));
    let chroma = (most - min(v.r, min(v.g, v.b))) / max(most, 1e-4);
    let ember = saturate((v.r - v.b) / max(most, 1e-4)) * smoothstep(0.1, 0.3, v.r - v.g);
    let blue = smoothstep(0.08, 0.35, chroma) * (1.0 - smoothstep(-0.3, 0.0, lean));
    v = max(g + (v - g) * (1.0 + (0.18 * blue + 0.3 * ember) * smoothstep(0.02, 0.3, g)), vec3f(0.0));
    return pow(saturate(outset * v), vec3f(2.2));
}

fn load(p: vec2i) -> vec3f {
    return textureLoad(hdr_tex, clamp(p, vec2i(0), vec2i(textureDimensions(hdr_tex)) - 1), 0).rgb;
}

@fragment
fn fs(in: Screen) -> @location(0) vec4f {
    let p = vec2i(in.pos.xy);
    let gain = exposure[0];
    // Bring back the bite that gathering frames softens.
    let c = load(p) * gain;
    let around = array(load(p + vec2i(1, 0)) * gain, load(p - vec2i(1, 0)) * gain,
        load(p + vec2i(0, 1)) * gain, load(p - vec2i(0, 1)) * gain);
    let low = min(c, min(min(around[0], around[1]), min(around[2], around[3])));
    let high = max(c, max(max(around[0], around[1]), max(around[2], around[3])));
    let mean = (around[0] + around[1] + around[2] + around[3]) * 0.25;
    var color = clamp(c + (c - mean) * 0.45, low, high);

    let bloom = textureSampleLevel(bloom_tex, linear_clamp, in.uv, 0.0).rgb * gain;
    color = mix(color, bloom, 0.08);

    // Pull the veil down by brightness, so colours in the shade keep their hue.
    let veil = exposure[2] * gain;
    let bright = max(luminance(color), 1e-6);
    color *= max(bright - veil, bright * bright / (bright + veil * 3.0) * 0.35) / bright;

    let q = in.uv * 2.0 - 1.0;
    color *= 1.0 - 0.16 * smoothstep(0.3, 2.0, dot(q, q));
    var shown = filmic(color);
    // Fine grain hides banding in the sky.
    shown += (hash12(in.pos.xy + f32(frame.frame_index % 512u) * 1.618) - 0.5) / 255.0 * (0.4 + shown);
    return vec4f(shown, 1.0);
}
