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
}
