// Picks which plants to draw and how. Runs once per view in three steps: count what lands in each
// bin, turn counts into offsets and draw arguments, then write the list of plants.

struct Draw {
    index_count: u32,
    instance_count: u32,
    first_index: u32,
    base_vertex: u32,
    first_instance: u32,
};

struct Bins {
    // Bin of each draw, and how many draws and bins there are.
    draws: u32,
    bins: u32,
    // Where the plant list starts in `visible`, after the bin offsets.
    list: u32,
    capacity: u32,
};

@group(1) @binding(0) var<uniform> view: View;
@group(1) @binding(1) var<storage, read> cells: array<Cell>;
@group(1) @binding(2) var<storage, read> plants: array<Plant>;
@group(1) @binding(3) var<storage, read> shapes: array<Shape>;
// One entry per visible group of 64 plants: group number, how many plants it holds.
@group(1) @binding(4) var<storage, read> chunks: array<vec2u>;
@group(1) @binding(5) var<storage, read_write> counts: array<atomic<u32>>;
@group(1) @binding(6) var<storage, read_write> visible: array<u32>;
@group(1) @binding(7) var<storage, read_write> draws: array<Draw>;
@group(1) @binding(8) var<uniform> bins: Bins;

struct Pick {
    // Up to two bins while one mesh fades into the next. 0xffffffff is none.
    bin: vec2u,
    fade: vec2u,
};

const NONE: u32 = 0xffffffffu;

// 10 bits: 9 of progress, then whether the plant is on its way out.
fn fade_bits(t: f32, leaving: bool) -> u32 {
    return u32(clamp(t, 0.0, 1.0) * 511.0) << 1u | u32(leaving);
}

fn pick(p: Plant) -> Pick {
    var out = Pick(vec2u(NONE), vec2u(fade_bits(1.0, false)));
    let s = shapes[plant_shape(p)];
    let c = cells[p.cell];
    let scale = plant_scale(p);
    let up = unpack_oct(p.up);
    let pos = c.offset + p.pos;
    let mid = pos + up * (s.middle * scale);
    let reach = s.reach * scale;
    for (var i = 0; i < 6; i++) {
        if dot(view.planes[i].xyz, mid) + view.planes[i].w < -reach {
            return out;
        }
    }
    let d = length(mid);
    let range = plant_range(p, s);
    if d > range || reach < view.smallest * d || reach < view.toward.w {
        return out;
    }
    // Flat pictures of trees need their distance most.
    let trees = select(vec3f(1.0), vec3f(view.trees.xx, mix(1.0, view.trees.x, 0.6)), s.impostor >= 0);
    let until = s.until * trees * (scale * view.detail);
    var lod = 0u;
    while lod < 3u && d > until[lod] {
        lod++;
    }
    let last = select(2u, 3u, s.impostor >= 0);
    lod = min(lod, last);
    let ring = u32(clamp(log2(d / 45.0), 0.0, f32(FAR_RINGS) - 1.0));
    out.bin.x = select(s.bin + lod, ring, lod == 3u);
    if lod < last {
        let t = (d - until[lod] * FADE) / (until[lod] * (1.0 - FADE));
        if t > 0.0 {
            out.bin.y = select(s.bin + lod + 1u, ring, lod + 1u == 3u);
            out.fade = vec2u(fade_bits(t, true), fade_bits(t, false));
            return out;
        }
    }
    if s.dithers == 1u {
        let t = (d - range * 0.9) / (range * 0.1);
        if t > 0.0 {
            out.fade.x = fade_bits(t, true);
        } else if c.grown < 1.0 {
            out.fade.x = fade_bits(c.grown, false);
        }
    }
    return out;
}

@compute @workgroup_size(64)
fn count(@builtin(workgroup_id) group: vec3u, @builtin(local_invocation_index) i: u32) {
    let chunk = chunks[group.x];
    if i >= chunk.y {
        return;
    }
    let p = pick(plants[chunk.x * 64u + i]);
    if p.bin.x != NONE {
        atomicAdd(&counts[p.bin.x], 1u);
    }
    if p.bin.y != NONE {
        atomicAdd(&counts[p.bin.y], 1u);
    }
}

@compute @workgroup_size(1)
fn offsets() {
    var at = 0u;
    // Meshes first: if the list ever overflows, the far impostors are the ones to go.
    for (var k = FAR_RINGS; k < bins.bins + FAR_RINGS; k++) {
        let bin = k % bins.bins;
        let n = min(atomicLoad(&counts[bin]), bins.capacity - at);
        visible[bin] = bins.list + at;
        // Two draws share each bin: solid parts, then leaves.
        draws[bin * 2u].instance_count = n;
        draws[bin * 2u + 1u].instance_count = n;
        // The next step counts up again from zero.
        atomicStore(&counts[bin], 0u);
        visible[bins.bins + bin] = n;
        at += n;
    }
}

fn put(bin: u32, entry: u32) {
    let at = atomicAdd(&counts[bin], 1u);
    if at < visible[bins.bins + bin] {
        visible[visible[bin] + at] = entry;
    }
}

@compute @workgroup_size(64)
fn list(@builtin(workgroup_id) group: vec3u, @builtin(local_invocation_index) i: u32) {
    let chunk = chunks[group.x];
    if i >= chunk.y {
        return;
    }
    let id = chunk.x * 64u + i;
    let p = pick(plants[id]);
    if p.bin.x != NONE {
        put(p.bin.x, id | p.fade.x << 21u);
    }
    if p.bin.y != NONE {
        put(p.bin.y, id | p.fade.y << 21u);
    }
}
