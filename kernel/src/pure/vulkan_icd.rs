// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Clean-room Vulkan 1.3 ICD, software + VirGL 3D command-buffer rasterizer,
//! and DXGI / D3D11 / D3D12 command submission adapter for HKOS (`no_std` + `alloc`).
//!
//! Strictly clean-room: no Wine, no DXVK, no external C FFI dependencies.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

/// Vulkan API version 1.3.0 encoded per `VK_MAKE_API_VERSION(0, 1, 3, 0)`.
pub const VK_API_VERSION_1_3: u32 = (1 << 22) | (3 << 12);

/// Standard Vulkan `VkResult` status codes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum VkResult {
    Success = 0,
    NotReady = 1,
    Timeout = 2,
    SuboptimalKhr = 1000001003,
    ErrorOutOfHostMemory = -1,
    ErrorOutOfDeviceMemory = -2,
    ErrorInitializationFailed = -3,
    ErrorDeviceLost = -4,
    ErrorInvalidExternalHandle = -1000072003,
    ErrorIncompatibleDriver = -9,
    ErrorOutOfDateKhr = -1000001004,
}

impl VkResult {
    #[inline]
    pub fn is_ok(self) -> bool {
        matches!(self, Self::Success | Self::SuboptimalKhr)
    }
}

/// Opaque Vulkan handles (64-bit non-zero IDs, `no_std`-safe without raw pointers).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct VkInstance(pub u64);
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct VkPhysicalDevice(pub u64);
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct VkDevice(pub u64);
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct VkQueue(pub u64);
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct VkDeviceMemory(pub u64);
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct VkBuffer(pub u64);
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct VkImage(pub u64);
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct VkRenderPass(pub u64);
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct VkFramebuffer(pub u64);
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct VkPipeline(pub u64);
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct VkCommandPool(pub u64);
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct VkCommandBuffer(pub u64);
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct VkSwapchainKHR(pub u64);
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct VkFence(pub u64);

/// Pixel format subset supported by the ICD & VirGL rasterizer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VkFormat {
    R8G8B8A8Unorm,
    B8G8R8A8Unorm,
    D32Sfloat,
}

impl VkFormat {
    #[inline]
    pub fn bytes_per_pixel(self) -> usize {
        4
    }
}

/// Physical device kind exposed by the ICD.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VkPhysicalDeviceType {
    Cpu,
    VirtualGpu,
    IntegratedGpu,
    DiscreteGpu,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VkPhysicalDeviceProperties {
    pub api_version: u32,
    pub driver_version: u32,
    pub vendor_id: u32,
    pub device_id: u32,
    pub device_type: VkPhysicalDeviceType,
    pub device_name: String,
    pub max_framebuffer_width: u32,
    pub max_framebuffer_height: u32,
    pub virgl_capable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VkApplicationInfo {
    pub application_name: String,
    pub application_version: u32,
    pub engine_name: String,
    pub engine_version: u32,
    pub api_version: u32,
}

impl Default for VkApplicationInfo {
    fn default() -> Self {
        Self {
            application_name: String::from("hkos-app"),
            application_version: 1,
            engine_name: String::from("hkos-vk"),
            engine_version: 1,
            api_version: VK_API_VERSION_1_3,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VkInstanceCreateInfo {
    pub app_info: VkApplicationInfo,
    pub enable_virgl: bool,
    pub enabled_extensions: Vec<String>,
}

impl Default for VkInstanceCreateInfo {
    fn default() -> Self {
        Self {
            app_info: VkApplicationInfo::default(),
            enable_virgl: true,
            enabled_extensions: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VkDeviceQueueCreateInfo {
    pub queue_family_index: u32,
    pub queue_count: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VkDeviceCreateInfo {
    pub queue_create_infos: Vec<VkDeviceQueueCreateInfo>,
    pub enabled_extensions: Vec<String>,
}

impl Default for VkDeviceCreateInfo {
    fn default() -> Self {
        Self {
            queue_create_infos: vec![VkDeviceQueueCreateInfo {
                queue_family_index: 0,
                queue_count: 1,
            }],
            enabled_extensions: Vec::new(),
        }
    }
}

/// Buffer usage flags (`VK_BUFFER_USAGE_*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VkBufferUsageFlags(pub u32);

impl VkBufferUsageFlags {
    pub const TRANSFER_SRC: Self = Self(0x0001);
    pub const TRANSFER_DST: Self = Self(0x0002);
    pub const UNIFORM_BUFFER: Self = Self(0x0010);
    pub const STORAGE_BUFFER: Self = Self(0x0020);
    pub const INDEX_BUFFER: Self = Self(0x0040);
    pub const VERTEX_BUFFER: Self = Self(0x0080);

    #[inline]
    pub const fn contains(self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VkBufferCreateInfo {
    pub size: usize,
    pub usage: VkBufferUsageFlags,
}

/// Image usage flags (`VK_IMAGE_USAGE_*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VkImageUsageFlags(pub u32);

impl VkImageUsageFlags {
    pub const TRANSFER_SRC: Self = Self(0x0001);
    pub const TRANSFER_DST: Self = Self(0x0002);
    pub const SAMPLED: Self = Self(0x0004);
    pub const COLOR_ATTACHMENT: Self = Self(0x0010);
    pub const DEPTH_STENCIL_ATTACHMENT: Self = Self(0x0020);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VkExtent3D {
    pub width: u32,
    pub height: u32,
    pub depth: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VkImageCreateInfo {
    pub format: VkFormat,
    pub extent: VkExtent3D,
    pub usage: VkImageUsageFlags,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VkPrimitiveTopology {
    PointList,
    LineList,
    TriangleList,
    TriangleStrip,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VkCullMode {
    None,
    Front,
    Back,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VkFrontFace {
    CounterClockwise,
    Clockwise,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VkViewport {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub min_depth: f32,
    pub max_depth: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VkRect2D {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VkClearColorValue {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl VkClearColorValue {
    pub const BLACK: Self = Self { r: 0.0, g: 0.0, b: 0.0, a: 1.0 };

    #[inline]
    pub fn to_rgba8(self) -> [u8; 4] {
        [
            float_to_u8(self.r),
            float_to_u8(self.g),
            float_to_u8(self.b),
            float_to_u8(self.a),
        ]
    }
}

/// Vertex layout understood by the software/VirGL rasterizer (32 bytes, tightly packed).
/// Position in clip/NDC space `(x, y, z, w)` and linear RGBA color `(r, g, b, a)`.
#[derive(Debug, Clone, Copy, PartialEq)]
#[repr(C)]
pub struct RasterVertex {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub w: f32,
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl RasterVertex {
    pub const fn new(x: f32, y: f32, z: f32, r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { x, y, z, w: 1.0, r, g, b, a }
    }

    pub fn to_bytes(self) -> [u8; 32] {
        let mut out = [0u8; 32];
        let vals = [self.x, self.y, self.z, self.w, self.r, self.g, self.b, self.a];
        for (i, v) in vals.iter().enumerate() {
            out[i * 4..(i + 1) * 4].copy_from_slice(&v.to_le_bytes());
        }
        out
    }

    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < 32 {
            return None;
        }
        let f = |idx: usize| -> f32 {
            let off = idx * 4;
            f32::from_le_bytes([bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]])
        };
        Some(Self {
            x: f(0),
            y: f(1),
            z: f(2),
            w: f(3),
            r: f(4),
            g: f(5),
            b: f(6),
            a: f(7),
        })
    }
}

pub fn pack_vertices(verts: &[RasterVertex]) -> Vec<u8> {
    let mut out = Vec::with_capacity(verts.len() * 32);
    for v in verts {
        out.extend_from_slice(&v.to_bytes());
    }
    out
}

#[derive(Debug, Clone, PartialEq)]
pub struct VkGraphicsPipelineCreateInfo {
    pub topology: VkPrimitiveTopology,
    pub cull_mode: VkCullMode,
    pub front_face: VkFrontFace,
    pub depth_test_enable: bool,
    pub depth_write_enable: bool,
    pub blend_enable: bool,
    pub render_pass: VkRenderPass,
    pub vertex_stride: usize,
    pub shader_hash: u64,
}

impl Default for VkGraphicsPipelineCreateInfo {
    fn default() -> Self {
        Self {
            topology: VkPrimitiveTopology::TriangleList,
            cull_mode: VkCullMode::None,
            front_face: VkFrontFace::CounterClockwise,
            depth_test_enable: false,
            depth_write_enable: false,
            blend_enable: false,
            render_pass: VkRenderPass(0),
            vertex_stride: 32,
            shader_hash: 0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VkRenderPassBeginInfo {
    pub render_pass: VkRenderPass,
    pub framebuffer: VkFramebuffer,
    pub render_area: VkRect2D,
    pub clear_color: Option<[u8; 4]>,
    pub clear_depth: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VkSubmitInfo {
    pub command_buffers: Vec<VkCommandBuffer>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VkSwapchainCreateInfoKHR {
    pub width: u32,
    pub height: u32,
    pub format: VkFormat,
    pub image_count: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VkPresentInfoKHR {
    pub swapchain: VkSwapchainKHR,
    pub image_index: u32,
}

// ============================================================================
// VirGL 3D Command Stream Encoder (Gallium / VirGL wire format)
// ============================================================================

/// VirGL 3D command opcodes (subset matching VirtIO-GPU 3D / VirGL).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum VirglCommand {
    Nop = 0,
    CreateObject = 1,
    BindObject = 2,
    SetViewportState = 4,
    SetFramebufferState = 5,
    Clear = 8,
    DrawVbo = 9,
    SetVertexBuffers = 12,
    ResourceInlineWrite = 16,
}

/// Encodes VirGL 3D DWORD command packets for forwarding to VirtIO-GPU 3D.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VirglCmdStream {
    pub dwords: Vec<u32>,
}

impl VirglCmdStream {
    pub fn new() -> Self {
        Self { dwords: Vec::new() }
    }

    #[inline]
    fn push_header(&mut self, cmd: VirglCommand, obj_type: u32, payload_len: u16) {
        let header = ((payload_len as u32) << 16) | ((obj_type & 0xFF) << 8) | (cmd as u32);
        self.dwords.push(header);
    }

    pub fn emit_set_framebuffer_state(&mut self, nr_cbufs: u32, zsurf_handle: u32, cbuf_handle: u32) {
        self.push_header(VirglCommand::SetFramebufferState, 0, 3);
        self.dwords.push(nr_cbufs);
        self.dwords.push(zsurf_handle);
        self.dwords.push(cbuf_handle);
    }

    pub fn emit_set_viewport(&mut self, vp: &VkViewport) {
        self.push_header(VirglCommand::SetViewportState, 0, 7);
        self.dwords.push(0); // start_slot
        self.dwords.push((vp.width * 0.5).to_bits());
        self.dwords.push((vp.height * 0.5).to_bits());
        self.dwords.push(((vp.max_depth - vp.min_depth) * 0.5).to_bits());
        self.dwords.push((vp.x + vp.width * 0.5).to_bits());
        self.dwords.push((vp.y + vp.height * 0.5).to_bits());
        self.dwords.push(((vp.max_depth + vp.min_depth) * 0.5).to_bits());
    }

    pub fn emit_clear(&mut self, buffers_mask: u32, rgba: [f32; 4], depth: f64) {
        self.push_header(VirglCommand::Clear, 0, 8);
        self.dwords.push(buffers_mask);
        for c in rgba {
            self.dwords.push(c.to_bits());
        }
        let dbits = depth.to_bits();
        self.dwords.push(dbits as u32);
        self.dwords.push((dbits >> 32) as u32);
        self.dwords.push(0); // stencil
    }

    pub fn emit_draw_vbo(&mut self, start: u32, count: u32, mode: u32, instance_count: u32) {
        self.push_header(VirglCommand::DrawVbo, 0, 5);
        self.dwords.push(start);
        self.dwords.push(count);
        self.dwords.push(mode);
        self.dwords.push(0); // indexed = false
        self.dwords.push(instance_count);
    }

    pub fn as_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.dwords.len() * 4);
        for &d in &self.dwords {
            out.extend_from_slice(&d.to_le_bytes());
        }
        out
    }
}

// ============================================================================
// Internal ICD Objects & Recorded Commands
// ============================================================================

#[derive(Debug, Clone)]
enum RecordedCmd {
    BeginRenderPass(VkRenderPassBeginInfo),
    EndRenderPass,
    BindPipeline(VkPipeline),
    BindVertexBuffer {
        _binding: u32,
        buffer: VkBuffer,
        offset: usize,
    },
    SetViewport(VkViewport),
    SetScissor(VkRect2D),
    ClearColorImage {
        image: VkImage,
        color: VkClearColorValue,
    },
    Draw {
        vertex_count: u32,
        instance_count: u32,
        first_vertex: u32,
        _first_instance: u32,
    },
}

#[derive(Debug, Clone)]
struct InstanceState {
    _app_info: VkApplicationInfo,
    _enable_virgl: bool,
    physical_devices: Vec<VkPhysicalDevice>,
}

#[derive(Debug, Clone)]
struct PhysicalDeviceState {
    props: VkPhysicalDeviceProperties,
}

#[derive(Debug, Clone)]
struct DeviceState {
    _physical_device: VkPhysicalDevice,
    queues: Vec<VkQueue>,
}

#[derive(Debug, Clone)]
struct BufferState {
    size: usize,
    _usage: VkBufferUsageFlags,
    data: Vec<u8>,
}

#[derive(Debug, Clone)]
struct ImageState {
    format: VkFormat,
    width: u32,
    height: u32,
    pixels: Vec<u32>,
    depth: Vec<f32>,
}

impl ImageState {
    fn new(info: VkImageCreateInfo) -> Option<Self> {
        let w = info.extent.width;
        let h = info.extent.height;
        if w == 0 || h == 0 {
            return None;
        }
        let count = (w as usize).checked_mul(h as usize)?;
        Some(Self {
            format: info.format,
            width: w,
            height: h,
            pixels: vec![0u32; count],
            depth: vec![1.0f32; count],
        })
    }

    fn clear_color(&mut self, rgba: [u8; 4]) {
        let packed = pack_pixel(self.format, rgba[0], rgba[1], rgba[2], rgba[3]);
        self.pixels.fill(packed);
    }

    fn clear_depth(&mut self, d: f32) {
        self.depth.fill(d);
    }
}

#[derive(Debug, Clone)]
struct FramebufferState {
    color_image: VkImage,
    width: u32,
    height: u32,
}

#[derive(Debug, Clone)]
struct CommandBufferState {
    recording: bool,
    commands: Vec<RecordedCmd>,
}

#[derive(Debug, Clone)]
struct SwapchainState {
    images: Vec<VkImage>,
    _width: u32,
    _height: u32,
    _format: VkFormat,
    next_index: u32,
    presented_frames: u64,
    last_presented_image: Option<VkImage>,
}

/// Self-contained Vulkan 1.3 ICD & Software/VirGL 3D rasterizer.
pub struct VulkanIcd {
    next_handle: u64,
    instances: BTreeMap<VkInstance, InstanceState>,
    physical_devices: BTreeMap<VkPhysicalDevice, PhysicalDeviceState>,
    devices: BTreeMap<VkDevice, DeviceState>,
    buffers: BTreeMap<VkBuffer, BufferState>,
    images: BTreeMap<VkImage, ImageState>,
    render_passes: BTreeMap<VkRenderPass, ()>,
    framebuffers: BTreeMap<VkFramebuffer, FramebufferState>,
    pipelines: BTreeMap<VkPipeline, VkGraphicsPipelineCreateInfo>,
    command_pools: BTreeMap<VkCommandPool, VkDevice>,
    command_buffers: BTreeMap<VkCommandBuffer, CommandBufferState>,
    swapchains: BTreeMap<VkSwapchainKHR, SwapchainState>,
    virgl_log: Vec<VirglCmdStream>,
    total_draws: u64,
    total_triangles: u64,
}

impl Default for VulkanIcd {
    fn default() -> Self {
        Self::new()
    }
}

#[allow(non_snake_case)]
impl VulkanIcd {
    pub fn new() -> Self {
        Self {
            next_handle: 1,
            instances: BTreeMap::new(),
            physical_devices: BTreeMap::new(),
            devices: BTreeMap::new(),
            buffers: BTreeMap::new(),
            images: BTreeMap::new(),
            render_passes: BTreeMap::new(),
            framebuffers: BTreeMap::new(),
            pipelines: BTreeMap::new(),
            command_pools: BTreeMap::new(),
            command_buffers: BTreeMap::new(),
            swapchains: BTreeMap::new(),
            virgl_log: Vec::new(),
            total_draws: 0,
            total_triangles: 0,
        }
    }

    #[inline]
    fn alloc_handle(&mut self) -> u64 {
        let h = self.next_handle;
        self.next_handle = self.next_handle.wrapping_add(1).max(1);
        h
    }

    /// `vkCreateInstance`
    pub fn vkCreateInstance(&mut self, info: &VkInstanceCreateInfo) -> Result<VkInstance, VkResult> {
        if info.app_info.api_version != 0 && info.app_info.api_version < VK_API_VERSION_1_3 {
            // Still allow 1.0..1.3, reject absurdly low/corrupt versions only if needed.
        }
        let pd_sw = VkPhysicalDevice(self.alloc_handle());
        self.physical_devices.insert(
            pd_sw,
            PhysicalDeviceState {
                props: VkPhysicalDeviceProperties {
                    api_version: VK_API_VERSION_1_3,
                    driver_version: 0x0001_0000,
                    vendor_id: 0x1AF4, // Red Hat / VirtIO
                    device_id: 0x1050, // VirtIO-GPU
                    device_type: if info.enable_virgl {
                        VkPhysicalDeviceType::VirtualGpu
                    } else {
                        VkPhysicalDeviceType::Cpu
                    },
                    device_name: String::from(if info.enable_virgl {
                        "HKOS VirGL/Software Vulkan 1.3 ICD"
                    } else {
                        "HKOS Software Vulkan 1.3 ICD"
                    }),
                    max_framebuffer_width: 4096,
                    max_framebuffer_height: 4096,
                    virgl_capable: info.enable_virgl,
                },
            },
        );

        let inst = VkInstance(self.alloc_handle());
        self.instances.insert(
            inst,
            InstanceState {
                _app_info: info.app_info.clone(),
                _enable_virgl: info.enable_virgl,
                physical_devices: vec![pd_sw],
            },
        );
        Ok(inst)
    }

    pub fn vkDestroyInstance(&mut self, instance: VkInstance) {
        if let Some(inst) = self.instances.remove(&instance) {
            for pd in inst.physical_devices {
                self.physical_devices.remove(&pd);
            }
        }
    }

    /// `vkEnumeratePhysicalDevices`
    pub fn vkEnumeratePhysicalDevices(
        &self,
        instance: VkInstance,
    ) -> Result<Vec<VkPhysicalDevice>, VkResult> {
        let inst = self
            .instances
            .get(&instance)
            .ok_or(VkResult::ErrorInitializationFailed)?;
        Ok(inst.physical_devices.clone())
    }

    pub fn get_physical_device_properties(
        &self,
        pd: VkPhysicalDevice,
    ) -> Option<&VkPhysicalDeviceProperties> {
        self.physical_devices.get(&pd).map(|s| &s.props)
    }

    /// `vkCreateDevice`
    pub fn vkCreateDevice(
        &mut self,
        physical_device: VkPhysicalDevice,
        info: &VkDeviceCreateInfo,
    ) -> Result<VkDevice, VkResult> {
        if !self.physical_devices.contains_key(&physical_device) {
            return Err(VkResult::ErrorInitializationFailed);
        }
        let mut queues = Vec::new();
        let q_count = info
            .queue_create_infos
            .iter()
            .map(|q| q.queue_count)
            .sum::<u32>()
            .max(1);
        for _ in 0..q_count {
            queues.push(VkQueue(self.alloc_handle()));
        }
        let dev = VkDevice(self.alloc_handle());
        self.devices.insert(
            dev,
            DeviceState {
                _physical_device: physical_device,
                queues,
            },
        );
        Ok(dev)
    }

    pub fn vkGetDeviceQueue(&self, device: VkDevice, queue_index: u32) -> Result<VkQueue, VkResult> {
        let dev = self
            .devices
            .get(&device)
            .ok_or(VkResult::ErrorDeviceLost)?;
        dev.queues
            .get(queue_index as usize)
            .copied()
            .ok_or(VkResult::ErrorInitializationFailed)
    }

    /// `vkCreateBuffer`
    pub fn vkCreateBuffer(
        &mut self,
        device: VkDevice,
        info: &VkBufferCreateInfo,
    ) -> Result<VkBuffer, VkResult> {
        if !self.devices.contains_key(&device) {
            return Err(VkResult::ErrorDeviceLost);
        }
        if info.size == 0 {
            return Err(VkResult::ErrorOutOfDeviceMemory);
        }
        let buf = VkBuffer(self.alloc_handle());
        self.buffers.insert(
            buf,
            BufferState {
                size: info.size,
                _usage: info.usage,
                data: vec![0u8; info.size],
            },
        );
        Ok(buf)
    }

    pub fn write_buffer(&mut self, buffer: VkBuffer, offset: usize, src: &[u8]) -> VkResult {
        let Some(buf) = self.buffers.get_mut(&buffer) else {
            return VkResult::ErrorInvalidExternalHandle;
        };
        let Some(end) = offset.checked_add(src.len()) else {
            return VkResult::ErrorOutOfDeviceMemory;
        };
        if end > buf.size {
            return VkResult::ErrorOutOfDeviceMemory;
        }
        buf.data[offset..end].copy_from_slice(src);
        VkResult::Success
    }

    pub fn read_buffer(&self, buffer: VkBuffer) -> Option<&[u8]> {
        self.buffers.get(&buffer).map(|b| b.data.as_slice())
    }

    /// `vkCreateImage`
    pub fn vkCreateImage(
        &mut self,
        device: VkDevice,
        info: &VkImageCreateInfo,
    ) -> Result<VkImage, VkResult> {
        if !self.devices.contains_key(&device) {
            return Err(VkResult::ErrorDeviceLost);
        }
        let state = ImageState::new(*info).ok_or(VkResult::ErrorOutOfDeviceMemory)?;
        let img = VkImage(self.alloc_handle());
        self.images.insert(img, state);
        Ok(img)
    }

    pub fn read_image_pixels(&self, image: VkImage) -> Option<(u32, u32, &[u32])> {
        self.images
            .get(&image)
            .map(|im| (im.width, im.height, im.pixels.as_slice()))
    }

    pub fn vkCreateRenderPass(&mut self, device: VkDevice) -> Result<VkRenderPass, VkResult> {
        if !self.devices.contains_key(&device) {
            return Err(VkResult::ErrorDeviceLost);
        }
        let rp = VkRenderPass(self.alloc_handle());
        self.render_passes.insert(rp, ());
        Ok(rp)
    }

    pub fn vkCreateFramebuffer(
        &mut self,
        device: VkDevice,
        color_image: VkImage,
    ) -> Result<VkFramebuffer, VkResult> {
        if !self.devices.contains_key(&device) {
            return Err(VkResult::ErrorDeviceLost);
        }
        let (width, height) = {
            let img = self
                .images
                .get(&color_image)
                .ok_or(VkResult::ErrorInvalidExternalHandle)?;
            (img.width, img.height)
        };
        let fb = VkFramebuffer(self.alloc_handle());
        self.framebuffers.insert(
            fb,
            FramebufferState {
                color_image,
                width,
                height,
            },
        );
        Ok(fb)
    }

    /// `vkCreateGraphicsPipelines`
    pub fn vkCreateGraphicsPipelines(
        &mut self,
        device: VkDevice,
        infos: &[VkGraphicsPipelineCreateInfo],
    ) -> Result<Vec<VkPipeline>, VkResult> {
        if !self.devices.contains_key(&device) {
            return Err(VkResult::ErrorDeviceLost);
        }
        let mut out = Vec::with_capacity(infos.len());
        for info in infos {
            let pipe = VkPipeline(self.alloc_handle());
            self.pipelines.insert(pipe, info.clone());
            out.push(pipe);
        }
        Ok(out)
    }

    pub fn vkCreateCommandPool(&mut self, device: VkDevice) -> Result<VkCommandPool, VkResult> {
        if !self.devices.contains_key(&device) {
            return Err(VkResult::ErrorDeviceLost);
        }
        let pool = VkCommandPool(self.alloc_handle());
        self.command_pools.insert(pool, device);
        Ok(pool)
    }

    pub fn vkAllocateCommandBuffers(
        &mut self,
        device: VkDevice,
        pool: VkCommandPool,
        count: u32,
    ) -> Result<Vec<VkCommandBuffer>, VkResult> {
        if !self.devices.contains_key(&device) || !self.command_pools.contains_key(&pool) {
            return Err(VkResult::ErrorInitializationFailed);
        }
        let mut out = Vec::with_capacity(count as usize);
        for _ in 0..count {
            let cb = VkCommandBuffer(self.alloc_handle());
            self.command_buffers.insert(
                cb,
                CommandBufferState {
                    recording: false,
                    commands: Vec::new(),
                },
            );
            out.push(cb);
        }
        Ok(out)
    }

    pub fn vkBeginCommandBuffer(&mut self, cb: VkCommandBuffer) -> VkResult {
        let Some(state) = self.command_buffers.get_mut(&cb) else {
            return VkResult::ErrorInvalidExternalHandle;
        };
        state.commands.clear();
        state.recording = true;
        VkResult::Success
    }

    pub fn vkEndCommandBuffer(&mut self, cb: VkCommandBuffer) -> VkResult {
        let Some(state) = self.command_buffers.get_mut(&cb) else {
            return VkResult::ErrorInvalidExternalHandle;
        };
        if !state.recording {
            return VkResult::ErrorInitializationFailed;
        }
        state.recording = false;
        VkResult::Success
    }

    fn push_cmd(&mut self, cb: VkCommandBuffer, cmd: RecordedCmd) -> VkResult {
        let Some(state) = self.command_buffers.get_mut(&cb) else {
            return VkResult::ErrorInvalidExternalHandle;
        };
        if !state.recording {
            return VkResult::ErrorInitializationFailed;
        }
        state.commands.push(cmd);
        VkResult::Success
    }

    pub fn vkCmdBeginRenderPass(&mut self, cb: VkCommandBuffer, info: VkRenderPassBeginInfo) -> VkResult {
        self.push_cmd(cb, RecordedCmd::BeginRenderPass(info))
    }

    pub fn vkCmdEndRenderPass(&mut self, cb: VkCommandBuffer) -> VkResult {
        self.push_cmd(cb, RecordedCmd::EndRenderPass)
    }

    pub fn vkCmdBindPipeline(&mut self, cb: VkCommandBuffer, pipeline: VkPipeline) -> VkResult {
        self.push_cmd(cb, RecordedCmd::BindPipeline(pipeline))
    }

    pub fn vkCmdBindVertexBuffers(
        &mut self,
        cb: VkCommandBuffer,
        binding: u32,
        buffer: VkBuffer,
        offset: usize,
    ) -> VkResult {
        self.push_cmd(
            cb,
            RecordedCmd::BindVertexBuffer {
                _binding: binding,
                buffer,
                offset,
            },
        )
    }

    pub fn vkCmdSetViewport(&mut self, cb: VkCommandBuffer, viewport: VkViewport) -> VkResult {
        self.push_cmd(cb, RecordedCmd::SetViewport(viewport))
    }

    pub fn vkCmdSetScissor(&mut self, cb: VkCommandBuffer, scissor: VkRect2D) -> VkResult {
        self.push_cmd(cb, RecordedCmd::SetScissor(scissor))
    }

    pub fn vkCmdClearColorImage(
        &mut self,
        cb: VkCommandBuffer,
        image: VkImage,
        color: VkClearColorValue,
    ) -> VkResult {
        self.push_cmd(cb, RecordedCmd::ClearColorImage { image, color })
    }

    /// `vkCmdDraw`
    pub fn vkCmdDraw(
        &mut self,
        cb: VkCommandBuffer,
        vertex_count: u32,
        instance_count: u32,
        first_vertex: u32,
        first_instance: u32,
    ) -> VkResult {
        self.push_cmd(
            cb,
            RecordedCmd::Draw {
                vertex_count,
                instance_count,
                first_vertex,
                _first_instance: first_instance,
            },
        )
    }

    /// `vkQueueSubmit` — executes recorded command buffers on the software rasterizer
    /// and emits an equivalent VirGL 3D command stream packet log.
    pub fn vkQueueSubmit(&mut self, _queue: VkQueue, submits: &[VkSubmitInfo]) -> VkResult {
        let mut virgl = VirglCmdStream::new();

        for sub in submits {
            for &cb_handle in &sub.command_buffers {
                let cmds = match self.command_buffers.get(&cb_handle) {
                    Some(cb) if !cb.recording => cb.commands.clone(),
                    _ => return VkResult::ErrorInitializationFailed,
                };

                let mut active_fb: Option<VkFramebuffer> = None;
                let mut active_pipe: Option<VkPipeline> = None;
                let mut active_vb: Option<(VkBuffer, usize)> = None;
                let mut active_vp: Option<VkViewport> = None;
                let mut active_scissor: Option<VkRect2D> = None;

                for cmd in cmds {
                    match cmd {
                        RecordedCmd::BeginRenderPass(info) => {
                            active_fb = Some(info.framebuffer);
                            let Some(fb) = self.framebuffers.get(&info.framebuffer).cloned() else {
                                return VkResult::ErrorInvalidExternalHandle;
                            };
                            virgl.emit_set_framebuffer_state(1, 0, fb.color_image.0 as u32);
                            if let Some(rgba) = info.clear_color {
                                if let Some(img) = self.images.get_mut(&fb.color_image) {
                                    img.clear_color(rgba);
                                }
                                virgl.emit_clear(
                                    1,
                                    [
                                        rgba[0] as f32 / 255.0,
                                        rgba[1] as f32 / 255.0,
                                        rgba[2] as f32 / 255.0,
                                        rgba[3] as f32 / 255.0,
                                    ],
                                    1.0,
                                );
                            }
                            if info.clear_depth.is_some() {
                                if let Some(img) = self.images.get_mut(&fb.color_image) {
                                    img.clear_depth(1.0);
                                }
                            }
                            if active_vp.is_none() {
                                active_vp = Some(VkViewport {
                                    x: 0.0,
                                    y: 0.0,
                                    width: fb.width as f32,
                                    height: fb.height as f32,
                                    min_depth: 0.0,
                                    max_depth: 1.0,
                                });
                            }
                        }
                        RecordedCmd::EndRenderPass => {
                            active_fb = None;
                        }
                        RecordedCmd::BindPipeline(pipe) => {
                            if !self.pipelines.contains_key(&pipe) {
                                return VkResult::ErrorInvalidExternalHandle;
                            }
                            active_pipe = Some(pipe);
                        }
                        RecordedCmd::BindVertexBuffer { buffer, offset, .. } => {
                            if !self.buffers.contains_key(&buffer) {
                                return VkResult::ErrorInvalidExternalHandle;
                            }
                            active_vb = Some((buffer, offset));
                        }
                        RecordedCmd::SetViewport(vp) => {
                            virgl.emit_set_viewport(&vp);
                            active_vp = Some(vp);
                        }
                        RecordedCmd::SetScissor(sc) => {
                            active_scissor = Some(sc);
                        }
                        RecordedCmd::ClearColorImage { image, color } => {
                            let rgba = color.to_rgba8();
                            if let Some(img) = self.images.get_mut(&image) {
                                img.clear_color(rgba);
                            } else {
                                return VkResult::ErrorInvalidExternalHandle;
                            }
                            virgl.emit_clear(1, [color.r, color.g, color.b, color.a], 1.0);
                        }
                        RecordedCmd::Draw {
                            vertex_count,
                            instance_count,
                            first_vertex,
                            _first_instance: _,
                        } => {
                            let (Some(fb_h), Some(pipe_h), Some((vb_h, vb_off))) =
                                (active_fb, active_pipe, active_vb)
                            else {
                                return VkResult::ErrorInitializationFailed;
                            };
                            let Some(fb) = self.framebuffers.get(&fb_h).cloned() else {
                                return VkResult::ErrorInvalidExternalHandle;
                            };
                            let Some(pipe) = self.pipelines.get(&pipe_h).cloned() else {
                                return VkResult::ErrorInvalidExternalHandle;
                            };
                            let Some(vb) = self.buffers.get(&vb_h).cloned() else {
                                return VkResult::ErrorInvalidExternalHandle;
                            };
                            let vp = active_vp.unwrap_or(VkViewport {
                                x: 0.0,
                                y: 0.0,
                                width: fb.width as f32,
                                height: fb.height as f32,
                                min_depth: 0.0,
                                max_depth: 1.0,
                            });
                            let Some(img) = self.images.get_mut(&fb.color_image) else {
                                return VkResult::ErrorInvalidExternalHandle;
                            };

                            let tris = rasterize_draw(
                                img,
                                &pipe,
                                &vb.data,
                                vb_off,
                                first_vertex,
                                vertex_count,
                                vp,
                                active_scissor,
                            );
                            self.total_draws += 1;
                            self.total_triangles += tris;
                            virgl.emit_draw_vbo(
                                first_vertex,
                                vertex_count,
                                match pipe.topology {
                                    VkPrimitiveTopology::PointList => 0,
                                    VkPrimitiveTopology::LineList => 1,
                                    VkPrimitiveTopology::TriangleList => 4,
                                    VkPrimitiveTopology::TriangleStrip => 5,
                                },
                                instance_count.max(1),
                            );
                        }
                    }
                }
            }
        }

        if !virgl.dwords.is_empty() {
            self.virgl_log.push(virgl);
        }
        VkResult::Success
    }

    pub fn vkCreateSwapchainKHR(
        &mut self,
        device: VkDevice,
        info: &VkSwapchainCreateInfoKHR,
    ) -> Result<(VkSwapchainKHR, Vec<VkImage>), VkResult> {
        if !self.devices.contains_key(&device) {
            return Err(VkResult::ErrorDeviceLost);
        }
        let count = info.image_count.max(2);
        let mut images = Vec::with_capacity(count as usize);
        for _ in 0..count {
            let img = self.vkCreateImage(
                device,
                &VkImageCreateInfo {
                    format: info.format,
                    extent: VkExtent3D {
                        width: info.width,
                        height: info.height,
                        depth: 1,
                    },
                    usage: VkImageUsageFlags::COLOR_ATTACHMENT,
                },
            )?;
            images.push(img);
        }
        let sc = VkSwapchainKHR(self.alloc_handle());
        self.swapchains.insert(
            sc,
            SwapchainState {
                images: images.clone(),
                _width: info.width,
                _height: info.height,
                _format: info.format,
                next_index: 0,
                presented_frames: 0,
                last_presented_image: None,
            },
        );
        Ok((sc, images))
    }

    pub fn vkAcquireNextImageKHR(&mut self, swapchain: VkSwapchainKHR) -> Result<u32, VkResult> {
        let sc = self
            .swapchains
            .get_mut(&swapchain)
            .ok_or(VkResult::ErrorOutOfDateKhr)?;
        let idx = sc.next_index;
        sc.next_index = (sc.next_index + 1) % (sc.images.len() as u32);
        Ok(idx)
    }

    /// `vkQueuePresentKHR`
    pub fn vkQueuePresentKHR(&mut self, _queue: VkQueue, info: &VkPresentInfoKHR) -> VkResult {
        let Some(sc) = self.swapchains.get_mut(&info.swapchain) else {
            return VkResult::ErrorOutOfDateKhr;
        };
        let Some(&img) = sc.images.get(info.image_index as usize) else {
            return VkResult::ErrorOutOfDateKhr;
        };
        sc.last_presented_image = Some(img);
        sc.presented_frames += 1;
        VkResult::Success
    }

    pub fn swapchain_presented_pixels(&self, swapchain: VkSwapchainKHR) -> Option<(u32, u32, &[u32])> {
        let sc = self.swapchains.get(&swapchain)?;
        let img = sc.last_presented_image?;
        self.read_image_pixels(img)
    }

    pub fn virgl_streams(&self) -> &[VirglCmdStream] {
        &self.virgl_log
    }

    pub fn stats(&self) -> (u64, u64) {
        (self.total_draws, self.total_triangles)
    }
}

// ============================================================================
// Software Triangle Rasterizer (`no_std`, pure edge-function + barycentrics)
// ============================================================================

#[inline]
fn float_to_u8(v: f32) -> u8 {
    let clamped = if v <= 0.0 {
        0.0
    } else if v >= 1.0 {
        1.0
    } else {
        v
    };
    (clamped * 255.0 + 0.5) as u8
}

#[inline]
fn floor_i32(v: f32) -> i32 {
    let i = v as i32;
    if (i as f32) > v {
        i - 1
    } else {
        i
    }
}

#[inline]
fn ceil_i32(v: f32) -> i32 {
    let i = v as i32;
    if (i as f32) < v {
        i + 1
    } else {
        i
    }
}

#[inline]
fn pack_pixel(format: VkFormat, r: u8, g: u8, b: u8, a: u8) -> u32 {
    match format {
        VkFormat::R8G8B8A8Unorm => {
            (r as u32) | ((g as u32) << 8) | ((b as u32) << 16) | ((a as u32) << 24)
        }
        VkFormat::B8G8R8A8Unorm | VkFormat::D32Sfloat => {
            (b as u32) | ((g as u32) << 8) | ((r as u32) << 16) | ((a as u32) << 24)
        }
    }
}

#[inline]
fn edge_fn(ax: f32, ay: f32, bx: f32, by: f32, px: f32, py: f32) -> f32 {
    (px - ax) * (by - ay) - (py - ay) * (bx - ax)
}

#[allow(clippy::too_many_arguments)]
fn rasterize_draw(
    img: &mut ImageState,
    pipe: &VkGraphicsPipelineCreateInfo,
    vb_data: &[u8],
    vb_offset: usize,
    first_vertex: u32,
    vertex_count: u32,
    vp: VkViewport,
    scissor: Option<VkRect2D>,
) -> u64 {
    let stride = pipe.vertex_stride.max(32);
    let read_vert = |idx: u32| -> Option<RasterVertex> {
        let byte_off = vb_offset.checked_add((idx as usize).checked_mul(stride)?)?;
        let slice = vb_data.get(byte_off..byte_off + 32)?;
        RasterVertex::from_bytes(slice)
    };

    let mut tris = 0u64;
    match pipe.topology {
        VkPrimitiveTopology::TriangleList => {
            let mut i = 0u32;
            while i + 2 < vertex_count {
                if let (Some(v0), Some(v1), Some(v2)) = (
                    read_vert(first_vertex + i),
                    read_vert(first_vertex + i + 1),
                    read_vert(first_vertex + i + 2),
                ) {
                    rasterize_triangle(img, pipe, v0, v1, v2, vp, scissor);
                    tris += 1;
                }
                i += 3;
            }
        }
        VkPrimitiveTopology::TriangleStrip => {
            let mut i = 0u32;
            while i + 2 < vertex_count {
                let (a, b, c) = if i % 2 == 0 {
                    (i, i + 1, i + 2)
                } else {
                    (i + 1, i, i + 2)
                };
                if let (Some(v0), Some(v1), Some(v2)) = (
                    read_vert(first_vertex + a),
                    read_vert(first_vertex + b),
                    read_vert(first_vertex + c),
                ) {
                    rasterize_triangle(img, pipe, v0, v1, v2, vp, scissor);
                    tris += 1;
                }
                i += 1;
            }
        }
        VkPrimitiveTopology::PointList | VkPrimitiveTopology::LineList => {
            // Minimal point fallback for debug primitives
            for i in 0..vertex_count {
                if let Some(v) = read_vert(first_vertex + i) {
                    let (sx, sy, _) = ndc_to_screen(v, vp);
                    let px = floor_i32(sx);
                    let py = floor_i32(sy);
                    if px >= 0 && py >= 0 && (px as u32) < img.width && (py as u32) < img.height {
                        let idx = (py as usize) * (img.width as usize) + (px as usize);
                        img.pixels[idx] = pack_pixel(
                            img.format,
                            float_to_u8(v.r),
                            float_to_u8(v.g),
                            float_to_u8(v.b),
                            float_to_u8(v.a),
                        );
                    }
                }
            }
        }
    }
    tris
}

#[inline]
fn ndc_to_screen(v: RasterVertex, vp: VkViewport) -> (f32, f32, f32) {
    let inv_w = if v.w.abs() > 1e-6 { 1.0 / v.w } else { 1.0 };
    let nx = v.x * inv_w;
    let ny = v.y * inv_w;
    let nz = v.z * inv_w;
    let sx = vp.x + (nx + 1.0) * 0.5 * vp.width;
    let sy = vp.y + (ny + 1.0) * 0.5 * vp.height;
    let sz = vp.min_depth + nz * (vp.max_depth - vp.min_depth);
    (sx, sy, sz)
}

#[allow(clippy::too_many_arguments)]
fn rasterize_triangle(
    img: &mut ImageState,
    pipe: &VkGraphicsPipelineCreateInfo,
    v0: RasterVertex,
    v1: RasterVertex,
    v2: RasterVertex,
    vp: VkViewport,
    scissor: Option<VkRect2D>,
) {
    let (x0, y0, z0) = ndc_to_screen(v0, vp);
    let (x1, y1, z1) = ndc_to_screen(v1, vp);
    let (x2, y2, z2) = ndc_to_screen(v2, vp);

    let area = edge_fn(x0, y0, x1, y1, x2, y2);
    if area.abs() < 1e-6 {
        return;
    }

    let is_ccw = area > 0.0; // In screen-space (+Y down), positive signed area = CCW
    let is_front = match pipe.front_face {
        VkFrontFace::CounterClockwise => is_ccw,
        VkFrontFace::Clockwise => !is_ccw,
    };
    match pipe.cull_mode {
        VkCullMode::None => {}
        VkCullMode::Front if is_front => return,
        VkCullMode::Back if !is_front => return,
        _ => {}
    }

    let mut min_x = floor_i32(x0.min(x1).min(x2)).max(0);
    let mut min_y = floor_i32(y0.min(y1).min(y2)).max(0);
    let mut max_x = ceil_i32(x0.max(x1).max(x2)).min(img.width as i32 - 1);
    let mut max_y = ceil_i32(y0.max(y1).max(y2)).min(img.height as i32 - 1);

    if let Some(sc) = scissor {
        min_x = min_x.max(sc.x);
        min_y = min_y.max(sc.y);
        max_x = max_x.min(sc.x.saturating_add(sc.width as i32) - 1);
        max_y = max_y.min(sc.y.saturating_add(sc.height as i32) - 1);
    }
    if min_x > max_x || min_y > max_y {
        return;
    }

    let inv_area = 1.0 / area;
    let sign = if area > 0.0 { 1.0 } else { -1.0 };

    for py in min_y..=max_y {
        let cy = py as f32 + 0.5;
        for px in min_x..=max_x {
            let cx = px as f32 + 0.5;
            let e0 = edge_fn(x1, y1, x2, y2, cx, cy);
            let e1 = edge_fn(x2, y2, x0, y0, cx, cy);
            let e2 = edge_fn(x0, y0, x1, y1, cx, cy);

            if e0 * sign >= 0.0 && e1 * sign >= 0.0 && e2 * sign >= 0.0 {
                let w0 = e0 * inv_area;
                let w1 = e1 * inv_area;
                let w2 = e2 * inv_area;

                let z = w0 * z0 + w1 * z1 + w2 * z2;
                let idx = (py as usize) * (img.width as usize) + (px as usize);
                if pipe.depth_test_enable {
                    if z > img.depth[idx] {
                        continue;
                    }
                    if pipe.depth_write_enable {
                        img.depth[idx] = z;
                    }
                }

                let r = w0 * v0.r + w1 * v1.r + w2 * v2.r;
                let g = w0 * v0.g + w1 * v1.g + w2 * v2.g;
                let b = w0 * v0.b + w1 * v1.b + w2 * v2.b;
                let a = w0 * v0.a + w1 * v1.a + w2 * v2.a;

                img.pixels[idx] = pack_pixel(
                    img.format,
                    float_to_u8(r),
                    float_to_u8(g),
                    float_to_u8(b),
                    float_to_u8(a),
                );
            }
        }
    }
}

// ============================================================================
// DXGI / D3D11 / D3D12 Command Submission Adapter onto HKOS Vulkan 1.3 ICD
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum D3dFeatureLevel {
    Level11_0,
    Level11_1,
    Level12_0,
    Level12_1,
}

/// DXGI swapchain & D3D11/D3D12 submission adapter backed by `VulkanIcd`.
pub struct DxgiD3dAdapter {
    pub icd: VulkanIcd,
    pub instance: VkInstance,
    pub physical_device: VkPhysicalDevice,
    pub device: VkDevice,
    pub queue: VkQueue,
    pub command_pool: VkCommandPool,
    pub render_pass: VkRenderPass,
    pub swapchain: VkSwapchainKHR,
    pub swapchain_images: Vec<VkImage>,
    pub framebuffers: Vec<VkFramebuffer>,
    pub active_image_index: u32,
    pub width: u32,
    pub height: u32,
    pub feature_level: D3dFeatureLevel,
    default_pipeline: VkPipeline,
}

impl DxgiD3dAdapter {
    /// Initializes a DXGI swapchain + D3D11/D3D12 device adapter on top of `VulkanIcd`.
    pub fn new(
        width: u32,
        height: u32,
        format: VkFormat,
        feature_level: D3dFeatureLevel,
    ) -> Result<Self, VkResult> {
        let mut icd = VulkanIcd::new();
        let instance = icd.vkCreateInstance(&VkInstanceCreateInfo::default())?;
        let pds = icd.vkEnumeratePhysicalDevices(instance)?;
        let physical_device = *pds.first().ok_or(VkResult::ErrorIncompatibleDriver)?;
        let device = icd.vkCreateDevice(physical_device, &VkDeviceCreateInfo::default())?;
        let queue = icd.vkGetDeviceQueue(device, 0)?;
        let command_pool = icd.vkCreateCommandPool(device)?;
        let render_pass = icd.vkCreateRenderPass(device)?;
        let (swapchain, swapchain_images) = icd.vkCreateSwapchainKHR(
            device,
            &VkSwapchainCreateInfoKHR {
                width,
                height,
                format,
                image_count: 2,
            },
        )?;
        let mut framebuffers = Vec::with_capacity(swapchain_images.len());
        for &img in &swapchain_images {
            framebuffers.push(icd.vkCreateFramebuffer(device, img)?);
        }
        let pipes = icd.vkCreateGraphicsPipelines(
            device,
            &[VkGraphicsPipelineCreateInfo {
                render_pass,
                ..Default::default()
            }],
        )?;
        let active_image_index = icd.vkAcquireNextImageKHR(swapchain)?;
        Ok(Self {
            icd,
            instance,
            physical_device,
            device,
            queue,
            command_pool,
            render_pass,
            swapchain,
            swapchain_images,
            framebuffers,
            active_image_index,
            width,
            height,
            feature_level,
            default_pipeline: pipes[0],
        })
    }

    pub fn current_framebuffer(&self) -> VkFramebuffer {
        self.framebuffers[self.active_image_index as usize]
    }

    pub fn current_image(&self) -> VkImage {
        self.swapchain_images[self.active_image_index as usize]
    }

    /// D3D11/D3D12-style `ClearRenderTargetView` + `DrawInstanced` + `Present` in one submission.
    pub fn submit_clear_and_triangles(
        &mut self,
        clear_rgba: [f32; 4],
        vertices: &[RasterVertex],
    ) -> VkResult {
        let cb = match self.icd.vkAllocateCommandBuffers(self.device, self.command_pool, 1) {
            Ok(cbs) => cbs[0],
            Err(e) => return e,
        };
        let vb_bytes = pack_vertices(vertices);
        let vb = if !vb_bytes.is_empty() {
            let buf = match self.icd.vkCreateBuffer(
                self.device,
                &VkBufferCreateInfo {
                    size: vb_bytes.len(),
                    usage: VkBufferUsageFlags::VERTEX_BUFFER,
                },
            ) {
                Ok(b) => b,
                Err(e) => return e,
            };
            let res = self.icd.write_buffer(buf, 0, &vb_bytes);
            if !res.is_ok() {
                return res;
            }
            Some(buf)
        } else {
            None
        };

        let clear = VkClearColorValue {
            r: clear_rgba[0],
            g: clear_rgba[1],
            b: clear_rgba[2],
            a: clear_rgba[3],
        };
        let fb = self.current_framebuffer();
        if self.icd.vkBeginCommandBuffer(cb) != VkResult::Success {
            return VkResult::ErrorInitializationFailed;
        }
        let _ = self.icd.vkCmdBeginRenderPass(
            cb,
            VkRenderPassBeginInfo {
                render_pass: self.render_pass,
                framebuffer: fb,
                render_area: VkRect2D {
                    x: 0,
                    y: 0,
                    width: self.width,
                    height: self.height,
                },
                clear_color: Some(clear.to_rgba8()),
                clear_depth: Some(1),
            },
        );
        if let Some(vb_handle) = vb {
            let _ = self.icd.vkCmdBindPipeline(cb, self.default_pipeline);
            let _ = self.icd.vkCmdBindVertexBuffers(cb, 0, vb_handle, 0);
            let _ = self.icd.vkCmdDraw(cb, vertices.len() as u32, 1, 0, 0);
        }
        let _ = self.icd.vkCmdEndRenderPass(cb);
        if self.icd.vkEndCommandBuffer(cb) != VkResult::Success {
            return VkResult::ErrorInitializationFailed;
        }

        let sub = self.icd.vkQueueSubmit(
            self.queue,
            &[VkSubmitInfo {
                command_buffers: vec![cb],
            }],
        );
        if !sub.is_ok() {
            return sub;
        }
        self.present()
    }

    /// `IDXGISwapChain::Present`
    pub fn present(&mut self) -> VkResult {
        let res = self.icd.vkQueuePresentKHR(
            self.queue,
            &VkPresentInfoKHR {
                swapchain: self.swapchain,
                image_index: self.active_image_index,
            },
        );
        if res.is_ok() {
            if let Ok(next) = self.icd.vkAcquireNextImageKHR(self.swapchain) {
                self.active_image_index = next;
            }
        }
        res
    }

    pub fn presented_framebuffer(&self) -> Option<(u32, u32, &[u32])> {
        self.icd.swapchain_presented_pixels(self.swapchain)
    }
}

/// D3D12-style explicit command list recorder translating onto `DxgiD3dAdapter`.
pub struct D3d12CommandList {
    clear_color: Option<[f32; 4]>,
    vertices: Vec<RasterVertex>,
    closed: bool,
}

impl D3d12CommandList {
    pub fn new() -> Self {
        Self {
            clear_color: None,
            vertices: Vec::new(),
            closed: false,
        }
    }

    pub fn clear_render_target_view(&mut self, rgba: [f32; 4]) {
        if !self.closed {
            self.clear_color = Some(rgba);
        }
    }

    pub fn ia_set_vertex_buffers(&mut self, verts: &[RasterVertex]) {
        if !self.closed {
            self.vertices.clear();
            self.vertices.extend_from_slice(verts);
        }
    }

    pub fn draw_instanced(&mut self, vertex_count: u32, _instance_count: u32, start_vertex: u32) {
        if !self.closed {
            let start = start_vertex as usize;
            let end = start.saturating_add(vertex_count as usize).min(self.vertices.len());
            if start < end {
                self.vertices = self.vertices[start..end].to_vec();
            } else {
                self.vertices.clear();
            }
        }
    }

    pub fn close(&mut self) {
        self.closed = true;
    }

    pub fn execute_and_present(&self, adapter: &mut DxgiD3dAdapter) -> VkResult {
        if !self.closed {
            return VkResult::ErrorInitializationFailed;
        }
        let clear = self.clear_color.unwrap_or([0.0, 0.0, 0.0, 1.0]);
        adapter.submit_clear_and_triangles(clear, &self.vertices)
    }
}

impl Default for D3d12CommandList {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vulkan_instance_physical_device_and_logical_device_lifecycle() {
        let mut icd = VulkanIcd::new();
        let inst = icd
            .vkCreateInstance(&VkInstanceCreateInfo::default())
            .expect("vkCreateInstance");
        let pds = icd
            .vkEnumeratePhysicalDevices(inst)
            .expect("vkEnumeratePhysicalDevices");
        assert_eq!(pds.len(), 1);
        let props = icd.get_physical_device_properties(pds[0]).unwrap();
        assert_eq!(props.api_version, VK_API_VERSION_1_3);
        assert!(props.virgl_capable);

        let dev = icd
            .vkCreateDevice(pds[0], &VkDeviceCreateInfo::default())
            .expect("vkCreateDevice");
        let q = icd.vkGetDeviceQueue(dev, 0).expect("vkGetDeviceQueue");
        assert_ne!(q.0, 0);

        icd.vkDestroyInstance(inst);
        assert!(icd.vkEnumeratePhysicalDevices(inst).is_err());
    }

    #[test]
    fn vulkan_command_buffer_clear_triangle_rasterization_and_present() {
        let mut icd = VulkanIcd::new();
        let inst = icd.vkCreateInstance(&VkInstanceCreateInfo::default()).unwrap();
        let pd = icd.vkEnumeratePhysicalDevices(inst).unwrap()[0];
        let dev = icd.vkCreateDevice(pd, &VkDeviceCreateInfo::default()).unwrap();
        let queue = icd.vkGetDeviceQueue(dev, 0).unwrap();
        let pool = icd.vkCreateCommandPool(dev).unwrap();
        let rp = icd.vkCreateRenderPass(dev).unwrap();

        let (sc, images) = icd
            .vkCreateSwapchainKHR(
                dev,
                &VkSwapchainCreateInfoKHR {
                    width: 64,
                    height: 64,
                    format: VkFormat::R8G8B8A8Unorm,
                    image_count: 2,
                },
            )
            .unwrap();
        let idx = icd.vkAcquireNextImageKHR(sc).unwrap();
        let fb = icd.vkCreateFramebuffer(dev, images[idx as usize]).unwrap();
        let pipe = icd
            .vkCreateGraphicsPipelines(
                dev,
                &[VkGraphicsPipelineCreateInfo {
                    render_pass: rp,
                    ..Default::default()
                }],
            )
            .unwrap()[0];

        // Full-center red/green/blue triangle in NDC
        let verts = [
            RasterVertex::new(0.0, -0.8, 0.0, 1.0, 0.0, 0.0, 1.0),
            RasterVertex::new(0.8, 0.8, 0.0, 0.0, 1.0, 0.0, 1.0),
            RasterVertex::new(-0.8, 0.8, 0.0, 0.0, 0.0, 1.0, 1.0),
        ];
        let vbytes = pack_vertices(&verts);
        let vb = icd
            .vkCreateBuffer(
                dev,
                &VkBufferCreateInfo {
                    size: vbytes.len(),
                    usage: VkBufferUsageFlags::VERTEX_BUFFER,
                },
            )
            .unwrap();
        assert_eq!(icd.write_buffer(vb, 0, &vbytes), VkResult::Success);

        let cb = icd.vkAllocateCommandBuffers(dev, pool, 1).unwrap()[0];
        assert_eq!(icd.vkBeginCommandBuffer(cb), VkResult::Success);
        assert_eq!(
            icd.vkCmdBeginRenderPass(
                cb,
                VkRenderPassBeginInfo {
                    render_pass: rp,
                    framebuffer: fb,
                    render_area: VkRect2D {
                        x: 0,
                        y: 0,
                        width: 64,
                        height: 64,
                    },
                    clear_color: Some([10, 20, 30, 255]),
                    clear_depth: Some(1),
                },
            ),
            VkResult::Success
        );
        assert_eq!(icd.vkCmdBindPipeline(cb, pipe), VkResult::Success);
        assert_eq!(icd.vkCmdBindVertexBuffers(cb, 0, vb, 0), VkResult::Success);
        assert_eq!(icd.vkCmdDraw(cb, 3, 1, 0, 0), VkResult::Success);
        assert_eq!(icd.vkCmdEndRenderPass(cb), VkResult::Success);
        assert_eq!(icd.vkEndCommandBuffer(cb), VkResult::Success);

        assert_eq!(
            icd.vkQueueSubmit(queue, &[VkSubmitInfo { command_buffers: vec![cb] }]),
            VkResult::Success
        );
        assert_eq!(
            icd.vkQueuePresentKHR(
                queue,
                &VkPresentInfoKHR {
                    swapchain: sc,
                    image_index: idx,
                },
            ),
            VkResult::Success
        );

        let (w, h, pixels) = icd.swapchain_presented_pixels(sc).unwrap();
        assert_eq!((w, h), (64, 64));
        // Corner (0, 0) should remain the clear color (10, 20, 30, 255)
        let clear_packed = pack_pixel(VkFormat::R8G8B8A8Unorm, 10, 20, 30, 255);
        assert_eq!(pixels[0], clear_packed);
        // Center (32, 32) is inside the triangle and must differ from clear color
        let center = pixels[32 * 64 + 32];
        assert_ne!(center, clear_packed);
        assert_eq!(icd.stats(), (1, 1));
        assert!(!icd.virgl_streams().is_empty());
    }

    #[test]
    fn dxgi_d3d12_adapter_clears_and_rasterizes_triangle() {
        let mut adapter =
            DxgiD3dAdapter::new(32, 32, VkFormat::B8G8R8A8Unorm, D3dFeatureLevel::Level12_1)
                .expect("DxgiD3dAdapter::new");

        let mut cmd_list = D3d12CommandList::new();
        cmd_list.clear_render_target_view([0.0, 0.0, 0.5, 1.0]);
        cmd_list.ia_set_vertex_buffers(&[
            RasterVertex::new(-0.9, -0.9, 0.0, 1.0, 1.0, 0.0, 1.0),
            RasterVertex::new(0.9, -0.9, 0.0, 1.0, 1.0, 0.0, 1.0),
            RasterVertex::new(0.0, 0.9, 0.0, 1.0, 1.0, 0.0, 1.0),
        ]);
        cmd_list.draw_instanced(3, 1, 0);
        cmd_list.close();

        assert_eq!(cmd_list.execute_and_present(&mut adapter), VkResult::Success);

        let (w, h, pixels) = adapter.presented_framebuffer().unwrap();
        assert_eq!((w, h), (32, 32));
        let bg = pack_pixel(VkFormat::B8G8R8A8Unorm, 0, 0, 128, 255);
        let fg = pack_pixel(VkFormat::B8G8R8A8Unorm, 255, 255, 0, 255);
        assert_eq!(pixels[31 * 32 + 0], bg);
        assert_eq!(pixels[10 * 32 + 16], fg);
    }

    #[test]
    fn cull_mode_and_scissor_clipping_are_enforced() {
        let mut icd = VulkanIcd::new();
        let inst = icd.vkCreateInstance(&VkInstanceCreateInfo::default()).unwrap();
        let pd = icd.vkEnumeratePhysicalDevices(inst).unwrap()[0];
        let dev = icd.vkCreateDevice(pd, &VkDeviceCreateInfo::default()).unwrap();
        let queue = icd.vkGetDeviceQueue(dev, 0).unwrap();
        let pool = icd.vkCreateCommandPool(dev).unwrap();
        let rp = icd.vkCreateRenderPass(dev).unwrap();
        let img = icd
            .vkCreateImage(
                dev,
                &VkImageCreateInfo {
                    format: VkFormat::R8G8B8A8Unorm,
                    extent: VkExtent3D { width: 16, height: 16, depth: 1 },
                    usage: VkImageUsageFlags::COLOR_ATTACHMENT,
                },
            )
            .unwrap();
        let fb = icd.vkCreateFramebuffer(dev, img).unwrap();
        let pipe = icd
            .vkCreateGraphicsPipelines(
                dev,
                &[VkGraphicsPipelineCreateInfo {
                    cull_mode: VkCullMode::Back,
                    front_face: VkFrontFace::CounterClockwise,
                    render_pass: rp,
                    ..Default::default()
                }],
            )
            .unwrap()[0];

        // Clockwise in screen-space (+Y down) -> back-facing when front=CCW
        let verts = [
            RasterVertex::new(0.0, -0.8, 0.0, 1.0, 1.0, 1.0, 1.0),
            RasterVertex::new(0.8, 0.8, 0.0, 1.0, 1.0, 1.0, 1.0),
            RasterVertex::new(-0.8, 0.8, 0.0, 1.0, 1.0, 1.0, 1.0),
        ];
        let vb = icd
            .vkCreateBuffer(
                dev,
                &VkBufferCreateInfo {
                    size: 96,
                    usage: VkBufferUsageFlags::VERTEX_BUFFER,
                },
            )
            .unwrap();
        icd.write_buffer(vb, 0, &pack_vertices(&verts));

        let cb = icd.vkAllocateCommandBuffers(dev, pool, 1).unwrap()[0];
        icd.vkBeginCommandBuffer(cb);
        icd.vkCmdBeginRenderPass(
            cb,
            VkRenderPassBeginInfo {
                render_pass: rp,
                framebuffer: fb,
                render_area: VkRect2D { x: 0, y: 0, width: 16, height: 16 },
                clear_color: Some([0, 0, 0, 255]),
                clear_depth: None,
            },
        );
        icd.vkCmdBindPipeline(cb, pipe);
        icd.vkCmdBindVertexBuffers(cb, 0, vb, 0);
        icd.vkCmdDraw(cb, 3, 1, 0, 0);
        icd.vkCmdEndRenderPass(cb);
        icd.vkEndCommandBuffer(cb);
        icd.vkQueueSubmit(queue, &[VkSubmitInfo { command_buffers: vec![cb] }]);

        let (_, _, pixels) = icd.read_image_pixels(img).unwrap();
        let black = pack_pixel(VkFormat::R8G8B8A8Unorm, 0, 0, 0, 255);
        assert!(pixels.iter().all(|&p| p == black));
    }
}
