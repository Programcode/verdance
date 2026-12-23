//! What a frame is seen from and lit by.

use glam::{DMat3, DQuat, DVec3, Vec3};

#[derive(Clone, Copy, Debug)]
pub struct View {
    /// Eye position in planet space, metres.
    pub eye: DVec3,
    /// Camera to world. The camera looks along -Z with +Y up and +X right.
    pub rotation: DQuat,
    pub fov_y: f32,
    /// Unit vector towards the sun.
    pub sun_dir: Vec3,
    /// Seconds on the trip clock. Drives wind, water and clouds.
    pub time: f64,
}

impl View {
    pub fn look_at(eye: DVec3, target: DVec3, up: DVec3) -> DQuat {
        let back = (eye - target).normalize();
        let right = up.cross(back).normalize();
        DQuat::from_mat3(&DMat3::from_cols(right, back.cross(right), back))
    }

    pub fn forward(&self) -> DVec3 {
        self.rotation * DVec3::NEG_Z
    }
}
