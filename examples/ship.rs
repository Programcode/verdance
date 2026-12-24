//! Looks at the ship from given places, on the ship's own axes in metres.
//! cargo run --profile fast --example ship -- DIR 960x540 NAME=X,Y,Z:X,Y,Z[:FIELD[:SECONDS[:LIFT[:CAR[:VOYAGE]]]]] ...
//! SECONDS moves what moves by itself. LIFT and CAR are how far those are on their way, in seconds. VOYAGE is where the
//! ship is: FROM-TO-SECONDS, with the worlds by their places in `Bodies::list`.

use std::sync::Arc;

use glam::{DVec3, dvec3};
use verdance::capture::{FORMAT, Readback, settle};
use verdance::gpu::Gpu;
use verdance::planet::Planet;
use verdance::renderer::Renderer;
use verdance::body::Bodies;
use verdance::ship::{State, look};
use verdance::trip::Sun;
use verdance::view::View;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (w, h) = args[1].split_once('x').expect("WIDTHxHEIGHT");
    let size = (w.parse().unwrap(), h.parse().unwrap());
    let place = |s: &str| -> DVec3 {
        let v: Vec<f64> = s.split(',').map(|n| n.parse().unwrap()).collect();
        dvec3(v[0], v[1], v[2])
    };
    let gpu = Gpu::new(&verdance::gpu::instance(), None);
    let planet = Arc::new(Planet::new(1));
    let mut renderer = Renderer::new(&gpu, planet.clone(), size, FORMAT);
    let bodies: Bodies = Sun::bodies(planet.clone());
    let readback = Readback::new(&gpu, size);
    std::fs::create_dir_all(&args[0]).unwrap();
    for shot in &args[2..] {
        let (name, at) = shot.split_once('=').expect("NAME=PLACE:TARGET");
        let parts: Vec<&str> = at.split(':').collect();
        let fov_y = parts.get(2).map_or(0.96, |f| f.parse().unwrap());
        let time = parts.get(3).map_or(120.0, |t| t.parse().unwrap());
        let lifts = [4, 5].map(|i| parts.get(i).map_or(0.0, |l| l.parse().unwrap()));
        let state = parts.get(6).map_or(State::default(), |v| {
            let v: Vec<f64> = v.split('-').map(|n| n.parse().unwrap()).collect();
            State::under_way(&bodies.voyage(v[0] as usize, v[1] as usize), v[2])
        });
        renderer.ship.set(State { lifts, ..state });
        let (eye, rotation) = look(&renderer.ship.berth, place(parts[0]), place(parts[1]));
        let view = View { eye, rotation, fov_y, sun_dir: Sun::new(&planet).at(time).as_vec3(), time };
        settle(&gpu, &mut renderer, &view);
        readback.draw(&gpu, &mut renderer, &view, 2).save(format!("{}/{name}.png", args[0])).unwrap();
        println!("{name}");
    }
}
