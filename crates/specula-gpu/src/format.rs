//! Backend-neutral core graphics types shared across all [`crate::backend::RenderBackend`]
//! implementations (Vulkan, Metal, and Null), the pure-CPU [`crate::graph::RenderGraph`],
//! and [`crate::frame_plan`].
//!
//! Zero Vulkan or OS/driver types live here.

use crate::MemoryKind;
use std::ops::{BitOr, BitOrAssign};

/// Device-lost error code reported in [`crate::GpuError::vk_result`] (`-4`).
pub(crate) const DEVICE_LOST_CODE: i32 = -4;

/// Backend-neutral pixel format for render targets, depth buffers, shadow maps, and textures.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PixelFormat {
    /// 8-bit unsigned normalized single channel (glyph/coverage masks).
    R8Unorm,
    /// 8-bit unsigned normalized RGBA (data textures, normal/metallic-roughness maps).
    Rgba8Unorm,
    /// 8-bit sRGB RGBA (offscreen targets, base-colour textures).
    Rgba8Srgb,
    /// 8-bit unsigned normalized BGRA (linear swapchain fallback).
    Bgra8Unorm,
    /// 8-bit sRGB BGRA (preferred swapchain format).
    Bgra8Srgb,
    /// 16-bit float RGBA (HDR scene target, bloom chain, flash watch).
    Rgba16Float,
    /// 16-bit float RG (SSAO occlusion + view depth).
    Rg16Float,
    /// 16-bit float single channel.
    R16Float,
    /// 32-bit unsigned integer single channel (sight ID buffer).
    R32Uint,
    /// 16-bit unsigned normalized depth (cascaded shadow maps).
    D16Unorm,
    /// 32-bit float depth (scene and ID buffer reversed-Z depth).
    D32Float,
    /// Platform/driver-specific format code (e.g. an unusual swapchain surface format).
    Other(i32),
}

impl PixelFormat {
    /// True for depth formats (`D16Unorm`, `D32Float`, or standard raw depth format codes).
    pub const fn is_depth(self) -> bool {
        match self {
            PixelFormat::D16Unorm | PixelFormat::D32Float => true,
            PixelFormat::Other(raw) => raw >= 124 && raw <= 130,
            _ => false,
        }
    }

    /// True for sRGB-encoded colour formats.
    pub const fn is_srgb(self) -> bool {
        matches!(self, PixelFormat::Rgba8Srgb | PixelFormat::Bgra8Srgb)
    }

    /// Bytes per pixel (0 for unknown driver formats).
    pub const fn bytes_per_pixel(self) -> u32 {
        match self {
            PixelFormat::R8Unorm => 1,
            PixelFormat::R16Float | PixelFormat::D16Unorm => 2,
            PixelFormat::Rgba8Unorm
            | PixelFormat::Rgba8Srgb
            | PixelFormat::Bgra8Unorm
            | PixelFormat::Bgra8Srgb
            | PixelFormat::Rg16Float
            | PixelFormat::R32Uint
            | PixelFormat::D32Float => 4,
            PixelFormat::Rgba16Float => 8,
            PixelFormat::Other(_) => 0,
        }
    }

    /// True if hardware alpha blending is supported on this format.
    pub const fn supports_blending(self) -> bool {
        matches!(
            self,
            PixelFormat::R8Unorm
                | PixelFormat::Rgba8Unorm
                | PixelFormat::Rgba8Srgb
                | PixelFormat::Bgra8Unorm
                | PixelFormat::Bgra8Srgb
                | PixelFormat::Rgba16Float
                | PixelFormat::Rg16Float
                | PixelFormat::R16Float
        )
    }

    /// Stable numeric code for diagnostics ([`crate::GraphResource::format`]).
    /// Matches standard Khronos format numbers so existing diagnostics/tests stay readable.
    pub const fn code(self) -> i32 {
        match self {
            PixelFormat::R8Unorm => 9,
            PixelFormat::Rgba8Unorm => 37,
            PixelFormat::Rgba8Srgb => 43,
            PixelFormat::Bgra8Unorm => 44,
            PixelFormat::Bgra8Srgb => 50,
            PixelFormat::R16Float => 76,
            PixelFormat::Rg16Float => 83,
            PixelFormat::Rgba16Float => 97,
            PixelFormat::R32Uint => 98,
            PixelFormat::D16Unorm => 124,
            PixelFormat::D32Float => 126,
            PixelFormat::Other(raw) => raw,
        }
    }

    /// Reconstruct from [`PixelFormat::code`].
    pub const fn from_code(raw: i32) -> PixelFormat {
        match raw {
            9 => PixelFormat::R8Unorm,
            37 => PixelFormat::Rgba8Unorm,
            43 => PixelFormat::Rgba8Srgb,
            44 => PixelFormat::Bgra8Unorm,
            50 => PixelFormat::Bgra8Srgb,
            76 => PixelFormat::R16Float,
            83 => PixelFormat::Rg16Float,
            97 => PixelFormat::Rgba16Float,
            98 => PixelFormat::R32Uint,
            124 => PixelFormat::D16Unorm,
            126 => PixelFormat::D32Float,
            other => PixelFormat::Other(other),
        }
    }

    /// Human-readable short name.
    pub const fn name(self) -> &'static str {
        match self {
            PixelFormat::R8Unorm => "r8_unorm",
            PixelFormat::Rgba8Unorm => "rgba8_unorm",
            PixelFormat::Rgba8Srgb => "rgba8_srgb",
            PixelFormat::Bgra8Unorm => "bgra8_unorm",
            PixelFormat::Bgra8Srgb => "bgra8_srgb",
            PixelFormat::Rgba16Float => "rgba16_float",
            PixelFormat::Rg16Float => "rg16_float",
            PixelFormat::R16Float => "r16_float",
            PixelFormat::R32Uint => "r32_uint",
            PixelFormat::D16Unorm => "d16_unorm",
            PixelFormat::D32Float => "d32_float",
            PixelFormat::Other(_) => "other",
        }
    }
}

impl From<crate::TextureFormat> for PixelFormat {
    fn from(f: crate::TextureFormat) -> Self {
        match f {
            crate::TextureFormat::R8 => PixelFormat::R8Unorm,
            crate::TextureFormat::Rgba8Srgb => PixelFormat::Rgba8Srgb,
            crate::TextureFormat::Rgba8Unorm => PixelFormat::Rgba8Unorm,
        }
    }
}

/// Two-dimensional pixel extent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Extent2D {
    pub width: u32,
    pub height: u32,
}

impl Extent2D {
    pub const fn new(width: u32, height: u32) -> Extent2D {
        Extent2D { width, height }
    }
}

/// Active GPU backend kind, powering [`crate::SystemInfo::gpu_backend`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BackendKind {
    Vulkan,
    Metal,
    Null,
}

impl BackendKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            BackendKind::Vulkan => "vulkan",
            BackendKind::Metal => "metal",
            BackendKind::Null => "null",
        }
    }
}

/// Active shader IR / binary target, powering [`crate::SystemInfo::shader_target`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ShaderTarget {
    Spirv16,
    Msl30,
    Null,
}

impl ShaderTarget {
    pub const fn as_str(self) -> &'static str {
        match self {
            ShaderTarget::Spirv16 => "spirv-1.6",
            ShaderTarget::Msl30 => "msl-3.0",
            ShaderTarget::Null => "null",
        }
    }
}

/// Backend-neutral pipeline synchronization stage.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SyncStage {
    TopOfPipe,
    ColorAttachment,
    EarlyLateDepth,
    FragmentShader,
    ComputeShader,
    Transfer,
    Host,
    BottomOfPipe,
}

impl SyncStage {
    /// Convert a single stage into its corresponding [`SyncStages`] bitmask.
    pub const fn mask(self) -> SyncStages {
        match self {
            SyncStage::TopOfPipe => SyncStages::NONE,
            SyncStage::ColorAttachment => SyncStages::COLOR_ATTACHMENT,
            SyncStage::EarlyLateDepth => SyncStages::EARLY_LATE_DEPTH,
            SyncStage::FragmentShader => SyncStages::FRAGMENT_SHADER,
            SyncStage::ComputeShader => SyncStages::COMPUTE_SHADER,
            SyncStage::Transfer => SyncStages::TRANSFER,
            SyncStage::Host => SyncStages::HOST,
            SyncStage::BottomOfPipe => SyncStages::BOTTOM_OF_PIPE,
        }
    }
}

/// Bitmask of backend-neutral pipeline synchronization stages.
///
/// Bit positions are chosen cleanly (matching standard stage flag numbering where applicable
/// so [`crate::graph::stage_names`] stays compact and deterministic across all backends).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct SyncStages(pub u64);

impl SyncStages {
    pub const NONE: SyncStages = SyncStages(0);
    pub const VERTEX_INPUT: SyncStages = SyncStages(1 << 2);
    pub const FRAGMENT_SHADER: SyncStages = SyncStages(1 << 7);
    pub const EARLY_DEPTH: SyncStages = SyncStages(1 << 8);
    pub const LATE_DEPTH: SyncStages = SyncStages(1 << 9);
    pub const EARLY_LATE_DEPTH: SyncStages = SyncStages((1 << 8) | (1 << 9));
    pub const COLOR_ATTACHMENT: SyncStages = SyncStages(1 << 10);
    pub const COMPUTE_SHADER: SyncStages = SyncStages(1 << 11);
    pub const BOTTOM_OF_PIPE: SyncStages = SyncStages(1 << 13);
    pub const HOST: SyncStages = SyncStages(1 << 14);
    pub const ALL_COMMANDS: SyncStages = SyncStages(1 << 16);
    pub const TRANSFER: SyncStages = SyncStages(1 << 32);

    pub const fn bits(self) -> u64 {
        self.0
    }

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub const fn contains(self, other: SyncStages) -> bool {
        (self.0 & other.0) == other.0
    }

    pub const fn intersects(self, other: SyncStages) -> bool {
        (self.0 & other.0) != 0
    }

    pub const fn union(self, other: SyncStages) -> SyncStages {
        SyncStages(self.0 | other.0)
    }

    pub const fn difference(self, other: SyncStages) -> SyncStages {
        SyncStages(self.0 & !other.0)
    }
}

impl BitOr for SyncStages {
    type Output = SyncStages;
    fn bitor(self, rhs: SyncStages) -> SyncStages {
        SyncStages(self.0 | rhs.0)
    }
}

impl BitOrAssign for SyncStages {
    fn bitor_assign(&mut self, rhs: SyncStages) {
        self.0 |= rhs.0;
    }
}

/// Bitmask of backend-neutral memory access kinds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct SyncAccess(pub u64);

impl SyncAccess {
    pub const NONE: SyncAccess = SyncAccess(0);
    pub const COLOR_READ: SyncAccess = SyncAccess(1 << 7);
    pub const COLOR_WRITE: SyncAccess = SyncAccess(1 << 8);
    pub const COLOR_READ_WRITE: SyncAccess = SyncAccess((1 << 7) | (1 << 8));
    pub const DEPTH_READ: SyncAccess = SyncAccess(1 << 9);
    pub const DEPTH_WRITE: SyncAccess = SyncAccess(1 << 10);
    pub const DEPTH_READ_WRITE: SyncAccess = SyncAccess((1 << 9) | (1 << 10));
    pub const TRANSFER_READ: SyncAccess = SyncAccess(1 << 11);
    pub const TRANSFER_WRITE: SyncAccess = SyncAccess(1 << 12);
    pub const HOST_READ: SyncAccess = SyncAccess(1 << 13);
    pub const SAMPLED_READ: SyncAccess = SyncAccess(1 << 32);
    pub const STORAGE_READ: SyncAccess = SyncAccess(1 << 33);
    pub const STORAGE_WRITE: SyncAccess = SyncAccess(1 << 34);

    pub const ALL_WRITES: SyncAccess = SyncAccess(
        Self::COLOR_WRITE.0 | Self::DEPTH_WRITE.0 | Self::TRANSFER_WRITE.0 | Self::STORAGE_WRITE.0,
    );

    pub const fn bits(self) -> u64 {
        self.0
    }

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub const fn intersection(self, other: SyncAccess) -> SyncAccess {
        SyncAccess(self.0 & other.0)
    }

    pub const fn union(self, other: SyncAccess) -> SyncAccess {
        SyncAccess(self.0 | other.0)
    }

    pub const fn difference(self, other: SyncAccess) -> SyncAccess {
        SyncAccess(self.0 & !other.0)
    }
}

impl BitOr for SyncAccess {
    type Output = SyncAccess;
    fn bitor(self, rhs: SyncAccess) -> SyncAccess {
        SyncAccess(self.0 | rhs.0)
    }
}

impl BitOrAssign for SyncAccess {
    fn bitor_assign(&mut self, rhs: SyncAccess) {
        self.0 |= rhs.0;
    }
}

/// Backend-neutral logical image layout tracked by [`crate::graph::RenderGraph`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ImageLayout {
    #[default]
    Undefined,
    General,
    ColorAttachment,
    DepthAttachment,
    ShaderReadOnly,
    TransferSrc,
    TransferDst,
    Present,
}

impl ImageLayout {
    pub const fn name(self) -> &'static str {
        match self {
            ImageLayout::Undefined => "undefined",
            ImageLayout::General => "general",
            ImageLayout::ColorAttachment => "color_attachment",
            ImageLayout::DepthAttachment => "depth_attachment",
            ImageLayout::ShaderReadOnly => "shader_read",
            ImageLayout::TransferSrc => "transfer_src",
            ImageLayout::TransferDst => "transfer_dst",
            ImageLayout::Present => "present",
        }
    }
}

/// Backend-neutral image usage bitflags derived automatically by [`crate::graph::RenderGraph`]
/// from declared [`crate::Access`] uses.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ImageUsageFlags(pub u32);

impl ImageUsageFlags {
    pub const EMPTY: ImageUsageFlags = ImageUsageFlags(0);
    pub const TRANSFER_SRC: ImageUsageFlags = ImageUsageFlags(0x01);
    pub const TRANSFER_DST: ImageUsageFlags = ImageUsageFlags(0x02);
    pub const SAMPLED: ImageUsageFlags = ImageUsageFlags(0x04);
    pub const STORAGE: ImageUsageFlags = ImageUsageFlags(0x08);
    pub const COLOR_ATTACHMENT: ImageUsageFlags = ImageUsageFlags(0x10);
    pub const DEPTH_ATTACHMENT: ImageUsageFlags = ImageUsageFlags(0x20);

    pub const fn bits(self) -> u32 {
        self.0
    }

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub const fn contains(self, other: ImageUsageFlags) -> bool {
        (self.0 & other.0) == other.0
    }

    pub const fn intersects(self, other: ImageUsageFlags) -> bool {
        (self.0 & other.0) != 0
    }
}

impl BitOr for ImageUsageFlags {
    type Output = ImageUsageFlags;
    fn bitor(self, rhs: ImageUsageFlags) -> ImageUsageFlags {
        ImageUsageFlags(self.0 | rhs.0)
    }
}

impl BitOrAssign for ImageUsageFlags {
    fn bitor_assign(&mut self, rhs: ImageUsageFlags) {
        self.0 |= rhs.0;
    }
}

/// Backend-neutral buffer usage bitflags derived automatically by [`crate::graph::RenderGraph`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct BufferUsageFlags(pub u32);

impl BufferUsageFlags {
    pub const EMPTY: BufferUsageFlags = BufferUsageFlags(0);
    pub const TRANSFER_SRC: BufferUsageFlags = BufferUsageFlags(0x01);
    pub const TRANSFER_DST: BufferUsageFlags = BufferUsageFlags(0x02);
    pub const STORAGE: BufferUsageFlags = BufferUsageFlags(0x20);

    pub const fn bits(self) -> u32 {
        self.0
    }
}

impl BitOr for BufferUsageFlags {
    type Output = BufferUsageFlags;
    fn bitor(self, rhs: BufferUsageFlags) -> BufferUsageFlags {
        BufferUsageFlags(self.0 | rhs.0)
    }
}

impl BitOrAssign for BufferUsageFlags {
    fn bitor_assign(&mut self, rhs: BufferUsageFlags) {
        self.0 |= rhs.0;
    }
}

/// Description of a transient image owned by [`crate::graph::RenderGraph`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ImageDesc {
    pub format: PixelFormat,
    pub extent: Extent2D,
    /// Array layers (`1..=MAX_LAYERS`); each gets its own attachment view.
    pub layers: u32,
    /// Also create a 2D-array view over every layer (sampled as an array, like the shadow map).
    pub array_view: bool,
    /// Give it a slot in the bindless texture array (sampled post-chain inputs).
    pub bindless: bool,
    pub memory: MemoryKind,
    /// Extra usage flags (the render graph also derives usages automatically from declared passes).
    pub usage: ImageUsageFlags,
}

impl ImageDesc {
    /// A single-layer colour image, sampled through the bindless array if it is sampled at all.
    pub const fn color(format: PixelFormat, width: u32, height: u32, memory: MemoryKind) -> ImageDesc {
        ImageDesc {
            format,
            extent: Extent2D::new(width, height),
            layers: 1,
            array_view: false,
            bindless: true,
            memory,
            usage: ImageUsageFlags::EMPTY,
        }
    }

    /// A single-layer depth image.
    pub const fn depth(format: PixelFormat, width: u32, height: u32, memory: MemoryKind) -> ImageDesc {
        ImageDesc {
            format,
            extent: Extent2D::new(width, height),
            layers: 1,
            array_view: false,
            bindless: false,
            memory,
            usage: ImageUsageFlags::EMPTY,
        }
    }

    pub const fn width(self) -> u32 {
        self.extent.width
    }

    pub const fn height(self) -> u32 {
        self.extent.height
    }
}

/// What happened to an imported resource before this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Prior {
    /// Its contents don't matter. `after`: the stage of earlier work that must finish before
    /// this frame touches it (e.g. [`SyncStage::Transfer`] for an offscreen target read back
    /// last frame, or [`SyncStage::ColorAttachment`] for a swapchain image).
    Discard { after: SyncStage },
    /// It holds contents in `layout`, last written/used at `stage` with `access`.
    Contents { layout: ImageLayout, stage: SyncStage, access: SyncAccess },
}

/// What an imported resource is used for after the frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Final {
    /// Left as the last pass left it; assumed to be needed (stored).
    AsIs,
    /// Presented (swapchain image).
    Present,
    /// Copied out by later commands (readback).
    TransferSrc,
    /// Sampled by fragment shaders in later frames.
    Sampled,
    /// Read by the host after the frame's fence (buffers).
    HostRead,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pixel_format_queries_and_roundtrip() {
        assert!(PixelFormat::D16Unorm.is_depth());
        assert!(PixelFormat::D32Float.is_depth());
        assert!(!PixelFormat::Rgba8Srgb.is_depth());
        assert!(!PixelFormat::R32Uint.is_depth());

        assert!(PixelFormat::Rgba8Srgb.is_srgb());
        assert!(PixelFormat::Bgra8Srgb.is_srgb());
        assert!(!PixelFormat::Rgba8Unorm.is_srgb());
        assert!(!PixelFormat::Rgba16Float.is_srgb());

        assert_eq!(PixelFormat::R8Unorm.bytes_per_pixel(), 1);
        assert_eq!(PixelFormat::R16Float.bytes_per_pixel(), 2);
        assert_eq!(PixelFormat::D16Unorm.bytes_per_pixel(), 2);
        assert_eq!(PixelFormat::Rgba8Srgb.bytes_per_pixel(), 4);
        assert_eq!(PixelFormat::Rg16Float.bytes_per_pixel(), 4);
        assert_eq!(PixelFormat::R32Uint.bytes_per_pixel(), 4);
        assert_eq!(PixelFormat::D32Float.bytes_per_pixel(), 4);
        assert_eq!(PixelFormat::Rgba16Float.bytes_per_pixel(), 8);

        assert!(PixelFormat::Rgba8Srgb.supports_blending());
        assert!(PixelFormat::Rgba16Float.supports_blending());
        assert!(!PixelFormat::R32Uint.supports_blending());
        assert!(!PixelFormat::D32Float.supports_blending());

        for fmt in [
            PixelFormat::R8Unorm,
            PixelFormat::Rgba8Unorm,
            PixelFormat::Rgba8Srgb,
            PixelFormat::Bgra8Unorm,
            PixelFormat::Bgra8Srgb,
            PixelFormat::Rgba16Float,
            PixelFormat::Rg16Float,
            PixelFormat::R16Float,
            PixelFormat::R32Uint,
            PixelFormat::D16Unorm,
            PixelFormat::D32Float,
        ] {
            assert_eq!(PixelFormat::from_code(fmt.code()), fmt);
            assert!(!fmt.name().is_empty());
        }
    }

    #[test]
    fn backend_and_shader_target_strings() {
        assert_eq!(BackendKind::Vulkan.as_str(), "vulkan");
        assert_eq!(BackendKind::Metal.as_str(), "metal");
        assert_eq!(BackendKind::Null.as_str(), "null");
        assert_eq!(ShaderTarget::Spirv16.as_str(), "spirv-1.6");
        assert_eq!(ShaderTarget::Msl30.as_str(), "msl-3.0");
        assert_eq!(ShaderTarget::Null.as_str(), "null");
    }

    #[test]
    fn image_usage_bitflags_combine() {
        let mut u = ImageUsageFlags::COLOR_ATTACHMENT;
        u |= ImageUsageFlags::SAMPLED;
        assert!(u.contains(ImageUsageFlags::COLOR_ATTACHMENT));
        assert!(u.contains(ImageUsageFlags::SAMPLED));
        assert!(!u.contains(ImageUsageFlags::DEPTH_ATTACHMENT));
    }
}
