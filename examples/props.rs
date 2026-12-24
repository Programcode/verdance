//! Objects of your own in the scene: stones, a waymark and a lantern near the landing, by day, among trees and on the moon.
//! cargo run --profile fast --example props -- DIR [1280x720]

use std::sync::Arc;

use glam::{DQuat, DVec3, Vec3, vec3};
use verdance::body::Ground;
use verdance::capture::{FORMAT, Readback, settle};
use verdance::flight::{tangent, walk_over};
use verdance::gpu::Gpu;
use verdance::planet::{PLANET_RADIUS, Planet};
use verdance::props::{Prop, Vertex};
use verdance::renderer::Renderer;
use verdance::trip::{self, Sun, Trip};
use verdance::view::View;

/// A ball of `n` by `2n` patches, pushed in and out by `shape`.
fn ball(n: u32, color: [f32; 3], rough: f32, glow: f32, shape: impl Fn(Vec3) -> f32) -> (Vec<Vertex>, Vec<u32>) {
    let at = |i: f32, j: f32| {
        let (a, b) = (i / n as f32 * std::f32::consts::PI, j / n as f32 * std::f32::consts::PI);
        let dir = vec3(a.sin() * b.cos(), a.cos(), a.sin() * b.sin());
        dir * shape(dir)
    };
    let (mut vertices, mut indices) = (Vec::new(), Vec::new());
    for i in 0..=n {
        for j in 0..=2 * n {
            let (u, v) = (i as f32, j as f32);
            let pos = at(u, v);
            // The poles have no slope of their own along `j`.
            let k = u.clamp(0.1, n as f32 - 0.1);
            let normal = (at(k, v + 0.1) - at(k, v - 0.1)).cross(at(k + 0.1, v) - at(k - 0.1, v)).normalize();
            vertices.push(Vertex { pos, normal: normal * normal.dot(pos).signum(), color, rough, metal: 0.0, glow });
            if i < n && j < 2 * n {
                let a = i * (2 * n + 1) + j;
                indices.extend([a, a + 1, a + 2 * n + 1, a + 2 * n + 1, a + 1, a + 2 * n + 2]);
            }
        }
    }
    (vertices, indices)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let size = args.get(1).map_or((960, 540), |s| {
        let (w, h) = s.split_once('x').expect("WIDTHxHEIGHT");
        (w.parse().unwrap(), h.parse().unwrap())
    });
    let gpu = Gpu::new(&verdance::gpu::instance(), None);
    let planet = Arc::new(Planet::new(1));
    let mut renderer = Renderer::new(&gpu, planet.clone(), size, FORMAT);
    let readback = Readback::new(&gpu, size);

    // Register each mesh once.
    let bumps = |d: Vec3| 0.8 + 0.12 * (d.x * 5.0 + d.y * 3.0).sin() + 0.08 * (d.z * 9.0 - d.x * 4.0).sin();
    let (v, i) = ball(24, [0.30, 0.27, 0.24], 0.8, 0.0, bumps);
    let stone = renderer.props.add(&gpu, &v, &i);
    // More vertices than 16 bits can count.
    let (v, i) = ball(200, [0.62, 0.15, 0.06], 0.3, 0.0, |d| 0.7 + 0.3 * (d.y * 24.0).cos().abs() * (1.0 - d.y * d.y));
    println!("the waymark has {} vertices", v.len());
    let waymark = renderer.props.add(&gpu, &v, &i);
    let (v, i) = ball(16, [0.35, 1.0, 0.75], 0.4, 3.0, |_| 1.0);
    let lantern = renderer.props.add(&gpu, &v, &i);

    let bodies = Sun::bodies(planet.clone());
    let time = trip::shot_time("landing").unwrap();
    let sun_dir = Trip::new(&planet).view(time).sun_dir;
    // Name, body, metres ahead and right of the landing, degrees to turn right.
    let places: [(&str, &dyn Ground, f64, f64, f64); 3] =
        [("day", &*bodies.planet, 0.0, 0.0, 0.0), ("trees", &*bodies.planet, -70.0, 62.0, 40.0), ("moon", &*bodies.moon, 0.0, 0.0, 0.0)];
    for (name, body, ahead, right, turn) in places {
        let toward = if body.has_air() { body.landmark() } else { body.up(bodies.planet.center()) };
        // The way from the landing, metres ahead and right.
        let from = |start: DVec3, toward: DVec3, ahead: f64, right: f64| {
            let metres = PLANET_RADIUS / body.radius();
            let dir = walk_over(start, tangent(toward, start), ahead * metres);
            walk_over(dir, tangent(toward, dir).cross(dir), right * metres)
        };
        let here = from(body.landing(), toward, ahead, right);
        let forward = DQuat::from_axis_angle(here, -f64::to_radians(turn)) * tangent(toward, here);
        let ground = |ahead: f64, right: f64| body.point(from(here, forward, ahead, right), 0.0);

        // Set the list fresh for every frame.
        renderer.props.list.clear();
        for k in 0..60 {
            let (a, r) = (k as f64 * 2.4, 2.0 + k as f64 * 0.35);
            let mut p = Prop::new(stone, ground(16.0 + r * a.sin(), r * a.cos()));
            p.rotation = DQuat::from_axis_angle(here, a);
            p.scale = 0.2 + 0.5 * (k as f32 * 0.618).fract();
            p.tint = Vec3::splat(0.7 + 0.6 * (k as f32 * 0.377).fract());
            renderer.props.list.push(p);
        }
        let mut p = Prop::new(waymark, ground(12.0, -3.0) + here * 1.9);
        p.rotation = DQuat::from_rotation_arc(DVec3::Y, here);
        p.scale = 2.0;
        renderer.props.list.push(p);
        let mut p = Prop::new(lantern, ground(7.0, 1.5) + here * 0.5);
        p.scale = 0.2;
        p.light = Some((vec3(0.35, 1.0, 0.75) * 1.5, 9.0));
        renderer.props.list.push(p);
        renderer.lander.pose = Some((ground(17.0, 5.0), View::look_at(DVec3::ZERO, forward, here)));

        let eye = ground(0.0, 0.0) + here * 1.8;
        let rotation = View::look_at(eye, ground(14.0, 0.5) + here * 0.8, here);
        let view = View { eye, rotation, fov_y: 0.95, sun_dir, time };
        settle(&gpu, &mut renderer, &view);
        readback.draw(&gpu, &mut renderer, &view, 4).save(format!("{}/{name}.png", args[0])).unwrap();
    }
}
