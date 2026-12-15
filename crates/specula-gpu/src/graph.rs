//! Backend-agnostic render graph IR, hazard validator, and barrier/store-op planner.
//!
//! Passes declare the images and buffers they use and how; the graph validates every hazard rule,
//! computes every barrier and layout transition between passes, picks attachment load/store ops
//! (eliding stores when nothing reads an attachment later — tile-GPU friendly on both Vulkan
//! iGPUs and Apple Silicon Metal TBDR), and derives image/buffer usage flags automatically.
//!
//! It is deliberately small, explicit, and 100% pure CPU with zero Vulkan/Metal/OS dependencies.
//! Passes run **in the order they are declared** (no reordering, no culling). Each frame the
//! renderer declares passes into reused storage; when the declaration equals the last one (same
//! passes, accesses, formats and sizes), the compiled plan is reused with zero allocations and
//! `recompiled == false`.

pub use crate::format::{
    BufferUsageFlags, Extent2D, Final, ImageDesc, ImageLayout, ImageUsageFlags, PixelFormat, Prior, SyncAccess,
    SyncStages,
};
use crate::{ErrorReason, GpuError};
use std::fmt;

/// Most passes, resources and uses in one graph (agents' debug output stays bounded).
pub const MAX_GRAPH_PASSES: usize = 64;
pub const MAX_GRAPH_RESOURCES: usize = 64;
pub const MAX_GRAPH_USES: usize = 256;
/// Most array layers of a transient image.
pub const MAX_LAYERS: usize = 8;
/// Owner of transients shared by every graph (the shadow map).
pub const SHARED_OWNER: u32 = 0;
/// No bindless slot.
pub const NO_SLOT: u32 = u32::MAX;

/// A resource of one graph declaration (valid until the next [`RenderGraph::begin`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Res(pub(crate) u16);

/// What an attachment write does with the old contents.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Load {
    /// Cleared to a value.
    Clear,
    /// Undefined; every pixel is written.
    DontCare,
    /// Kept (read-modify-write, e.g. blending over what is there).
    Keep,
}

/// How a pass uses a resource.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Access {
    /// Colour attachment (written; blending may read it).
    Color(Load),
    /// Depth attachment, tested and written.
    Depth(Load),
    /// Depth attachment, tested only.
    DepthRead,
    /// Sampled by fragment shaders.
    Sampled,
    /// Storage image or buffer read by compute shaders.
    StorageRead,
    /// Storage image or buffer written (whole) by compute shaders.
    StorageWrite,
    /// Copy source.
    TransferSrc,
    /// Copy destination (the whole resource is written).
    TransferDst,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct SyncInfo {
    stages: SyncStages,
    access: SyncAccess,
    layout: ImageLayout,
}

impl Access {
    fn sync(self) -> SyncInfo {
        let (stages, access, layout) = match self {
            Access::Color(_) => (SyncStages::COLOR_ATTACHMENT, SyncAccess::COLOR_READ_WRITE, ImageLayout::ColorAttachment),
            Access::Depth(_) => (SyncStages::EARLY_LATE_DEPTH, SyncAccess::DEPTH_READ_WRITE, ImageLayout::DepthAttachment),
            Access::DepthRead => (SyncStages::EARLY_LATE_DEPTH, SyncAccess::DEPTH_READ, ImageLayout::DepthAttachment),
            Access::Sampled => (SyncStages::FRAGMENT_SHADER, SyncAccess::SAMPLED_READ, ImageLayout::ShaderReadOnly),
            Access::StorageRead => (SyncStages::COMPUTE_SHADER, SyncAccess::STORAGE_READ, ImageLayout::General),
            Access::StorageWrite => (SyncStages::COMPUTE_SHADER, SyncAccess::STORAGE_WRITE, ImageLayout::General),
            Access::TransferSrc => (SyncStages::TRANSFER, SyncAccess::TRANSFER_READ, ImageLayout::TransferSrc),
            Access::TransferDst => (SyncStages::TRANSFER, SyncAccess::TRANSFER_WRITE, ImageLayout::TransferDst),
        };
        SyncInfo { stages, access, layout }
    }

    /// Reads the contents left by earlier passes.
    pub fn reads(self) -> bool {
        match self {
            Access::Color(l) | Access::Depth(l) => l == Load::Keep,
            Access::DepthRead | Access::Sampled | Access::StorageRead | Access::TransferSrc => true,
            Access::StorageWrite | Access::TransferDst => false,
        }
    }

    pub fn writes(self) -> bool {
        matches!(self, Access::Color(_) | Access::Depth(_) | Access::StorageWrite | Access::TransferDst)
    }

    pub(crate) fn attachment(self) -> bool {
        matches!(self, Access::Color(_) | Access::Depth(_) | Access::DepthRead)
    }

    pub(crate) fn image_usage(self) -> ImageUsageFlags {
        match self {
            Access::Color(_) => ImageUsageFlags::COLOR_ATTACHMENT,
            Access::Depth(_) | Access::DepthRead => ImageUsageFlags::DEPTH_ATTACHMENT,
            Access::Sampled => ImageUsageFlags::SAMPLED,
            Access::StorageRead | Access::StorageWrite => ImageUsageFlags::STORAGE,
            Access::TransferSrc => ImageUsageFlags::TRANSFER_SRC,
            Access::TransferDst => ImageUsageFlags::TRANSFER_DST,
        }
    }

    /// `None`: not an access a buffer can have.
    pub(crate) fn buffer_usage(self) -> Option<BufferUsageFlags> {
        match self {
            Access::StorageRead | Access::StorageWrite => Some(BufferUsageFlags::STORAGE),
            Access::TransferSrc => Some(BufferUsageFlags::TRANSFER_SRC),
            Access::TransferDst => Some(BufferUsageFlags::TRANSFER_DST),
            _ => None,
        }
    }
}

/// Kind of a declared render graph resource.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResourceKind {
    Transient { desc: ImageDesc, shared: bool },
    Image { format: PixelFormat, extent: Extent2D, layers: u32, prior: Prior, fin: Final },
    Buffer { size: u64, prior: Prior, fin: Final },
}

/// A declared resource inside a [`RenderGraph`] or [`CompiledGraph`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResourceDecl {
    pub name: &'static str,
    pub kind: ResourceKind,
}

impl ResourceDecl {
    pub const fn is_buffer(&self) -> bool {
        matches!(self.kind, ResourceKind::Buffer { .. })
    }

    pub const fn extent(&self) -> Option<Extent2D> {
        match self.kind {
            ResourceKind::Transient { desc, .. } => Some(desc.extent),
            ResourceKind::Image { extent, .. } => Some(extent),
            ResourceKind::Buffer { .. } => None,
        }
    }

    pub const fn format(&self) -> Option<PixelFormat> {
        match self.kind {
            ResourceKind::Transient { desc, .. } => Some(desc.format),
            ResourceKind::Image { format, .. } => Some(format),
            ResourceKind::Buffer { .. } => None,
        }
    }

    pub const fn layers(&self) -> u32 {
        match self.kind {
            ResourceKind::Transient { desc, .. } => desc.layers,
            ResourceKind::Image { layers, .. } => layers,
            ResourceKind::Buffer { .. } => 0,
        }
    }
}

/// A declared pass inside a [`RenderGraph`] or [`CompiledGraph`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PassDecl<T> {
    pub name: &'static str,
    pub tag: T,
    pub inline: bool,
}

/// One resource usage declared on a pass.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UseDecl {
    pub pass: u16,
    pub res: Res,
    pub access: Access,
}

#[derive(Clone, Debug, PartialEq)]
struct Decl<T> {
    resources: Vec<ResourceDecl>,
    passes: Vec<PassDecl<T>>,
    uses: Vec<UseDecl>,
}

impl<T> Default for Decl<T> {
    fn default() -> Self {
        Decl { resources: Vec::new(), passes: Vec::new(), uses: Vec::new() }
    }
}

impl<T: Clone> Decl<T> {
    fn clear(&mut self) {
        self.resources.clear();
        self.passes.clear();
        self.uses.clear();
    }

    /// Copy `other` into `self`, reusing storage.
    fn assign(&mut self, other: &Decl<T>) {
        self.resources.clone_from(&other.resources);
        self.passes.clone_from(&other.passes);
        self.uses.clone_from(&other.uses);
    }
}

/// Why a graph declaration was rejected (inside [`GpuError::reason`] as `ErrorReason::Graph`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GraphError {
    /// `pass` reads `resource`, which holds nothing yet this frame.
    ReadBeforeWrite { pass: &'static str, resource: &'static str },
    /// `pass` overwrites `resource` although nothing read what `written_by` wrote there.
    UnreadOverwrite { pass: &'static str, resource: &'static str, written_by: &'static str },
    /// `resource`, an attachment of `pass`, is `width`×`height`; the pass renders `expected`.
    SizeMismatch { pass: &'static str, resource: &'static str, width: u32, height: u32, expected: (u32, u32) },
    /// `pass` declares `resource` twice.
    DuplicateUse { pass: &'static str, resource: &'static str },
    /// Two transients of one owner (or two shared ones) are named `resource`: they would get the
    /// same pool image.
    DuplicateName { resource: &'static str },
    /// `access` doesn't apply to `resource` (e.g. a buffer as an attachment).
    WrongAccess { pass: &'static str, resource: &'static str, access: Access },
    /// A resource id that this declaration doesn't have (from another graph or an earlier frame).
    UnknownResource { pass: &'static str, index: u32 },
    /// `pass` is inline but `resource` would need a barrier (or isn't an attachment of the pass it
    /// joins).
    InlineNeedsBarrier { pass: &'static str, resource: &'static str },
    /// `pass` is inline but has no pass before it to join.
    InlineFirst { pass: &'static str },
    /// `resource` must hold contents after the frame (presented, read back) but nothing wrote it.
    NeverWritten { resource: &'static str },
    /// `pass` has more than one depth attachment or more than eight colour attachments.
    TooManyAttachments { pass: &'static str },
    /// A resource with no pixels or bytes, too many layers, or a final use it can't have (an image
    /// read by the host, a buffer presented or sampled).
    BadDesc { resource: &'static str },
    /// More passes, resources or uses than a graph may have.
    TooLarge { what: &'static str, count: u32, max: u32 },
}

impl fmt::Display for GraphError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            GraphError::ReadBeforeWrite { pass, resource } => write!(f, "pass '{pass}' reads '{resource}', which nothing wrote this frame"),
            GraphError::UnreadOverwrite { pass, resource, written_by } => {
                write!(f, "pass '{pass}' overwrites '{resource}', but nothing read what '{written_by}' wrote there")
            }
            GraphError::SizeMismatch { pass, resource, width, height, expected } => write!(
                f,
                "pass '{pass}': attachment '{resource}' is {width}x{height}, the pass renders {}x{}",
                expected.0, expected.1
            ),
            GraphError::DuplicateUse { pass, resource } => write!(f, "pass '{pass}' declares '{resource}' twice"),
            GraphError::DuplicateName { resource } => write!(f, "two transients are named '{resource}' (they would share one image)"),
            GraphError::WrongAccess { pass, resource, access } => write!(f, "pass '{pass}': {access:?} doesn't apply to '{resource}'"),
            GraphError::UnknownResource { pass, index } => write!(f, "pass '{pass}' uses resource #{index}, which this graph doesn't declare"),
            GraphError::InlineNeedsBarrier { pass, resource } => {
                write!(f, "inline pass '{pass}' can't use '{resource}' inside the previous pass's rendering (it needs a barrier)")
            }
            GraphError::InlineFirst { pass } => write!(f, "inline pass '{pass}' has no pass before it to join"),
            GraphError::NeverWritten { resource } => write!(f, "'{resource}' is used after the frame but no pass wrote it"),
            GraphError::TooManyAttachments { pass } => write!(f, "pass '{pass}' has more than one depth or eight colour attachments"),
            GraphError::BadDesc { resource } => {
                write!(f, "'{resource}' has a zero size, 0 or more than {MAX_LAYERS} layers, or a final use it can't have")
            }
            GraphError::TooLarge { what, count, max } => write!(f, "{count} graph {what}; at most {max}"),
        }
    }
}

pub(crate) fn graph_error(e: GraphError) -> GpuError {
    GpuError::rejected(ErrorReason::Graph(e), format!("render graph: {e}"))
}

// ---------------------------------------------------------------------------------------------
// Debug info for agents
// ---------------------------------------------------------------------------------------------

/// One barrier the graph records (image or buffer).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GraphBarrier {
    pub resource: &'static str,
    /// Layout names (`"-"` for buffers).
    pub old_layout: &'static str,
    pub new_layout: &'static str,
    /// Pipeline stage & access bitmasks ([`SyncStages`] / [`SyncAccess`]). A transient's first
    /// barrier waits for its last use in an earlier frame, known only when recording: `src_stage`
    /// shows `ALL_COMMANDS` there.
    pub src_stage: u64,
    pub src_access: u64,
    pub dst_stage: u64,
    pub dst_access: u64,
}

/// How one pass uses one resource.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GraphUse {
    pub resource: &'static str,
    pub access: Access,
    /// For attachments: `"clear"`, `"dont_care"` or `"load"`, and `"store"` or `"dont_care"`.
    pub load_op: &'static str,
    pub store_op: &'static str,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphPass {
    pub name: &'static str,
    /// Recorded inside the previous pass's rendering instance.
    pub inline: bool,
    pub uses: Vec<GraphUse>,
    /// Recorded just before the pass.
    pub barriers: Vec<GraphBarrier>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphResource {
    pub name: &'static str,
    /// `"transient"`, `"shared"` (a transient every graph uses, e.g. the shadow map),
    /// `"imported"` (image) or `"buffer"`.
    pub kind: &'static str,
    pub width: u32,
    pub height: u32,
    pub layers: u32,
    /// Numeric [`PixelFormat::code`] (`0` for buffers).
    pub format: i32,
    /// Usage flags derived from the declared accesses.
    pub usage: u32,
    /// Buffers: size in bytes.
    pub bytes: u64,
}

/// A compiled frame graph, as data: what each pass reads and writes and which barriers the graph
/// inserts. From [`crate::Gpu::last_graph`]. `Display` prints it compactly, one line per pass.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GraphInfo {
    pub resources: Vec<GraphResource>,
    pub passes: Vec<GraphPass>,
    /// After the last pass (present, readback).
    pub final_barriers: Vec<GraphBarrier>,
    /// Times this graph was (re)compiled: only when its passes, formats or sizes changed.
    pub compiles: u64,
}

impl GraphInfo {
    /// Barriers per frame (image and buffer).
    pub fn barrier_count(&self) -> usize {
        self.passes.iter().map(|p| p.barriers.len()).sum::<usize>() + self.final_barriers.len()
    }
}

/// Short names of the stages in `stages`, joined with `+`.
pub fn stage_names(stages: u64) -> String {
    const NAMES: [(u64, &str); 9] = [
        (SyncStages::COLOR_ATTACHMENT.bits(), "color_out"),
        (SyncStages::EARLY_DEPTH.bits(), "early_z"),
        (SyncStages::LATE_DEPTH.bits(), "late_z"),
        (SyncStages::FRAGMENT_SHADER.bits(), "fragment"),
        (SyncStages::COMPUTE_SHADER.bits(), "compute"),
        (SyncStages::TRANSFER.bits(), "copy"),
        (SyncStages::HOST.bits(), "host"),
        (SyncStages::ALL_COMMANDS.bits(), "all"),
        (SyncStages::VERTEX_INPUT.bits(), "vertex_input"),
    ];
    if stages == 0 {
        return "none".into();
    }
    let mut out = String::new();
    let mut rest = stages;
    for (bit, name) in NAMES {
        if stages & bit != 0 {
            if !out.is_empty() {
                out.push('+');
            }
            out.push_str(name);
            rest &= !bit;
        }
    }
    if rest != 0 {
        if !out.is_empty() {
            out.push('+');
        }
        out.push_str(&format!("{rest:#x}"));
    }
    out
}

/// Short display name for an [`ImageLayout`].
pub fn layout_name(layout: ImageLayout) -> &'static str {
    layout.name()
}

impl fmt::Display for GraphBarrier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ", self.resource)?;
        if self.old_layout != self.new_layout {
            write!(f, "{}->{} ", self.old_layout, self.new_layout)?;
        }
        write!(f, "[{} -> {}]", stage_names(self.src_stage), stage_names(self.dst_stage))
    }
}

impl fmt::Display for GraphInfo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "render graph: {} passes, {} barriers, compiled {} time(s)", self.passes.len(), self.barrier_count(), self.compiles)?;
        for p in &self.passes {
            write!(f, "{}{}:", p.name, if p.inline { " (inline)" } else { "" })?;
            for u in &p.uses {
                write!(f, " {}={:?}", u.resource, u.access)?;
                if u.store_op != "-" {
                    write!(f, "({}/{})", u.load_op, u.store_op)?;
                }
            }
            for b in &p.barriers {
                write!(f, " | {b}")?;
            }
            writeln!(f)?;
        }
        if !self.final_barriers.is_empty() {
            write!(f, "end:")?;
            for b in &self.final_barriers {
                write!(f, " | {b}")?;
            }
            writeln!(f)?;
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------------------------
// Compiled backend-agnostic plan IR
// ---------------------------------------------------------------------------------------------

/// Where a barrier's source synchronization scope comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarrierSource {
    Known { stages: SyncStages, access: SyncAccess },
    /// The transient's last use in an earlier frame (resolved from the backend's transient pool).
    Pool,
}

/// One backend-agnostic planned synchronization barrier produced by [`RenderGraph::compile`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlannedBarrier {
    pub res: Res,
    pub is_buffer: bool,
    pub src: BarrierSource,
    pub dst_stages: SyncStages,
    pub dst_access: SyncAccess,
    pub old_layout: ImageLayout,
    pub new_layout: ImageLayout,
    pub discard_old_contents: bool,
    /// `Some(pass_index)` before that pass, or `None` for end-of-frame final transitions.
    pub before_pass: Option<usize>,
}

/// Backend-agnostic load operation chosen for an attachment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttachmentLoadOp {
    Clear,
    DontCare,
    Load,
}

/// Attachment load/store operations chosen by the graph (`store = false` enables tile-GPU store elision).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AttachmentOps {
    pub load: AttachmentLoadOp,
    pub store: bool,
}

/// Validated, compiled backend-neutral execution plan produced by [`RenderGraph::compile`].
pub struct CompiledGraph<T> {
    decl: Decl<T>,
    /// Per pass: its uses (`decl.uses[a..b]`) and barriers (`barriers[c..d]`); one more entry
    /// holds the final barriers.
    use_ranges: Vec<(u32, u32)>,
    barrier_ranges: Vec<(u32, u32)>,
    barriers: Vec<PlannedBarrier>,
    ops: Vec<Option<AttachmentOps>>,
    /// Per resource: derived image/buffer usage flags, and post-frame sync state for transient pools.
    image_usage: Vec<ImageUsageFlags>,
    buffer_usage: Vec<BufferUsageFlags>,
    last: Vec<(SyncStages, SyncAccess)>,
    info: GraphInfo,
}

impl<T> Default for CompiledGraph<T> {
    fn default() -> Self {
        CompiledGraph {
            decl: Decl::default(),
            use_ranges: Vec::new(),
            barrier_ranges: Vec::new(),
            barriers: Vec::new(),
            ops: Vec::new(),
            image_usage: Vec::new(),
            buffer_usage: Vec::new(),
            last: Vec::new(),
            info: GraphInfo::default(),
        }
    }
}

impl<T: Copy> CompiledGraph<T> {
    pub fn resources(&self) -> &[ResourceDecl] {
        &self.decl.resources
    }

    pub fn resource(&self, res: Res) -> &ResourceDecl {
        &self.decl.resources[res.0 as usize]
    }

    pub fn pass_barriers(&self, pass: usize) -> &[PlannedBarrier] {
        let (a, b) = self.barrier_ranges[pass];
        &self.barriers[a as usize..b as usize]
    }

    pub fn final_barriers(&self) -> &[PlannedBarrier] {
        let (a, b) = self.barrier_ranges[self.decl.passes.len()];
        &self.barriers[a as usize..b as usize]
    }

    pub fn image_usage(&self, res: Res) -> ImageUsageFlags {
        self.image_usage[res.0 as usize]
    }

    pub fn last_sync(&self, res: Res) -> (SyncStages, SyncAccess) {
        self.last[res.0 as usize]
    }

    pub fn attachment_ops(&self, pass: usize, res: Res) -> AttachmentOps {
        let (a, b) = self.use_ranges[pass];
        let found = (a..b).find(|&i| self.decl.uses[i as usize].res == res);
        debug_assert!(found.is_some(), "pass {pass} renders to a resource it did not declare");
        found
            .and_then(|i| self.ops[i as usize])
            .unwrap_or(AttachmentOps { load: AttachmentLoadOp::Load, store: true })
    }
}

/// Per-resource state while planning.
#[derive(Clone, Copy, Debug)]
struct State {
    contents: bool,
    layout: ImageLayout,
    /// Last write (a layout transition counts as a write in its barrier's destination stages).
    write: (SyncStages, SyncAccess),
    /// Stages that read since the last write.
    read_stages: SyncStages,
    /// Stages and accesses the last write is visible to.
    visible: (SyncStages, SyncAccess),
    /// The pass whose write nothing has read yet.
    unread: Option<u16>,
    /// Touched this frame (the first barrier of a transient waits on the pool's state).
    touched: bool,
}

fn load_op(access: Access) -> AttachmentLoadOp {
    match access {
        Access::Color(Load::Clear) | Access::Depth(Load::Clear) => AttachmentLoadOp::Clear,
        Access::Color(Load::DontCare) | Access::Depth(Load::DontCare) => AttachmentLoadOp::DontCare,
        _ => AttachmentLoadOp::Load,
    }
}

fn final_needs_contents(f: Final) -> bool {
    !matches!(f, Final::AsIs)
}

fn final_sync(f: Final) -> Option<(SyncStages, SyncAccess, ImageLayout)> {
    match f {
        Final::AsIs => None,
        Final::Present => Some((SyncStages::NONE, SyncAccess::NONE, ImageLayout::Present)),
        Final::TransferSrc => Some((SyncStages::TRANSFER, SyncAccess::TRANSFER_READ, ImageLayout::TransferSrc)),
        Final::Sampled => Some((SyncStages::FRAGMENT_SHADER, SyncAccess::SAMPLED_READ, ImageLayout::ShaderReadOnly)),
        Final::HostRead => Some((SyncStages::HOST, SyncAccess::HOST_READ, ImageLayout::Undefined)),
    }
}

impl<T: Copy + PartialEq> CompiledGraph<T> {
    /// Validate `decl` and plan its barriers and store ops into `self` (reusing storage).
    fn compile(&mut self, decl: &Decl<T>, compiles: u64) -> Result<(), GraphError> {
        let check = |what, count: usize, max: usize| {
            if count > max {
                Err(GraphError::TooLarge { what, count: count as u32, max: max as u32 })
            } else {
                Ok(())
            }
        };
        check("passes", decl.passes.len(), MAX_GRAPH_PASSES)?;
        check("resources", decl.resources.len(), MAX_GRAPH_RESOURCES)?;
        check("uses", decl.uses.len(), MAX_GRAPH_USES)?;
        for (i, r) in decl.resources.iter().enumerate() {
            if let ResourceKind::Transient { shared, .. } = r.kind {
                let clash = decl.resources[..i]
                    .iter()
                    .any(|o| matches!(o.kind, ResourceKind::Transient { shared: s, .. } if s == shared) && o.name == r.name);
                if clash {
                    return Err(GraphError::DuplicateName { resource: r.name });
                }
            }
            let bad = match r.kind {
                ResourceKind::Transient { desc, .. } => {
                    desc.extent.width == 0 || desc.extent.height == 0 || desc.layers == 0 || desc.layers as usize > MAX_LAYERS
                }
                ResourceKind::Image { extent, fin, .. } => extent.width == 0 || extent.height == 0 || fin == Final::HostRead,
                ResourceKind::Buffer { size, fin, .. } => size == 0 || matches!(fin, Final::Present | Final::Sampled),
            };
            if bad {
                return Err(GraphError::BadDesc { resource: r.name });
            }
        }
        self.use_ranges.clear();
        self.barrier_ranges.clear();
        self.barriers.clear();
        self.ops.clear();
        self.image_usage.clear();
        self.image_usage.resize(decl.resources.len(), ImageUsageFlags::EMPTY);
        self.buffer_usage.clear();
        self.buffer_usage.resize(decl.resources.len(), BufferUsageFlags::EMPTY);
        self.last.clear();
        self.last.resize(decl.resources.len(), (SyncStages::NONE, SyncAccess::NONE));

        for (i, r) in decl.resources.iter().enumerate() {
            if let ResourceKind::Transient { desc, .. } = r.kind {
                self.image_usage[i] |= desc.usage;
            }
        }

        let mut states: Vec<State> = decl
            .resources
            .iter()
            .map(|r| {
                let prior = match r.kind {
                    ResourceKind::Transient { .. } => None,
                    ResourceKind::Image { prior, .. } | ResourceKind::Buffer { prior, .. } => Some(prior),
                };
                let (contents, layout, write) = match prior {
                    None => (false, ImageLayout::Undefined, (SyncStages::NONE, SyncAccess::NONE)),
                    Some(Prior::Discard { after }) => (false, ImageLayout::Undefined, (after.mask(), SyncAccess::NONE)),
                    Some(Prior::Contents { layout, stage, access }) => (true, layout, (stage.mask(), access)),
                };
                State {
                    contents,
                    layout,
                    write,
                    read_stages: SyncStages::NONE,
                    visible: (SyncStages::NONE, SyncAccess::NONE),
                    unread: None,
                    touched: false,
                }
            })
            .collect();

        let mut u = 0usize;
        for (p, pass) in decl.passes.iter().enumerate() {
            let start = u;
            while u < decl.uses.len() && decl.uses[u].pass as usize == p {
                u += 1;
            }
            let uses = &decl.uses[start..u];
            self.use_ranges.push((start as u32, u as u32));
            let first_barrier = self.barriers.len();
            if pass.inline && p == 0 {
                return Err(GraphError::InlineFirst { pass: pass.name });
            }
            // Per-pass checks: known resources, kinds, duplicates, attachment sizes and counts.
            let mut extent: Option<(u32, u32)> = None;
            let (mut colors, mut depths) = (0, 0);
            for (i, use_) in uses.iter().enumerate() {
                let Some(r) = decl.resources.get(use_.res.0 as usize) else {
                    return Err(GraphError::UnknownResource { pass: pass.name, index: use_.res.0 as u32 });
                };
                if uses[..i].iter().any(|o| o.res == use_.res) {
                    return Err(GraphError::DuplicateUse { pass: pass.name, resource: r.name });
                }
                let a = use_.access;
                let fits = if r.is_buffer() {
                    a.buffer_usage().is_some()
                } else {
                    let is_depth = r.format().is_some_and(PixelFormat::is_depth);
                    match a {
                        Access::Depth(_) | Access::DepthRead => is_depth,
                        Access::Color(_) => !is_depth,
                        _ => true,
                    }
                };
                if !fits {
                    return Err(GraphError::WrongAccess { pass: pass.name, resource: r.name, access: a });
                }
                if a.attachment() {
                    let e_cur = r.extent().map_or((0, 0), |e| (e.width, e.height));
                    match extent {
                        None => extent = Some(e_cur),
                        Some(e) if e != e_cur => {
                            return Err(GraphError::SizeMismatch {
                                pass: pass.name,
                                resource: r.name,
                                width: e_cur.0,
                                height: e_cur.1,
                                expected: e,
                            })
                        }
                        _ => {}
                    }
                    if matches!(a, Access::Color(_)) {
                        colors += 1;
                    } else {
                        depths += 1;
                    }
                }
                if r.is_buffer() {
                    if let Some(bu) = a.buffer_usage() {
                        self.buffer_usage[use_.res.0 as usize] |= bu;
                    }
                } else {
                    self.image_usage[use_.res.0 as usize] |= a.image_usage();
                }
            }
            if colors > 8 || depths > 1 {
                return Err(GraphError::TooManyAttachments { pass: pass.name });
            }
            if pass.inline {
                let (ps, pe) = self.use_ranges[p - 1];
                for use_ in uses {
                    let name = decl.resources[use_.res.0 as usize].name;
                    let joined = decl.uses[ps as usize..pe as usize].iter().find(|o| o.res == use_.res);
                    let ok = use_.access.attachment()
                        && joined.is_some_and(|o| o.access.attachment() && o.access.sync().layout == use_.access.sync().layout);
                    if !ok {
                        return Err(GraphError::InlineNeedsBarrier { pass: pass.name, resource: name });
                    }
                    let s = &mut states[use_.res.0 as usize];
                    if use_.access.reads() {
                        s.unread = None;
                    }
                    if use_.access.writes() {
                        s.unread = Some(p as u16);
                    }
                }
                self.barrier_ranges.push((first_barrier as u32, first_barrier as u32));
                continue;
            }
            for use_ in uses {
                let r = &decl.resources[use_.res.0 as usize];
                let a = use_.access;
                let sync = a.sync();
                let s = &mut states[use_.res.0 as usize];
                if a.reads() && !s.contents {
                    return Err(GraphError::ReadBeforeWrite { pass: pass.name, resource: r.name });
                }
                if a.writes() && !a.reads() {
                    if let Some(w) = s.unread {
                        return Err(GraphError::UnreadOverwrite {
                            pass: pass.name,
                            resource: r.name,
                            written_by: decl.passes[w as usize].name,
                        });
                    }
                }
                let buffer = r.is_buffer();
                let layout_change = !buffer && s.layout != sync.layout;
                let pool_src = matches!(r.kind, ResourceKind::Transient { .. }) && !s.touched;
                if a.writes() || layout_change || pool_src {
                    let src = if pool_src {
                        BarrierSource::Pool
                    } else if !s.read_stages.is_empty() {
                        BarrierSource::Known { stages: s.read_stages | s.write.0, access: SyncAccess::NONE }
                    } else {
                        BarrierSource::Known { stages: s.write.0, access: s.write.1 }
                    };
                    let discard = !s.contents || (a.writes() && !a.reads());
                    let old_layout = if buffer {
                        ImageLayout::Undefined
                    } else if discard {
                        if s.layout == sync.layout && s.contents {
                            sync.layout
                        } else {
                            ImageLayout::Undefined
                        }
                    } else {
                        s.layout
                    };
                    self.barriers.push(PlannedBarrier {
                        res: use_.res,
                        is_buffer: buffer,
                        src,
                        dst_stages: sync.stages,
                        dst_access: sync.access,
                        old_layout,
                        new_layout: if buffer { ImageLayout::Undefined } else { sync.layout },
                        discard_old_contents: discard,
                        before_pass: Some(p),
                    });
                    if a.writes() {
                        s.write = (sync.stages, sync.access.intersection(SyncAccess::ALL_WRITES));
                        s.read_stages = SyncStages::NONE;
                        s.visible = (SyncStages::NONE, SyncAccess::NONE);
                    } else {
                        if layout_change || pool_src {
                            s.write.0 |= sync.stages;
                        }
                        s.read_stages |= sync.stages;
                        s.visible = (s.visible.0 | sync.stages, s.visible.1 | sync.access);
                    }
                } else if !sync.stages.difference(s.visible.0).is_empty() || !sync.access.difference(s.visible.1).is_empty() {
                    self.barriers.push(PlannedBarrier {
                        res: use_.res,
                        is_buffer: buffer,
                        src: BarrierSource::Known { stages: s.write.0, access: s.write.1 },
                        dst_stages: sync.stages,
                        dst_access: sync.access,
                        old_layout: if buffer { ImageLayout::Undefined } else { s.layout },
                        new_layout: if buffer { ImageLayout::Undefined } else { s.layout },
                        discard_old_contents: false,
                        before_pass: Some(p),
                    });
                    s.read_stages |= sync.stages;
                    s.visible = (s.visible.0 | sync.stages, s.visible.1 | sync.access);
                } else {
                    s.read_stages |= sync.stages;
                }
                if !buffer {
                    s.layout = sync.layout;
                }
                s.touched = true;
                if a.reads() {
                    s.unread = None;
                }
                if a.writes() {
                    s.contents = true;
                    s.unread = Some(p as u16);
                }
            }
            self.barrier_ranges.push((first_barrier as u32, self.barriers.len() as u32));
        }
        self.use_ranges.push((u as u32, u as u32));

        // Final transitions of imports; the pool's view of each transient.
        let first_final = self.barriers.len();
        for (i, r) in decl.resources.iter().enumerate() {
            let s = &states[i];
            let src = if !s.read_stages.is_empty() {
                (s.read_stages | s.write.0, SyncAccess::NONE)
            } else {
                s.write
            };
            self.last[i] = (s.read_stages | s.write.0, s.write.1);
            let fin = match r.kind {
                ResourceKind::Image { fin, .. } | ResourceKind::Buffer { fin, .. } => fin,
                ResourceKind::Transient { .. } => continue,
            };
            if final_needs_contents(fin) && !s.contents {
                return Err(GraphError::NeverWritten { resource: r.name });
            }
            let Some((stages, access, layout)) = final_sync(fin) else { continue };
            if r.is_buffer() {
                self.barriers.push(PlannedBarrier {
                    res: Res(i as u16),
                    is_buffer: true,
                    src: BarrierSource::Known { stages: src.0, access: src.1 },
                    dst_stages: stages,
                    dst_access: access,
                    old_layout: ImageLayout::Undefined,
                    new_layout: ImageLayout::Undefined,
                    discard_old_contents: false,
                    before_pass: None,
                });
            } else if s.touched || s.layout != layout {
                self.barriers.push(PlannedBarrier {
                    res: Res(i as u16),
                    is_buffer: false,
                    src: BarrierSource::Known { stages: src.0, access: src.1 },
                    dst_stages: stages,
                    dst_access: access,
                    old_layout: s.layout,
                    new_layout: layout,
                    discard_old_contents: false,
                    before_pass: None,
                });
            }
        }
        self.barrier_ranges.push((first_final as u32, self.barriers.len() as u32));

        // Store ops: keep an attachment only if something reads it later or it is imported.
        for (i, use_) in decl.uses.iter().enumerate() {
            if !use_.access.attachment() {
                self.ops.push(None);
                continue;
            }
            let r = &decl.resources[use_.res.0 as usize];
            let mut end = use_.pass as usize + 1;
            while end < decl.passes.len() && decl.passes[end].inline {
                end += 1;
            }
            let later = decl.uses[i + 1..].iter().any(|o| o.res == use_.res && o.access.reads() && o.pass as usize >= end);
            let after = !matches!(r.kind, ResourceKind::Transient { .. });
            self.ops.push(Some(AttachmentOps { load: load_op(use_.access), store: later || after }));
        }
        self.decl.assign(decl);
        self.build_info(compiles);
        Ok(())
    }

    fn barrier_info(&self, b: &PlannedBarrier) -> GraphBarrier {
        let r = &self.decl.resources[b.res.0 as usize];
        let (src_stage, src_access) = match b.src {
            BarrierSource::Known { stages, access } => (stages.bits(), access.bits()),
            BarrierSource::Pool => (SyncStages::ALL_COMMANDS.bits(), 0),
        };
        GraphBarrier {
            resource: r.name,
            old_layout: if b.is_buffer { "-" } else { layout_name(b.old_layout) },
            new_layout: if b.is_buffer { "-" } else { layout_name(b.new_layout) },
            src_stage,
            src_access,
            dst_stage: b.dst_stages.bits(),
            dst_access: b.dst_access.bits(),
        }
    }

    fn build_info(&mut self, compiles: u64) {
        let d = &self.decl;
        let resources = d
            .resources
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let ext = r.extent().unwrap_or_default();
                let usage = if r.is_buffer() { self.buffer_usage[i].bits() } else { self.image_usage[i].bits() };
                GraphResource {
                    name: r.name,
                    kind: match r.kind {
                        ResourceKind::Transient { shared: true, .. } => "shared",
                        ResourceKind::Transient { .. } => "transient",
                        ResourceKind::Image { .. } => "imported",
                        ResourceKind::Buffer { .. } => "buffer",
                    },
                    width: ext.width,
                    height: ext.height,
                    layers: r.layers(),
                    format: r.format().map_or(0, PixelFormat::code),
                    usage,
                    bytes: match r.kind {
                        ResourceKind::Buffer { size, .. } => size,
                        _ => 0,
                    },
                }
            })
            .collect();
        let passes = d
            .passes
            .iter()
            .enumerate()
            .map(|(p, pass)| {
                let (a, b) = self.use_ranges[p];
                let (c, e) = self.barrier_ranges[p];
                GraphPass {
                    name: pass.name,
                    inline: pass.inline,
                    uses: (a..b)
                        .map(|i| {
                            let use_ = &d.uses[i as usize];
                            let (load_op, store_op) = match self.ops[i as usize] {
                                None => ("-", "-"),
                                Some(ops) => (
                                    match ops.load {
                                        AttachmentLoadOp::Clear => "clear",
                                        AttachmentLoadOp::Load => "load",
                                        AttachmentLoadOp::DontCare => "dont_care",
                                    },
                                    if ops.store { "store" } else { "dont_care" },
                                ),
                            };
                            GraphUse {
                                resource: d.resources[use_.res.0 as usize].name,
                                access: use_.access,
                                load_op,
                                store_op,
                            }
                        })
                        .collect(),
                    barriers: self.barriers[c as usize..e as usize].iter().map(|b| self.barrier_info(b)).collect(),
                }
            })
            .collect();
        let (c, e) = self.barrier_ranges[d.passes.len()];
        let final_barriers = self.barriers[c as usize..e as usize].iter().map(|b| self.barrier_info(b)).collect();
        self.info = GraphInfo { resources, passes, final_barriers, compiles };
    }
}

// ---------------------------------------------------------------------------------------------
// Pure-CPU RenderGraph
// ---------------------------------------------------------------------------------------------

/// A backend-agnostic render graph (one per render target or window); `T` tags passes for the
/// backend recorder's `match`.
pub struct RenderGraph<T> {
    owner: u32,
    decl: Decl<T>,
    plan: CompiledGraph<T>,
    compiled: bool,
    compiles: u64,
    /// True if the last [`RenderGraph::compile`] recompiled (the declaration changed).
    recompiled: bool,
}

/// Builder for one pass's uses; see [`RenderGraph::pass`].
pub struct PassBuilder<'g, T> {
    g: &'g mut RenderGraph<T>,
    pass: u16,
}

impl<T: Copy + PartialEq> PassBuilder<'_, T> {
    pub fn access(self, res: Res, access: Access) -> Self {
        self.g.decl.uses.push(UseDecl { pass: self.pass, res, access });
        self
    }

    pub fn color(self, res: Res, load: Load) -> Self {
        self.access(res, Access::Color(load))
    }

    pub fn depth(self, res: Res, load: Load) -> Self {
        self.access(res, Access::Depth(load))
    }

    pub fn depth_read(self, res: Res) -> Self {
        self.access(res, Access::DepthRead)
    }

    pub fn sampled(self, res: Res) -> Self {
        self.access(res, Access::Sampled)
    }

    pub fn transfer_src(self, res: Res) -> Self {
        self.access(res, Access::TransferSrc)
    }

    pub fn transfer_dst(self, res: Res) -> Self {
        self.access(res, Access::TransferDst)
    }

    /// Record inside the previous pass's rendering instance.
    pub fn inline(self) -> Self {
        self.g.decl.passes[self.pass as usize].inline = true;
        self
    }
}

impl<T: Copy + PartialEq + fmt::Debug> RenderGraph<T> {
    /// A graph whose transients belong to `owner` (not [`SHARED_OWNER`]).
    pub fn new(owner: u32) -> RenderGraph<T> {
        RenderGraph {
            owner,
            decl: Decl::default(),
            plan: CompiledGraph::default(),
            compiled: false,
            compiles: 0,
            recompiled: false,
        }
    }

    pub fn owner(&self) -> u32 {
        self.owner
    }

    /// Start declaring a frame (existing Vec capacities are preserved for zero-alloc reuse).
    pub fn begin(&mut self) {
        self.decl.clear();
    }

    fn add(&mut self, name: &'static str, kind: ResourceKind) -> Res {
        let i = self.decl.resources.len();
        self.decl.resources.push(ResourceDecl { name, kind });
        Res(i.min(u16::MAX as usize) as u16)
    }

    /// An image the graph owns, private to this graph.
    pub fn transient(&mut self, name: &'static str, desc: ImageDesc) -> Res {
        self.add(name, ResourceKind::Transient { desc, shared: false })
    }

    /// An image the graph owns, shared with every other graph (one per name and description).
    pub fn shared(&mut self, name: &'static str, desc: ImageDesc) -> Res {
        self.add(name, ResourceKind::Transient { desc, shared: true })
    }

    /// An image owned elsewhere (a target, a swapchain image); bind its handles each frame.
    pub fn import_image(&mut self, name: &'static str, format: PixelFormat, width: u32, height: u32, prior: Prior, fin: Final) -> Res {
        self.add(name, ResourceKind::Image { format, extent: Extent2D::new(width, height), layers: 1, prior, fin })
    }

    /// A buffer owned elsewhere; bind its handle each frame.
    pub fn import_buffer(&mut self, name: &'static str, size: u64, prior: Prior, fin: Final) -> Res {
        self.add(name, ResourceKind::Buffer { size, prior, fin })
    }

    /// Add a pass (run after every pass declared before it).
    pub fn pass(&mut self, name: &'static str, tag: T) -> PassBuilder<'_, T> {
        let pass = self.decl.passes.len().min(u16::MAX as usize) as u16;
        self.decl.passes.push(PassDecl { name, tag, inline: false });
        PassBuilder { g: self, pass }
    }

    /// Validate and compile the current declaration if it changed since the last compile.
    /// Identical consecutive declarations reuse the existing plan with zero allocations
    /// (`recompiled() == false`).
    pub fn compile(&mut self) -> Result<&CompiledGraph<T>, GpuError> {
        self.recompiled = !self.compiled || self.plan.decl != self.decl;
        if self.recompiled {
            self.compiled = false;
            self.compiles += 1;
            self.plan.compile(&self.decl, self.compiles).map_err(graph_error)?;
            self.compiled = true;
        }
        Ok(&self.plan)
    }

    /// The compiled graph, if compiled and matching the latest declaration.
    pub fn compiled(&self) -> Option<&CompiledGraph<T>> {
        self.compiled.then_some(&self.plan)
    }

    /// True if compiled and up to date with the current declaration.
    pub fn is_compiled_current(&self) -> bool {
        self.compiled && self.plan.decl == self.decl
    }

    /// Resources declared since the last `begin()` (even before compiling).
    pub fn declared_resources(&self) -> &[ResourceDecl] {
        &self.decl.resources
    }

    pub fn pass_count(&self) -> usize {
        self.plan.decl.passes.len()
    }

    pub fn tag(&self, pass: usize) -> T {
        self.plan.decl.passes[pass].tag
    }

    pub fn is_inline(&self, pass: usize) -> bool {
        self.plan.decl.passes[pass].inline
    }

    /// The inline passes that join `pass`'s rendering instance, in order.
    pub fn joined(&self, pass: usize) -> impl Iterator<Item = usize> + '_ {
        (pass + 1..self.plan.decl.passes.len()).take_while(|&q| self.plan.decl.passes[q].inline)
    }

    /// The compiled graph as data.
    pub fn info(&self) -> &GraphInfo {
        &self.plan.info
    }

    /// Summary statistics for [`crate::FrameStats::graph`].
    pub fn frame_stats(&self, recorded_barriers: u32) -> crate::GraphStats {
        crate::GraphStats {
            passes: self.plan.decl.passes.len() as u32,
            barriers: recorded_barriers,
            recompiled: self.recompiled,
            compiles: self.compiles,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::SyncStage;
    use crate::MemoryKind;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum P {
        Shadow,
        Scene,
        Overlay,
        Fxaa,
        IdBuffer,
        IdCopy,
    }

    const LDR: PixelFormat = PixelFormat::Rgba8Srgb;
    const W: u32 = 64;
    const H: u32 = 32;

    fn plan(g: &RenderGraph<P>) -> Result<CompiledGraph<P>, GraphError> {
        let mut plan = CompiledGraph::default();
        plan.compile(&g.decl, 1).map(|()| plan)
    }

    fn scene_graph(g: &mut RenderGraph<P>, fxaa: bool) -> (Res, Res) {
        g.begin();
        let out = g.import_image("target", LDR, W, H, Prior::Discard { after: SyncStage::Transfer }, Final::TransferSrc);
        let depth = g.transient("depth", ImageDesc::depth(PixelFormat::D32Float, W, H, MemoryKind::RenderTargets));
        let shadow_desc = ImageDesc {
            format: PixelFormat::D16Unorm,
            extent: Extent2D::new(256, 256),
            layers: 2,
            array_view: true,
            bindless: false,
            memory: MemoryKind::ShadowMaps,
            usage: ImageUsageFlags::EMPTY,
        };
        let shadow = g.shared("shadow", shadow_desc);
        g.pass("shadow", P::Shadow).depth(shadow, Load::Clear);
        if fxaa {
            let ldr = g.transient("ldr", ImageDesc::color(LDR, W, H, MemoryKind::PostTargets));
            g.pass("scene", P::Scene).color(ldr, Load::Clear).depth(depth, Load::Clear).sampled(shadow);
            g.pass("fxaa", P::Fxaa).sampled(ldr).color(out, Load::DontCare);
        } else {
            g.pass("scene", P::Scene).color(out, Load::Clear).depth(depth, Load::Clear).sampled(shadow);
        }
        g.pass("overlay", P::Overlay).inline().color(out, Load::Keep);
        (out, depth)
    }

    fn barriers(info: &GraphInfo, pass: &str) -> Vec<String> {
        info.passes.iter().find(|p| p.name == pass).unwrap().barriers.iter().map(|b| b.to_string()).collect()
    }

    #[test]
    fn frame_barriers_and_ops() {
        let mut g = RenderGraph::<P>::new(7);
        scene_graph(&mut g, true);
        let p = plan(&g).unwrap();
        let info = &p.info;
        eprintln!("{info}");
        assert_eq!(barriers(info, "shadow"), ["shadow undefined->depth_attachment [all -> early_z+late_z]"]);
        assert_eq!(
            barriers(info, "scene"),
            [
                "ldr undefined->color_attachment [all -> color_out]",
                "depth undefined->depth_attachment [all -> early_z+late_z]",
                "shadow depth_attachment->shader_read [early_z+late_z -> fragment]",
            ]
        );
        assert_eq!(
            barriers(info, "fxaa"),
            ["ldr color_attachment->shader_read [color_out -> fragment]", "target undefined->color_attachment [copy -> color_out]"]
        );
        assert!(barriers(info, "overlay").is_empty());
        assert_eq!(info.final_barriers.len(), 1);
        assert_eq!(info.final_barriers[0].to_string(), "target color_attachment->transfer_src [color_out -> copy]");
        let scene = &info.passes[1];
        let ops: Vec<_> = scene.uses.iter().map(|u| (u.resource, u.load_op, u.store_op)).collect();
        assert_eq!(ops, [("ldr", "clear", "store"), ("depth", "clear", "dont_care"), ("shadow", "-", "-")], "depth is never read again");
        let fxaa = &info.passes[2];
        assert_eq!((fxaa.uses[1].load_op, fxaa.uses[1].store_op), ("dont_care", "store"), "the overlay loads, the readback needs it");
        assert_eq!(info.barrier_count(), 7);
        // Usage comes from the accesses.
        let usage = |n: &str| info.resources.iter().find(|r| r.name == n).unwrap().usage;
        assert_eq!(usage("ldr"), (ImageUsageFlags::COLOR_ATTACHMENT | ImageUsageFlags::SAMPLED).bits());
        assert_eq!(usage("shadow"), (ImageUsageFlags::DEPTH_ATTACHMENT | ImageUsageFlags::SAMPLED).bits());
        // Direct path: the scene writes the target, the overlay joins it.
        scene_graph(&mut g, false);
        let p = plan(&g).unwrap();
        assert_eq!(barriers(&p.info, "scene")[0], "target undefined->color_attachment [copy -> color_out]");
        assert_eq!(p.info.passes[1].uses[0].store_op, "store");
    }

    #[test]
    fn id_buffer_recipe_compiles() {
        let mut g = RenderGraph::<P>::new(7);
        let (_, depth) = scene_graph(&mut g, false);
        let ids = g.transient("ids", ImageDesc::color(PixelFormat::R32Uint, W, H, MemoryKind::RenderTargets));
        g.pass("id_buffer", P::IdBuffer).color(ids, Load::Clear).depth_read(depth);
        let readback = g.import_buffer("id_readback", (W * H * 4) as u64, Prior::Discard { after: SyncStage::Host }, Final::HostRead);
        g.pass("id_copy", P::IdCopy).transfer_src(ids).transfer_dst(readback);
        let p = plan(&g).unwrap();
        let info = &p.info;
        eprintln!("{info}");
        assert_eq!(info.passes[1].uses[1].store_op, "store", "the scene's depth is kept for the id pass");
        assert_eq!(
            barriers(info, "id_buffer"),
            ["ids undefined->color_attachment [all -> color_out]", "depth [early_z+late_z -> early_z+late_z]"]
        );
        assert_eq!(
            barriers(info, "id_copy"),
            ["ids color_attachment->transfer_src [color_out -> copy]", "id_readback [host -> copy]"]
        );
        let ends: Vec<_> = info.final_barriers.iter().map(|b| b.to_string()).collect();
        assert_eq!(ends, ["target color_attachment->transfer_src [color_out -> copy]", "id_readback [copy -> host]"]);
        let id_pass = &info.passes[3];
        assert_eq!((id_pass.uses[0].load_op, id_pass.uses[0].store_op), ("clear", "store"));
        assert_eq!(id_pass.uses[1].store_op, "dont_care", "nothing reads the depth after the id pass");
    }

    #[test]
    fn mistakes_are_structured_errors() {
        let t = |g: &mut RenderGraph<P>| {
            g.begin();
            let a = g.transient("a", ImageDesc::color(LDR, W, H, MemoryKind::PostTargets));
            let b = g.transient("b", ImageDesc::color(LDR, W / 2, H, MemoryKind::PostTargets));
            let out = g.import_image("out", LDR, W, H, Prior::Discard { after: SyncStage::TopOfPipe }, Final::Present);
            (a, b, out)
        };
        let mut g = RenderGraph::<P>::new(1);
        let (a, _, out) = t(&mut g);
        g.pass("fxaa", P::Fxaa).sampled(a).color(out, Load::DontCare);
        assert_eq!(plan(&g).err(), Some(GraphError::ReadBeforeWrite { pass: "fxaa", resource: "a" }));

        let (a, _, out) = t(&mut g);
        g.pass("scene", P::Scene).color(a, Load::Clear);
        g.pass("fxaa", P::Fxaa).color(a, Load::Clear);
        g.pass("x", P::IdBuffer).sampled(a).color(out, Load::Clear);
        assert_eq!(plan(&g).err(), Some(GraphError::UnreadOverwrite { pass: "fxaa", resource: "a", written_by: "scene" }));

        let (a, b, _) = t(&mut g);
        g.pass("scene", P::Scene).color(a, Load::Clear).color(b, Load::Clear);
        assert_eq!(
            plan(&g).err(),
            Some(GraphError::SizeMismatch { pass: "scene", resource: "b", width: W / 2, height: H, expected: (W, H) })
        );

        let (a, _, _) = t(&mut g);
        g.pass("scene", P::Scene).color(a, Load::Clear).sampled(a);
        assert_eq!(plan(&g).err(), Some(GraphError::DuplicateUse { pass: "scene", resource: "a" }));

        let (a, _, _) = t(&mut g);
        g.pass("scene", P::Scene).depth(a, Load::Clear);
        assert_eq!(plan(&g).err(), Some(GraphError::WrongAccess { pass: "scene", resource: "a", access: Access::Depth(Load::Clear) }));

        t(&mut g);
        g.pass("scene", P::Scene).color(Res(40), Load::Clear);
        assert_eq!(plan(&g).err(), Some(GraphError::UnknownResource { pass: "scene", index: 40 }));

        let (a, b, out) = t(&mut g);
        g.pass("scene", P::Scene).color(a, Load::Clear);
        g.pass("overlay", P::Overlay).inline().sampled(a).color(b, Load::Keep);
        g.pass("fxaa", P::Fxaa).sampled(a).color(out, Load::Clear);
        assert_eq!(plan(&g).err(), Some(GraphError::InlineNeedsBarrier { pass: "overlay", resource: "a" }));

        let (a, _, _) = t(&mut g);
        g.pass("overlay", P::Overlay).inline().color(a, Load::Keep);
        assert_eq!(plan(&g).err(), Some(GraphError::InlineFirst { pass: "overlay" }));

        let (a, _, _) = t(&mut g);
        g.pass("scene", P::Scene).color(a, Load::Clear);
        assert_eq!(plan(&g).err(), Some(GraphError::NeverWritten { resource: "out" }));

        g.begin();
        g.transient("z", ImageDesc::color(LDR, 0, 4, MemoryKind::PostTargets));
        assert_eq!(plan(&g).err(), Some(GraphError::BadDesc { resource: "z" }));

        // Same name and description: one pool image for two resources (garbage sampling).
        let (a, _, out) = t(&mut g);
        let a2 = g.transient("a", ImageDesc::color(LDR, W, H, MemoryKind::PostTargets));
        g.pass("scene", P::Scene).color(a, Load::Clear).color(a2, Load::Clear);
        g.pass("fxaa", P::Fxaa).sampled(a).sampled(a2).color(out, Load::Clear);
        assert_eq!(plan(&g).err(), Some(GraphError::DuplicateName { resource: "a" }));
        // A shared and a private transient may share a name (different owners).
        let (a, _, out) = t(&mut g);
        let s = g.shared("a", ImageDesc::color(LDR, W, H, MemoryKind::PostTargets));
        g.pass("scene", P::Scene).color(a, Load::Clear).color(s, Load::Clear);
        g.pass("fxaa", P::Fxaa).sampled(a).sampled(s).color(out, Load::Clear);
        assert!(plan(&g).is_ok());

        // Inside a GpuError: machine-readable reason plus words.
        let e = graph_error(GraphError::ReadBeforeWrite { pass: "fxaa", resource: "a" });
        assert_eq!(e.reason, Some(ErrorReason::Graph(GraphError::ReadBeforeWrite { pass: "fxaa", resource: "a" })));
        assert!(e.message.contains("fxaa") && e.message.contains("'a'"), "{e}");
    }

    #[test]
    fn unchanged_declarations_reuse_the_plan() {
        let mut g = RenderGraph::<P>::new(3);
        scene_graph(&mut g, true);
        g.compile().unwrap();
        assert!(g.recompiled);
        assert_eq!(g.compiles, 1);
        scene_graph(&mut g, true);
        g.compile().unwrap();
        assert!(!g.recompiled, "the same frame reuses the compiled plan");
        assert_eq!(g.compiles, 1);
        scene_graph(&mut g, false);
        g.compile().unwrap();
        assert!(g.recompiled, "a different pass set recompiles");
        assert_eq!(g.compiles, 2);
        // A size change too.
        g.begin();
        g.import_image("target", LDR, W + 1, H, Prior::Discard { after: SyncStage::TopOfPipe }, Final::TransferSrc);
        assert!(g.plan.decl != g.decl);
    }

    #[test]
    fn stage_and_layout_names() {
        assert_eq!(stage_names(0), "none");
        assert_eq!(stage_names((SyncStages::TRANSFER | SyncStages::HOST).bits()), "copy+host");
        assert_eq!(layout_name(ImageLayout::Present), "present");
        assert!(PixelFormat::D16Unorm.is_depth() && !PixelFormat::R32Uint.is_depth());
    }
}
