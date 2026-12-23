//! Turns a controller, keyboard and mouse into one frame of intent. Nothing past this file knows which device was used.

#[cfg(not(target_os = "linux"))]
use gilrs::{Axis, Button, Gilrs};
use glam::{DVec2, dvec2};
use std::collections::HashSet;
use winit::event::MouseButton;
use winit::keyboard::KeyCode;

/// What the player wants this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Controls {
    /// x right, y forward, length at most 1.
    pub travel: DVec2,
    /// Radians to turn this frame. x right, y up.
    pub look: DVec2,
    /// -1 down to 1 up.
    pub climb: f64,
    pub fast: bool,
    /// Held: set course while flying, get in or out on the ground.
    pub act: bool,
    pub jump: bool,
    pub cancel: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Device {
    Controller,
    Keyboard,
}

pub struct Input {
    #[cfg(not(target_os = "linux"))]
    pads: Option<Gilrs>,
    keys: HashSet<KeyCode>,
    buttons: HashSet<MouseButton>,
    mouse: DVec2,
    #[cfg_attr(target_os = "linux", allow(dead_code))]
    stick_look: DVec2,
    /// The device used last, so hints name the right button.
    pub device: Device,
}

const MOUSE_RADIANS_PER_PIXEL: f64 = 0.0017;
/// Radians per second at full stick.
#[cfg_attr(target_os = "linux", allow(dead_code))]
const STICK_LOOK: DVec2 = dvec2(2.3, 1.5);

impl Default for Input {
    fn default() -> Self {
        Self::new()
    }
}

impl Input {
    pub fn new() -> Self {
        #[cfg(not(target_os = "linux"))]
        let pads = Gilrs::new().map_err(|e| eprintln!("Controller support is off: {e}")).ok();
        #[cfg(not(target_os = "linux"))]
        let connected = pads.as_ref().is_some_and(|p| p.gamepads().next().is_some());
        #[cfg(target_os = "linux")]
        let connected = false;
        Self {
            #[cfg(not(target_os = "linux"))]
            pads,
            keys: HashSet::new(),
            buttons: HashSet::new(),
            mouse: DVec2::ZERO,
            stick_look: DVec2::ZERO,
            device: if connected { Device::Controller } else { Device::Keyboard },
        }
    }

    pub fn key(&mut self, code: KeyCode, down: bool) {
        self.device = Device::Keyboard;
        if down {
            self.keys.insert(code);
        } else {
            self.keys.remove(&code);
        }
    }

    pub fn button(&mut self, button: MouseButton, down: bool) {
        if down {
            self.buttons.insert(button);
        } else {
            self.buttons.remove(&button);
        }
    }

    pub fn mouse_moved(&mut self, dx: f64, dy: f64) {
        self.mouse += dvec2(dx, dy);
    }

    /// Let go of everything, for when the window loses focus.
    pub fn release(&mut self) {
        self.keys.clear();
        self.buttons.clear();
        self.mouse = DVec2::ZERO;
    }

    /// Read every device. Call once a frame.
    pub fn poll(&mut self, dt: f64) -> Controls {
        let mut out = Controls::default();
        self.keyboard(&mut out);
        self.controller(&mut out, dt);
        out.travel = out.travel.clamp_length_max(1.0);
        out.climb = out.climb.clamp(-1.0, 1.0);
        out
    }

    fn keyboard(&mut self, out: &mut Controls) {
        let held = |codes: &[KeyCode]| codes.iter().any(|c| self.keys.contains(c));
        let axis = |plus: &[KeyCode], minus: &[KeyCode]| held(plus) as i8 as f64 - held(minus) as i8 as f64;
        out.travel += dvec2(
            axis(&[KeyCode::KeyD, KeyCode::ArrowRight], &[KeyCode::KeyA, KeyCode::ArrowLeft]),
            axis(&[KeyCode::KeyW, KeyCode::ArrowUp], &[KeyCode::KeyS, KeyCode::ArrowDown]),
        );
        out.climb += axis(&[KeyCode::Space], &[KeyCode::KeyC, KeyCode::ControlLeft]);
        out.fast |= held(&[KeyCode::ShiftLeft, KeyCode::ShiftRight]);
        out.act |= held(&[KeyCode::KeyE]) || self.buttons.contains(&MouseButton::Left);
        out.jump |= held(&[KeyCode::Space]);
        out.cancel |= held(&[KeyCode::KeyQ]) || self.buttons.contains(&MouseButton::Right);
        out.look += dvec2(self.mouse.x, -self.mouse.y) * MOUSE_RADIANS_PER_PIXEL;
        self.mouse = DVec2::ZERO;
    }

    /// Linux builds are for testing and have no controller support.
    #[cfg(target_os = "linux")]
    fn controller(&mut self, _: &mut Controls, _: f64) {}

    #[cfg(not(target_os = "linux"))]
    fn controller(&mut self, out: &mut Controls, dt: f64) {
        let Some(pads) = &mut self.pads else { return };
        let mut used = None;
        while let Some(event) = pads.next_event() {
            match event.event {
                gilrs::EventType::ButtonPressed(..) => used = Some(event.id),
                gilrs::EventType::AxisChanged(_, v, _) if v.abs() > 0.3 => used = Some(event.id),
                _ => {}
            }
        }
        if used.is_some() {
            self.device = Device::Controller;
        }
        let mut wanted = DVec2::ZERO;
        for (_, pad) in pads.gamepads() {
            let stick = |x, y| dvec2(pad.value(x) as f64, pad.value(y) as f64);
            let trigger = |b| pad.button_data(b).map_or(0.0, |d| d.value() as f64);
            let down = |b| pad.is_pressed(b);
            out.travel += shape(stick(Axis::LeftStickX, Axis::LeftStickY), 1.4);
            wanted += shape(stick(Axis::RightStickX, Axis::RightStickY), 2.0);
            out.climb += trigger(Button::RightTrigger2) - trigger(Button::LeftTrigger2);
            out.fast |= down(Button::LeftThumb) || down(Button::RightTrigger);
            out.act |= down(Button::South);
            out.jump |= down(Button::West);
            out.cancel |= down(Button::East);
        }
        // A short ramp takes the edge off stick flicks without feeling late.
        self.stick_look = self.stick_look.lerp(wanted, 1.0 - (-dt / 0.05).exp());
        out.look += self.stick_look * STICK_LOOK * dt;
    }
}

#[cfg_attr(target_os = "linux", allow(dead_code))]
/// Round dead zone, then a curve that gives fine control near the middle.
fn shape(stick: DVec2, power: f64) -> DVec2 {
    const DEAD: f64 = 0.14;
    const FULL: f64 = 0.95;
    let length = stick.length();
    if length <= DEAD {
        return DVec2::ZERO;
    }
    let t = ((length - DEAD) / (FULL - DEAD)).min(1.0);
    stick / length * t.powf(power)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sticks_rest_at_zero_and_reach_one() {
        assert_eq!(shape(dvec2(0.1, 0.08), 2.0), DVec2::ZERO);
        assert!((shape(dvec2(0.0, 1.0), 2.0).y - 1.0).abs() < 1e-9);
        let diagonal = shape(dvec2(0.7, 0.7), 2.0);
        assert!(diagonal.length() <= 1.0 + 1e-9 && diagonal.x == diagonal.y);
    }
}
