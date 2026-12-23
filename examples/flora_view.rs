//! Looks at the plants without a GPU: a small software rasterizer with sun, shadow and sky.
//!
//!     cargo run --release --example flora_view -- OUT_DIR "PICTURE" "PICTURE" ...
//!
//! A picture is a file name, a mode and its arguments. Write plant names with dashes.
//!
//!     "a textures"                     every texture layer
//!     "b plant tree-fern 0 1"          variant 0, detail level 1, from three sides
//!     "c variants tree-fern"           all variants side by side
//!     "d lods tree-fern 0"             all detail levels of variant 0
//!     "e close finroot 0 X Y Z X Y Z"  from the first point, looking at the second
//!     "f grove" / "g up" / "h air"     a patch of forest from the ground, looking up, and from above

use glam::{Mat4, Vec2, Vec3, Vec4};
use rayon::prelude::*;
use verdance::flora::{Flora, Kind, Vertex, layer};

struct Item {
    mesh: usize,
    at: Mat4,
}

struct View {
    eye: Vec3,
    target: Vec3,
    /// Vertical field of view in degrees, or a negative orthographic half height in metres.
    fov: f32,
    haze: f32,
}

struct Tri {
    /// Screen x, y, 1/w-like depth (larger is nearer), and w for perspective correction.
    s: [Vec3; 3],
    inv_w: [f32; 3],
    uv: [Vec2; 3],
    item: u32,
    idx: [u32; 3],
    layer: u32,
    mip: f32,
}

struct Raster {
    w: usize,
    h: usize,
    depth: Vec<f32>,
    /// Triangle and barycentrics.
    hit: Vec<(u32, f32, f32)>,
    tris: Vec<Tri>,
}

fn texel(level: &[u8], size: usize, x: i32, y: i32, wrap: bool) -> Vec4 {
    let f = |v: i32| {
        if wrap {
            v.rem_euclid(size as i32) as usize
        } else {
            v.clamp(0, size as i32 - 1) as usize
        }
    };
    let i = (f(y) * size + f(x)) * 4;
    Vec4::new(
        level[i] as f32,
        level[i + 1] as f32,
        level[i + 2] as f32,
        level[i + 3] as f32,
    ) / 255.0
}

fn sample(t: &verdance::flora::TextureArray, l: u32, uv: Vec2, mip: f32, srgb: bool) -> Vec4 {
    let mips = &t.layers[l as usize];
    let m = (mip.round().max(0.0) as usize).min(mips.len() - 1);
    let size = t.size as usize >> m;
    let p = uv * size as f32 - 0.5;
    let (i, f) = (p.floor(), p - p.floor());
    let wrap = l < layer::FIRST_LEAF;
    let g = |dx: i32, dy: i32| {
        let mut c = texel(&mips[m], size, i.x as i32 + dx, i.y as i32 + dy, wrap);
        if srgb {
            c = (c.truncate().powf(2.2)).extend(c.w);
        }
        c
    };
    g(0, 0).lerp(g(1, 0), f.x).lerp(g(0, 1).lerp(g(1, 1), f.x), f.y)
}

fn raster(f: &Flora, items: &[Item], proj: Mat4, w: usize, h: usize) -> Raster {
    let tris: Vec<Tri> = items
        .par_iter()
        .enumerate()
        .flat_map_iter(|(n, it)| {
            let m = &f.meshes[it.mesh];
            let mvp = proj * it.at;
            let base = m.base_vertex as u32;
            let range = m.solid.start as usize..m.cutout.end as usize;
            f.indices[range].chunks(3).filter_map(move |t| {
                let idx = [t[0] + base, t[1] + base, t[2] + base];
                let v = idx.map(|i| &f.vertices[i as usize]);
                let c = v.map(|v| mvp * Vec3::from(v.pos).extend(1.0));
                if c.iter().any(|c| c.w < 0.05) {
                    return None;
                }
                let s = c.map(|c| {
                    Vec3::new(
                        (c.x / c.w * 0.5 + 0.5) * w as f32,
                        (0.5 - c.y / c.w * 0.5) * h as f32,
                        c.z / c.w,
                    )
                });
                let (lo, hi) = (s[0].min(s[1]).min(s[2]), s[0].max(s[1]).max(s[2]));
                if hi.x < 0.0 || hi.y < 0.0 || lo.x > w as f32 || lo.y > h as f32 {
                    return None;
                }
                let uv = v.map(|v| Vec2::from(v.uv));
                let area = (s[1] - s[0]).truncate().perp_dot((s[2] - s[0]).truncate()).abs();
                let tex = (uv[1] - uv[0]).perp_dot(uv[2] - uv[0]).abs()
                    * (f.textures.albedo.size as f32).powi(2);
                Some(Tri {
                    s,
                    inv_w: c.map(|c| 1.0 / c.w),
                    uv,
                    item: n as u32,
                    idx,
                    layer: v[0].wind[3] as u32,
                    mip: 0.5 * (tex / area.max(1e-6)).max(1e-6).log2(),
                })
            })
        })
        .collect();
    const BAND: usize = 32;
    let bands = h.div_ceil(BAND);
    let mut bins = vec![Vec::new(); bands];
    for (i, t) in tris.iter().enumerate() {
        let lo = t.s.iter().fold(f32::MAX, |a, p| a.min(p.y)).max(0.0) as usize / BAND;
        let hi = t.s.iter().fold(0.0f32, |a, p| a.max(p.y)).min(h as f32 - 1.0) as usize / BAND;
        for b in lo..=hi.min(bands - 1) {
            bins[b].push(i as u32);
        }
    }
    let mut depth = vec![0.0f32; w * h];
    let mut hit = vec![(u32::MAX, 0.0, 0.0); w * h];
    (depth.par_chunks_mut(w * BAND))
        .zip(hit.par_chunks_mut(w * BAND))
        .enumerate()
        .for_each(|(b, (depth, hit))| {
            let y0 = b * BAND;
            let rows = depth.len() / w;
            for &i in &bins[b] {
                let t = &tris[i as usize];
                let [p, q, r] = t.s.map(|s| s.truncate());
                let area = (q - p).perp_dot(r - p);
                // Solid parts are closed, so their back faces are skipped as in the engine.
                if area.abs() < 1e-7 || (t.layer < layer::FIRST_LEAF && area > 0.0) {
                    continue;
                }
                let lo = p.min(q).min(r);
                let hi = p.max(q).max(r);
                let ys = (lo.y.max(y0 as f32) as usize)..((hi.y + 1.0).min((y0 + rows) as f32) as usize);
                for y in ys {
                    for x in (lo.x.max(0.0) as usize)..((hi.x + 1.0).min(w as f32) as usize) {
                        let c = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                        let u = (c - p).perp_dot(r - p) / area;
                        let v = (q - p).perp_dot(c - p) / area;
                        if u < 0.0 || v < 0.0 || u + v > 1.0 {
                            continue;
                        }
                        let k = (y - y0) * w + x;
                        let z = t.s[0].z * (1.0 - u - v) + t.s[1].z * u + t.s[2].z * v;
                        if z <= depth[k] {
                            continue;
                        }
                        let (a, b, d) = (
                            t.inv_w[0] * (1.0 - u - v),
                            t.inv_w[1] * u,
                            t.inv_w[2] * v,
                        );
                        let n = 1.0 / (a + b + d);
                        let (u, v) = (b * n, d * n);
                        if t.layer >= layer::FIRST_LEAF {
                            let uv = t.uv[0] * (1.0 - u - v) + t.uv[1] * u + t.uv[2] * v;
                            if sample(&f.textures.albedo, t.layer, uv, t.mip, false).w < 0.5 {
                                continue;
                            }
                        }
                        depth[k] = z;
                        hit[k] = (i, u, v);
                    }
                }
            }
        });
    Raster { w, h, depth, hit, tris }
}

fn render(f: &Flora, items: &[Item], view: &View, w: usize, h: usize, ground: bool) -> Vec<Vec3> {
    const SS: usize = 2;
    let (fw, fh) = (w * SS, h * SS);
    let up = if (view.target - view.eye).normalize().y.abs() > 0.98 { Vec3::X } else { Vec3::Y };
    let look = glam::camera::rh::view::look_at_mat4(view.eye, view.target, up);
    let aspect = w as f32 / h as f32;
    let proj = if view.fov > 0.0 {
        glam::camera::rh::proj::directx::perspective_infinite_reverse(view.fov.to_radians(), aspect, 0.05)
    } else {
        let s = -view.fov;
        glam::camera::rh::proj::directx::orthographic(-s * aspect, s * aspect, -s, s, 400.0, -400.0)
    } * look;
    let sun = Vec3::new(0.55, 0.75, 0.35).normalize();

    // Sun shadow map around the middle of the view.
    let far = items.iter().fold(8.0f32, |a, i| {
        a.max((i.at.w_axis.truncate() - view.target).length() + 45.0)
    });
    let size = items.iter().map(|i| mesh_size(f, i.mesh)).fold(1.0f32, f32::max);
    let span = if items.len() == 1 { size * 1.1 } else { far.min(75.0) };
    let mid = if items.len() == 1 {
        items[0].at.w_axis.truncate() + Vec3::Y * size * 0.4
    } else {
        view.target.with_y(10.0)
    };
    let light = glam::camera::rh::proj::directx::orthographic(-span, span, -span, span, 300.0, -300.0)
        * glam::camera::rh::view::look_at_mat4(mid + sun * 10.0, mid, Vec3::Y);
    let sh = 2048usize;
    let shadow = raster(f, items, light, sh, sh);
    let lit = |p: Vec3, n: Vec3| {
        let q = light * (p + n * span * 0.0012 + sun * span * 0.0015).extend(1.0);
        let (x, y) = ((q.x * 0.5 + 0.5) * sh as f32, (0.5 - q.y * 0.5) * sh as f32);
        let mut s = 0.0;
        for dy in -1..=1 {
            for dx in -1..=1 {
                let (u, v) = (x as i32 + dx, y as i32 + dy);
                if u < 0 || v < 0 || u >= sh as i32 || v >= sh as i32 {
                    s += 1.0;
                } else {
                    s += (q.z >= shadow.depth[v as usize * sh + u as usize]) as u32 as f32;
                }
            }
        }
        s / 9.0
    };

    let r = raster(f, items, proj, fw, fh);
    let inv = proj.inverse();
    let sun_color = Vec3::new(1.0, 0.86, 0.66) * 5.2;
    let sky = Vec3::new(0.42, 0.58, 0.78) * 1.5;
    let bounce = Vec3::new(0.20, 0.19, 0.10) * 0.9;
    let background = |d: Vec3| {
        let t = (d.y * 1.6).clamp(0.0, 1.0);
        let glow = d.dot(sun).max(0.0).powi(12) * 0.9;
        Vec3::new(0.80, 0.84, 0.80).lerp(Vec3::new(0.30, 0.48, 0.74), t) * 1.1
            + Vec3::new(1.0, 0.8, 0.5) * glow
    };
    let shade = |x: usize, y: usize| -> Vec3 {
        let k = y * r.w + x;
        let ndc = Vec2::new(
            (x as f32 + 0.5) / r.w as f32 * 2.0 - 1.0,
            1.0 - (y as f32 + 0.5) / r.h as f32 * 2.0,
        );
        let a = inv * ndc.extend(0.9).extend(1.0);
        let b = inv * ndc.extend(0.1).extend(1.0);
        let (a, b) = (a.truncate() / a.w, b.truncate() / b.w);
        let dir = (b - a).normalize();
        let origin = if view.fov > 0.0 { view.eye } else { a };
        let (tri, u, v) = r.hit[k];
        let (color, dist);
        let floor = -origin.y / dir.y;
        let ahead = if tri == u32::MAX {
            f32::MAX
        } else {
            let t = &r.tris[tri as usize];
            let at = &items[t.item as usize].at;
            let q = t.idx.map(|i| at.transform_point3(Vec3::from(f.vertices[i as usize].pos)));
            (q[0] * (1.0 - u - v) + q[1] * u + q[2] * v - origin).dot(dir)
        };
        if tri == u32::MAX || (ground && floor > 0.0 && floor < ahead) {
            let t = floor;
            if ground && t > 0.0 && t < 400.0 {
                let p = origin + dir * t;
                let s = lit(p, Vec3::Y);
                color = Vec3::new(0.085, 0.075, 0.04) * (sun_color * sun.y * s + sky * 0.5) / 3.14 * 1.6;
                dist = t;
            } else {
                return background(dir);
            }
        } else {
            let t = &r.tris[tri as usize];
            let vs: [&Vertex; 3] = t.idx.map(|i| &f.vertices[i as usize]);
            let at = &items[t.item as usize].at;
            let bc = [1.0 - u - v, u, v];
            let mixv = |g: &dyn Fn(&Vertex) -> Vec4| {
                g(vs[0]) * bc[0] + g(vs[1]) * bc[1] + g(vs[2]) * bc[2]
            };
            let pos = |v: &Vertex| at.transform_point3(Vec3::from(v.pos));
            let p = pos(vs[0]) * bc[0] + pos(vs[1]) * bc[1] + pos(vs[2]) * bc[2];
            let nm = mixv(&|v| Vec4::from(v.normal.map(|x| x as f32 / 127.0)));
            let tint = mixv(&|v| Vec4::from(v.color.map(|x| x as f32 / 255.0)));
            let uv = mixv(&|v| Vec2::from(v.uv).extend(0.0).extend(0.0)).truncate().truncate();
            let mut n = at.transform_vector3(nm.truncate()).normalize_or(Vec3::Y);
            let (e1, e2) = (pos(vs[1]) - pos(vs[0]), pos(vs[2]) - pos(vs[0]));
            let (d1, d2) = (t.uv[1] - t.uv[0], t.uv[2] - t.uv[0]);
            let det = d1.perp_dot(d2);
            let det = if det.abs() < 1e-9 { 1e-9 } else { det };
            let tx = ((e1 * d2.y - e2 * d1.y) / det).normalize_or(Vec3::X);
            let ty = ((e2 * d1.x - e1 * d2.x) / det).normalize_or(Vec3::Z);
            let mut alb = sample(&f.textures.albedo, t.layer, uv, t.mip, true).truncate();
            let mut det = sample(&f.textures.detail, t.layer, uv, t.mip, false);
            if nm.w > 0.01 && t.layer < layer::FIRST_LEAF {
                let (uv, mip) = (uv * layer::MOSS_SCALE, t.mip + layer::MOSS_SCALE.log2());
                let m = sample(&f.textures.albedo, layer::MOSS, uv, mip, true).truncate();
                let md = sample(&f.textures.detail, layer::MOSS, uv, mip, false);
                let k = ((nm.w * 1.6 - 0.3) + (md.z - 0.5) * 0.8).clamp(0.0, 1.0);
                alb = alb.lerp(m, k);
                det = det.lerp(md, k);
            }
            alb *= tint.truncate() * 2.0;
            let geo = e1.cross(e2).normalize_or(Vec3::Y);
            let leaf = t.layer >= layer::FIRST_LEAF;
            let tn = det * 2.0 - 1.0;
            if leaf && geo.dot(dir) > 0.0 && geo.dot(n).abs() > 0.8 {
                // A single leaf seen from behind.
                n = if n.dot(dir) > 0.0 { -n } else { n };
            }
            n = (n + (tx * tn.x + ty * tn.y) * 0.9).normalize_or(n);
            let ao = tint.w;
            let nl = n.dot(sun);
            let s = lit(p, if leaf { Vec3::ZERO } else { n });
            let pi = std::f32::consts::PI;
            let mut c = alb / pi * sun_color * s * nl.max(0.0);
            c += alb * (sky.lerp(bounce, 0.5 - 0.5 * n.y)) * ao / pi * 1.6;
            if leaf {
                let through = (1.0 - det.w) * (-nl).max(0.0).max(0.25 * (1.0 - nl.abs()));
                let glow = alb.powf(0.75) * Vec3::new(1.15, 1.1, 0.45);
                c += glow * through * sun_color * s * 0.7 / pi * 2.0;
            }
            let hv = (sun - dir).normalize();
            if leaf {
                c += alb * nm.w.max(0.0) * layer::GLOW;
            }
            let gloss = 2.0 / det.z.max(0.2).powi(4);
            let spec = n.dot(hv).max(0.0).powf(gloss) * (gloss + 8.0) / 25.0 * 0.04;
            c += sun_color * s * spec.min(2.0) * nl.max(0.0);
            c += sky * ao * 0.04 * (1.0 + n.dot(dir)).clamp(0.0, 1.0).powi(4) * (1.0 - det.z);
            color = c;
            dist = (p - origin).length();
        }
        let fog = 1.0 - (-dist * view.haze).exp();
        let warm = Vec3::new(0.50, 0.50, 0.38) + Vec3::new(1.0, 0.8, 0.45) * dir.dot(sun).max(0.0).powi(3) * 0.7;
        color.lerp(warm, fog)
    };
    (0..w * h)
        .into_par_iter()
        .map(|i| {
            let (x, y) = (i % w * SS, i / w * SS);
            let mut c = Vec3::ZERO;
            for dy in 0..SS {
                for dx in 0..SS {
                    let v = shade(x + dx, y + dy) * 0.95;
                    c += (v * (2.51 * v + 0.03)) / (v * (2.43 * v + 0.59) + 0.14);
                }
            }
            c / (SS * SS) as f32
        })
        .collect()
}

fn mesh_size(f: &Flora, mesh: usize) -> f32 {
    for s in &f.species {
        for v in &s.variants {
            if v.lods.iter().any(|l| l.mesh == mesh) {
                return v.height.max(v.radius);
            }
        }
    }
    10.0
}

struct Sheet {
    w: usize,
    h: usize,
    px: Vec<Vec3>,
}

impl Sheet {
    fn new(w: usize, h: usize) -> Self {
        Sheet { w, h, px: vec![Vec3::ZERO; w * h] }
    }
    fn put(&mut self, x: usize, y: usize, w: usize, img: &[Vec3]) {
        for (i, c) in img.iter().enumerate() {
            self.px[(y + i / w) * self.w + x + i % w] = *c;
        }
    }
    fn save(&self, path: &str) {
        let bytes: Vec<u8> = (self.px.iter())
            .flat_map(|c| c.powf(1.0 / 2.2).to_array().map(|x| (x.clamp(0.0, 1.0) * 255.0) as u8))
            .collect();
        image::save_buffer(path, &bytes, self.w as u32, self.h as u32, image::ColorType::Rgb8)
            .unwrap();
    }
}

fn frame(f: &Flora, mesh: usize, az: f32, el: f32, w: usize, h: usize) -> Vec<Vec3> {
    let m = f.meshes[mesh].clone();
    let base = m.base_vertex as u32;
    let (mut lo, mut hi) = (Vec3::MAX, Vec3::MIN);
    for &i in &f.indices[m.solid.start as usize..m.cutout.end as usize] {
        let p = Vec3::from(f.vertices[(i + base) as usize].pos);
        (lo, hi) = (lo.min(p), hi.max(p));
    }
    let hang = lo.y < -3.0 && hi.y < 1.0;
    if !hang {
        lo.y = lo.y.max(-0.1);
    }
    let mid = (lo + hi) * 0.5;
    let half = Vec2::new((hi - lo).with_y(0.0).length() * 0.5 * h as f32 / w as f32, (hi.y - lo.y) * 0.5);
    let r = half.x.max(half.y) * 1.08;
    let d = Vec3::new(az.sin() * el.cos(), el.sin(), az.cos() * el.cos());
    let fov = 28.0f32;
    let view = View {
        eye: mid + d * r / (fov * 0.5).to_radians().tan(),
        target: mid,
        fov,
        haze: 0.0,
    };
    render(f, &[Item { mesh, at: Mat4::IDENTITY }], &view, w, h, !hang)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let dir = args.first().map(String::as_str).unwrap_or(".");
    let t = std::time::Instant::now();
    let f = Flora::build(1);
    println!(
        "built in {:.2?}: {} vertices, {} triangles, {:.1} MB geometry",
        t.elapsed(),
        f.vertices.len(),
        f.indices.len() / 3,
        (f.vertices.len() * 32 + f.indices.len() * 4) as f32 / 1e6
    );
    for s in &f.species {
        let v: Vec<String> = (s.variants.iter())
            .map(|v| {
                let t: Vec<u32> = v.lods.iter().map(|l| f.meshes[l.mesh].triangles()).collect();
                format!("{:.1}m r{:.1} {t:?}", v.height, v.radius)
            })
            .collect();
        println!("{:14} {}", s.name, v.join("  "));
    }
    for picture in args.iter().skip(1) {
        let t = std::time::Instant::now();
        let mut words: Vec<String> = picture.split_whitespace().map(str::to_string).collect();
        let out = format!("{dir}/{}.png", words[0]);
        words[0].clear();
        draw(&f, &out, &words);
        println!("{picture}: {:.2?}", t.elapsed());
    }
}

fn draw(f: &Flora, out: &str, args: &[String]) {
    let mode = args[1].as_str();
    let find = |name: &str| {
        (f.species.iter())
            .find(|s| s.name == name.replace('-', " "))
            .unwrap_or_else(|| panic!("no plant called {name}"))
    };
    let num = |i: usize| args.get(i).and_then(|a| a.parse::<usize>().ok()).unwrap_or(0);
    match mode {
        "textures" => {
            let n = f.textures.albedo.size as usize / 2;
            let cols = 6;
            let rows = (layer::COUNT as usize).div_ceil(cols);
            let mut s = Sheet::new(cols * n, rows * n * 2);
            for l in 0..layer::COUNT as usize {
                for (k, t) in [&f.textures.albedo, &f.textures.detail].into_iter().enumerate() {
                    let img: Vec<Vec3> = (0..n * n)
                        .map(|i| {
                            let c = texel(&t.layers[l][1], n, (i % n) as i32, (n - 1 - i / n) as i32, false);
                            if k == 0 {
                                let a = if c.w > 0.5 { 1.0 } else { 0.25 };
                                (c.truncate() * a + Vec3::splat(0.35 * (1.0 - a))).powf(2.2)
                            } else {
                                c.truncate().powf(2.2)
                            }
                        })
                        .collect();
                    s.put(l % cols * n, (l / cols * 2 + k) * n, n, &img);
                }
            }
            s.save(out);
        }
        "plant" => {
            let v = &find(&args[2]).variants[num(3)];
            let mesh = v.lods[num(4)].mesh;
            let (w, h) = (640, 760);
            let mut s = Sheet::new(w * 3, h);
            for (i, (az, el)) in [(0.5, 0.05), (2.6, 0.3), (4.4, 0.9)].into_iter().enumerate() {
                s.put(i * w, 0, w, &frame(f, mesh, az, el, w, h));
            }
            s.save(out);
        }
        "variants" | "lods" => {
            let sp = find(&args[2]);
            let list: Vec<usize> = if mode == "lods" {
                sp.variants[num(3)].lods.iter().map(|l| l.mesh).collect()
            } else {
                sp.variants.iter().map(|v| v.lods[0].mesh).collect()
            };
            let (w, h) = (1920 / list.len(), 800);
            // Levels of detail should cover the same share of the picture in the same colour.
            for &m in &list {
                let it = [Item { mesh: m, at: Mat4::IDENTITY }];
                let s = mesh_size(f, m);
                let mut line = String::new();
                for (eye, up) in [(Vec3::new(9.0, 0.5, 4.0), 0.5), (Vec3::new(1.0, 9.0, 0.0), 0.5), (Vec3::new(0.5, -9.0, 0.0), 0.5)] {
                    let target = Vec3::Y * s * up;
                    let view = View { eye: target + eye.normalize() * 100.0, target, fov: -s * 0.75, haze: 0.0 };
                    let look = render(f, &it, &View { eye: view.eye, target, ..view }, 240, 240, false);
                    let (mut n, mut c) = (0.0, Vec3::ZERO);
                    for p in look {
                        if p.y > p.z * 1.05 || p.x > p.z * 1.05 {
                            n += 1.0;
                            c += p;
                        }
                    }
                    line += &format!("  {:.3} rgb {:.3}", n / 57600.0, c / n);
                }
                println!("   side, top, below:{line}");
            }
            let mut s = Sheet::new(w * list.len(), h);
            for (i, &m) in list.iter().enumerate() {
                s.put(i * w, 0, w, &frame(f, m, 0.6, 0.12, w, h));
            }
            s.save(out);
        }
        "close" => {
            // close NAME variant eye-xyz target-xyz fov
            let v = &find(&args[2]).variants[num(3)];
            let g = |i: usize| args[i].parse::<f32>().unwrap();
            let view = View {
                eye: Vec3::new(g(4), g(5), g(6)),
                target: Vec3::new(g(7), g(8), g(9)),
                fov: 50.0,
                haze: 0.0,
            };
            let mut s = Sheet::new(1280, 800);
            let it = [Item { mesh: v.lods[0].mesh, at: Mat4::IDENTITY }];
            s.put(0, 0, 1280, &render(f, &it, &view, 1280, 800, true));
            s.save(out);
        }
        "grove" | "up" | "air" => {
            let items = grove(f);
            let tris: u32 = items.iter().map(|i| f.meshes[i.mesh].triangles()).sum();
            println!("{} plants, {} triangles", items.len(), tris);
            let view = if mode == "up" {
                View { eye: Vec3::new(1.0, 1.7, 0.0), target: Vec3::new(8.0, 12.0, 4.0), fov: 75.0, haze: 0.003 }
            } else if mode == "air" {
                View { eye: Vec3::new(-75.0, 90.0, -40.0), target: Vec3::new(0.0, 25.0, 0.0), fov: 50.0, haze: 0.002 }
            } else {
                View { eye: Vec3::new(0.0, 1.8, 0.0), target: Vec3::new(20.0, 4.2, 6.0), fov: 62.0, haze: 0.0055 }
            };
            let (w, h) = (1600, 900);
            let mut s = Sheet::new(w, h);
            s.put(0, 0, w, &render(f, &items, &view, w, h, true));
            s.save(out);
        }
        _ => panic!("no mode called {mode}"),
    }
}

/// A patch of forest, only to judge how the plants look together.
fn grove(f: &Flora) -> Vec<Item> {
    let mut items = Vec::new();
    let mut seed = 7u32;
    let mut rnd = || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        ((seed >> 8) & 0xffff) as f32 / 65535.0
    };
    for s in &f.species {
        let reach: f32 = match s.kind {
            Kind::Canopy => 95.0,
            Kind::Midstorey | Kind::TreeFern => 60.0,
            Kind::Grass | Kind::Moss | Kind::Carpet => 14.0,
            Kind::Fern | Kind::Broadleaf => 26.0,
            Kind::Shrub => 34.0,
            Kind::Fungus => 16.0,
            Kind::Beacon | Kind::Giant => 90.0,
            Kind::Water => continue,
            _ => 40.0,
        };
        let area = (2.0 * reach).powi(2) / 10_000.0;
        let n = (s.density * area) as usize;
        let mut taken: Vec<Vec3> = Vec::new();
        for _ in 0..n {
            let mut p = Vec3::ZERO;
            for _ in 0..12 {
                p = Vec3::new(rnd() * 2.0 - 1.0, 0.0, rnd() * 2.0 - 1.0) * reach;
                let room = s.trunk_radius * 6.0;
                let path = (p.z - p.x * 0.3).abs() / 1.05;
                let clear = p.x > -2.0 && path < 1.2 + s.trunk_radius * 1.6;
                if p.length() > 1.6 + s.trunk_radius * 3.0 && !clear
                    && taken.iter().all(|q| q.distance(p) > room)
                {
                    break;
                }
            }
            taken.push(p);
            let v = &s.variants[(rnd() * 0.999 * s.variants.len() as f32) as usize];
            let k = s.scale[0] + (s.scale[1] - s.scale[0]) * rnd();
            let d = p.length() / k;
            let lod = v.lods.iter().find(|l| d < l.until).or(v.lods.last()).unwrap();
            let at = Mat4::from_translation(p)
                * Mat4::from_rotation_y(rnd() * 6.283)
                * Mat4::from_scale(Vec3::splat(k));
            items.push(Item { mesh: lod.mesh, at });
            if s.kind == Kind::Canopy && let Some(vine) = f.species.iter().find(|s| s.kind == Kind::Vine) {
                for a in &v.attach {
                    let q = at.transform_point3(Vec3::from(*a));
                    let w = &vine.variants[(rnd() * 0.999 * vine.variants.len() as f32) as usize];
                    let lod = w.lods.iter().find(|l| q.length() < l.until).or(w.lods.last()).unwrap();
                    items.push(Item { mesh: lod.mesh, at: Mat4::from_translation(q) * Mat4::from_rotation_y(rnd() * 6.0) });
                }
            }
        }
    }
    items
}
