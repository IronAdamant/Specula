//! Vulkan texture table and overlay draw recording.

use super::device::{Device, Image};
use super::record::PUSH_STAGES;
use super::timing::PassTimer;
use super::vk::*;
use crate::format::Extent2D;
use crate::frame_plan::{PushConstants, TextureLookup, TextureMeta};
use crate::{TextureFormat, TextureId, PASS_OVERLAY};
use std::collections::HashMap;
use std::ffi::c_void;
use std::mem::size_of;

pub fn vk_format(f: TextureFormat) -> VkFormat {
    match f {
        TextureFormat::R8 => VK_FORMAT_R8_UNORM,
        TextureFormat::Rgba8Srgb => VK_FORMAT_R8G8B8A8_SRGB,
        TextureFormat::Rgba8Unorm => VK_FORMAT_R8G8B8A8_UNORM,
    }
}

pub struct Texture {
    pub image: Image,
    pub slot: u32,
    pub format: TextureFormat,
    pub width: u32,
    pub height: u32,
    /// Mip levels (1 for overlay textures).
    pub levels: u32,
}

/// Live Vulkan textures by id.
#[derive(Default)]
pub struct Textures {
    pub map: HashMap<u32, Texture>,
}

impl TextureLookup for Textures {
    fn texture_meta(&self, id: TextureId) -> Option<TextureMeta> {
        self.map.get(&id.0).map(|t| TextureMeta {
            slot: t.slot,
            extent: Extent2D::new(t.width, t.height),
            format: t.format,
            mip_levels: t.levels,
        })
    }
}

/// What the last pass needs to draw the overlay inside its rendering instance.
#[derive(Clone, Copy)]
pub struct OverlayDraw {
    pub pipeline: VkPipeline,
    pub layout: VkPipelineLayout,
    pub frame: u64,
    pub quads: u64,
    pub count: u32,
}

/// Draw the overlay (inside a rendering instance whose viewport covers the target), timed as its
/// own pass.
pub fn record_overlay(dev: &Device, cmd: VkCommandBuffer, draw: &OverlayDraw, timer: Option<&mut PassTimer>) {
    if draw.count == 0 || draw.pipeline == VK_NULL_HANDLE {
        return;
    }
    let mut timer = timer;
    let pass = timer.as_mut().and_then(|t| t.begin_pass(dev, cmd, PASS_OVERLAY));
    let pc = PushConstants { frame: draw.frame, draws: draw.quads, material: 0, pass: 0, bones: 0 };
    // SAFETY: `cmd` is recording inside a rendering instance compatible with the pipeline; the
    // global set is bound with `layout`; `quads` holds `count` records in the frame's upload buffer.
    unsafe {
        (dev.fns.cmd_bind_pipeline)(cmd, VK_PIPELINE_BIND_POINT_GRAPHICS, draw.pipeline);
        (dev.fns.cmd_push_constants)(
            cmd,
            draw.layout,
            PUSH_STAGES,
            0,
            size_of::<PushConstants>() as u32,
            &pc as *const PushConstants as *const c_void,
        );
        (dev.fns.cmd_draw)(cmd, 6, draw.count, 0, 0);
    }
    if let Some(t) = timer {
        t.end_pass(dev, cmd, pass);
    }
}
