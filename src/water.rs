//! Rivers, ponds and the sea. Owned by the terrain work. Not built yet.

use crate::gpu::Gpu;
use crate::renderer::{Globals, Targets};

pub struct Water;

impl Water {
    pub fn new(_gpu: &Gpu, _globals: &Globals, _targets: &Targets) -> Self {
        Self
    }

    /// Recreate whatever depends on the screen size.
    pub fn resize(&mut self, _gpu: &Gpu, _targets: &Targets) {}

    pub fn draw(&mut self, _gpu: &Gpu, _globals: &Globals, _targets: &Targets, _encoder: &mut wgpu::CommandEncoder) {}
}
