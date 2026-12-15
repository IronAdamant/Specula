//! Vulkan resident buffer management for baked GI probe volumes (`crate::gi`).

use super::device::{buffer_barrier, Buffer, Device};
use super::stream::{Retired, Uploads};
use super::vk::*;
use crate::gi::{irradiance_range, irradiance_view, GiBinding, GiFrame};
use crate::{GpuError, MemoryKind};
use std::ptr;

/// The resident volumes' Vulkan buffer.
#[derive(Default)]
pub struct GiBuffer {
    key: u64,
    buffer: Option<Buffer>,
    address: u64,
    volumes: u32,
    pub rebuilds: u64,
    pub failure: Option<(u64, String)>,
    pub view_scale: f32,
    pub view_lo: f32,
}

/// Upload packed GI words into a device-local Vulkan buffer.
pub fn upload(
    dev: &Device,
    words: &[u32],
    run: impl FnOnce(&Device, &dyn Fn(&Device, VkCommandBuffer)) -> Result<(), GpuError>,
) -> Result<Buffer, GpuError> {
    let bytes = (words.len() * 4) as u64;
    let staging = dev.create_buffer(
        bytes,
        VK_BUFFER_USAGE_TRANSFER_SRC_BIT,
        VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT,
        0,
        MemoryKind::Staging,
        "gi staging",
    )?;
    // SAFETY: `mapped` is coherent host memory of `bytes` bytes nothing else uses; `words` holds
    // exactly that many bytes.
    unsafe { ptr::copy_nonoverlapping(words.as_ptr() as *const u8, staging.mapped as *mut u8, bytes as usize) };
    let buffer = match dev.create_buffer(
        bytes,
        VK_BUFFER_USAGE_SHADER_DEVICE_ADDRESS_BIT | VK_BUFFER_USAGE_TRANSFER_DST_BIT,
        VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT,
        0,
        MemoryKind::Gi,
        "gi probes",
    ) {
        Ok(b) => b,
        Err(e) => {
            dev.destroy_buffer(&staging);
            return Err(e);
        }
    };
    let record = |dev: &Device, cmd: VkCommandBuffer| {
        let region = VkBufferCopy { src_offset: 0, dst_offset: 0, size: bytes };
        // SAFETY: recording; both buffers are live and hold `bytes` bytes.
        unsafe { (dev.fns.cmd_copy_buffer)(cmd, staging.handle, buffer.handle, 1, &region) };
        dev.barrier(
            cmd,
            &[buffer_barrier(
                buffer.handle,
                VK_PIPELINE_STAGE_2_COPY_BIT,
                VK_ACCESS_2_TRANSFER_WRITE_BIT,
                VK_PIPELINE_STAGE_2_ALL_COMMANDS_BIT,
                VK_ACCESS_2_SHADER_STORAGE_READ_BIT,
            )],
            &[],
        );
    };
    let ran = run(dev, &record);
    dev.destroy_buffer(&staging);
    if let Err(e) = ran {
        dev.destroy_buffer(&buffer);
        return Err(e);
    }
    Ok(buffer)
}

impl GiBuffer {
    pub fn stale(&self, gi: &GiFrame) -> bool {
        gi.active() && (self.buffer.is_none() || self.key != gi.key) && !self.failed(gi)
    }

    pub fn failed(&self, gi: &GiFrame) -> bool {
        self.failure.as_ref().is_some_and(|(k, _)| *k == gi.key)
    }

    pub fn fail(&mut self, key: u64, why: String) {
        self.failure = Some((key, why));
    }

    pub fn install(&mut self, uploads: &mut Uploads, dev: &Device, buffer: Buffer, gi: &GiFrame) {
        let address = dev.buffer_address(&buffer);
        self.release(uploads);
        self.buffer = Some(buffer);
        self.address = address;
        self.volumes = gi.volumes.len() as u32;
        self.key = gi.key;
        (self.view_scale, self.view_lo) = irradiance_view(irradiance_range(gi.volumes));
        self.rebuilds += 1;
        self.failure = None;
    }

    pub fn bind(&mut self, uploads: &mut Uploads, gi: &GiFrame, ready: bool, offscreen: bool) -> GiBinding {
        if !gi.active() {
            if gi.key == 0 && !offscreen {
                self.release(uploads);
                self.failure = None;
            }
            return GiBinding::default();
        }
        if !ready || self.buffer.is_none() || self.key != gi.key {
            return GiBinding::default();
        }
        GiBinding {
            address: self.address,
            volumes: self.volumes,
            visibility: true,
            view: gi.view,
            quality: gi.quality,
            view_scale: self.view_scale,
            view_lo: self.view_lo,
        }
    }

    pub fn bytes(&self) -> u64 {
        self.buffer.as_ref().map_or(0, |b| b.bytes)
    }

    fn release(&mut self, uploads: &mut Uploads) {
        if let Some(b) = self.buffer.take() {
            uploads.retire(Retired::Buffer(b));
        }
        self.address = 0;
        self.volumes = 0;
        self.key = 0;
    }

    pub fn destroy(&mut self, dev: &Device) {
        if let Some(b) = self.buffer.take() {
            dev.destroy_buffer(&b);
        }
    }
}
