// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Clean-room DirectX / Vulkan / OpenGL capability contracts, shader-cache key hashing,
//! and frame-pacing (1%-low / 0.1%-low) statistics for HKOS (GAME-01, GAME-04, G19-A..G).
//! Strictly no-Wine / no-Proton: Direct3D translation requires a native HKOS Vulkan stack.

use alloc::vec::Vec;

/// Versioned graphics API surface tracked by HKOS.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GraphicsApi {
    Direct3D8,
    Direct3D9,
    Direct3D10,
    Direct3D11,
    Direct3D12,
    Dxgi,
    Vulkan13,
    OpenGl46,
}

/// Underlying execution backend for a graphics API.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GraphicsBackend {
    /// Native HKOS 2D/framebuffer software path (VirtIO-GPU 2D / UEFI GOP).
    Software2D,
    /// Native HKOS Vulkan ICD (required before any D3D->Vulkan translation).
    NativeVulkanIcd,
    /// Native HKOS OpenGL/Gallium driver (e.g. Mesa port).
    NativeOpenGl,
}

/// Honest support state for a graphics API on HKOS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApiSupportState {
    Supported,
    PrototypeOnly,
    BlockedOnDriver,
}

/// Versioned capability contract for one graphics API.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GraphicsApiContract {
    pub api: GraphicsApi,
    pub target_backend: GraphicsBackend,
    pub state: ApiSupportState,
    pub no_wine_compliant: bool,
    pub requires_native_vulkan: bool,
    pub blocker: &'static str,
}

/// Default honest capability matrix for HKOS graphics APIs.
pub const GRAPHICS_CONTRACTS: &[GraphicsApiContract] = &[
    GraphicsApiContract {
        api: GraphicsApi::Vulkan13,
        target_backend: GraphicsBackend::NativeVulkanIcd,
        state: ApiSupportState::BlockedOnDriver,
        no_wine_compliant: true,
        requires_native_vulkan: false,
        blocker: "Requires native GPU 3D kernel driver + Vulkan ICD/loader (DRV-01, G09-C)",
    },
    GraphicsApiContract {
        api: GraphicsApi::OpenGl46,
        target_backend: GraphicsBackend::NativeOpenGl,
        state: ApiSupportState::BlockedOnDriver,
        no_wine_compliant: true,
        requires_native_vulkan: false,
        blocker: "Requires native GPU 3D driver or Mesa Lavapipe/Gallium port (G09-D)",
    },
    GraphicsApiContract {
        api: GraphicsApi::Dxgi,
        target_backend: GraphicsBackend::NativeVulkanIcd,
        state: ApiSupportState::BlockedOnDriver,
        no_wine_compliant: true,
        requires_native_vulkan: true,
        blocker: "Requires native HKOS Vulkan swapchain + Win32 GUI/COM surface (G19-D, WIN-06)",
    },
    GraphicsApiContract {
        api: GraphicsApi::Direct3D8,
        target_backend: GraphicsBackend::NativeVulkanIcd,
        state: ApiSupportState::BlockedOnDriver,
        no_wine_compliant: true,
        requires_native_vulkan: true,
        blocker: "D3D8->Vulkan translation gated on native HKOS Vulkan ICD (G19-B/D)",
    },
    GraphicsApiContract {
        api: GraphicsApi::Direct3D9,
        target_backend: GraphicsBackend::NativeVulkanIcd,
        state: ApiSupportState::BlockedOnDriver,
        no_wine_compliant: true,
        requires_native_vulkan: true,
        blocker: "D3D9->Vulkan translation gated on native HKOS Vulkan ICD (G19-B/D)",
    },
    GraphicsApiContract {
        api: GraphicsApi::Direct3D10,
        target_backend: GraphicsBackend::NativeVulkanIcd,
        state: ApiSupportState::BlockedOnDriver,
        no_wine_compliant: true,
        requires_native_vulkan: true,
        blocker: "D3D10->Vulkan translation gated on native HKOS Vulkan ICD (G19-B/D)",
    },
    GraphicsApiContract {
        api: GraphicsApi::Direct3D11,
        target_backend: GraphicsBackend::NativeVulkanIcd,
        state: ApiSupportState::BlockedOnDriver,
        no_wine_compliant: true,
        requires_native_vulkan: true,
        blocker: "D3D11->Vulkan translation gated on native HKOS Vulkan ICD (G19-B/D)",
    },
    GraphicsApiContract {
        api: GraphicsApi::Direct3D12,
        target_backend: GraphicsBackend::NativeVulkanIcd,
        state: ApiSupportState::BlockedOnDriver,
        no_wine_compliant: true,
        requires_native_vulkan: true,
        blocker: "D3D12->Vulkan translation gated on native HKOS Vulkan 1.3 ICD (G19-B/D)",
    },
];

/// Look up the capability contract for a specific graphics API.
pub fn graphics_contract(api: GraphicsApi) -> Option<&'static GraphicsApiContract> {
    GRAPHICS_CONTRACTS.iter().find(|c| c.api == api)
}

/// Shader binary intermediate format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShaderFormat {
    /// Legacy Direct3D 10/11 DXBC container (`"DXBC"` magic).
    Dxbc,
    /// Direct3D 12 DXIL container (`"DXBC"` container with `"DXIL"` chunk).
    Dxil,
    /// Vulkan / OpenGL SPIR-V binary (`0x07230203` magic).
    SpirV,
    /// Unrecognized or truncated shader bytes.
    Unknown,
}

/// Detect shader container format from raw bytecode bytes.
pub fn detect_shader_format(bytes: &[u8]) -> ShaderFormat {
    if bytes.len() < 4 {
        return ShaderFormat::Unknown;
    }
    let magic_le = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    if magic_le == 0x0723_0203 {
        return ShaderFormat::SpirV;
    }
    if &bytes[0..4] == b"DXBC" {
        // Scan for a "DXIL" chunk fourcc inside the container header/body.
        if bytes.windows(4).any(|w| w == b"DXIL") {
            return ShaderFormat::Dxil;
        }
        return ShaderFormat::Dxbc;
    }
    ShaderFormat::Unknown
}

/// Deterministic 128-bit shader-cache key (domain-separated dual FNV-1a 64-bit).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ShaderCacheKey {
    pub hi: u64,
    pub lo: u64,
}

fn fnv1a_64(seed: u64, data: &[u8]) -> u64 {
    let mut h = seed;
    for &b in data {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01B3);
    }
    h
}

/// Compute a deterministic shader-cache key from format, target API, driver revision, and bytecode.
pub fn compute_shader_cache_key(
    format: ShaderFormat,
    api: GraphicsApi,
    driver_rev: u32,
    bytecode: &[u8],
) -> ShaderCacheKey {
    let tag: [u8; 8] = [
        format as u8,
        api as u8,
        0x48,
        0x4B,
        (driver_rev & 0xff) as u8,
        ((driver_rev >> 8) & 0xff) as u8,
        ((driver_rev >> 16) & 0xff) as u8,
        ((driver_rev >> 24) & 0xff) as u8,
    ];
    let hi = fnv1a_64(fnv1a_64(0xcbf2_9ce4_8422_2325, &tag), bytecode);
    let lo = fnv1a_64(fnv1a_64(0xaf63_dc4c_8601_ec8c, &tag), bytecode);
    ShaderCacheKey { hi, lo }
}

/// Integer-only frame-pacing summary (safe for `no_std` soft-float kernel).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FramePacingStats {
    pub sample_count: usize,
    pub min_us: u32,
    pub median_us: u32,
    pub avg_us: u32,
    pub p99_us: u32,
    pub p999_us: u32,
    pub max_us: u32,
    /// Average FPS scaled by 100 (e.g. 6000 = 60.00 FPS).
    pub avg_fps_x100: u32,
    /// 1%-low FPS scaled by 100 (derived from p99 frame time).
    pub one_percent_low_fps_x100: u32,
    /// 0.1%-low FPS scaled by 100 (derived from p99.9 frame time).
    pub point_one_percent_low_fps_x100: u32,
    /// Number of frames exceeding 2x the median frame time.
    pub stutter_frames: usize,
}

fn fps_x100_from_us(us: u32) -> u32 {
    if us == 0 {
        return 0;
    }
    // 1_000_000 us/sec * 100 = 100_000_000
    (100_000_000u64 / (us as u64)).min(u32::MAX as u64) as u32
}

/// Compute frame-pacing statistics (min, median, avg, p99 / 1%-low, p99.9 / 0.1%-low, stutters)
/// from a slice of frame durations in microseconds.
pub fn compute_frame_pacing_stats(frame_times_us: &[u32]) -> Option<FramePacingStats> {
    if frame_times_us.is_empty() {
        return None;
    }
    let mut sorted: Vec<u32> = frame_times_us.to_vec();
    sorted.sort_unstable();
    let n = sorted.len();
    let sum: u64 = sorted.iter().map(|&v| v as u64).sum();
    let avg_us = (sum / (n as u64)) as u32;
    let min_us = sorted[0];
    let max_us = sorted[n - 1];
    let median_us = sorted[n / 2];

    let p99_idx = ((n * 99) / 100).min(n - 1);
    let p999_idx = ((n * 999) / 1000).min(n - 1);
    let p99_us = sorted[p99_idx];
    let p999_us = sorted[p999_idx];

    let stutter_thresh = median_us.saturating_mul(2);
    let stutter_frames = sorted.iter().filter(|&&v| v > stutter_thresh).count();

    Some(FramePacingStats {
        sample_count: n,
        min_us,
        median_us,
        avg_us,
        p99_us,
        p999_us,
        max_us,
        avg_fps_x100: fps_x100_from_us(avg_us),
        one_percent_low_fps_x100: fps_x100_from_us(p99_us),
        point_one_percent_low_fps_x100: fps_x100_from_us(p999_us),
        stutter_frames,
    })
}

// ---------------------------------------------------------------------------
// ST-GFX-03 / ST-GFX-04: D3D11/12 Command-List, Descriptor Heap, Root Signature
// and Shader LRU Cache translation state (no_std + alloc, zero unsafe, integer).
// ---------------------------------------------------------------------------

/// Maximum descriptor slots allowed in a single descriptor heap.
pub const MAX_DESCRIPTOR_HEAP_CAPACITY: u32 = 65_536;

/// Errors returned by D3D11/12 translation state and ST-GFX-05 runtime helpers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DxError {
    CommandListNotOpen,
    CommandListAlreadyOpen,
    CommandListClosed,
    CommandListFull,
    DescriptorOutOfBounds { index: u32, capacity: u32 },
    DescriptorRangeOutOfBounds { start: u32, count: u32, capacity: u32 },
    DescriptorHeapTypeMismatch,
    RootParameterOutOfBounds { index: u32, count: u32 },
    RootSignatureNotBound,
    PipelineNotBound,
    InvalidCapacity,
    Overflow,
}

/// Direct3D 12 descriptor heap category.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DescriptorHeapType {
    CbvSrvUav,
    Sampler,
    Rtv,
    Dsv,
}

/// Bound resource descriptor stored in a `DescriptorHeap`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DescriptorEntry {
    pub resource_id: u64,
    pub offset_bytes: u64,
    pub size_bytes: u64,
}

/// Bounded D3D12-style descriptor heap with checked slot and range validation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DescriptorHeap {
    heap_type: DescriptorHeapType,
    capacity: u32,
    shader_visible: bool,
    slots: Vec<Option<DescriptorEntry>>,
    allocated: u32,
}

impl DescriptorHeap {
    pub fn new(
        heap_type: DescriptorHeapType,
        capacity: u32,
        shader_visible: bool,
    ) -> Result<Self, DxError> {
        if capacity == 0 || capacity > MAX_DESCRIPTOR_HEAP_CAPACITY {
            return Err(DxError::InvalidCapacity);
        }
        let mut slots = Vec::new();
        slots.resize(capacity as usize, None);
        Ok(Self {
            heap_type,
            capacity,
            shader_visible,
            slots,
            allocated: 0,
        })
    }

    pub fn heap_type(&self) -> DescriptorHeapType {
        self.heap_type
    }

    pub fn capacity(&self) -> u32 {
        self.capacity
    }

    pub fn allocated(&self) -> u32 {
        self.allocated
    }

    pub fn is_shader_visible(&self) -> bool {
        self.shader_visible
    }

    pub fn write(&mut self, index: u32, entry: DescriptorEntry) -> Result<(), DxError> {
        if index >= self.capacity {
            return Err(DxError::DescriptorOutOfBounds {
                index,
                capacity: self.capacity,
            });
        }
        let slot = &mut self.slots[index as usize];
        if slot.is_none() {
            self.allocated = self.allocated.checked_add(1).ok_or(DxError::Overflow)?;
        }
        *slot = Some(entry);
        Ok(())
    }

    pub fn free(&mut self, index: u32) -> Result<(), DxError> {
        if index >= self.capacity {
            return Err(DxError::DescriptorOutOfBounds {
                index,
                capacity: self.capacity,
            });
        }
        let slot = &mut self.slots[index as usize];
        if slot.take().is_some() {
            self.allocated = self.allocated.saturating_sub(1);
        }
        Ok(())
    }

    pub fn get(&self, index: u32) -> Result<Option<&DescriptorEntry>, DxError> {
        if index >= self.capacity {
            return Err(DxError::DescriptorOutOfBounds {
                index,
                capacity: self.capacity,
            });
        }
        Ok(self.slots[index as usize].as_ref())
    }

    /// Validate that `[start, start + count)` lies within `[0, capacity)`.
    pub fn validate_range(&self, start: u32, count: u32) -> Result<(), DxError> {
        let end = start.checked_add(count).ok_or(DxError::Overflow)?;
        if end > self.capacity {
            return Err(DxError::DescriptorRangeOutOfBounds {
                start,
                count,
                capacity: self.capacity,
            });
        }
        Ok(())
    }
}

/// Parameter entry inside a D3D12 `RootSignature`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RootParameter {
    DescriptorTable {
        heap_type: DescriptorHeapType,
        descriptor_count: u32,
    },
    Constants32Bit {
        num_32bit_values: u32,
    },
    InlineCbv,
}

/// D3D12 root signature describing shader-visible parameter bindings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RootSignature {
    id: u64,
    params: Vec<RootParameter>,
}

impl RootSignature {
    pub fn new(id: u64, params: Vec<RootParameter>) -> Self {
        Self { id, params }
    }

    pub fn id(&self) -> u64 {
        self.id
    }

    pub fn param_count(&self) -> u32 {
        self.params.len().min(u32::MAX as usize) as u32
    }

    pub fn param(&self, index: u32) -> Result<&RootParameter, DxError> {
        self.params
            .get(index as usize)
            .ok_or(DxError::RootParameterOutOfBounds {
                index,
                count: self.param_count(),
            })
    }
}

/// Lifecycle state of a D3D11/12 command list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandListState {
    Open,
    Closed,
}

/// Recorded translation command inside a `DxCommandList`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DxCommand {
    SetRootSignature(u64),
    SetPipelineState(ShaderCacheKey),
    BindDescriptorTable {
        root_param: u32,
        heap_type: DescriptorHeapType,
        start: u32,
        count: u32,
    },
    DrawInstanced {
        vertex_count: u32,
        instance_count: u32,
        start_vertex: u32,
        start_instance: u32,
    },
    Dispatch {
        x: u32,
        y: u32,
        z: u32,
    },
}

/// D3D11/12 command-list recorder enforcing open/close/reset lifecycle and binding validation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DxCommandList {
    api: GraphicsApi,
    state: CommandListState,
    max_commands: usize,
    commands: Vec<DxCommand>,
    bound_root_sig: Option<u64>,
    bound_pipeline: Option<ShaderCacheKey>,
    submit_count: u64,
}

impl DxCommandList {
    pub fn new(api: GraphicsApi, max_commands: usize) -> Result<Self, DxError> {
        if max_commands == 0 {
            return Err(DxError::InvalidCapacity);
        }
        Ok(Self {
            api,
            state: CommandListState::Open,
            max_commands,
            commands: Vec::new(),
            bound_root_sig: None,
            bound_pipeline: None,
            submit_count: 0,
        })
    }

    pub fn api(&self) -> GraphicsApi {
        self.api
    }

    pub fn state(&self) -> CommandListState {
        self.state
    }

    pub fn commands(&self) -> &[DxCommand] {
        &self.commands
    }

    pub fn submit_count(&self) -> u64 {
        self.submit_count
    }

    fn push_cmd(&mut self, cmd: DxCommand) -> Result<(), DxError> {
        if self.state != CommandListState::Open {
            return Err(DxError::CommandListNotOpen);
        }
        if self.commands.len() >= self.max_commands {
            return Err(DxError::CommandListFull);
        }
        self.commands.push(cmd);
        Ok(())
    }

    pub fn set_root_signature(&mut self, sig: &RootSignature) -> Result<(), DxError> {
        self.push_cmd(DxCommand::SetRootSignature(sig.id()))?;
        self.bound_root_sig = Some(sig.id());
        Ok(())
    }

    pub fn set_pipeline_state(&mut self, key: ShaderCacheKey) -> Result<(), DxError> {
        self.push_cmd(DxCommand::SetPipelineState(key))?;
        self.bound_pipeline = Some(key);
        Ok(())
    }

    pub fn bind_descriptor_table(
        &mut self,
        sig: &RootSignature,
        heap: &DescriptorHeap,
        root_param: u32,
        start: u32,
    ) -> Result<(), DxError> {
        if self.state != CommandListState::Open {
            return Err(DxError::CommandListNotOpen);
        }
        if self.bound_root_sig != Some(sig.id()) {
            return Err(DxError::RootSignatureNotBound);
        }
        let param = *sig.param(root_param)?;
        match param {
            RootParameter::DescriptorTable {
                heap_type,
                descriptor_count,
            } => {
                if heap.heap_type() != heap_type {
                    return Err(DxError::DescriptorHeapTypeMismatch);
                }
                heap.validate_range(start, descriptor_count)?;
                self.push_cmd(DxCommand::BindDescriptorTable {
                    root_param,
                    heap_type,
                    start,
                    count: descriptor_count,
                })
            }
            RootParameter::Constants32Bit { .. } | RootParameter::InlineCbv => {
                Err(DxError::DescriptorHeapTypeMismatch)
            }
        }
    }

    pub fn draw_instanced(
        &mut self,
        vertex_count: u32,
        instance_count: u32,
        start_vertex: u32,
        start_instance: u32,
    ) -> Result<(), DxError> {
        if self.state != CommandListState::Open {
            return Err(DxError::CommandListNotOpen);
        }
        if self.bound_root_sig.is_none() {
            return Err(DxError::RootSignatureNotBound);
        }
        if self.bound_pipeline.is_none() {
            return Err(DxError::PipelineNotBound);
        }
        self.push_cmd(DxCommand::DrawInstanced {
            vertex_count,
            instance_count,
            start_vertex,
            start_instance,
        })
    }

    pub fn dispatch(&mut self, x: u32, y: u32, z: u32) -> Result<(), DxError> {
        if self.state != CommandListState::Open {
            return Err(DxError::CommandListNotOpen);
        }
        if self.bound_root_sig.is_none() {
            return Err(DxError::RootSignatureNotBound);
        }
        if self.bound_pipeline.is_none() {
            return Err(DxError::PipelineNotBound);
        }
        self.push_cmd(DxCommand::Dispatch { x, y, z })
    }

    /// Close an open command list so it is ready for submission.
    pub fn close(&mut self) -> Result<(), DxError> {
        if self.state != CommandListState::Open {
            return Err(DxError::CommandListClosed);
        }
        self.state = CommandListState::Closed;
        Ok(())
    }

    /// Record a submission of a closed command list.
    pub fn mark_submitted(&mut self) -> Result<u64, DxError> {
        if self.state != CommandListState::Closed {
            return Err(DxError::CommandListAlreadyOpen);
        }
        self.submit_count = self.submit_count.checked_add(1).ok_or(DxError::Overflow)?;
        Ok(self.submit_count)
    }

    /// Reset a closed command list back to `Open`, clearing recorded commands and bindings.
    pub fn reset(&mut self) -> Result<(), DxError> {
        if self.state != CommandListState::Closed {
            return Err(DxError::CommandListAlreadyOpen);
        }
        self.commands.clear();
        self.bound_root_sig = None;
        self.bound_pipeline = None;
        self.state = CommandListState::Open;
        Ok(())
    }
}

/// Entry stored inside `ShaderLruCache`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShaderCacheEntry {
    pub key: ShaderCacheKey,
    pub pipeline_handle: u64,
    pub bytecode_len: u32,
}

/// Bounded LRU cache mapping `ShaderCacheKey` to translated Vulkan pipeline handles.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShaderLruCache {
    capacity: usize,
    entries: Vec<ShaderCacheEntry>,
    hits: u64,
    misses: u64,
    evictions: u64,
}

impl ShaderLruCache {
    pub fn new(capacity: usize) -> Result<Self, DxError> {
        if capacity == 0 {
            return Err(DxError::InvalidCapacity);
        }
        Ok(Self {
            capacity,
            entries: Vec::new(),
            hits: 0,
            misses: 0,
            evictions: 0,
        })
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn hits(&self) -> u64 {
        self.hits
    }

    pub fn misses(&self) -> u64 {
        self.misses
    }

    pub fn evictions(&self) -> u64 {
        self.evictions
    }

    /// Look up a cached pipeline handle and promote it to most-recently-used.
    pub fn get(&mut self, key: ShaderCacheKey) -> Option<u64> {
        if let Some(pos) = self.entries.iter().position(|e| e.key == key) {
            let entry = self.entries.remove(pos);
            let handle = entry.pipeline_handle;
            self.entries.push(entry);
            self.hits = self.hits.saturating_add(1);
            Some(handle)
        } else {
            self.misses = self.misses.saturating_add(1);
            None
        }
    }

    /// Insert or update a pipeline handle. Returns the evicted `ShaderCacheKey` if at capacity.
    pub fn insert(
        &mut self,
        key: ShaderCacheKey,
        pipeline_handle: u64,
        bytecode_len: u32,
    ) -> Option<ShaderCacheKey> {
        if let Some(pos) = self.entries.iter().position(|e| e.key == key) {
            self.entries.remove(pos);
            self.entries.push(ShaderCacheEntry {
                key,
                pipeline_handle,
                bytecode_len,
            });
            return None;
        }
        let mut evicted = None;
        if self.entries.len() >= self.capacity {
            let old = self.entries.remove(0);
            evicted = Some(old.key);
            self.evictions = self.evictions.saturating_add(1);
        }
        self.entries.push(ShaderCacheEntry {
            key,
            pipeline_handle,
            bytecode_len,
        });
        evicted
    }
}

// ---------------------------------------------------------------------------
// ST-GFX-05: Game Runtime (Gamepad normalization, AudioRingBuffer, FramePacingTelemetry)
// ---------------------------------------------------------------------------

/// Canonical XInput-compatible gamepad button bitmasks.
pub mod gamepad_button {
    pub const DPAD_UP: u16 = 0x0001;
    pub const DPAD_DOWN: u16 = 0x0002;
    pub const DPAD_LEFT: u16 = 0x0004;
    pub const DPAD_RIGHT: u16 = 0x0008;
    pub const START: u16 = 0x0010;
    pub const BACK: u16 = 0x0020;
    pub const LEFT_THUMB: u16 = 0x0040;
    pub const RIGHT_THUMB: u16 = 0x0080;
    pub const LEFT_SHOULDER: u16 = 0x0100;
    pub const RIGHT_SHOULDER: u16 = 0x0200;
    pub const A: u16 = 0x1000;
    pub const B: u16 = 0x2000;
    pub const X: u16 = 0x4000;
    pub const Y: u16 = 0x8000;
}

/// Normalized integer-only gamepad state (`XInput` and `evdev` inputs).
/// Sticks are normalized to `-1000..=1000`; triggers are normalized to `0..=1000`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GamepadState {
    pub buttons: u16,
    pub left_trigger: u16,
    pub right_trigger: u16,
    pub left_stick_x: i16,
    pub left_stick_y: i16,
    pub right_stick_x: i16,
    pub right_stick_y: i16,
}

fn normalize_signed_axis(raw: i64, min: i64, max: i64, deadzone: i64) -> i16 {
    if max <= min {
        return 0;
    }
    let clamped = raw.clamp(min, max);
    let center = min + (max - min) / 2;
    let delta = clamped - center;
    let dz = deadzone.max(0);
    if delta.abs() <= dz {
        return 0;
    }
    let half_span = ((max - min) / 2).max(1);
    let effective_span = (half_span - dz).max(1);
    let adjusted = if delta > 0 { delta - dz } else { delta + dz };
    let scaled = adjusted.saturating_mul(1000) / effective_span;
    scaled.clamp(-1000, 1000) as i16
}

fn normalize_trigger(raw: i64, max: i64) -> u16 {
    if max <= 0 || raw <= 0 {
        return 0;
    }
    let clamped = raw.min(max);
    let scaled = clamped.saturating_mul(1000) / max;
    scaled.clamp(0, 1000) as u16
}

impl GamepadState {
    /// Normalize raw XInput report (`0..=255` triggers, `i16::MIN..=i16::MAX` sticks).
    #[allow(clippy::too_many_arguments)]
    pub fn from_xinput(
        buttons: u16,
        lt: u8,
        rt: u8,
        lx: i16,
        ly: i16,
        rx: i16,
        ry: i16,
        deadzone: i16,
    ) -> Self {
        let dz = (deadzone as i64).abs();
        Self {
            buttons,
            left_trigger: normalize_trigger(lt as i64, 255),
            right_trigger: normalize_trigger(rt as i64, 255),
            left_stick_x: normalize_signed_axis(lx as i64, i16::MIN as i64, i16::MAX as i64, dz),
            left_stick_y: normalize_signed_axis(ly as i64, i16::MIN as i64, i16::MAX as i64, dz),
            right_stick_x: normalize_signed_axis(rx as i64, i16::MIN as i64, i16::MAX as i64, dz),
            right_stick_y: normalize_signed_axis(ry as i64, i16::MIN as i64, i16::MAX as i64, dz),
        }
    }

    /// Normalize raw Linux `evdev` report with caller-supplied axis ranges and deadzone.
    #[allow(clippy::too_many_arguments)]
    pub fn from_evdev(
        buttons: u16,
        lt: i32,
        rt: i32,
        trigger_max: i32,
        lx: i32,
        ly: i32,
        rx: i32,
        ry: i32,
        axis_min: i32,
        axis_max: i32,
        deadzone: i32,
    ) -> Self {
        let min = axis_min as i64;
        let max = axis_max as i64;
        let dz = (deadzone as i64).abs();
        Self {
            buttons,
            left_trigger: normalize_trigger(lt as i64, trigger_max as i64),
            right_trigger: normalize_trigger(rt as i64, trigger_max as i64),
            left_stick_x: normalize_signed_axis(lx as i64, min, max, dz),
            left_stick_y: normalize_signed_axis(ly as i64, min, max, dz),
            right_stick_x: normalize_signed_axis(rx as i64, min, max, dz),
            right_stick_y: normalize_signed_axis(ry as i64, min, max, dz),
        }
    }

    pub fn is_pressed(&self, button_mask: u16) -> bool {
        (self.buttons & button_mask) == button_mask
    }
}

/// Bounded low-latency PCM `i16` ring buffer with underrun/overrun counters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioRingBuffer {
    buf: Vec<i16>,
    capacity: usize,
    read_pos: usize,
    write_pos: usize,
    len: usize,
    underruns: u64,
    overruns: u64,
}

impl AudioRingBuffer {
    pub fn new(capacity: usize) -> Result<Self, DxError> {
        if capacity == 0 {
            return Err(DxError::InvalidCapacity);
        }
        let mut buf = Vec::new();
        buf.resize(capacity, 0);
        Ok(Self {
            buf,
            capacity,
            read_pos: 0,
            write_pos: 0,
            len: 0,
            underruns: 0,
            overruns: 0,
        })
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn available_write(&self) -> usize {
        self.capacity.saturating_sub(self.len)
    }

    pub fn underruns(&self) -> u64 {
        self.underruns
    }

    pub fn overruns(&self) -> u64 {
        self.overruns
    }

    /// Push as many samples as fit; increments `overruns` if any samples were dropped.
    pub fn push(&mut self, samples: &[i16]) -> usize {
        let to_write = samples.len().min(self.available_write());
        for &sample in &samples[..to_write] {
            self.buf[self.write_pos] = sample;
            self.write_pos = (self.write_pos + 1) % self.capacity;
        }
        self.len = self.len.saturating_add(to_write);
        if to_write < samples.len() {
            self.overruns = self.overruns.saturating_add(1);
        }
        to_write
    }

    /// Pop samples into `out`. Any unfilled tail is zero-filled (silence) and increments `underruns`.
    pub fn pop(&mut self, out: &mut [i16]) -> usize {
        let to_read = out.len().min(self.len);
        for slot in &mut out[..to_read] {
            *slot = self.buf[self.read_pos];
            self.read_pos = (self.read_pos + 1) % self.capacity;
        }
        self.len = self.len.saturating_sub(to_read);
        if to_read < out.len() {
            for slot in &mut out[to_read..] {
                *slot = 0;
            }
            self.underruns = self.underruns.saturating_add(1);
        }
        to_read
    }

    pub fn clear(&mut self) {
        self.read_pos = 0;
        self.write_pos = 0;
        self.len = 0;
    }
}

/// Rolling integer-only frame-pacing telemetry (FPS, avg frame time us, 1% low frame time us).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FramePacingTelemetry {
    window: Vec<u32>,
    capacity: usize,
    write_idx: usize,
    total_frames: u64,
}

impl FramePacingTelemetry {
    pub fn new(window_capacity: usize) -> Result<Self, DxError> {
        if window_capacity == 0 {
            return Err(DxError::InvalidCapacity);
        }
        Ok(Self {
            window: Vec::new(),
            capacity: window_capacity,
            write_idx: 0,
            total_frames: 0,
        })
    }

    pub fn record_frame_us(&mut self, frame_time_us: u32) {
        if self.window.len() < self.capacity {
            self.window.push(frame_time_us);
        } else {
            self.window[self.write_idx] = frame_time_us;
            self.write_idx = (self.write_idx + 1) % self.capacity;
        }
        self.total_frames = self.total_frames.saturating_add(1);
    }

    pub fn total_frames(&self) -> u64 {
        self.total_frames
    }

    pub fn sample_count(&self) -> usize {
        self.window.len()
    }

    pub fn snapshot(&self) -> Option<FramePacingStats> {
        compute_frame_pacing_stats(&self.window)
    }

    /// Average frame time in microseconds across the active rolling window.
    pub fn avg_frame_time_us(&self) -> u32 {
        self.snapshot().map_or(0, |s| s.avg_us)
    }

    /// 1%-low frame time (p99 duration) in microseconds across the active rolling window.
    pub fn one_percent_low_frame_time_us(&self) -> u32 {
        self.snapshot().map_or(0, |s| s.p99_us)
    }

    /// Integer FPS derived from the rolling average frame time.
    pub fn fps(&self) -> u32 {
        let avg = self.avg_frame_time_us();
        if avg == 0 {
            0
        } else {
            (1_000_000u64 / (avg as u64)).min(u32::MAX as u64) as u32
        }
    }

    /// Average FPS scaled by 100.
    pub fn fps_x100(&self) -> u32 {
        self.snapshot().map_or(0, |s| s.avg_fps_x100)
    }

    /// 1%-low FPS scaled by 100.
    pub fn one_percent_low_fps_x100(&self) -> u32 {
        self.snapshot().map_or(0, |s| s.one_percent_low_fps_x100)
    }
}

// ---------------------------------------------------------------------------
// Lane 13: GameModeProfile & DirectX 9/11/12 Game-Launch Readiness Check
// ---------------------------------------------------------------------------

/// Maximum priority level accepted by `GameModeProfile`.
pub const MAX_GAME_MODE_PRIORITY: u8 = 15;

/// Scheduling, frame-pacing, shader-prewarm, and input-latency profile for games.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GameModeProfile {
    pub cpu_priority: u8,
    pub gpu_priority: u8,
    pub target_frame_time_us: u32,
    pub shader_prewarm: bool,
    pub low_latency_input: bool,
}

impl GameModeProfile {
    /// Balanced 60 FPS game mode profile (16,667 us frame target).
    pub const fn balanced_60fps() -> Self {
        Self {
            cpu_priority: 10,
            gpu_priority: 10,
            target_frame_time_us: 16_667,
            shader_prewarm: true,
            low_latency_input: true,
        }
    }

    /// Competitive 120 FPS low-latency profile (8,333 us frame target).
    pub const fn competitive_120fps() -> Self {
        Self {
            cpu_priority: 14,
            gpu_priority: 14,
            target_frame_time_us: 8_333,
            shader_prewarm: true,
            low_latency_input: true,
        }
    }

    /// Validate priority bounds and non-zero frame-time target.
    pub fn validate(&self) -> Result<(), DxError> {
        if self.target_frame_time_us == 0
            || self.cpu_priority > MAX_GAME_MODE_PRIORITY
            || self.gpu_priority > MAX_GAME_MODE_PRIORITY
        {
            return Err(DxError::InvalidCapacity);
        }
        Ok(())
    }

    /// Integer target FPS derived from `target_frame_time_us`.
    pub fn target_fps(&self) -> u32 {
        if self.target_frame_time_us == 0 {
            0
        } else {
            (1_000_000u64 / (self.target_frame_time_us as u64)).min(u32::MAX as u64) as u32
        }
    }
}

/// Host/runtime environment probe used to evaluate DirectX game-launch readiness.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GameLaunchEnv {
    pub has_native_vulkan: bool,
    pub has_win32_surface: bool,
    pub has_audio_device: bool,
    pub vram_mb: u32,
    pub shader_cache_ready: bool,
}

/// Result of evaluating DirectX 9/11/12 game-launch readiness.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameLaunchReadiness {
    pub api: GraphicsApi,
    pub ready: bool,
    pub profile: GameModeProfile,
    pub min_vram_mb: u32,
    pub blockers: Vec<&'static str>,
}

/// Check whether a DirectX 9, 11, or 12 game can launch under the given environment and profile.
pub fn check_dx_game_launch_readiness(
    api: GraphicsApi,
    env: &GameLaunchEnv,
    profile: GameModeProfile,
) -> Result<GameLaunchReadiness, DxError> {
    profile.validate()?;
    let mut blockers = Vec::new();
    let min_vram_mb = match api {
        GraphicsApi::Direct3D9 => 256,
        GraphicsApi::Direct3D11 => 1024,
        GraphicsApi::Direct3D12 => 2048,
        _ => {
            blockers.push("Unsupported DirectX game API (expected Direct3D9, Direct3D11, or Direct3D12)");
            0
        }
    };
    if !env.has_native_vulkan {
        blockers.push("Native HKOS Vulkan ICD required for D3D->Vulkan translation");
    }
    if !env.has_win32_surface {
        blockers.push("Win32/DXGI swapchain surface not available");
    }
    if !env.has_audio_device {
        blockers.push("Audio output ring device not available");
    }
    if min_vram_mb > 0 && env.vram_mb < min_vram_mb {
        blockers.push("Insufficient GPU VRAM for target DirectX version");
    }
    if profile.shader_prewarm && !env.shader_cache_ready {
        blockers.push("Shader cache not ready for prewarm");
    }
    Ok(GameLaunchReadiness {
        api,
        ready: blockers.is_empty(),
        profile,
        min_vram_mb,
        blockers,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn graphics_contracts_enforce_no_wine() {
        for c in GRAPHICS_CONTRACTS {
            assert!(c.no_wine_compliant);
        }
        let d3d11 = graphics_contract(GraphicsApi::Direct3D11).unwrap();
        assert!(d3d11.requires_native_vulkan);
        assert_eq!(d3d11.state, ApiSupportState::BlockedOnDriver);
    }

    #[test]
    fn detects_shader_formats_and_hashes_deterministically() {
        let spirv = [0x03, 0x02, 0x23, 0x07, 0x00, 0x00, 0x01, 0x00];
        let dxbc = b"DXBC\x00\x00\x00\x00SHEX";
        let dxil = b"DXBC\x00\x00\x00\x00DXIL";

        assert_eq!(detect_shader_format(&spirv), ShaderFormat::SpirV);
        assert_eq!(detect_shader_format(dxbc), ShaderFormat::Dxbc);
        assert_eq!(detect_shader_format(dxil), ShaderFormat::Dxil);
        assert_eq!(detect_shader_format(b"NOPE"), ShaderFormat::Unknown);

        let k1 = compute_shader_cache_key(ShaderFormat::SpirV, GraphicsApi::Vulkan13, 1, &spirv);
        let k2 = compute_shader_cache_key(ShaderFormat::SpirV, GraphicsApi::Vulkan13, 1, &spirv);
        let k3 = compute_shader_cache_key(ShaderFormat::SpirV, GraphicsApi::Vulkan13, 2, &spirv);
        assert_eq!(k1, k2);
        assert_ne!(k1, k3);
    }

    #[test]
    fn computes_frame_pacing_and_one_percent_low() {
        assert!(compute_frame_pacing_stats(&[]).is_none());
        // 99 frames at 16_667 us (~60 FPS) + 1 stutter frame at 50_000 us (20 FPS)
        let mut samples = vec![16_667u32; 99];
        samples.push(50_000);
        let stats = compute_frame_pacing_stats(&samples).unwrap();
        assert_eq!(stats.sample_count, 100);
        assert_eq!(stats.median_us, 16_667);
        assert_eq!(stats.max_us, 50_000);
        assert_eq!(stats.stutter_frames, 1);
        assert!(stats.avg_fps_x100 >= 5800 && stats.avg_fps_x100 <= 6000);
        assert!(stats.one_percent_low_fps_x100 <= stats.avg_fps_x100);
    }

    #[test]
    fn command_list_open_close_reset_lifecycle() {
        let sig = RootSignature::new(
            7,
            vec![RootParameter::DescriptorTable {
                heap_type: DescriptorHeapType::CbvSrvUav,
                descriptor_count: 2,
            }],
        );
        let heap = DescriptorHeap::new(DescriptorHeapType::CbvSrvUav, 4, true).unwrap();
        let pso = compute_shader_cache_key(ShaderFormat::Dxil, GraphicsApi::Direct3D12, 1, b"DXBC");

        let mut cl = DxCommandList::new(GraphicsApi::Direct3D12, 8).unwrap();
        assert_eq!(cl.state(), CommandListState::Open);
        assert_eq!(cl.reset(), Err(DxError::CommandListAlreadyOpen));
        assert_eq!(cl.mark_submitted(), Err(DxError::CommandListAlreadyOpen));
        assert_eq!(cl.draw_instanced(3, 1, 0, 0), Err(DxError::RootSignatureNotBound));

        cl.set_root_signature(&sig).unwrap();
        assert_eq!(cl.draw_instanced(3, 1, 0, 0), Err(DxError::PipelineNotBound));

        cl.set_pipeline_state(pso).unwrap();
        cl.bind_descriptor_table(&sig, &heap, 0, 1).unwrap();
        cl.draw_instanced(3, 1, 0, 0).unwrap();
        cl.dispatch(1, 1, 1).unwrap();
        assert_eq!(cl.commands().len(), 5);

        cl.close().unwrap();
        assert_eq!(cl.state(), CommandListState::Closed);
        assert_eq!(cl.close(), Err(DxError::CommandListClosed));
        assert_eq!(cl.draw_instanced(3, 1, 0, 0), Err(DxError::CommandListNotOpen));
        assert_eq!(cl.mark_submitted().unwrap(), 1);

        cl.reset().unwrap();
        assert_eq!(cl.state(), CommandListState::Open);
        assert!(cl.commands().is_empty());
        assert_eq!(cl.draw_instanced(3, 1, 0, 0), Err(DxError::RootSignatureNotBound));
    }

    #[test]
    fn descriptor_heap_enforces_bounds_and_types() {
        assert_eq!(
            DescriptorHeap::new(DescriptorHeapType::CbvSrvUav, 0, true),
            Err(DxError::InvalidCapacity)
        );
        let mut heap = DescriptorHeap::new(DescriptorHeapType::CbvSrvUav, 4, true).unwrap();
        let entry = DescriptorEntry {
            resource_id: 42,
            offset_bytes: 0,
            size_bytes: 256,
        };
        heap.write(0, entry).unwrap();
        heap.write(3, entry).unwrap();
        assert_eq!(heap.allocated(), 2);
        assert_eq!(heap.get(3).unwrap(), Some(&entry));
        assert_eq!(
            heap.write(4, entry),
            Err(DxError::DescriptorOutOfBounds {
                index: 4,
                capacity: 4
            })
        );
        assert_eq!(
            heap.validate_range(3, 2),
            Err(DxError::DescriptorRangeOutOfBounds {
                start: 3,
                count: 2,
                capacity: 4
            })
        );
        assert_eq!(heap.validate_range(u32::MAX, 1), Err(DxError::Overflow));
        heap.free(0).unwrap();
        assert_eq!(heap.allocated(), 1);

        let sampler_heap = DescriptorHeap::new(DescriptorHeapType::Sampler, 4, true).unwrap();
        let sig = RootSignature::new(
            1,
            vec![RootParameter::DescriptorTable {
                heap_type: DescriptorHeapType::CbvSrvUav,
                descriptor_count: 2,
            }],
        );
        let mut cl = DxCommandList::new(GraphicsApi::Direct3D12, 4).unwrap();
        cl.set_root_signature(&sig).unwrap();
        assert_eq!(
            cl.bind_descriptor_table(&sig, &sampler_heap, 0, 0),
            Err(DxError::DescriptorHeapTypeMismatch)
        );
        assert_eq!(
            cl.bind_descriptor_table(&sig, &heap, 0, 3),
            Err(DxError::DescriptorRangeOutOfBounds {
                start: 3,
                count: 2,
                capacity: 4
            })
        );
    }

    #[test]
    fn shader_lru_cache_evicts_least_recently_used() {
        let mut cache = ShaderLruCache::new(2).unwrap();
        let k1 = compute_shader_cache_key(ShaderFormat::Dxbc, GraphicsApi::Direct3D11, 1, b"A");
        let k2 = compute_shader_cache_key(ShaderFormat::Dxbc, GraphicsApi::Direct3D11, 1, b"B");
        let k3 = compute_shader_cache_key(ShaderFormat::Dxbc, GraphicsApi::Direct3D11, 1, b"C");

        assert_eq!(cache.insert(k1, 101, 64), None);
        assert_eq!(cache.insert(k2, 202, 64), None);
        // Touch k1 so k2 becomes LRU.
        assert_eq!(cache.get(k1), Some(101));
        assert_eq!(cache.insert(k3, 303, 64), Some(k2));
        assert_eq!(cache.evictions(), 1);
        assert_eq!(cache.get(k2), None);
        assert_eq!(cache.get(k3), Some(303));
        assert_eq!(cache.hits(), 2);
        assert_eq!(cache.misses(), 1);
    }

    #[test]
    fn gamepad_normalizes_xinput_and_evdev() {
        let gp = GamepadState::from_xinput(
            gamepad_button::A | gamepad_button::START,
            255,
            0,
            i16::MAX,
            1000,
            i16::MIN,
            0,
            4000,
        );
        assert!(gp.is_pressed(gamepad_button::A));
        assert!(!gp.is_pressed(gamepad_button::B));
        assert_eq!(gp.left_trigger, 1000);
        assert_eq!(gp.right_trigger, 0);
        assert_eq!(gp.left_stick_x, 1000);
        assert_eq!(gp.left_stick_y, 0); // inside deadzone
        assert_eq!(gp.right_stick_x, -1000);

        let ev = GamepadState::from_evdev(
            gamepad_button::X,
            512,
            1023,
            1023,
            0,
            255,
            128,
            127,
            0,
            255,
            10,
        );
        assert!(ev.is_pressed(gamepad_button::X));
        assert!(ev.left_trigger >= 499 && ev.left_trigger <= 501);
        assert_eq!(ev.right_trigger, 1000);
        assert_eq!(ev.left_stick_x, -1000);
        assert_eq!(ev.left_stick_y, 1000);
        assert_eq!(ev.right_stick_x, 0);
    }

    #[test]
    fn audio_ring_buffer_wraps_and_tracks_underrun_overrun() {
        let mut rb = AudioRingBuffer::new(4).unwrap();
        assert_eq!(rb.push(&[10, 20, 30]), 3);
        assert_eq!(rb.len(), 3);
        assert_eq!(rb.overruns(), 0);

        let mut out = [0i16; 2];
        assert_eq!(rb.pop(&mut out), 2);
        assert_eq!(out, [10, 20]);
        assert_eq!(rb.underruns(), 0);

        // Push 4 samples when only 3 slots remain -> wraps and records overrun.
        assert_eq!(rb.push(&[40, 50, 60, 70]), 3);
        assert_eq!(rb.overruns(), 1);
        assert_eq!(rb.len(), 4);

        // Pop 5 samples when only 4 are queued -> zero-fills tail and records underrun.
        let mut out5 = [99i16; 5];
        assert_eq!(rb.pop(&mut out5), 4);
        assert_eq!(out5, [30, 40, 50, 60, 0]);
        assert_eq!(rb.underruns(), 1);
        assert!(rb.is_empty());
    }

    #[test]
    fn frame_pacing_telemetry_computes_one_percent_low_and_wraps() {
        let mut tel = FramePacingTelemetry::new(100).unwrap();
        assert_eq!(tel.fps(), 0);
        assert_eq!(tel.one_percent_low_frame_time_us(), 0);

        for _ in 0..99 {
            tel.record_frame_us(16_667);
        }
        tel.record_frame_us(40_000);
        assert_eq!(tel.sample_count(), 100);
        assert_eq!(tel.total_frames(), 100);
        assert_eq!(tel.one_percent_low_frame_time_us(), 40_000);
        assert!(tel.avg_frame_time_us() >= 16_800 && tel.avg_frame_time_us() <= 17_000);
        assert!(tel.fps() >= 58 && tel.fps() <= 60);
        assert_eq!(tel.one_percent_low_fps_x100(), 2500);

        // Overwrite the oldest 100 frames with smooth 8_333 us (~120 FPS) frames.
        for _ in 0..100 {
            tel.record_frame_us(8_333);
        }
        assert_eq!(tel.sample_count(), 100);
        assert_eq!(tel.total_frames(), 200);
        assert_eq!(tel.avg_frame_time_us(), 8_333);
        assert_eq!(tel.one_percent_low_frame_time_us(), 8_333);
        assert_eq!(tel.fps(), 120);
    }

    #[test]
    fn game_mode_profile_validates_and_computes_target_fps() {
        let balanced = GameModeProfile::balanced_60fps();
        assert_eq!(balanced.validate(), Ok(()));
        assert_eq!(balanced.target_fps(), 59);
        assert!(balanced.shader_prewarm);
        assert!(balanced.low_latency_input);

        let comp = GameModeProfile::competitive_120fps();
        assert_eq!(comp.validate(), Ok(()));
        assert_eq!(comp.target_fps(), 120);

        let bad_zero = GameModeProfile {
            target_frame_time_us: 0,
            ..balanced
        };
        assert_eq!(bad_zero.validate(), Err(DxError::InvalidCapacity));

        let bad_prio = GameModeProfile {
            cpu_priority: MAX_GAME_MODE_PRIORITY + 1,
            ..balanced
        };
        assert_eq!(bad_prio.validate(), Err(DxError::InvalidCapacity));
    }

    #[test]
    fn dx_game_launch_readiness_checks_d3d9_11_12_and_blockers() {
        let ready_env = GameLaunchEnv {
            has_native_vulkan: true,
            has_win32_surface: true,
            has_audio_device: true,
            vram_mb: 4096,
            shader_cache_ready: true,
        };
        let profile = GameModeProfile::balanced_60fps();

        for api in [
            GraphicsApi::Direct3D9,
            GraphicsApi::Direct3D11,
            GraphicsApi::Direct3D12,
        ] {
            let res = check_dx_game_launch_readiness(api, &ready_env, profile).unwrap();
            assert!(res.ready);
            assert!(res.blockers.is_empty());
        }

        // Low VRAM (512 MB) passes D3D9 (256 MB) but blocks D3D11 (1024 MB) and D3D12 (2048 MB).
        let low_vram = GameLaunchEnv {
            vram_mb: 512,
            ..ready_env
        };
        assert!(check_dx_game_launch_readiness(GraphicsApi::Direct3D9, &low_vram, profile).unwrap().ready);
        assert!(!check_dx_game_launch_readiness(GraphicsApi::Direct3D11, &low_vram, profile).unwrap().ready);
        assert!(!check_dx_game_launch_readiness(GraphicsApi::Direct3D12, &low_vram, profile).unwrap().ready);

        // Missing Vulkan and unready shader cache block launch.
        let blocked_env = GameLaunchEnv {
            has_native_vulkan: false,
            shader_cache_ready: false,
            ..ready_env
        };
        let res = check_dx_game_launch_readiness(GraphicsApi::Direct3D12, &blocked_env, profile).unwrap();
        assert!(!res.ready);
        assert_eq!(res.blockers.len(), 2);

        // Non-D3D9/11/12 API is rejected as not ready.
        let non_dx = check_dx_game_launch_readiness(GraphicsApi::OpenGl46, &ready_env, profile).unwrap();
        assert!(!non_dx.ready);
    }
}
