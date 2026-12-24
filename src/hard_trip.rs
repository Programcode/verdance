//! What a player does and the calm trip never shows: quick looks round and a fast drop. For finding smears, trails and
//! late clouds in a film. Four places with the same turns, ten seconds each, then a drop from orbit to the trees.

use glam::{DQuat, DVec3};

use crate::gpu::Gpu;
use crate::renderer::Renderer;
use crate::trip::{Script, Trip};
use crate::view::View;

const EACH: f64 = 10.0;
/// Where on the calm trip the turns are made: in orbit, over the clouds, among them, on foot.
const PLACES: [f64; 4] = [5.0, 46.0, 62.0, 112.0];
const DROP: f64 = 18.0;
const DROPS: (f64, f64) = (14.0, 91.0);
/// Seconds into a place, and degrees to the left from there on. Between two of them the view turns.
const TURNS: [(f64, f64); 8] =
    [(0.0, 0.0), (1.5, 0.0), (1.9, 70.0), (4.0, 70.0), (4.5, -40.0), (6.5, -40.0), (8.5, 0.0), (EACH, 0.0)];

pub struct HardTrip<'a>(pub Trip<'a>);

/// Which part this is, and the seconds into it.
fn part(time: f64) -> (usize, f64) {
    let n = ((time / EACH) as usize).min(PLACES.len());
    (n, time - n as f64 * EACH)
}

fn turned(t: f64) -> f64 {
    let i = TURNS.windows(2).position(|w| t < w[1].0).unwrap_or(TURNS.len() - 2);
    let (a, b) = (TURNS[i], TURNS[i + 1]);
    let x = ((t - a.0) / (b.0 - a.0)).clamp(0.0, 1.0);
    a.1 + (b.1 - a.1) * x * x * (3.0 - 2.0 * x)
}

/// The moment of the calm trip whose place in the air this is.
fn moment(time: f64) -> f64 {
    let (n, t) = part(time);
    match PLACES.get(n) {
        Some(at) => at + t * 0.5,
        None => DROPS.0 + (DROPS.1 - DROPS.0) * (t / DROP).clamp(0.0, 1.0),
    }
}

impl Script for HardTrip<'_> {
    fn duration(&self) -> f64 {
        EACH * PLACES.len() as f64 + DROP
    }
    fn shot_time(&self, _: &str) -> Option<f64> {
        None
    }
    fn view(&self, time: f64) -> View {
        let (n, t) = part(time);
        let mut view = self.0.view(moment(time));
        if n < PLACES.len() {
            view.rotation = DQuat::from_axis_angle(view.eye.normalize(), turned(t).to_radians()) * view.rotation;
        }
        view.time = time;
        view
    }
    fn lander(&self, time: f64) -> Option<(DVec3, DQuat)> {
        self.0.lander(moment(time))
    }
    fn live(&self, _: &Gpu, renderer: &mut Renderer, time: f64, dt: f64) {
        if part(time).0 != part(time - dt).0 {
            renderer.cut();
        }
    }
    fn chapter(&self, time: f64) -> &'static str {
        ["Turning in orbit", "Turning over the clouds", "Turning among the clouds", "Turning on foot", "Dropping"][part(time).0]
    }
    fn clearance(&self, eye: DVec3) -> f64 {
        self.0.clearance(eye)
    }
    fn ground(&self, eye: DVec3) -> (usize, DVec3, f64) {
        Script::ground(&self.0, eye)
    }
    fn distance(&self, eye: DVec3) -> f64 {
        self.0.distance(eye)
    }
    fn on_foot(&self, _: f64) -> bool {
        false
    }
}
