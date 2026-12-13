// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Clean-room .NET / CLR compatibility contracts for HKOS (WIN-07, M2-A, WIN-06):
//! - Bounds-checked PE32 and PE32+ CLR / COM-descriptor (`IMAGE_COR20_HEADER`) parser
//! - ECMA-335 metadata root (`BSJB`) version string extractor
//! - Runtime family & Target Framework Moniker (TFM) classification distinguishing
//!   modern CoreCLR (.NET Core / .NET 5+) from legacy .NET Framework 2.0-4.8.1
//! - Honest P/Invoke & CoreCLR PAL contract table (no Wine, no stubbed claims)

use alloc::{string::String, vec::Vec};

/// Errors returned while inspecting a PE image for CLR / .NET metadata.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DotNetError {
    NotPe,
    Truncated,
    UnsupportedOptionalMagic(u16),
    NoClrHeader,
    BadClrHeader,
    BadMetadataRoot,
}

/// PE optional header bitness.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PeBitness {
    Pe32,
    Pe32Plus,
}

/// CLR runtime flags from `IMAGE_COR20_HEADER.Flags` (ECMA-335 II.25.3.3.1).
pub const COMIMAGE_FLAGS_ILONLY: u32 = 0x0000_0001;
pub const COMIMAGE_FLAGS_32BITREQUIRED: u32 = 0x0000_0002;
pub const COMIMAGE_FLAGS_STRONGNAMESIGNED: u32 = 0x0000_0008;
pub const COMIMAGE_FLAGS_NATIVE_ENTRYPOINT: u32 = 0x0000_0010;
pub const COMIMAGE_FLAGS_32BITPREFERRED: u32 = 0x0002_0000;

/// Parsed `IMAGE_COR20_HEADER` (72 bytes, PE Data Directory index 14).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClrHeader {
    pub bitness: PeBitness,
    pub cb: u32,
    pub major_runtime_version: u16,
    pub minor_runtime_version: u16,
    pub metadata_rva: u32,
    pub metadata_size: u32,
    pub flags: u32,
    pub entry_point_token: u32,
    pub resources_rva: u32,
    pub resources_size: u32,
    pub strong_name_rva: u32,
    pub strong_name_size: u32,
    /// Metadata version string from the `BSJB` root (e.g. `"v4.0.30319"`), if present.
    pub metadata_version: Option<String>,
}

impl ClrHeader {
    pub fn is_il_only(&self) -> bool {
        (self.flags & COMIMAGE_FLAGS_ILONLY) != 0
    }

    pub fn requires_32bit(&self) -> bool {
        (self.flags & COMIMAGE_FLAGS_32BITREQUIRED) != 0
    }

    pub fn prefers_32bit(&self) -> bool {
        (self.flags & COMIMAGE_FLAGS_32BITPREFERRED) != 0
    }

    pub fn is_strong_name_signed(&self) -> bool {
        (self.flags & COMIMAGE_FLAGS_STRONGNAMESIGNED) != 0
    }
}

/// High-level .NET runtime family classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DotNetRuntimeFamily {
    /// Modern cross-platform .NET Core / .NET 5-9+ (CoreCLR + PAL).
    CoreClr,
    /// Legacy Windows-only .NET Framework 2.0-4.8.1 (mscoree.dll / CLR 2.0 or 4.0).
    FrameworkLegacy,
    /// Ahead-of-time compiled native binary (no CLR header or explicit NativeAOT).
    NativeAot,
    /// Unable to classify from available metadata.
    Unknown,
}

/// Parsed Target Framework Moniker (TFM) version.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TargetFramework {
    pub family: DotNetRuntimeFamily,
    pub major: u16,
    pub minor: u16,
    pub patch: u16,
}

/// Canonical .NET Target Framework profiles for ST-NET-03 / ST-NET-04.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetFrameworkKind {
    Net8,
    Net9,
    Net48,
}

impl TargetFrameworkKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Net8 => "net8.0",
            Self::Net9 => "net9.0",
            Self::Net48 => "net48",
        }
    }

    pub fn to_target_framework(self) -> TargetFramework {
        match self {
            Self::Net8 => TargetFramework::NET8,
            Self::Net9 => TargetFramework::NET9,
            Self::Net48 => TargetFramework::NET48,
        }
    }

    pub fn from_tfm(tfm: &str) -> Option<Self> {
        let parsed = parse_tfm(tfm)?;
        parsed.kind()
    }
}

impl TargetFramework {
    pub const NET8: Self = Self {
        family: DotNetRuntimeFamily::CoreClr,
        major: 8,
        minor: 0,
        patch: 0,
    };

    pub const NET9: Self = Self {
        family: DotNetRuntimeFamily::CoreClr,
        major: 9,
        minor: 0,
        patch: 0,
    };

    pub const NET48: Self = Self {
        family: DotNetRuntimeFamily::FrameworkLegacy,
        major: 4,
        minor: 8,
        patch: 0,
    };

    pub fn kind(&self) -> Option<TargetFrameworkKind> {
        match (self.family, self.major, self.minor, self.patch) {
            (DotNetRuntimeFamily::CoreClr, 8, 0, 0) => Some(TargetFrameworkKind::Net8),
            (DotNetRuntimeFamily::CoreClr, 9, 0, 0) => Some(TargetFrameworkKind::Net9),
            (DotNetRuntimeFamily::FrameworkLegacy, 4, 8, 0 | 1) => Some(TargetFrameworkKind::Net48),
            _ => None,
        }
    }

    pub fn moniker(&self) -> Option<&'static str> {
        self.kind().map(TargetFrameworkKind::as_str)
    }
}

/// Support state for a CoreCLR PAL or Windows P/Invoke surface on HKOS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PalSupportState {
    Supported,
    Partial,
    Blocked,
}

/// Contract entry describing one CoreCLR PAL / P/Invoke dependency.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PalContractEntry {
    pub area: &'static str,
    pub pal_symbol: &'static str,
    pub win32_equiv: &'static str,
    pub state: PalSupportState,
    pub blocker: &'static str,
}

fn u16_le(b: &[u8], off: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(off..off.checked_add(2)?)?.try_into().ok()?))
}

fn u32_le(b: &[u8], off: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(off..off.checked_add(4)?)?.try_into().ok()?))
}

#[derive(Clone, Copy)]
struct SecRange {
    rva: u32,
    vsize: u32,
    raw_off: u32,
    raw_size: u32,
}

fn rva_to_file_off(sections: &[SecRange], rva: u32, len: u32) -> Option<usize> {
    let end_rva = rva.checked_add(len)?;
    for s in sections {
        let span = s.vsize.max(s.raw_size);
        let sec_end = s.rva.checked_add(span)?;
        if rva >= s.rva && end_rva <= sec_end {
            let delta = rva - s.rva;
            if delta.checked_add(len)? <= s.raw_size {
                return Some(s.raw_off.checked_add(delta)? as usize);
            }
        }
    }
    None
}

/// Parse the `IMAGE_COR20_HEADER` (and optional `BSJB` metadata version string)
/// from an untrusted PE32 or PE32+ byte slice.
pub fn parse_clr_header(bytes: &[u8]) -> Result<ClrHeader, DotNetError> {
    if bytes.len() < 0x40 || bytes[0] != b'M' || bytes[1] != b'Z' {
        return Err(DotNetError::NotPe);
    }
    let pe_off = u32_le(bytes, 0x3c).ok_or(DotNetError::Truncated)? as usize;
    if bytes.get(pe_off..pe_off.checked_add(4).ok_or(DotNetError::Truncated)?) != Some(b"PE\0\0") {
        return Err(DotNetError::NotPe);
    }

    let coff_off = pe_off + 4;
    let num_sections = u16_le(bytes, coff_off + 2).ok_or(DotNetError::Truncated)? as usize;
    let opt_size = u16_le(bytes, coff_off + 16).ok_or(DotNetError::Truncated)? as usize;
    let opt_off = coff_off + 20;
    if opt_off.checked_add(opt_size).ok_or(DotNetError::Truncated)? > bytes.len() {
        return Err(DotNetError::Truncated);
    }

    let magic = u16_le(bytes, opt_off).ok_or(DotNetError::Truncated)?;
    let (bitness, dd_off, num_rva_off) = match magic {
        0x010b => (PeBitness::Pe32, opt_off + 96, opt_off + 92),
        0x020b => (PeBitness::Pe32Plus, opt_off + 112, opt_off + 108),
        other => return Err(DotNetError::UnsupportedOptionalMagic(other)),
    };

    let num_rva = u32_le(bytes, num_rva_off).ok_or(DotNetError::Truncated)?;
    if num_rva <= 14 {
        return Err(DotNetError::NoClrHeader);
    }
    let clr_dd_off = dd_off + 14 * 8;
    if clr_dd_off + 8 > opt_off + opt_size {
        return Err(DotNetError::NoClrHeader);
    }
    let clr_rva = u32_le(bytes, clr_dd_off).ok_or(DotNetError::Truncated)?;
    let clr_size = u32_le(bytes, clr_dd_off + 4).ok_or(DotNetError::Truncated)?;
    if clr_rva == 0 || clr_size < 72 {
        return Err(DotNetError::NoClrHeader);
    }

    let sec_table_off = opt_off + opt_size;
    let mut sections = Vec::with_capacity(num_sections.min(96));
    for i in 0..num_sections.min(96) {
        let off = sec_table_off.checked_add(i * 40).ok_or(DotNetError::Truncated)?;
        if off + 40 > bytes.len() {
            return Err(DotNetError::Truncated);
        }
        sections.push(SecRange {
            vsize: u32_le(bytes, off + 8).ok_or(DotNetError::Truncated)?,
            rva: u32_le(bytes, off + 12).ok_or(DotNetError::Truncated)?,
            raw_size: u32_le(bytes, off + 16).ok_or(DotNetError::Truncated)?,
            raw_off: u32_le(bytes, off + 20).ok_or(DotNetError::Truncated)?,
        });
    }

    let clr_off = rva_to_file_off(&sections, clr_rva, 72).ok_or(DotNetError::BadClrHeader)?;
    let cb = u32_le(bytes, clr_off).ok_or(DotNetError::BadClrHeader)?;
    if cb < 72 {
        return Err(DotNetError::BadClrHeader);
    }
    let major_runtime_version = u16_le(bytes, clr_off + 4).ok_or(DotNetError::BadClrHeader)?;
    let minor_runtime_version = u16_le(bytes, clr_off + 6).ok_or(DotNetError::BadClrHeader)?;
    let metadata_rva = u32_le(bytes, clr_off + 8).ok_or(DotNetError::BadClrHeader)?;
    let metadata_size = u32_le(bytes, clr_off + 12).ok_or(DotNetError::BadClrHeader)?;
    let flags = u32_le(bytes, clr_off + 16).ok_or(DotNetError::BadClrHeader)?;
    let entry_point_token = u32_le(bytes, clr_off + 20).ok_or(DotNetError::BadClrHeader)?;
    let resources_rva = u32_le(bytes, clr_off + 24).ok_or(DotNetError::BadClrHeader)?;
    let resources_size = u32_le(bytes, clr_off + 28).ok_or(DotNetError::BadClrHeader)?;
    let strong_name_rva = u32_le(bytes, clr_off + 32).ok_or(DotNetError::BadClrHeader)?;
    let strong_name_size = u32_le(bytes, clr_off + 36).ok_or(DotNetError::BadClrHeader)?;

    let metadata_version = if metadata_rva != 0 && metadata_size >= 16 {
        let md_off = rva_to_file_off(&sections, metadata_rva, 16)
            .ok_or(DotNetError::BadMetadataRoot)?;
        let sig = u32_le(bytes, md_off).ok_or(DotNetError::BadMetadataRoot)?;
        if sig != 0x424A_5342 {
            // "BSJB" little-endian
            return Err(DotNetError::BadMetadataRoot);
        }
        let ver_len = u32_le(bytes, md_off + 12).ok_or(DotNetError::BadMetadataRoot)? as usize;
        if ver_len == 0 || ver_len > 256 {
            return Err(DotNetError::BadMetadataRoot);
        }
        let ver_slice = bytes
            .get(md_off + 16..md_off + 16 + ver_len)
            .ok_or(DotNetError::BadMetadataRoot)?;
        let nul_pos = ver_slice.iter().position(|&c| c == 0).unwrap_or(ver_slice.len());
        let ver_str = core::str::from_utf8(&ver_slice[..nul_pos])
            .map_err(|_| DotNetError::BadMetadataRoot)?;
        Some(String::from(ver_str))
    } else {
        None
    };

    Ok(ClrHeader {
        bitness,
        cb,
        major_runtime_version,
        minor_runtime_version,
        metadata_rva,
        metadata_size,
        flags,
        entry_point_token,
        resources_rva,
        resources_size,
        strong_name_rva,
        strong_name_size,
        metadata_version,
    })
}

/// Classify a Target Framework Moniker (TFM) such as `"net8.0"`, `"netcoreapp3.1"`,
/// `"net481"`, `"net48"`, `"net472"`, `"net40"`, `"net35"`, `"net20"`.
pub fn parse_tfm(tfm: &str) -> Option<TargetFramework> {
    let s = tfm.trim();
    if let Some(rest) = s.strip_prefix("netcoreapp") {
        let (maj, min) = parse_dot_pair(rest)?;
        return Some(TargetFramework {
            family: DotNetRuntimeFamily::CoreClr,
            major: maj,
            minor: min,
            patch: 0,
        });
    }
    if let Some(rest) = s.strip_prefix("net") {
        // Modern .NET 5.0+ uses a dot: "net6.0", "net8.0", "net9.0-windows"
        let base = rest.split('-').next().unwrap_or(rest);
        if base.contains('.') {
            let (maj, min) = parse_dot_pair(base)?;
            if maj >= 5 {
                return Some(TargetFramework {
                    family: DotNetRuntimeFamily::CoreClr,
                    major: maj,
                    minor: min,
                    patch: 0,
                });
            }
            return None;
        }
        // Legacy .NET Framework compact TFMs: "net20", "net35", "net40", "net45", "net472", "net48", "net481"
        let digits: Vec<u8> = base.bytes().collect();
        if digits.len() == 2 && digits.iter().all(|b| b.is_ascii_digit()) {
            let maj = (digits[0] - b'0') as u16;
            let min = (digits[1] - b'0') as u16;
            if (2..=4).contains(&maj) {
                return Some(TargetFramework {
                    family: DotNetRuntimeFamily::FrameworkLegacy,
                    major: maj,
                    minor: min,
                    patch: 0,
                });
            }
        } else if digits.len() == 3 && digits.iter().all(|b| b.is_ascii_digit()) {
            let maj = (digits[0] - b'0') as u16;
            let min = (digits[1] - b'0') as u16;
            let pat = (digits[2] - b'0') as u16;
            if maj == 4 {
                return Some(TargetFramework {
                    family: DotNetRuntimeFamily::FrameworkLegacy,
                    major: maj,
                    minor: min,
                    patch: pat,
                });
            }
        }
    }
    None
}

fn parse_dot_pair(s: &str) -> Option<(u16, u16)> {
    let mut it = s.split('.');
    let maj = it.next()?.parse::<u16>().ok()?;
    let min = it.next()?.parse::<u16>().ok()?;
    if it.next().is_some() {
        return None;
    }
    Some((maj, min))
}

/// Classify the runtime family of an assembly given its parsed CLR header,
/// whether a `*.runtimeconfig.json` sidecar is present, and whether it imports `mscoree.dll`.
pub fn classify_runtime_family(
    clr: Option<&ClrHeader>,
    has_runtimeconfig_json: bool,
    imports_mscoree: bool,
) -> DotNetRuntimeFamily {
    let Some(hdr) = clr else {
        return DotNetRuntimeFamily::NativeAot;
    };
    if has_runtimeconfig_json {
        return DotNetRuntimeFamily::CoreClr;
    }
    if imports_mscoree {
        return DotNetRuntimeFamily::FrameworkLegacy;
    }
    if let Some(ref ver) = hdr.metadata_version {
        if ver.starts_with("v2.") || ver.starts_with("v1.") {
            return DotNetRuntimeFamily::FrameworkLegacy;
        }
    }
    DotNetRuntimeFamily::Unknown
}

/// Honest CoreCLR PAL & Windows P/Invoke contract table for HKOS (no Wine).
pub const PAL_CONTRACTS: &[PalContractEntry] = &[
    PalContractEntry {
        area: "virtual_memory_jit",
        pal_symbol: "VirtualAlloc / VirtualProtect",
        win32_equiv: "kernel32!VirtualAlloc",
        state: PalSupportState::Partial,
        blocker: "W^X JIT page flip + reserved-vs-committed 64-bit address space required for RyuJIT/GC",
    },
    PalContractEntry {
        area: "threading_sync",
        pal_symbol: "CreateThread / WaitForMultipleObjects",
        win32_equiv: "kernel32!CreateThread",
        state: PalSupportState::Partial,
        blocker: "Full futex/condvar + thread suspension for stop-the-world GC not yet implemented",
    },
    PalContractEntry {
        area: "dynamic_loading",
        pal_symbol: "LoadLibraryExW / GetProcAddress",
        win32_equiv: "kernel32!LoadLibraryExW",
        state: PalSupportState::Partial,
        blocker: "Runtime DLL/SO dlopen + P/Invoke marshalling for native CoreCLR/ICU/OpenSSL",
    },
    PalContractEntry {
        area: "signals_seh",
        pal_symbol: "SEH / Hardware Null-Ref & Stack-Overflow",
        win32_equiv: "ntdll!RtlAddVectoredExceptionHandler",
        state: PalSupportState::Blocked,
        blocker: "Structured Exception Handling (SEH) & alternate signal stack for managed null-ref traps",
    },
    PalContractEntry {
        area: "legacy_com_registry",
        pal_symbol: "CoInitializeEx / RegOpenKeyExW",
        win32_equiv: "ole32!CoInitializeEx / advapi32!RegOpenKeyExW",
        state: PalSupportState::Blocked,
        blocker: "WIN-06 Registry/COM + proprietary .NET Framework 2.0-4.8.1 runtime not redistributable",
    },
];

/// Look up a PAL contract entry by area name.
pub fn pal_contract(area: &str) -> Option<&'static PalContractEntry> {
    PAL_CONTRACTS.iter().find(|e| e.area == area)
}

// ---------------------------------------------------------------------------
// ST-NET-01: CoreCLR PAL Virtual Memory & Strict W^X JIT Page Transitions
// ---------------------------------------------------------------------------

/// Standard 4 KiB page size used by the CoreCLR PAL virtual memory manager.
pub const PAL_PAGE_SIZE: u64 = 4096;

/// Raw protection bitflags for `PalPageProt::from_bits` / `PalVmManager::protect_bits`.
pub const PAL_PROT_READ: u32 = 0x1;
pub const PAL_PROT_WRITE: u32 = 0x2;
pub const PAL_PROT_EXEC: u32 = 0x4;

/// Strict W^X page protection modes (simultaneous Write + Execute is unrepresentable).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PalPageProt {
    NoAccess,
    ReadOnly,
    Rw,
    Rx,
}

impl PalPageProt {
    /// Convert raw protection bitflags into a strict W^X `PalPageProt`.
    /// Rejects simultaneous `PAL_PROT_WRITE | PAL_PROT_EXEC` with `PalVmError::WxViolation`.
    pub fn from_bits(bits: u32) -> Result<Self, PalVmError> {
        let allowed = PAL_PROT_READ | PAL_PROT_WRITE | PAL_PROT_EXEC;
        if (bits & !allowed) != 0 {
            return Err(PalVmError::WxViolation);
        }
        let has_w = (bits & PAL_PROT_WRITE) != 0;
        let has_x = (bits & PAL_PROT_EXEC) != 0;
        if has_w && has_x {
            return Err(PalVmError::WxViolation);
        }
        let has_r = (bits & PAL_PROT_READ) != 0;
        match (has_r, has_w, has_x) {
            (false, false, false) => Ok(Self::NoAccess),
            (true, false, false) => Ok(Self::ReadOnly),
            (_, true, false) => Ok(Self::Rw),
            (_, false, true) => Ok(Self::Rx),
            (_, true, true) => Err(PalVmError::WxViolation),
        }
    }

    pub fn to_bits(self) -> u32 {
        match self {
            Self::NoAccess => 0,
            Self::ReadOnly => PAL_PROT_READ,
            Self::Rw => PAL_PROT_READ | PAL_PROT_WRITE,
            Self::Rx => PAL_PROT_READ | PAL_PROT_EXEC,
        }
    }
}

/// Lifecycle state of a PAL virtual memory region.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PalVmState {
    Reserved,
    Committed,
}

/// Errors returned by `PalVmManager`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PalVmError {
    Unaligned,
    ZeroLength,
    Overflow,
    OutOfBounds,
    Overlap,
    NotFound,
    NotCommitted,
    WxViolation,
    CapacityExceeded,
}

/// Tracked virtual memory reservation/commitment for CoreCLR PAL & RyuJIT.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PalVmRegion {
    pub base: u64,
    pub len: u64,
    pub committed_len: u64,
    pub state: PalVmState,
    pub prot: PalPageProt,
    pub wx_transitions: u64,
}

impl PalVmRegion {
    pub fn end(&self) -> Option<u64> {
        self.base.checked_add(self.len)
    }
}

/// Clean-room CoreCLR PAL virtual memory manager enforcing page alignment,
/// non-overlapping reservations, commit/decommit bounds, and strict W^X transitions.
#[derive(Debug, Clone)]
pub struct PalVmManager {
    min_addr: u64,
    max_addr: u64,
    max_regions: usize,
    regions: Vec<PalVmRegion>,
}

impl PalVmManager {
    pub fn new(min_addr: u64, max_addr: u64, max_regions: usize) -> Self {
        Self {
            min_addr,
            max_addr,
            max_regions,
            regions: Vec::new(),
        }
    }

    fn validate_range(&self, base: u64, len: u64) -> Result<u64, PalVmError> {
        if len == 0 {
            return Err(PalVmError::ZeroLength);
        }
        if (base % PAL_PAGE_SIZE) != 0 || (len % PAL_PAGE_SIZE) != 0 {
            return Err(PalVmError::Unaligned);
        }
        let end = base.checked_add(len).ok_or(PalVmError::Overflow)?;
        if base < self.min_addr || end > self.max_addr {
            return Err(PalVmError::OutOfBounds);
        }
        Ok(end)
    }

    /// Reserve a page-aligned virtual address range without committing backing pages.
    pub fn reserve(&mut self, base: u64, len: u64) -> Result<&PalVmRegion, PalVmError> {
        let end = self.validate_range(base, len)?;
        if self.regions.len() >= self.max_regions {
            return Err(PalVmError::CapacityExceeded);
        }
        for r in &self.regions {
            let r_end = r.end().ok_or(PalVmError::Overflow)?;
            if base < r_end && end > r.base {
                return Err(PalVmError::Overlap);
            }
        }
        self.regions.push(PalVmRegion {
            base,
            len,
            committed_len: 0,
            state: PalVmState::Reserved,
            prot: PalPageProt::NoAccess,
            wx_transitions: 0,
        });
        Ok(self.regions.last().expect("just pushed"))
    }

    /// Commit `[base, base + len)` within an existing reservation with strict W^X protection.
    pub fn commit(
        &mut self,
        base: u64,
        len: u64,
        prot: PalPageProt,
    ) -> Result<&PalVmRegion, PalVmError> {
        let end = self.validate_range(base, len)?;
        let idx = self
            .regions
            .iter()
            .position(|r| r.base == base)
            .ok_or(PalVmError::NotFound)?;
        let r_end = self.regions[idx].end().ok_or(PalVmError::Overflow)?;
        if end > r_end {
            return Err(PalVmError::OutOfBounds);
        }
        let reg = &mut self.regions[idx];
        reg.committed_len = len;
        reg.state = PalVmState::Committed;
        reg.prot = prot;
        Ok(&self.regions[idx])
    }

    /// Commit using raw protection bitflags, rejecting simultaneous `W+X`.
    pub fn commit_bits(
        &mut self,
        base: u64,
        len: u64,
        prot_bits: u32,
    ) -> Result<&PalVmRegion, PalVmError> {
        let prot = PalPageProt::from_bits(prot_bits)?;
        self.commit(base, len, prot)
    }

    /// Transition page protection on a committed region (e.g. RyuJIT `Rw` <-> `Rx` flip).
    pub fn protect(
        &mut self,
        base: u64,
        len: u64,
        new_prot: PalPageProt,
    ) -> Result<&PalVmRegion, PalVmError> {
        let end = self.validate_range(base, len)?;
        let idx = self
            .regions
            .iter()
            .position(|r| r.base == base)
            .ok_or(PalVmError::NotFound)?;
        let reg = &mut self.regions[idx];
        if reg.state != PalVmState::Committed || reg.committed_len == 0 {
            return Err(PalVmError::NotCommitted);
        }
        let committed_end = reg
            .base
            .checked_add(reg.committed_len)
            .ok_or(PalVmError::Overflow)?;
        if end > committed_end {
            return Err(PalVmError::OutOfBounds);
        }
        if (reg.prot == PalPageProt::Rw && new_prot == PalPageProt::Rx)
            || (reg.prot == PalPageProt::Rx && new_prot == PalPageProt::Rw)
        {
            reg.wx_transitions = reg.wx_transitions.saturating_add(1);
        }
        reg.prot = new_prot;
        Ok(&self.regions[idx])
    }

    /// Transition page protection using raw bitflags, rejecting simultaneous `W+X`.
    pub fn protect_bits(
        &mut self,
        base: u64,
        len: u64,
        prot_bits: u32,
    ) -> Result<&PalVmRegion, PalVmError> {
        let prot = PalPageProt::from_bits(prot_bits)?;
        self.protect(base, len, prot)
    }

    /// Decommit backing pages while retaining the virtual address reservation.
    pub fn decommit(&mut self, base: u64, len: u64) -> Result<&PalVmRegion, PalVmError> {
        let end = self.validate_range(base, len)?;
        let idx = self
            .regions
            .iter()
            .position(|r| r.base == base)
            .ok_or(PalVmError::NotFound)?;
        let reg = &mut self.regions[idx];
        if reg.state != PalVmState::Committed {
            return Err(PalVmError::NotCommitted);
        }
        let committed_end = reg
            .base
            .checked_add(reg.committed_len)
            .ok_or(PalVmError::Overflow)?;
        if end > committed_end {
            return Err(PalVmError::OutOfBounds);
        }
        reg.committed_len = reg.committed_len.saturating_sub(len);
        if reg.committed_len == 0 {
            reg.state = PalVmState::Reserved;
            reg.prot = PalPageProt::NoAccess;
        }
        Ok(&self.regions[idx])
    }

    /// Release an entire virtual memory reservation by its base address.
    pub fn release(&mut self, base: u64) -> Result<PalVmRegion, PalVmError> {
        let idx = self
            .regions
            .iter()
            .position(|r| r.base == base)
            .ok_or(PalVmError::NotFound)?;
        Ok(self.regions.remove(idx))
    }

    pub fn region(&self, base: u64) -> Option<&PalVmRegion> {
        self.regions.iter().find(|r| r.base == base)
    }

    pub fn total_reserved(&self) -> u64 {
        self.regions
            .iter()
            .fold(0u64, |acc, r| acc.saturating_add(r.len))
    }

    pub fn total_committed(&self) -> u64 {
        self.regions
            .iter()
            .fold(0u64, |acc, r| acc.saturating_add(r.committed_len))
    }
}

// ---------------------------------------------------------------------------
// ST-NET-02: RyuJIT / GC Cooperative Safepoint Bridge
// ---------------------------------------------------------------------------

/// Execution mode of a managed thread with respect to GC safepoints.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GcThreadState {
    /// Executing managed IL/JIT code; must poll safepoints cooperatively.
    CooperativeRunning,
    /// Executing native P/Invoke or runtime code; safe for GC without parking.
    PreemptiveNative,
    /// Parked at a cooperative GC safepoint awaiting `resume_all`.
    SuspendedAtSafepoint,
}

/// Coordinator phase for stop-the-world (STW) GC suspension.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GcPhase {
    Idle,
    Suspending,
    Suspended,
}

/// Errors returned by `GcSafepointCoordinator`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GcError {
    DuplicateThread,
    UnknownThread,
    GcAlreadyActive,
    NoActiveGc,
    NotAllSuspended,
    CapacityExceeded,
    SafepointTimeout,
}

/// Per-thread state tracked by `GcSafepointCoordinator`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ManagedThread {
    pub tid: u64,
    pub state: GcThreadState,
    pub safepoint_polls: u64,
}

/// Accounting counters for completed, aborted, and timed-out GC safepoint cycles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GcSafepointStats {
    pub completed_gcs: u64,
    pub aborted_gcs: u64,
    pub timeout_events: u64,
}

/// Cooperative GC safepoint coordinator with deadlock-safe timeout/abort accounting.
#[derive(Debug, Clone)]
pub struct GcSafepointCoordinator {
    max_threads: usize,
    timeout_ticks: u64,
    phase: GcPhase,
    gc_start_tick: u64,
    threads: Vec<ManagedThread>,
    stats: GcSafepointStats,
}

impl GcSafepointCoordinator {
    pub fn new(max_threads: usize, timeout_ticks: u64) -> Self {
        Self {
            max_threads,
            timeout_ticks,
            phase: GcPhase::Idle,
            gc_start_tick: 0,
            threads: Vec::new(),
            stats: GcSafepointStats::default(),
        }
    }

    pub fn phase(&self) -> GcPhase {
        self.phase
    }

    pub fn stats(&self) -> GcSafepointStats {
        self.stats
    }

    pub fn thread(&self, tid: u64) -> Option<&ManagedThread> {
        self.threads.iter().find(|t| t.tid == tid)
    }

    pub fn register_thread(&mut self, tid: u64) -> Result<(), GcError> {
        if self.threads.iter().any(|t| t.tid == tid) {
            return Err(GcError::DuplicateThread);
        }
        if self.threads.len() >= self.max_threads {
            return Err(GcError::CapacityExceeded);
        }
        let initial_state = if self.phase == GcPhase::Idle {
            GcThreadState::CooperativeRunning
        } else {
            GcThreadState::SuspendedAtSafepoint
        };
        self.threads.push(ManagedThread {
            tid,
            state: initial_state,
            safepoint_polls: 0,
        });
        Ok(())
    }

    pub fn unregister_thread(&mut self, tid: u64) -> Result<(), GcError> {
        let idx = self
            .threads
            .iter()
            .position(|t| t.tid == tid)
            .ok_or(GcError::UnknownThread)?;
        self.threads.remove(idx);
        self.refresh_suspended_phase();
        Ok(())
    }

    /// Transition a managed thread into preemptive (native/P/Invoke) mode.
    pub fn enter_preemptive(&mut self, tid: u64) -> Result<(), GcError> {
        let t = self
            .threads
            .iter_mut()
            .find(|t| t.tid == tid)
            .ok_or(GcError::UnknownThread)?;
        t.state = GcThreadState::PreemptiveNative;
        self.refresh_suspended_phase();
        Ok(())
    }

    /// Return a thread from preemptive native mode to managed execution.
    /// If a GC is currently active, the thread parks immediately at a safepoint.
    pub fn leave_preemptive(&mut self, tid: u64) -> Result<(), GcError> {
        let active = self.phase != GcPhase::Idle;
        let t = self
            .threads
            .iter_mut()
            .find(|t| t.tid == tid)
            .ok_or(GcError::UnknownThread)?;
        t.state = if active {
            GcThreadState::SuspendedAtSafepoint
        } else {
            GcThreadState::CooperativeRunning
        };
        Ok(())
    }

    /// Initiate a cooperative stop-the-world GC safepoint request at `now_tick`.
    pub fn request_gc(&mut self, now_tick: u64) -> Result<GcPhase, GcError> {
        if self.phase != GcPhase::Idle {
            return Err(GcError::GcAlreadyActive);
        }
        self.gc_start_tick = now_tick;
        self.phase = GcPhase::Suspending;
        self.refresh_suspended_phase();
        Ok(self.phase)
    }

    /// Cooperative safepoint poll called from RyuJIT-emitted managed code.
    /// Returns `Ok(true)` if the thread parked at a safepoint, `Ok(false)` if no GC is active.
    pub fn poll_safepoint(&mut self, tid: u64) -> Result<bool, GcError> {
        let active = self.phase != GcPhase::Idle;
        let t = self
            .threads
            .iter_mut()
            .find(|t| t.tid == tid)
            .ok_or(GcError::UnknownThread)?;
        t.safepoint_polls = t.safepoint_polls.saturating_add(1);
        if active && t.state == GcThreadState::CooperativeRunning {
            t.state = GcThreadState::SuspendedAtSafepoint;
            self.refresh_suspended_phase();
            return Ok(true);
        }
        Ok(t.state == GcThreadState::SuspendedAtSafepoint)
    }

    /// Check whether an in-progress GC suspension has exceeded `timeout_ticks`.
    /// On timeout, safely aborts the GC and resumes parked threads to prevent deadlock.
    pub fn check_timeout(&mut self, now_tick: u64) -> Result<GcPhase, GcError> {
        if self.phase != GcPhase::Suspending {
            return Ok(self.phase);
        }
        let elapsed = now_tick.saturating_sub(self.gc_start_tick);
        if elapsed >= self.timeout_ticks {
            self.release_parked_threads();
            self.phase = GcPhase::Idle;
            self.stats.timeout_events = self.stats.timeout_events.saturating_add(1);
            self.stats.aborted_gcs = self.stats.aborted_gcs.saturating_add(1);
            return Err(GcError::SafepointTimeout);
        }
        Ok(self.phase)
    }

    /// Explicitly abort an active GC request and resume any parked threads.
    pub fn abort_gc(&mut self) -> Result<(), GcError> {
        if self.phase == GcPhase::Idle {
            return Err(GcError::NoActiveGc);
        }
        self.release_parked_threads();
        self.phase = GcPhase::Idle;
        self.stats.aborted_gcs = self.stats.aborted_gcs.saturating_add(1);
        Ok(())
    }

    /// Resume all parked managed threads after a completed stop-the-world GC cycle.
    pub fn resume_all(&mut self) -> Result<(), GcError> {
        match self.phase {
            GcPhase::Idle => return Err(GcError::NoActiveGc),
            GcPhase::Suspending => return Err(GcError::NotAllSuspended),
            GcPhase::Suspended => {}
        }
        self.release_parked_threads();
        self.phase = GcPhase::Idle;
        self.stats.completed_gcs = self.stats.completed_gcs.saturating_add(1);
        Ok(())
    }

    fn all_threads_safe(&self) -> bool {
        self.threads
            .iter()
            .all(|t| t.state != GcThreadState::CooperativeRunning)
    }

    fn refresh_suspended_phase(&mut self) {
        if self.phase == GcPhase::Suspending && self.all_threads_safe() {
            self.phase = GcPhase::Suspended;
        }
    }

    fn release_parked_threads(&mut self) {
        for t in &mut self.threads {
            if t.state == GcThreadState::SuspendedAtSafepoint {
                t.state = GcThreadState::CooperativeRunning;
            }
        }
    }
}

// ---------------------------------------------------------------------------
// ST-NET-01 / ST-NET-02: Sandboxed AssemblyLoadContext P/Invoke Resolver
// ---------------------------------------------------------------------------

/// Errors returned by `PInvokeResolver`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PInvokeError {
    InvalidName,
    PathTraversal,
    OutsideSandbox,
    LibraryNotFound,
    SymbolNotFound,
    ContextNotFound,
    DuplicateContext,
}

/// Exported native symbol entry inside a registered shared library.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeSymbol {
    pub name: String,
    pub addr: u64,
}

/// Registered native library visible to `PInvokeResolver`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeLibraryEntry {
    pub path: String,
    pub symbols: Vec<NativeSymbol>,
}

/// Sandboxed `AssemblyLoadContext` with ordered native library search paths.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssemblyLoadContext {
    pub name: String,
    pub search_paths: Vec<String>,
}

/// Sandboxed native library & symbol resolver for CoreCLR P/Invoke (`DllImport`).
#[derive(Debug, Clone)]
pub struct PInvokeResolver {
    sandbox_roots: Vec<String>,
    contexts: Vec<AssemblyLoadContext>,
    libraries: Vec<NativeLibraryEntry>,
}

fn trim_trailing_slashes(path: &str) -> &str {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() && path.starts_with('/') {
        "/"
    } else {
        trimmed
    }
}

fn validate_sandbox_path(path: &str, roots: &[String]) -> Result<String, PInvokeError> {
    if path.is_empty() || path.contains('\0') || path.contains('\\') || !path.starts_with('/') {
        return Err(PInvokeError::InvalidName);
    }
    for seg in path.split('/') {
        if seg == ".." || seg == "." {
            return Err(PInvokeError::PathTraversal);
        }
    }
    let norm = trim_trailing_slashes(path);
    let inside = roots.iter().any(|root| {
        let r = trim_trailing_slashes(root);
        norm == r || (norm.starts_with(r) && norm.as_bytes().get(r.len()) == Some(&b'/'))
    });
    if !inside {
        return Err(PInvokeError::OutsideSandbox);
    }
    Ok(String::from(norm))
}

fn validate_simple_name(name: &str) -> Result<(), PInvokeError> {
    if name.is_empty() || name.contains('\0') || name.contains('\\') {
        return Err(PInvokeError::InvalidName);
    }
    if name.contains("..") || name.contains('/') {
        return Err(PInvokeError::PathTraversal);
    }
    Ok(())
}

impl PInvokeResolver {
    pub fn new(sandbox_roots: Vec<String>) -> Self {
        let cleaned = sandbox_roots
            .into_iter()
            .filter(|r| !r.is_empty() && r.starts_with('/') && !r.contains("..") && !r.contains('\0'))
            .map(|r| String::from(trim_trailing_slashes(&r)))
            .collect();
        Self {
            sandbox_roots: cleaned,
            contexts: Vec::new(),
            libraries: Vec::new(),
        }
    }

    /// Create a named `AssemblyLoadContext` with sandboxed search directories.
    pub fn create_context(
        &mut self,
        name: &str,
        search_paths: &[&str],
    ) -> Result<(), PInvokeError> {
        validate_simple_name(name)?;
        if self.contexts.iter().any(|c| c.name == name) {
            return Err(PInvokeError::DuplicateContext);
        }
        let mut validated = Vec::with_capacity(search_paths.len());
        for &p in search_paths {
            validated.push(validate_sandbox_path(p, &self.sandbox_roots)?);
        }
        self.contexts.push(AssemblyLoadContext {
            name: String::from(name),
            search_paths: validated,
        });
        Ok(())
    }

    /// Register a native library and its exported symbols inside the sandbox.
    pub fn register_library(
        &mut self,
        full_path: &str,
        symbols: &[(&str, u64)],
    ) -> Result<(), PInvokeError> {
        let norm = validate_sandbox_path(full_path, &self.sandbox_roots)?;
        let mut syms = Vec::with_capacity(symbols.len());
        for &(sym_name, addr) in symbols {
            validate_simple_name(sym_name)?;
            syms.push(NativeSymbol {
                name: String::from(sym_name),
                addr,
            });
        }
        if let Some(existing) = self.libraries.iter_mut().find(|l| l.path == norm) {
            existing.symbols = syms;
        } else {
            self.libraries.push(NativeLibraryEntry {
                path: norm,
                symbols: syms,
            });
        }
        Ok(())
    }

    /// Resolve a native library name within an `AssemblyLoadContext`'s sandboxed search paths.
    pub fn resolve_library(
        &self,
        context_name: &str,
        lib_name: &str,
    ) -> Result<&NativeLibraryEntry, PInvokeError> {
        validate_simple_name(lib_name)?;
        let ctx = self
            .contexts
            .iter()
            .find(|c| c.name == context_name)
            .ok_or(PInvokeError::ContextNotFound)?;

        let mut candidates = Vec::with_capacity(3);
        candidates.push(String::from(lib_name));
        if !lib_name.ends_with(".so") && !lib_name.ends_with(".dll") {
            let mut so = String::from("lib");
            so.push_str(lib_name);
            so.push_str(".so");
            candidates.push(so);

            let mut dll = String::from(lib_name);
            dll.push_str(".dll");
            candidates.push(dll);
        }

        for dir in &ctx.search_paths {
            for cand in &candidates {
                let mut full = String::with_capacity(dir.len() + 1 + cand.len());
                full.push_str(dir);
                full.push('/');
                full.push_str(cand);
                if let Some(lib) = self.libraries.iter().find(|l| l.path == full) {
                    return Ok(lib);
                }
            }
        }
        Err(PInvokeError::LibraryNotFound)
    }

    /// Resolve a P/Invoke native symbol address within the given `AssemblyLoadContext`.
    pub fn resolve_symbol(
        &self,
        context_name: &str,
        lib_name: &str,
        symbol: &str,
    ) -> Result<u64, PInvokeError> {
        validate_simple_name(symbol)?;
        let lib = self.resolve_library(context_name, lib_name)?;
        lib.symbols
            .iter()
            .find(|s| s.name == symbol)
            .map(|s| s.addr)
            .ok_or(PInvokeError::SymbolNotFound)
    }
}

// ---------------------------------------------------------------------------
// ST-NET-03: .NET BCL Capability Probe & CLI Command Plan Validation
// ---------------------------------------------------------------------------

/// Core .NET Base Class Library (BCL) subsystem categories.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BclSubsystem {
    FileIo,
    Networking,
    Cryptography,
    ProcessManagement,
}

/// Readiness status for a BCL subsystem on HKOS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BclCapabilityStatus {
    Ready,
    Degraded,
    Unavailable,
}

/// Probes and reports HKOS readiness across .NET BCL subsystems
/// (file I/O, networking, cryptography, process management).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BclCapabilityProbe {
    pub file_io: BclCapabilityStatus,
    pub networking: BclCapabilityStatus,
    pub cryptography: BclCapabilityStatus,
    pub process_management: BclCapabilityStatus,
}

impl BclCapabilityProbe {
    pub const fn new(
        file_io: BclCapabilityStatus,
        networking: BclCapabilityStatus,
        cryptography: BclCapabilityStatus,
        process_management: BclCapabilityStatus,
    ) -> Self {
        Self {
            file_io,
            networking,
            cryptography,
            process_management,
        }
    }

    /// Honest HKOS baseline readiness for BCL subsystems.
    pub const fn hkos_baseline() -> Self {
        Self {
            file_io: BclCapabilityStatus::Ready,
            networking: BclCapabilityStatus::Degraded,
            cryptography: BclCapabilityStatus::Ready,
            process_management: BclCapabilityStatus::Degraded,
        }
    }

    pub const fn status_of(&self, sub: BclSubsystem) -> BclCapabilityStatus {
        match sub {
            BclSubsystem::FileIo => self.file_io,
            BclSubsystem::Networking => self.networking,
            BclSubsystem::Cryptography => self.cryptography,
            BclSubsystem::ProcessManagement => self.process_management,
        }
    }

    pub const fn all_ready(&self) -> bool {
        matches!(self.file_io, BclCapabilityStatus::Ready)
            && matches!(self.networking, BclCapabilityStatus::Ready)
            && matches!(self.cryptography, BclCapabilityStatus::Ready)
            && matches!(self.process_management, BclCapabilityStatus::Ready)
    }

    pub const fn ready_count(&self) -> usize {
        let mut count = 0usize;
        if matches!(self.file_io, BclCapabilityStatus::Ready) {
            count += 1;
        }
        if matches!(self.networking, BclCapabilityStatus::Ready) {
            count += 1;
        }
        if matches!(self.cryptography, BclCapabilityStatus::Ready) {
            count += 1;
        }
        if matches!(self.process_management, BclCapabilityStatus::Ready) {
            count += 1;
        }
        count
    }

    /// Return any BCL subsystems that are not `Ready` for a given `dotnet` CLI command.
    pub fn missing_for_cli(&self, cmd: DotnetCliCommand) -> Vec<BclSubsystem> {
        let mut missing = Vec::new();
        if self.file_io != BclCapabilityStatus::Ready {
            missing.push(BclSubsystem::FileIo);
        }
        if self.process_management != BclCapabilityStatus::Ready {
            missing.push(BclSubsystem::ProcessManagement);
        }
        if matches!(cmd, DotnetCliCommand::Publish) && self.cryptography != BclCapabilityStatus::Ready
        {
            missing.push(BclSubsystem::Cryptography);
        }
        missing
    }
}

/// Supported `dotnet` CLI subcommands for ST-NET-03.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DotnetCliCommand {
    Build,
    Test,
    Run,
    Publish,
}

impl DotnetCliCommand {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Build => "build",
            Self::Test => "test",
            Self::Run => "run",
            Self::Publish => "publish",
        }
    }
}

/// Validation errors for `DotnetCliPlan`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DotnetCliError {
    EmptyProjectPath,
    InvalidPath,
    UnsupportedTfm,
    InvalidConfiguration,
    InvalidArgument,
    TooManyArguments,
    IncompatibleOption,
}

/// Maximum number of extra CLI arguments accepted by `DotnetCliPlan`.
pub const DOTNET_CLI_MAX_EXTRA_ARGS: usize = 32;

fn validate_cli_project_path(path: &str) -> Result<String, DotnetCliError> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Err(DotnetCliError::EmptyProjectPath);
    }
    if trimmed.contains('\0') || trimmed.contains('\\') || trimmed.contains('\n') || trimmed.contains('\r')
    {
        return Err(DotnetCliError::InvalidPath);
    }
    for seg in trimmed.split('/') {
        if seg == ".." {
            return Err(DotnetCliError::InvalidPath);
        }
    }
    Ok(String::from(trimmed))
}

fn validate_cli_arg(arg: &str) -> Result<String, DotnetCliError> {
    if arg.is_empty() || arg.len() > 256 {
        return Err(DotnetCliError::InvalidArgument);
    }
    for b in arg.bytes() {
        if b == 0 || b == b'\n' || b == b'\r' || b == b';' || b == b'|' || b == b'&' || b == b'`' || b == b'$' {
            return Err(DotnetCliError::InvalidArgument);
        }
    }
    Ok(String::from(arg))
}

/// Validated `dotnet` CLI execution plan (`build`, `test`, `run`, `publish`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DotnetCliPlan {
    pub command: DotnetCliCommand,
    pub project_path: String,
    pub tfm: TargetFramework,
    pub tfm_kind: TargetFrameworkKind,
    pub configuration: String,
    pub extra_args: Vec<String>,
    pub self_contained: bool,
}

impl DotnetCliPlan {
    pub fn new(
        command: DotnetCliCommand,
        project_path: &str,
        tfm_str: &str,
        configuration: &str,
        extra_args: &[&str],
        self_contained: bool,
    ) -> Result<Self, DotnetCliError> {
        let project = validate_cli_project_path(project_path)?;
        let tfm = parse_tfm(tfm_str).ok_or(DotnetCliError::UnsupportedTfm)?;
        let tfm_kind = tfm.kind().ok_or(DotnetCliError::UnsupportedTfm)?;

        if configuration != "Debug" && configuration != "Release" {
            return Err(DotnetCliError::InvalidConfiguration);
        }

        if self_contained
            && (command != DotnetCliCommand::Publish || tfm.family != DotNetRuntimeFamily::CoreClr)
        {
            return Err(DotnetCliError::IncompatibleOption);
        }

        if extra_args.len() > DOTNET_CLI_MAX_EXTRA_ARGS {
            return Err(DotnetCliError::TooManyArguments);
        }
        let mut validated_args = Vec::with_capacity(extra_args.len());
        for &arg in extra_args {
            validated_args.push(validate_cli_arg(arg)?);
        }

        Ok(Self {
            command,
            project_path: project,
            tfm,
            tfm_kind,
            configuration: String::from(configuration),
            extra_args: validated_args,
            self_contained,
        })
    }

    /// Materialize the validated plan into a deterministic `argv` vector.
    pub fn to_argv(&self) -> Vec<String> {
        let mut argv = Vec::with_capacity(7usize.saturating_add(self.extra_args.len()));
        argv.push(String::from("dotnet"));
        argv.push(String::from(self.command.as_str()));
        argv.push(self.project_path.clone());
        argv.push(String::from("-f"));
        argv.push(String::from(self.tfm_kind.as_str()));
        argv.push(String::from("-c"));
        argv.push(self.configuration.clone());
        if self.self_contained {
            argv.push(String::from("--self-contained"));
            argv.push(String::from("true"));
        }
        for arg in &self.extra_args {
            argv.push(arg.clone());
        }
        argv
    }
}

// ---------------------------------------------------------------------------
// ST-NET-04: .NET Desktop / Windows Compat Bridge (WinForms / WPF & TFM Routing)
// ---------------------------------------------------------------------------

/// Managed Windows desktop UI framework bridged to Win32 HWNDs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DesktopUiFramework {
    WinForms,
    Wpf,
}

/// Runtime routing decision for a given `TargetFramework`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuntimeRoute {
    pub family: DotNetRuntimeFamily,
    pub runtime_host: &'static str,
    pub requires_win32_compat: bool,
    pub supports_desktop_ui: bool,
}

/// Route a `TargetFramework` to either the legacy .NET Framework compatibility
/// host (`net48`) or modern CoreCLR (`net8.0` / `net9.0`).
pub fn select_runtime_for_tfm(tfm: TargetFramework) -> RuntimeRoute {
    match tfm.family {
        DotNetRuntimeFamily::FrameworkLegacy => RuntimeRoute {
            family: DotNetRuntimeFamily::FrameworkLegacy,
            runtime_host: "framework_legacy_compat",
            requires_win32_compat: true,
            supports_desktop_ui: true,
        },
        DotNetRuntimeFamily::CoreClr => RuntimeRoute {
            family: DotNetRuntimeFamily::CoreClr,
            runtime_host: "coreclr",
            requires_win32_compat: false,
            supports_desktop_ui: true,
        },
        DotNetRuntimeFamily::NativeAot => RuntimeRoute {
            family: DotNetRuntimeFamily::NativeAot,
            runtime_host: "native_aot",
            requires_win32_compat: false,
            supports_desktop_ui: false,
        },
        DotNetRuntimeFamily::Unknown => RuntimeRoute {
            family: DotNetRuntimeFamily::Unknown,
            runtime_host: "unsupported",
            requires_win32_compat: false,
            supports_desktop_ui: false,
        },
    }
}

/// Minimum and maximum supported integer DPI values (96 = 100%, 480 = 500%).
pub const MIN_WINDOW_DPI: u32 = 96;
pub const MAX_WINDOW_DPI: u32 = 480;

/// Errors returned by `ManagedWindowMap`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ManagedWindowError {
    DuplicateManagedId,
    DuplicateHwnd,
    UnknownManagedId,
    UnknownHwnd,
    InvalidHwnd,
    InvalidDpi,
    CapacityExceeded,
}

/// Win32 message-pump payload dispatched to a bound managed window/control.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowMessage {
    pub msg_id: u32,
    pub wparam: u64,
    pub lparam: u64,
}

/// Binding between a managed WinForms/WPF control or window ID and a Win32 HWND.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ManagedWindowBinding {
    pub managed_id: u64,
    pub hwnd: u64,
    pub framework: DesktopUiFramework,
    pub dpi: u32,
    pub scale_percent: u32,
    pub dispatched_messages: u64,
    pub last_msg_id: Option<u32>,
    pub closed: bool,
}

fn compute_scale_percent(dpi: u32) -> Result<u32, ManagedWindowError> {
    if !(MIN_WINDOW_DPI..=MAX_WINDOW_DPI).contains(&dpi) {
        return Err(ManagedWindowError::InvalidDpi);
    }
    let scaled = dpi.checked_mul(100).ok_or(ManagedWindowError::InvalidDpi)?;
    Ok(scaled / 96)
}

/// Tracks managed WinForms/WPF window/control IDs bound to Win32 HWNDs with
/// integer DPI scaling, message-pump dispatch, and deterministic close cleanup.
#[derive(Debug, Clone)]
pub struct ManagedWindowMap {
    max_windows: usize,
    bindings: Vec<ManagedWindowBinding>,
    total_closed: u64,
}

impl ManagedWindowMap {
    pub fn new(max_windows: usize) -> Self {
        Self {
            max_windows,
            bindings: Vec::new(),
            total_closed: 0,
        }
    }

    pub fn bind(
        &mut self,
        managed_id: u64,
        hwnd: u64,
        framework: DesktopUiFramework,
        dpi: u32,
    ) -> Result<&ManagedWindowBinding, ManagedWindowError> {
        if hwnd == 0 {
            return Err(ManagedWindowError::InvalidHwnd);
        }
        let scale_percent = compute_scale_percent(dpi)?;
        if self.bindings.iter().any(|b| b.managed_id == managed_id) {
            return Err(ManagedWindowError::DuplicateManagedId);
        }
        if self.bindings.iter().any(|b| b.hwnd == hwnd) {
            return Err(ManagedWindowError::DuplicateHwnd);
        }
        if self.bindings.len() >= self.max_windows {
            return Err(ManagedWindowError::CapacityExceeded);
        }
        self.bindings.push(ManagedWindowBinding {
            managed_id,
            hwnd,
            framework,
            dpi,
            scale_percent,
            dispatched_messages: 0,
            last_msg_id: None,
            closed: false,
        });
        Ok(self.bindings.last().expect("just pushed"))
    }

    pub fn update_dpi(&mut self, hwnd: u64, new_dpi: u32) -> Result<u32, ManagedWindowError> {
        let scale_percent = compute_scale_percent(new_dpi)?;
        let binding = self
            .bindings
            .iter_mut()
            .find(|b| b.hwnd == hwnd)
            .ok_or(ManagedWindowError::UnknownHwnd)?;
        binding.dpi = new_dpi;
        binding.scale_percent = scale_percent;
        Ok(scale_percent)
    }

    pub fn dispatch_message(
        &mut self,
        hwnd: u64,
        msg: WindowMessage,
    ) -> Result<u64, ManagedWindowError> {
        let binding = self
            .bindings
            .iter_mut()
            .find(|b| b.hwnd == hwnd)
            .ok_or(ManagedWindowError::UnknownHwnd)?;
        binding.dispatched_messages = binding.dispatched_messages.saturating_add(1);
        binding.last_msg_id = Some(msg.msg_id);
        Ok(binding.managed_id)
    }

    /// Deterministically remove and mark closed a binding by Win32 HWND.
    pub fn close_by_hwnd(&mut self, hwnd: u64) -> Result<ManagedWindowBinding, ManagedWindowError> {
        let idx = self
            .bindings
            .iter()
            .position(|b| b.hwnd == hwnd)
            .ok_or(ManagedWindowError::UnknownHwnd)?;
        let mut removed = self.bindings.remove(idx);
        removed.closed = true;
        self.total_closed = self.total_closed.saturating_add(1);
        Ok(removed)
    }

    /// Deterministically remove and mark closed a binding by managed control/window ID.
    pub fn close_by_managed_id(
        &mut self,
        managed_id: u64,
    ) -> Result<ManagedWindowBinding, ManagedWindowError> {
        let idx = self
            .bindings
            .iter()
            .position(|b| b.managed_id == managed_id)
            .ok_or(ManagedWindowError::UnknownManagedId)?;
        let mut removed = self.bindings.remove(idx);
        removed.closed = true;
        self.total_closed = self.total_closed.saturating_add(1);
        Ok(removed)
    }

    /// Deterministically clean up all remaining active window bindings.
    pub fn close_all(&mut self) -> usize {
        let count = self.bindings.len();
        self.bindings.clear();
        self.total_closed = self.total_closed.saturating_add(count as u64);
        count
    }

    pub fn get_by_hwnd(&self, hwnd: u64) -> Option<&ManagedWindowBinding> {
        self.bindings.iter().find(|b| b.hwnd == hwnd)
    }

    pub fn get_by_managed_id(&self, managed_id: u64) -> Option<&ManagedWindowBinding> {
        self.bindings.iter().find(|b| b.managed_id == managed_id)
    }

    pub fn active_count(&self) -> usize {
        self.bindings.len()
    }

    pub fn total_closed(&self) -> u64 {
        self.total_closed
    }
}

// ---------------------------------------------------------------------------
// Lane 13: Managed Runtime Dependency Planner (.NET Core / .NET Framework / VC++)
// ---------------------------------------------------------------------------

/// Category of runtime dependency required to launch a managed application.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ManagedDepKind {
    DotNetCoreRuntime,
    DotNetFrameworkRuntime,
    VcRedistRuntime,
    NativePalShim,
}

/// Single runtime dependency entry produced by `resolve_managed_deps`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ManagedDep {
    pub kind: ManagedDepKind,
    pub package_id: &'static str,
    pub min_version: &'static str,
    pub required: bool,
}

/// Input descriptor for managed runtime dependency planning.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ManagedDepRequest {
    pub tfm: TargetFramework,
    pub uses_native_cpp_interop: bool,
    pub uses_desktop_ui: bool,
    pub self_contained: bool,
}

/// Resolved managed dependency plan for .NET Core, .NET Framework, or NativeAOT apps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManagedDepPlan {
    pub family: DotNetRuntimeFamily,
    pub deps: Vec<ManagedDep>,
    pub requires_win32_compat: bool,
}

fn push_unique_dep(deps: &mut Vec<ManagedDep>, dep: ManagedDep) {
    if !deps.iter().any(|d| d.package_id == dep.package_id) {
        deps.push(dep);
    }
}

/// Resolve required .NET Core, .NET Framework, PAL, and VC++ runtime dependencies.
pub fn resolve_managed_deps(req: &ManagedDepRequest) -> ManagedDepPlan {
    let mut deps = Vec::new();
    let mut requires_win32_compat = false;

    match req.tfm.family {
        DotNetRuntimeFamily::CoreClr => {
            if !req.self_contained {
                let (pkg, ver) = match req.tfm.major {
                    9 => ("dotnet-runtime-9.0", "9.0.0"),
                    8 => ("dotnet-runtime-8.0", "8.0.0"),
                    _ => ("dotnet-runtime-coreclr", "6.0.0"),
                };
                push_unique_dep(
                    &mut deps,
                    ManagedDep {
                        kind: ManagedDepKind::DotNetCoreRuntime,
                        package_id: pkg,
                        min_version: ver,
                        required: true,
                    },
                );
            }
            push_unique_dep(
                &mut deps,
                ManagedDep {
                    kind: ManagedDepKind::NativePalShim,
                    package_id: "hkos-coreclr-pal",
                    min_version: "1.0.0",
                    required: true,
                },
            );
            if req.uses_desktop_ui {
                push_unique_dep(
                    &mut deps,
                    ManagedDep {
                        kind: ManagedDepKind::DotNetCoreRuntime,
                        package_id: "dotnet-desktop-runtime",
                        min_version: "8.0.0",
                        required: true,
                    },
                );
            }
        }
        DotNetRuntimeFamily::FrameworkLegacy => {
            requires_win32_compat = true;
            push_unique_dep(
                &mut deps,
                ManagedDep {
                    kind: ManagedDepKind::DotNetFrameworkRuntime,
                    package_id: "netfx-4.8-compat",
                    min_version: "4.8.0",
                    required: true,
                },
            );
        }
        DotNetRuntimeFamily::NativeAot | DotNetRuntimeFamily::Unknown => {}
    }

    if req.uses_native_cpp_interop {
        push_unique_dep(
            &mut deps,
            ManagedDep {
                kind: ManagedDepKind::VcRedistRuntime,
                package_id: "vcredist-x64",
                min_version: "14.40",
                required: true,
            },
        );
    }

    ManagedDepPlan {
        family: req.tfm.family,
        deps,
        requires_win32_compat,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    /// Build a minimal valid PE32 or PE32+ image with an optional CLR header and BSJB metadata root.
    fn build_synthetic_pe(pe32_plus: bool, with_clr: bool, meta_ver: Option<&str>) -> Vec<u8> {
        let mut buf = vec![0u8; 0x600];
        buf[0] = b'M';
        buf[1] = b'Z';
        let pe_off: usize = 0x80;
        buf[0x3c..0x40].copy_from_slice(&(pe_off as u32).to_le_bytes());
        buf[pe_off..pe_off + 4].copy_from_slice(b"PE\0\0");

        let coff = pe_off + 4;
        buf[coff + 2..coff + 4].copy_from_slice(&1u16.to_le_bytes()); // 1 section
        let opt_size: u16 = if pe32_plus { 240 } else { 224 };
        buf[coff + 16..coff + 18].copy_from_slice(&opt_size.to_le_bytes());

        let opt = coff + 20;
        let magic: u16 = if pe32_plus { 0x020b } else { 0x010b };
        buf[opt..opt + 2].copy_from_slice(&magic.to_le_bytes());
        let (dd_off, num_rva_off) = if pe32_plus {
            (opt + 112, opt + 108)
        } else {
            (opt + 96, opt + 92)
        };
        buf[num_rva_off..num_rva_off + 4].copy_from_slice(&16u32.to_le_bytes());
        if with_clr {
            let clr_dd = dd_off + 14 * 8;
            buf[clr_dd..clr_dd + 4].copy_from_slice(&0x2000u32.to_le_bytes()); // RVA
            buf[clr_dd + 4..clr_dd + 8].copy_from_slice(&72u32.to_le_bytes()); // Size
        }

        // Section 0: .text at RVA 0x2000, raw_off 0x400, size 0x200
        let sec = opt + opt_size as usize;
        buf[sec..sec + 5].copy_from_slice(b".text");
        buf[sec + 8..sec + 12].copy_from_slice(&0x200u32.to_le_bytes()); // vsize
        buf[sec + 12..sec + 16].copy_from_slice(&0x2000u32.to_le_bytes()); // rva
        buf[sec + 16..sec + 20].copy_from_slice(&0x200u32.to_le_bytes()); // raw_size
        buf[sec + 20..sec + 24].copy_from_slice(&0x400u32.to_le_bytes()); // raw_off

        if with_clr {
            let clr = 0x400;
            buf[clr..clr + 4].copy_from_slice(&72u32.to_le_bytes()); // cb
            buf[clr + 4..clr + 6].copy_from_slice(&2u16.to_le_bytes()); // major
            buf[clr + 6..clr + 8].copy_from_slice(&5u16.to_le_bytes()); // minor
            if let Some(ver) = meta_ver {
                buf[clr + 8..clr + 12].copy_from_slice(&0x2080u32.to_le_bytes()); // metadata_rva
                buf[clr + 12..clr + 16].copy_from_slice(&0x40u32.to_le_bytes()); // metadata_size
                let md = 0x480;
                buf[md..md + 4].copy_from_slice(&0x424A_5342u32.to_le_bytes()); // BSJB
                let vb = ver.as_bytes();
                let padded = ((vb.len() + 1 + 3) / 4) * 4;
                buf[md + 12..md + 16].copy_from_slice(&(padded as u32).to_le_bytes());
                buf[md + 16..md + 16 + vb.len()].copy_from_slice(vb);
            }
            buf[clr + 16..clr + 20].copy_from_slice(&COMIMAGE_FLAGS_ILONLY.to_le_bytes());
            buf[clr + 20..clr + 24].copy_from_slice(&0x0600_0001u32.to_le_bytes());
        }
        buf
    }

    #[test]
    fn parses_pe32_and_pe32plus_clr_headers() {
        let pe64 = build_synthetic_pe(true, true, Some("v4.0.30319"));
        let hdr64 = parse_clr_header(&pe64).expect("valid PE32+ CLR");
        assert_eq!(hdr64.bitness, PeBitness::Pe32Plus);
        assert_eq!(hdr64.major_runtime_version, 2);
        assert_eq!(hdr64.minor_runtime_version, 5);
        assert!(hdr64.is_il_only());
        assert_eq!(hdr64.metadata_version.as_deref(), Some("v4.0.30319"));

        let pe32 = build_synthetic_pe(false, true, Some("v2.0.50727"));
        let hdr32 = parse_clr_header(&pe32).expect("valid PE32 CLR");
        assert_eq!(hdr32.bitness, PeBitness::Pe32);
        assert_eq!(hdr32.metadata_version.as_deref(), Some("v2.0.50727"));
    }

    #[test]
    fn rejects_non_dotnet_and_malformed_pe() {
        let native = build_synthetic_pe(true, false, None);
        assert_eq!(parse_clr_header(&native), Err(DotNetError::NoClrHeader));
        assert_eq!(parse_clr_header(b"not a pe"), Err(DotNetError::NotPe));
    }

    #[test]
    fn classifies_tfms_and_runtime_families() {
        let n8 = parse_tfm("net8.0").unwrap();
        assert_eq!(n8.family, DotNetRuntimeFamily::CoreClr);
        assert_eq!((n8.major, n8.minor), (8, 0));

        let n481 = parse_tfm("net481").unwrap();
        assert_eq!(n481.family, DotNetRuntimeFamily::FrameworkLegacy);
        assert_eq!((n481.major, n481.minor, n481.patch), (4, 8, 1));

        let pe64 = build_synthetic_pe(true, true, Some("v4.0.30319"));
        let hdr = parse_clr_header(&pe64).unwrap();
        assert_eq!(
            classify_runtime_family(Some(&hdr), true, false),
            DotNetRuntimeFamily::CoreClr
        );
        assert_eq!(
            classify_runtime_family(Some(&hdr), false, true),
            DotNetRuntimeFamily::FrameworkLegacy
        );
        assert_eq!(
            classify_runtime_family(None, false, false),
            DotNetRuntimeFamily::NativeAot
        );
    }

    #[test]
    fn pal_contracts_are_honest_and_lookupable() {
        let jit = pal_contract("virtual_memory_jit").unwrap();
        assert_eq!(jit.state, PalSupportState::Partial);
        let com = pal_contract("legacy_com_registry").unwrap();
        assert_eq!(com.state, PalSupportState::Blocked);
    }

    #[test]
    fn pal_vm_reserve_commit_decommit_release_and_bounds() {
        let mut vm = PalVmManager::new(0x0010_0000, 0x0100_0000, 4);

        // Reject unaligned, zero-length, out-of-bounds, and overflow ranges.
        assert_eq!(vm.reserve(0x0010_0001, PAL_PAGE_SIZE), Err(PalVmError::Unaligned));
        assert_eq!(vm.reserve(0x0010_0000, 0), Err(PalVmError::ZeroLength));
        assert_eq!(vm.reserve(0x0001_0000, PAL_PAGE_SIZE), Err(PalVmError::OutOfBounds));
        assert_eq!(vm.reserve(u64::MAX - 4095, 8192), Err(PalVmError::Overflow));

        // Reserve 64 KiB, reject overlap.
        let r = vm.reserve(0x0020_0000, 16 * PAL_PAGE_SIZE).unwrap();
        assert_eq!(r.state, PalVmState::Reserved);
        assert_eq!(r.prot, PalPageProt::NoAccess);
        assert_eq!(vm.reserve(0x0020_4000, PAL_PAGE_SIZE), Err(PalVmError::Overlap));
        assert_eq!(vm.total_reserved(), 16 * PAL_PAGE_SIZE);
        assert_eq!(vm.total_committed(), 0);

        // Commit 16 KiB, reject commit exceeding reservation.
        assert_eq!(
            vm.commit(0x0020_0000, 32 * PAL_PAGE_SIZE, PalPageProt::Rw),
            Err(PalVmError::OutOfBounds)
        );
        let c = vm.commit(0x0020_0000, 4 * PAL_PAGE_SIZE, PalPageProt::Rw).unwrap();
        assert_eq!(c.state, PalVmState::Committed);
        assert_eq!(c.committed_len, 4 * PAL_PAGE_SIZE);
        assert_eq!(vm.total_committed(), 4 * PAL_PAGE_SIZE);

        // Decommit returns region to Reserved/NoAccess.
        let d = vm.decommit(0x0020_0000, 4 * PAL_PAGE_SIZE).unwrap();
        assert_eq!(d.state, PalVmState::Reserved);
        assert_eq!(d.prot, PalPageProt::NoAccess);
        assert_eq!(vm.total_committed(), 0);

        // Release removes reservation.
        let released = vm.release(0x0020_0000).unwrap();
        assert_eq!(released.base, 0x0020_0000);
        assert_eq!(vm.total_reserved(), 0);
        assert_eq!(vm.release(0x0020_0000), Err(PalVmError::NotFound));
    }

    #[test]
    fn pal_vm_enforces_strict_wx_jit_transitions() {
        let mut vm = PalVmManager::new(0x0010_0000, 0x0100_0000, 4);
        vm.reserve(0x0040_0000, 2 * PAL_PAGE_SIZE).unwrap();

        // Cannot protect before commit.
        assert_eq!(
            vm.protect(0x0040_0000, PAL_PAGE_SIZE, PalPageProt::Rx),
            Err(PalVmError::NotCommitted)
        );

        // Reject simultaneous W+X on commit_bits.
        assert_eq!(
            vm.commit_bits(
                0x0040_0000,
                2 * PAL_PAGE_SIZE,
                PAL_PROT_READ | PAL_PROT_WRITE | PAL_PROT_EXEC
            ),
            Err(PalVmError::WxViolation)
        );

        // Commit RW, flip RW -> RX -> RW, reject W+X on protect_bits.
        vm.commit_bits(0x0040_0000, 2 * PAL_PAGE_SIZE, PAL_PROT_READ | PAL_PROT_WRITE)
            .unwrap();
        assert_eq!(
            vm.protect_bits(
                0x0040_0000,
                2 * PAL_PAGE_SIZE,
                PAL_PROT_WRITE | PAL_PROT_EXEC
            ),
            Err(PalVmError::WxViolation)
        );

        let rx = vm
            .protect_bits(0x0040_0000, 2 * PAL_PAGE_SIZE, PAL_PROT_READ | PAL_PROT_EXEC)
            .unwrap();
        assert_eq!(rx.prot, PalPageProt::Rx);
        assert_eq!(rx.wx_transitions, 1);

        let rw = vm
            .protect(0x0040_0000, 2 * PAL_PAGE_SIZE, PalPageProt::Rw)
            .unwrap();
        assert_eq!(rw.prot, PalPageProt::Rw);
        assert_eq!(rw.wx_transitions, 2);
    }

    #[test]
    fn gc_safepoint_suspend_resume_and_timeout_abort() {
        let mut gc = GcSafepointCoordinator::new(8, 50);
        gc.register_thread(1).unwrap();
        gc.register_thread(2).unwrap();
        gc.register_thread(3).unwrap();

        // Thread 3 is in native P/Invoke (preemptive), so it does not block STW.
        gc.enter_preemptive(3).unwrap();

        // Poll while idle does not suspend.
        assert_eq!(gc.poll_safepoint(1), Ok(false));

        // Request GC at tick 100.
        assert_eq!(gc.request_gc(100), Ok(GcPhase::Suspending));
        assert_eq!(gc.resume_all(), Err(GcError::NotAllSuspended));

        // Thread 1 and 2 hit safepoints -> coordinator transitions to Suspended.
        assert_eq!(gc.poll_safepoint(1), Ok(true));
        assert_eq!(gc.phase(), GcPhase::Suspending);
        assert_eq!(gc.poll_safepoint(2), Ok(true));
        assert_eq!(gc.phase(), GcPhase::Suspended);

        // Thread 3 returning from P/Invoke during active GC parks immediately.
        gc.leave_preemptive(3).unwrap();
        assert_eq!(
            gc.thread(3).unwrap().state,
            GcThreadState::SuspendedAtSafepoint
        );

        // Resume all completes the GC cycle.
        gc.resume_all().unwrap();
        assert_eq!(gc.phase(), GcPhase::Idle);
        assert_eq!(gc.stats().completed_gcs, 1);
        assert_eq!(gc.thread(1).unwrap().state, GcThreadState::CooperativeRunning);
        assert_eq!(gc.thread(3).unwrap().state, GcThreadState::CooperativeRunning);

        // Deadlock-safe timeout: Thread 1 parks, Thread 2 never polls.
        assert_eq!(gc.request_gc(200), Ok(GcPhase::Suspending));
        assert_eq!(gc.poll_safepoint(1), Ok(true));
        assert_eq!(gc.check_timeout(249), Ok(GcPhase::Suspending));
        assert_eq!(gc.check_timeout(250), Err(GcError::SafepointTimeout));
        assert_eq!(gc.phase(), GcPhase::Idle);
        assert_eq!(gc.stats().timeout_events, 1);
        assert_eq!(gc.stats().aborted_gcs, 1);
        assert_eq!(gc.thread(1).unwrap().state, GcThreadState::CooperativeRunning);
    }

    #[test]
    fn pinvoke_resolver_sandboxes_paths_and_resolves_symbols() {
        let mut resolver = PInvokeResolver::new(vec![
            String::from("/usr/lib/dotnet"),
            String::from("/app/native"),
        ]);

        // Reject outside-sandbox and path-traversal search paths.
        assert_eq!(
            resolver.create_context("bad_escape", &["/etc"]),
            Err(PInvokeError::OutsideSandbox)
        );
        assert_eq!(
            resolver.create_context("bad_trav", &["/usr/lib/dotnet/../etc"]),
            Err(PInvokeError::PathTraversal)
        );

        resolver
            .create_context("default", &["/app/native", "/usr/lib/dotnet"])
            .unwrap();

        resolver
            .register_library(
                "/usr/lib/dotnet/libSystem.Native.so",
                &[("SystemNative_GetUnixRelease", 0x7000_1000)],
            )
            .unwrap();
        resolver
            .register_library(
                "/app/native/custom.dll",
                &[("ComputeHash", 0x7000_2000)],
            )
            .unwrap();

        // Resolve via short name (lib<name>.so and <name>.dll) and exact name.
        assert_eq!(
            resolver.resolve_symbol("default", "System.Native", "SystemNative_GetUnixRelease"),
            Ok(0x7000_1000)
        );
        assert_eq!(
            resolver.resolve_symbol("default", "custom", "ComputeHash"),
            Ok(0x7000_2000)
        );
        assert_eq!(
            resolver.resolve_symbol("default", "custom.dll", "MissingSym"),
            Err(PInvokeError::SymbolNotFound)
        );
        assert_eq!(
            resolver.resolve_symbol("default", "../etc/passwd", "ComputeHash"),
            Err(PInvokeError::PathTraversal)
        );
    }

    #[test]
    fn tfm_profiles_and_runtime_routing_distinguish_coreclr_from_net48() {
        assert_eq!(TargetFrameworkKind::from_tfm("net8.0"), Some(TargetFrameworkKind::Net8));
        assert_eq!(TargetFrameworkKind::from_tfm("net9.0"), Some(TargetFrameworkKind::Net9));
        assert_eq!(TargetFrameworkKind::from_tfm("net48"), Some(TargetFrameworkKind::Net48));
        assert_eq!(TargetFramework::NET8.moniker(), Some("net8.0"));
        assert_eq!(TargetFramework::NET9.moniker(), Some("net9.0"));
        assert_eq!(TargetFramework::NET48.moniker(), Some("net48"));

        let r8 = select_runtime_for_tfm(TargetFramework::NET8);
        assert_eq!(r8.family, DotNetRuntimeFamily::CoreClr);
        assert_eq!(r8.runtime_host, "coreclr");
        assert!(!r8.requires_win32_compat);
        assert!(r8.supports_desktop_ui);

        let r9 = select_runtime_for_tfm(TargetFramework::NET9);
        assert_eq!(r9.family, DotNetRuntimeFamily::CoreClr);
        assert_eq!(r9.runtime_host, "coreclr");

        let r48 = select_runtime_for_tfm(TargetFramework::NET48);
        assert_eq!(r48.family, DotNetRuntimeFamily::FrameworkLegacy);
        assert_eq!(r48.runtime_host, "framework_legacy_compat");
        assert!(r48.requires_win32_compat);
        assert!(r48.supports_desktop_ui);
    }

    #[test]
    fn bcl_capability_probe_reports_readiness_and_cli_requirements() {
        let baseline = BclCapabilityProbe::hkos_baseline();
        assert!(!baseline.all_ready());
        assert_eq!(baseline.ready_count(), 2);
        assert_eq!(baseline.status_of(BclSubsystem::FileIo), BclCapabilityStatus::Ready);
        assert_eq!(baseline.status_of(BclSubsystem::Networking), BclCapabilityStatus::Degraded);
        assert_eq!(
            baseline.missing_for_cli(DotnetCliCommand::Build),
            vec![BclSubsystem::ProcessManagement]
        );

        let full = BclCapabilityProbe::new(
            BclCapabilityStatus::Ready,
            BclCapabilityStatus::Ready,
            BclCapabilityStatus::Ready,
            BclCapabilityStatus::Ready,
        );
        assert!(full.all_ready());
        assert_eq!(full.ready_count(), 4);
        assert!(full.missing_for_cli(DotnetCliCommand::Publish).is_empty());
    }

    #[test]
    fn dotnet_cli_plan_validates_commands_tfms_and_arguments() {
        // Valid publish plan on net9.0 with self-contained.
        let plan = DotnetCliPlan::new(
            DotnetCliCommand::Publish,
            "/work/app/App.csproj",
            "net9.0",
            "Release",
            &["--no-restore", "-r", "linux-x64"],
            true,
        )
        .unwrap();
        assert_eq!(plan.tfm_kind, TargetFrameworkKind::Net9);
        let argv = plan.to_argv();
        assert_eq!(argv[0], "dotnet");
        assert_eq!(argv[1], "publish");
        assert_eq!(argv[2], "/work/app/App.csproj");
        assert!(argv.contains(&String::from("--self-contained")));

        // Valid build/test/run plans.
        assert!(DotnetCliPlan::new(
            DotnetCliCommand::Build,
            "/work/app/App.csproj",
            "net8.0",
            "Debug",
            &[],
            false,
        )
        .is_ok());
        assert!(DotnetCliPlan::new(
            DotnetCliCommand::Test,
            "/work/app/Tests.csproj",
            "net48",
            "Debug",
            &[],
            false,
        )
        .is_ok());
        assert!(DotnetCliPlan::new(
            DotnetCliCommand::Run,
            "/work/app/App.csproj",
            "net8.0",
            "Release",
            &[],
            false,
        )
        .is_ok());

        // Reject invalid paths, unsupported TFMs, bad configs, incompatible self-contained, and shell metachars.
        assert_eq!(
            DotnetCliPlan::new(DotnetCliCommand::Build, "", "net8.0", "Debug", &[], false),
            Err(DotnetCliError::EmptyProjectPath)
        );
        assert_eq!(
            DotnetCliPlan::new(
                DotnetCliCommand::Build,
                "/work/../etc/App.csproj",
                "net8.0",
                "Debug",
                &[],
                false
            ),
            Err(DotnetCliError::InvalidPath)
        );
        assert_eq!(
            DotnetCliPlan::new(
                DotnetCliCommand::Build,
                "/work/App.csproj",
                "net35",
                "Debug",
                &[],
                false
            ),
            Err(DotnetCliError::UnsupportedTfm)
        );
        assert_eq!(
            DotnetCliPlan::new(
                DotnetCliCommand::Build,
                "/work/App.csproj",
                "net8.0",
                "Staging",
                &[],
                false
            ),
            Err(DotnetCliError::InvalidConfiguration)
        );
        assert_eq!(
            DotnetCliPlan::new(
                DotnetCliCommand::Publish,
                "/work/App.csproj",
                "net48",
                "Release",
                &[],
                true
            ),
            Err(DotnetCliError::IncompatibleOption)
        );
        assert_eq!(
            DotnetCliPlan::new(
                DotnetCliCommand::Run,
                "/work/App.csproj",
                "net8.0",
                "Debug",
                &["--arg;rm -rf /"],
                false
            ),
            Err(DotnetCliError::InvalidArgument)
        );
    }

    #[test]
    fn managed_window_map_binds_dispatches_and_cleans_up_winforms_and_wpf() {
        let mut map = ManagedWindowMap::new(4);

        // Reject null HWND and out-of-range DPI.
        assert_eq!(
            map.bind(1, 0, DesktopUiFramework::WinForms, 96),
            Err(ManagedWindowError::InvalidHwnd)
        );
        assert_eq!(
            map.bind(1, 0x1001, DesktopUiFramework::WinForms, 48),
            Err(ManagedWindowError::InvalidDpi)
        );

        // Bind a WinForms form (96 DPI = 100%) and a WPF window (144 DPI = 150%).
        let wf = map.bind(101, 0x1001, DesktopUiFramework::WinForms, 96).unwrap();
        assert_eq!(wf.framework, DesktopUiFramework::WinForms);
        assert_eq!(wf.scale_percent, 100);

        let wpf = map.bind(202, 0x2002, DesktopUiFramework::Wpf, 144).unwrap();
        assert_eq!(wpf.framework, DesktopUiFramework::Wpf);
        assert_eq!(wpf.scale_percent, 150);
        assert_eq!(map.active_count(), 2);

        // Reject duplicate managed ID or HWND.
        assert_eq!(
            map.bind(101, 0x3003, DesktopUiFramework::WinForms, 96),
            Err(ManagedWindowError::DuplicateManagedId)
        );
        assert_eq!(
            map.bind(303, 0x2002, DesktopUiFramework::Wpf, 96),
            Err(ManagedWindowError::DuplicateHwnd)
        );

        // Update DPI and dispatch message pump events.
        assert_eq!(map.update_dpi(0x1001, 192), Ok(200));
        let target = map
            .dispatch_message(
                0x1001,
                WindowMessage {
                    msg_id: 0x000F, // WM_PAINT
                    wparam: 0,
                    lparam: 0,
                },
            )
            .unwrap();
        assert_eq!(target, 101);
        let wf_after = map.get_by_hwnd(0x1001).unwrap();
        assert_eq!(wf_after.dispatched_messages, 1);
        assert_eq!(wf_after.last_msg_id, Some(0x000F));
        assert_eq!(wf_after.scale_percent, 200);

        // Deterministic cleanup on close.
        let closed_wf = map.close_by_hwnd(0x1001).unwrap();
        assert!(closed_wf.closed);
        assert_eq!(closed_wf.managed_id, 101);
        assert!(map.get_by_hwnd(0x1001).is_none());
        assert_eq!(map.active_count(), 1);
        assert_eq!(map.total_closed(), 1);

        // Dispatching to a closed HWND fails cleanly.
        assert_eq!(
            map.dispatch_message(
                0x1001,
                WindowMessage {
                    msg_id: 0x0010,
                    wparam: 0,
                    lparam: 0,
                }
            ),
            Err(ManagedWindowError::UnknownHwnd)
        );

        // Close remaining windows via close_all.
        assert_eq!(map.close_all(), 1);
        assert_eq!(map.active_count(), 0);
        assert_eq!(map.total_closed(), 2);
    }

    #[test]
    fn resolve_managed_deps_plans_coreclr_framework_and_vcredist() {
        // .NET 8 framework-dependent desktop app with native C++ interop.
        let net8 = resolve_managed_deps(&ManagedDepRequest {
            tfm: TargetFramework::NET8,
            uses_native_cpp_interop: true,
            uses_desktop_ui: true,
            self_contained: false,
        });
        assert_eq!(net8.family, DotNetRuntimeFamily::CoreClr);
        assert!(!net8.requires_win32_compat);
        assert!(net8.deps.iter().any(|d| d.package_id == "dotnet-runtime-8.0"));
        assert!(net8.deps.iter().any(|d| d.package_id == "hkos-coreclr-pal"));
        assert!(net8.deps.iter().any(|d| d.package_id == "dotnet-desktop-runtime"));
        assert!(net8.deps.iter().any(|d| d.package_id == "vcredist-x64"));

        // .NET 9 self-contained console app omits dotnet-runtime-9.0 but keeps PAL shim.
        let net9_sc = resolve_managed_deps(&ManagedDepRequest {
            tfm: TargetFramework::NET9,
            uses_native_cpp_interop: false,
            uses_desktop_ui: false,
            self_contained: true,
        });
        assert!(!net9_sc.deps.iter().any(|d| d.package_id == "dotnet-runtime-9.0"));
        assert!(net9_sc.deps.iter().any(|d| d.package_id == "hkos-coreclr-pal"));
        assert!(!net9_sc.deps.iter().any(|d| d.kind == ManagedDepKind::VcRedistRuntime));

        // Legacy .NET Framework 4.8 requires Win32 compat + netfx-4.8-compat.
        let net48 = resolve_managed_deps(&ManagedDepRequest {
            tfm: TargetFramework::NET48,
            uses_native_cpp_interop: true,
            uses_desktop_ui: true,
            self_contained: false,
        });
        assert_eq!(net48.family, DotNetRuntimeFamily::FrameworkLegacy);
        assert!(net48.requires_win32_compat);
        assert!(net48.deps.iter().any(|d| d.package_id == "netfx-4.8-compat"));
        assert!(net48.deps.iter().any(|d| d.package_id == "vcredist-x64"));

        // NativeAOT needs no CLR runtime, only VC++ redist if C++ interop is enabled.
        let aot = resolve_managed_deps(&ManagedDepRequest {
            tfm: TargetFramework {
                family: DotNetRuntimeFamily::NativeAot,
                major: 8,
                minor: 0,
                patch: 0,
            },
            uses_native_cpp_interop: true,
            uses_desktop_ui: false,
            self_contained: true,
        });
        assert_eq!(aot.deps.len(), 1);
        assert_eq!(aot.deps[0].kind, ManagedDepKind::VcRedistRuntime);
    }
}
