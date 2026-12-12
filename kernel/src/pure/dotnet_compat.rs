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
}
