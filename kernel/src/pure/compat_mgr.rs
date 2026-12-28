// Unified Compatibility Manager (§41) & Legacy DOS MZ/COM Header Validator (§48).
// Pure no_std + alloc module; zero unsafe, checked arithmetic, no floating point.

#[cfg(test)]
extern crate alloc;

use alloc::collections::BTreeMap;
use alloc::vec;
use alloc::vec::Vec;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExecFormat {
    Pe32,
    Pe32Plus,
    Elf32,
    Elf64,
    ClrManaged,
    DosMz,
    DosCom,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeRequirement {
    Win32,
    Wow64,
    LinuxElf64,
    LinuxElf32,
    DotNetCore,
    DotNetFramework,
    DirectX,
    Vulkan,
    OpenGl,
    DosRealMode,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Readiness {
    Supported,
    Partial,
    Unsupported,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MzError {
    TooShort,
    BadMagic,
    InvalidSize,
    InvalidHeaderSize,
    InvalidRelocations,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MzHeader {
    pub bytes_in_last_page: u16,
    pub pages_in_file: u16,
    pub relocations: u16,
    pub header_paragraphs: u16,
    pub min_extra_paragraphs: u16,
    pub max_extra_paragraphs: u16,
    pub initial_ss: u16,
    pub initial_sp: u16,
    pub checksum: u16,
    pub initial_ip: u16,
    pub initial_cs: u16,
    pub reloc_table_offset: u16,
    pub overlay_number: u16,
    pub pe_header_offset: Option<u32>,
    pub image_size: usize,
    pub header_size: usize,
}

impl MzHeader {
    pub fn payload_size(&self) -> Option<usize> {
        self.image_size.checked_sub(self.header_size)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompatProfile {
    pub format: ExecFormat,
    pub readiness: Readiness,
    pub requirements: Vec<RuntimeRequirement>,
    pub missing_dependencies: Vec<&'static str>,
    pub notes: &'static str,
}

fn read_u16_le(bytes: &[u8], off: usize) -> Option<u16> {
    let end = off.checked_add(2)?;
    let s = bytes.get(off..end)?;
    Some(u16::from_le_bytes([s[0], s[1]]))
}

fn read_u32_le(bytes: &[u8], off: usize) -> Option<u32> {
    let end = off.checked_add(4)?;
    let s = bytes.get(off..end)?;
    Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

/// Validates an MS-DOS MZ header in isolation with checked arithmetic.
pub fn parse_mz_header(bytes: &[u8]) -> Result<MzHeader, MzError> {
    if bytes.len() < 28 {
        return Err(MzError::TooShort);
    }
    if bytes[0] != b'M' || bytes[1] != b'Z' {
        return Err(MzError::BadMagic);
    }
    let bytes_in_last_page = read_u16_le(bytes, 2).ok_or(MzError::TooShort)?;
    let pages_in_file = read_u16_le(bytes, 4).ok_or(MzError::TooShort)?;
    let relocations = read_u16_le(bytes, 6).ok_or(MzError::TooShort)?;
    let header_paragraphs = read_u16_le(bytes, 8).ok_or(MzError::TooShort)?;
    if pages_in_file == 0 || bytes_in_last_page > 512 {
        return Err(MzError::InvalidSize);
    }
    let image_size = if bytes_in_last_page == 0 {
        (pages_in_file as usize).checked_mul(512)
    } else {
        (pages_in_file as usize)
            .checked_sub(1)
            .and_then(|p| p.checked_mul(512))
            .and_then(|b| b.checked_add(bytes_in_last_page as usize))
    }
    .ok_or(MzError::InvalidSize)?;

    let header_size = (header_paragraphs as usize)
        .checked_mul(16)
        .ok_or(MzError::InvalidHeaderSize)?;
    if header_size < 28 || header_size > image_size {
        return Err(MzError::InvalidHeaderSize);
    }

    let reloc_table_offset = read_u16_le(bytes, 24).ok_or(MzError::TooShort)?;
    if relocations > 0 {
        let reloc_bytes = (relocations as usize)
            .checked_mul(4)
            .ok_or(MzError::InvalidRelocations)?;
        let reloc_end = (reloc_table_offset as usize)
            .checked_add(reloc_bytes)
            .ok_or(MzError::InvalidRelocations)?;
        if reloc_end > header_size {
            return Err(MzError::InvalidRelocations);
        }
    }

    let pe_header_offset = if bytes.len() >= 64 {
        read_u32_le(bytes, 0x3C).filter(|&v| v != 0)
    } else {
        None
    };

    Ok(MzHeader {
        bytes_in_last_page,
        pages_in_file,
        relocations,
        header_paragraphs,
        min_extra_paragraphs: read_u16_le(bytes, 10).ok_or(MzError::TooShort)?,
        max_extra_paragraphs: read_u16_le(bytes, 12).ok_or(MzError::TooShort)?,
        initial_ss: read_u16_le(bytes, 14).ok_or(MzError::TooShort)?,
        initial_sp: read_u16_le(bytes, 16).ok_or(MzError::TooShort)?,
        checksum: read_u16_le(bytes, 18).ok_or(MzError::TooShort)?,
        initial_ip: read_u16_le(bytes, 20).ok_or(MzError::TooShort)?,
        initial_cs: read_u16_le(bytes, 22).ok_or(MzError::TooShort)?,
        reloc_table_offset,
        overlay_number: read_u16_le(bytes, 26).ok_or(MzError::TooShort)?,
        pe_header_offset,
        image_size,
        header_size,
    })
}

fn has_clr_header(bytes: &[u8], opt_off: usize, rva_count_rel: usize, clr_dir_rel: usize) -> bool {
    let count = opt_off
        .checked_add(rva_count_rel)
        .and_then(|o| read_u32_le(bytes, o))
        .unwrap_or(0);
    if count < 15 {
        return false;
    }
    let clr_off = match opt_off.checked_add(clr_dir_rel) {
        Some(o) => o,
        None => return false,
    };
    let rva = read_u32_le(bytes, clr_off).unwrap_or(0);
    let size = clr_off
        .checked_add(4)
        .and_then(|o| read_u32_le(bytes, o))
        .unwrap_or(0);
    rva != 0 && size != 0
}

/// Inspects raw executable bytes and classifies their binary format.
pub fn detect_executable(bytes: &[u8]) -> ExecFormat {
    if bytes.len() >= 5 && &bytes[0..4] == b"\x7FELF" {
        return match bytes[4] {
            1 => ExecFormat::Elf32,
            2 => ExecFormat::Elf64,
            _ => ExecFormat::Unknown,
        };
    }

    if bytes.len() >= 2 && bytes[0] == b'M' && bytes[1] == b'Z' {
        if let Some(pe_off) = (bytes.len() >= 64)
            .then(|| read_u32_le(bytes, 0x3C))
            .flatten()
            .map(|v| v as usize)
        {
            if pe_off
                .checked_add(4)
                .and_then(|end| bytes.get(pe_off..end))
                == Some(b"PE\0\0")
            {
                if let Some(opt_off) = pe_off.checked_add(24) {
                    return match read_u16_le(bytes, opt_off) {
                        Some(0x010b) => {
                            if has_clr_header(bytes, opt_off, 92, 208) {
                                ExecFormat::ClrManaged
                            } else {
                                ExecFormat::Pe32
                            }
                        }
                        Some(0x020b) => {
                            if has_clr_header(bytes, opt_off, 108, 224) {
                                ExecFormat::ClrManaged
                            } else {
                                ExecFormat::Pe32Plus
                            }
                        }
                        _ => ExecFormat::Unknown,
                    };
                }
            }
        }
        return if parse_mz_header(bytes).is_ok() {
            ExecFormat::DosMz
        } else {
            ExecFormat::Unknown
        };
    }

    // Legacy MS-DOS .COM: flat real-mode image <= 65,280 bytes (64 KiB - 256-byte PSP).
    if !bytes.is_empty()
        && bytes.len() <= 65_280
        && matches!(
            bytes[0],
            0xE9 | 0xEB | 0xB4 | 0xB8 | 0xBA | 0xBE | 0xBF | 0xCD | 0x90 | 0xFC | 0xFA
        )
    {
        return ExecFormat::DosCom;
    }

    ExecFormat::Unknown
}

pub struct CompatManager;

impl CompatManager {
    pub fn check_requirement(req: RuntimeRequirement) -> (Readiness, &'static str) {
        match req {
            RuntimeRequirement::LinuxElf64 => (Readiness::Partial, "static ELF64 subset only"),
            RuntimeRequirement::LinuxElf32 => (Readiness::Unsupported, "no IA-32 compat syscall layer"),
            RuntimeRequirement::Win32 => (Readiness::Partial, "PE64 loader/shim work in progress"),
            RuntimeRequirement::Wow64 => (Readiness::Unsupported, "no WoW64 32-bit thunk layer"),
            RuntimeRequirement::DotNetCore => (Readiness::Unsupported, "CoreCLR/JIT not ported"),
            RuntimeRequirement::DotNetFramework => (Readiness::Unsupported, "no .NET Framework CLR"),
            RuntimeRequirement::DirectX => (Readiness::Unsupported, "no DX8-12 translation layer"),
            RuntimeRequirement::Vulkan => (Readiness::Unsupported, "no Vulkan ICD or GPU driver"),
            RuntimeRequirement::OpenGl => (Readiness::Unsupported, "no OpenGL/Mesa runtime"),
            RuntimeRequirement::DosRealMode => (Readiness::Unsupported, "no real-mode/DOS emulator"),
        }
    }

    pub fn analyze(bytes: &[u8]) -> CompatProfile {
        let format = detect_executable(bytes);
        match format {
            ExecFormat::Elf64 => CompatProfile {
                format,
                readiness: Readiness::Partial,
                requirements: vec![RuntimeRequirement::LinuxElf64],
                missing_dependencies: vec![
                    "linux-dynamic-linker-ldso",
                    "linux-glibc-abi-full",
                ],
                notes: "Native ELF64 supported for HKOS binaries; Linux glibc/epoll/futex ABI incomplete.",
            },
            ExecFormat::Elf32 => CompatProfile {
                format,
                readiness: Readiness::Partial,
                requirements: vec![RuntimeRequirement::LinuxElf32],
                missing_dependencies: vec!["full-ia32-syscall-coverage", "glibc-musl-compat-depth"],
                notes: "32-bit Linux ELF loading exists; complete syscall and distribution compatibility is not qualified.",
            },
            ExecFormat::Pe32Plus => CompatProfile {
                format,
                readiness: Readiness::Partial,
                requirements: vec![RuntimeRequirement::Win32],
                missing_dependencies: vec![
                    "win32-ntdll-kernel32-full",
                    "win32-user32-gdi32-subsystem",
                ],
                notes: "64-bit Windows PE detected; Win32 API surface is not yet complete.",
            },
            ExecFormat::Pe32 => CompatProfile {
                format,
                readiness: Readiness::Partial,
                requirements: vec![RuntimeRequirement::Win32, RuntimeRequirement::Wow64],
                missing_dependencies: vec!["wow64-dispatch-depth", "full-kernelbase-ntdll-depth"],
                notes: "32-bit Windows PE loading and a native Win32 compatibility subset exist; full Wow64 is not yet qualified.",
            },
            ExecFormat::ClrManaged => CompatProfile {
                format,
                readiness: Readiness::Unsupported,
                requirements: vec![
                    RuntimeRequirement::DotNetCore,
                    RuntimeRequirement::DotNetFramework,
                ],
                missing_dependencies: vec!["clr-jit-runtime", "coreclr-hostfxr"],
                notes: "Managed .NET assembly detected; no CLR runtime is available.",
            },
            ExecFormat::DosMz | ExecFormat::DosCom => CompatProfile {
                format,
                readiness: Readiness::Unsupported,
                requirements: vec![RuntimeRequirement::DosRealMode],
                missing_dependencies: vec!["dos-realmode-emulator", "int21h-dos-api"],
                notes: "Legacy 16-bit MS-DOS image validated; real-mode execution is not supported.",
            },
            ExecFormat::Unknown => CompatProfile {
                format,
                readiness: Readiness::Unsupported,
                requirements: Vec::new(),
                missing_dependencies: vec!["unrecognized-executable-format"],
                notes: "Binary header does not match a known executable format.",
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompatAbi {
    NativeHkos,
    Win32,
    Win64,
    LinuxElf32,
    LinuxElf64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionState {
    Running,
    Exited(i32),
    Faulted { fault_code: u32 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionError {
    DuplicatePid,
    NotFound,
    CapacityExceeded,
    NotRunning,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CompatSession {
    pub pid: u32,
    pub abi: CompatAbi,
    pub state: SessionState,
    pub fault_count: u32,
}

/// Tracks simultaneous Native HKOS, Win32/64, and Linux ELF32/64 processes with
/// strict per-process crash containment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompatSessionTable {
    sessions: BTreeMap<u32, CompatSession>,
    max_sessions: usize,
}

impl CompatSessionTable {
    pub fn new(max_sessions: usize) -> Self {
        Self {
            sessions: BTreeMap::new(),
            max_sessions: max_sessions.max(1),
        }
    }

    pub fn spawn(&mut self, pid: u32, abi: CompatAbi) -> Result<&CompatSession, SessionError> {
        if self.sessions.contains_key(&pid) {
            return Err(SessionError::DuplicatePid);
        }
        if self.sessions.len() >= self.max_sessions {
            return Err(SessionError::CapacityExceeded);
        }
        self.sessions.insert(
            pid,
            CompatSession {
                pid,
                abi,
                state: SessionState::Running,
                fault_count: 0,
            },
        );
        Ok(self.sessions.get(&pid).expect("inserted"))
    }

    pub fn get(&self, pid: u32) -> Option<&CompatSession> {
        self.sessions.get(&pid)
    }

    pub fn mark_exited(&mut self, pid: u32, code: i32) -> Result<(), SessionError> {
        let s = self.sessions.get_mut(&pid).ok_or(SessionError::NotFound)?;
        if s.state != SessionState::Running {
            return Err(SessionError::NotRunning);
        }
        s.state = SessionState::Exited(code);
        Ok(())
    }

    /// Marks only `pid` as faulted, leaving all sibling sessions untouched.
    pub fn contain_fault(&mut self, pid: u32, fault_code: u32) -> Result<(), SessionError> {
        let s = self.sessions.get_mut(&pid).ok_or(SessionError::NotFound)?;
        s.state = SessionState::Faulted { fault_code };
        s.fault_count = s.fault_count.saturating_add(1);
        Ok(())
    }

    pub fn remove(&mut self, pid: u32) -> Option<CompatSession> {
        self.sessions.remove(&pid)
    }

    pub fn running_count(&self) -> usize {
        self.sessions.values().filter(|s| s.state == SessionState::Running).count()
    }

    pub fn faulted_count(&self) -> usize {
        self.sessions
            .values()
            .filter(|s| matches!(s.state, SessionState::Faulted { .. }))
            .count()
    }

    pub fn count_by_abi(&self, abi: CompatAbi) -> usize {
        self.sessions.values().filter(|s| s.abi == abi).count()
    }
}

// ---------------------------------------------------------------------------
// Lane 13: Curated Application & Package Compatibility Catalog
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackageSource {
    HkRepo,
    DebianApt,
    WindowsInstaller,
    PortableArchive,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SandboxCap {
    Network,
    FilesystemHome,
    Gpu3D,
    Audio,
    Clipboard,
    TerminalTty,
    PackageAdmin,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppProfile {
    pub id: &'static str,
    pub name: &'static str,
    pub package_source: PackageSource,
    pub abi: CompatAbi,
    pub readiness: Readiness,
    pub required_runtimes: Vec<RuntimeRequirement>,
    pub sandbox_caps: Vec<SandboxCap>,
    pub install_cmd: &'static str,
    pub launch_cmd: &'static str,
    pub update_cmd: &'static str,
}

/// Built-in curated catalog covering Linux productivity/browser apps, DirectX games,
/// and `.deb`/`.hk` package management profiles.
pub fn builtin_app_catalog() -> Vec<AppProfile> {
    vec![
        AppProfile {
            id: "mc",
            name: "Midnight Commander",
            package_source: PackageSource::DebianApt,
            abi: CompatAbi::LinuxElf64,
            readiness: Readiness::Partial,
            required_runtimes: vec![RuntimeRequirement::LinuxElf64],
            sandbox_caps: vec![SandboxCap::FilesystemHome, SandboxCap::TerminalTty],
            install_cmd: "hk install mc",
            launch_cmd: "/usr/bin/mc",
            update_cmd: "hk upgrade mc",
        },
        AppProfile {
            id: "openoffice",
            name: "Apache OpenOffice",
            package_source: PackageSource::DebianApt,
            abi: CompatAbi::LinuxElf64,
            readiness: Readiness::Partial,
            required_runtimes: vec![RuntimeRequirement::LinuxElf64],
            sandbox_caps: vec![SandboxCap::FilesystemHome, SandboxCap::Clipboard],
            install_cmd: "hk install openoffice",
            launch_cmd: "/opt/openoffice4/program/soffice",
            update_cmd: "hk upgrade openoffice",
        },
        AppProfile {
            id: "firefox",
            name: "Mozilla Firefox",
            package_source: PackageSource::DebianApt,
            abi: CompatAbi::LinuxElf64,
            readiness: Readiness::Partial,
            required_runtimes: vec![RuntimeRequirement::LinuxElf64, RuntimeRequirement::OpenGl],
            sandbox_caps: vec![
                SandboxCap::Network,
                SandboxCap::FilesystemHome,
                SandboxCap::Gpu3D,
                SandboxCap::Audio,
                SandboxCap::Clipboard,
            ],
            install_cmd: "hk install firefox",
            launch_cmd: "/usr/bin/firefox",
            update_cmd: "hk upgrade firefox",
        },
        AppProfile {
            id: "thunderbird",
            name: "Mozilla Thunderbird",
            package_source: PackageSource::DebianApt,
            abi: CompatAbi::LinuxElf64,
            readiness: Readiness::Partial,
            required_runtimes: vec![RuntimeRequirement::LinuxElf64],
            sandbox_caps: vec![
                SandboxCap::Network,
                SandboxCap::FilesystemHome,
                SandboxCap::Clipboard,
            ],
            install_cmd: "hk install thunderbird",
            launch_cmd: "/usr/bin/thunderbird",
            update_cmd: "hk upgrade thunderbird",
        },
        AppProfile {
            id: "chrome",
            name: "Google Chrome",
            package_source: PackageSource::DebianApt,
            abi: CompatAbi::LinuxElf64,
            readiness: Readiness::Partial,
            required_runtimes: vec![RuntimeRequirement::LinuxElf64, RuntimeRequirement::Vulkan],
            sandbox_caps: vec![
                SandboxCap::Network,
                SandboxCap::FilesystemHome,
                SandboxCap::Gpu3D,
                SandboxCap::Audio,
                SandboxCap::Clipboard,
            ],
            install_cmd: "hk install google-chrome-stable",
            launch_cmd: "/usr/bin/google-chrome",
            update_cmd: "hk upgrade google-chrome-stable",
        },
        AppProfile {
            id: "dx-games",
            name: "DirectX 9-12 Games",
            package_source: PackageSource::WindowsInstaller,
            abi: CompatAbi::Win64,
            readiness: Readiness::Unsupported,
            required_runtimes: vec![
                RuntimeRequirement::Win32,
                RuntimeRequirement::DirectX,
                RuntimeRequirement::Vulkan,
            ],
            sandbox_caps: vec![
                SandboxCap::FilesystemHome,
                SandboxCap::Gpu3D,
                SandboxCap::Audio,
            ],
            install_cmd: "hk compat-install --abi win64",
            launch_cmd: "hk launch --game-mode",
            update_cmd: "hk compat-update --abi win64",
        },
        AppProfile {
            id: "linux-packages",
            name: "Linux .deb/.hk Packages",
            package_source: PackageSource::HkRepo,
            abi: CompatAbi::NativeHkos,
            readiness: Readiness::Supported,
            required_runtimes: vec![RuntimeRequirement::LinuxElf64],
            sandbox_caps: vec![
                SandboxCap::Network,
                SandboxCap::FilesystemHome,
                SandboxCap::PackageAdmin,
            ],
            install_cmd: "hk install <package.deb|package.hk>",
            launch_cmd: "hk run <package>",
            update_cmd: "hk update && hk upgrade",
        },
    ]
}

/// Look up a built-in application profile by its stable identifier.
pub fn lookup_app_profile(id: &str) -> Option<AppProfile> {
    builtin_app_catalog().into_iter().find(|p| p.id == id)
}

/// Curated, license-audited free/open-source application entry for the initial user bundle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FossBundleEntry {
    pub id: &'static str,
    pub name: &'static str,
    pub license: &'static str,
    pub upstream_url: &'static str,
    pub package_source: PackageSource,
    pub install_on_first_boot: bool,
}

/// Default initial FOSS software bundle for regular users (all OSI-approved licenses).
pub fn default_initial_foss_bundle() -> Vec<FossBundleEntry> {
    vec![
        FossBundleEntry {
            id: "vlc",
            name: "VLC media player",
            license: "GPL-2.0-or-later",
            upstream_url: "https://www.videolan.org/vlc/",
            package_source: PackageSource::DebianApt,
            install_on_first_boot: true,
        },
        FossBundleEntry {
            id: "firefox",
            name: "Mozilla Firefox",
            license: "MPL-2.0",
            upstream_url: "https://www.mozilla.org/firefox/",
            package_source: PackageSource::DebianApt,
            install_on_first_boot: true,
        },
        FossBundleEntry {
            id: "thunderbird",
            name: "Mozilla Thunderbird",
            license: "MPL-2.0",
            upstream_url: "https://www.thunderbird.net/",
            package_source: PackageSource::DebianApt,
            install_on_first_boot: true,
        },
        FossBundleEntry {
            id: "openoffice",
            name: "Apache OpenOffice",
            license: "Apache-2.0",
            upstream_url: "https://www.openoffice.org/",
            package_source: PackageSource::DebianApt,
            install_on_first_boot: true,
        },
        FossBundleEntry {
            id: "mc",
            name: "Midnight Commander",
            license: "GPL-3.0-or-later",
            upstream_url: "https://midnight-commander.org/",
            package_source: PackageSource::DebianApt,
            install_on_first_boot: true,
        },
        FossBundleEntry {
            id: "gimp",
            name: "GIMP",
            license: "GPL-3.0-or-later",
            upstream_url: "https://www.gimp.org/",
            package_source: PackageSource::DebianApt,
            install_on_first_boot: true,
        },
        FossBundleEntry {
            id: "p7zip",
            name: "7-Zip / p7zip",
            license: "LGPL-2.1",
            upstream_url: "https://www.7-zip.org/",
            package_source: PackageSource::DebianApt,
            install_on_first_boot: true,
        },
        FossBundleEntry {
            id: "htop",
            name: "htop",
            license: "GPL-2.0-or-later",
            upstream_url: "https://htop.dev/",
            package_source: PackageSource::DebianApt,
            install_on_first_boot: true,
        },
    ]
}

/// Curated offline-ready developer toolchain profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DevToolProfile {
    pub id: &'static str,
    pub name: &'static str,
    pub license: &'static str,
    pub package_source: PackageSource,
    pub abi: CompatAbi,
    pub install_cmd: &'static str,
    pub launch_cmd: &'static str,
    pub offline_ready: bool,
}

/// Default developer toolchain catalog covering IDEs, VCS, compilers, and runtimes.
pub fn default_developer_toolchain_catalog() -> Vec<DevToolProfile> {
    vec![
        DevToolProfile {
            id: "vscode",
            name: "Visual Studio Code",
            license: "MIT",
            package_source: PackageSource::DebianApt,
            abi: CompatAbi::LinuxElf64,
            install_cmd: "hk install code",
            launch_cmd: "/usr/bin/code",
            offline_ready: true,
        },
        DevToolProfile {
            id: "android-studio",
            name: "Android Studio",
            license: "Apache-2.0",
            package_source: PackageSource::PortableArchive,
            abi: CompatAbi::LinuxElf64,
            install_cmd: "hk install android-studio",
            launch_cmd: "/opt/android-studio/bin/studio.sh",
            offline_ready: true,
        },
        DevToolProfile {
            id: "git",
            name: "Git",
            license: "GPL-2.0-only",
            package_source: PackageSource::DebianApt,
            abi: CompatAbi::LinuxElf64,
            install_cmd: "hk install git",
            launch_cmd: "/usr/bin/git",
            offline_ready: true,
        },
        DevToolProfile {
            id: "rust",
            name: "Rust/Cargo",
            license: "MIT OR Apache-2.0",
            package_source: PackageSource::HkRepo,
            abi: CompatAbi::LinuxElf64,
            install_cmd: "hk install rustc cargo",
            launch_cmd: "/usr/bin/cargo",
            offline_ready: true,
        },
        DevToolProfile {
            id: "python3",
            name: "Python 3",
            license: "PSF-2.0",
            package_source: PackageSource::DebianApt,
            abi: CompatAbi::LinuxElf64,
            install_cmd: "hk install python3",
            launch_cmd: "/usr/bin/python3",
            offline_ready: true,
        },
        DevToolProfile {
            id: "nodejs",
            name: "Node.js",
            license: "MIT",
            package_source: PackageSource::DebianApt,
            abi: CompatAbi::LinuxElf64,
            install_cmd: "hk install nodejs",
            launch_cmd: "/usr/bin/node",
            offline_ready: true,
        },
        DevToolProfile {
            id: "go",
            name: "Go",
            license: "BSD-3-Clause",
            package_source: PackageSource::PortableArchive,
            abi: CompatAbi::LinuxElf64,
            install_cmd: "hk install golang",
            launch_cmd: "/usr/local/go/bin/go",
            offline_ready: true,
        },
        DevToolProfile {
            id: "dotnet-sdk",
            name: ".NET SDK",
            license: "MIT",
            package_source: PackageSource::DebianApt,
            abi: CompatAbi::LinuxElf64,
            install_cmd: "hk install dotnet-sdk-8.0",
            launch_cmd: "/usr/bin/dotnet",
            offline_ready: true,
        },
        DevToolProfile {
            id: "openjdk",
            name: "OpenJDK",
            license: "GPL-2.0-with-classpath-exception",
            package_source: PackageSource::DebianApt,
            abi: CompatAbi::LinuxElf64,
            install_cmd: "hk install openjdk-21-jdk",
            launch_cmd: "/usr/bin/java",
            offline_ready: true,
        },
        DevToolProfile {
            id: "clang-gcc",
            name: "Clang/GCC",
            license: "Apache-2.0 WITH LLVM-exception",
            package_source: PackageSource::DebianApt,
            abi: CompatAbi::LinuxElf64,
            install_cmd: "hk install clang gcc",
            launch_cmd: "/usr/bin/clang",
            offline_ready: true,
        },
    ]
}

/// Verifies every entry in `default_initial_foss_bundle()` has a valid OSI license,
/// supported package source, and installable offline metadata.
pub fn verify_offline_bundle_ready() -> Result<usize, &'static str> {
    const VALID_LICENSES: &[&str] = &[
        "GPL-2.0-or-later",
        "GPL-3.0-or-later",
        "MPL-2.0",
        "Apache-2.0",
        "LGPL-2.1",
        "MIT",
        "BSD-3-Clause",
    ];
    let bundle = default_initial_foss_bundle();
    if bundle.is_empty() {
        return Err("empty offline bundle");
    }
    let mut seen = alloc::collections::BTreeSet::new();
    let mut count: usize = 0;
    for entry in &bundle {
        if entry.id.is_empty() || entry.name.is_empty() {
            return Err("missing bundle identity");
        }
        if !seen.insert(entry.id) {
            return Err("duplicate bundle id");
        }
        if !VALID_LICENSES.contains(&entry.license) {
            return Err("invalid or unaudited license");
        }
        if !entry.upstream_url.starts_with("https://") {
            return Err("invalid upstream url");
        }
        if !matches!(
            entry.package_source,
            PackageSource::HkRepo | PackageSource::DebianApt | PackageSource::PortableArchive
        ) {
            return Err("unsupported offline package source");
        }
        if !entry.install_on_first_boot {
            return Err("entry not marked installable offline");
        }
        count = count.checked_add(1).ok_or("bundle count overflow")?;
    }
    Ok(count)
}

// ============================================================================
// HKUX-04-19: App-Specific Shell Interop Capabilities & Generic Fallback
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ShellInteropAction {
    TaskbarProgress,
    Notifications,
    JumpRecentList,
    CustomIcon,
    FileAssociations,
    GenericWindowMenu,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShellInteropCaps {
    pub abi: CompatAbi,
    pub taskbar_progress: bool,
    pub notifications: bool,
    pub jump_recent_list: bool,
    pub custom_icon: bool,
    pub file_associations: bool,
    pub uses_generic_fallback: bool,
}

impl ShellInteropCaps {
    pub const fn for_abi(abi: CompatAbi) -> Self {
        match abi {
            CompatAbi::NativeHkos => Self {
                abi,
                taskbar_progress: true,
                notifications: true,
                jump_recent_list: true,
                custom_icon: true,
                file_associations: true,
                uses_generic_fallback: false,
            },
            CompatAbi::Win64 | CompatAbi::Win32 | CompatAbi::LinuxElf64 | CompatAbi::LinuxElf32 => Self {
                abi,
                taskbar_progress: false,
                notifications: true,
                jump_recent_list: false,
                custom_icon: true,
                file_associations: true,
                uses_generic_fallback: true,
            },
        }
    }

    /// Honest action capability check so inert/unsupported shell menu items are never shown.
    pub const fn is_action_supported(&self, action: ShellInteropAction) -> bool {
        match action {
            ShellInteropAction::TaskbarProgress => self.taskbar_progress,
            ShellInteropAction::Notifications => self.notifications,
            ShellInteropAction::JumpRecentList => self.jump_recent_list,
            ShellInteropAction::CustomIcon => self.custom_icon,
            ShellInteropAction::FileAssociations => self.file_associations,
            ShellInteropAction::GenericWindowMenu => true,
        }
    }

    /// Filter requested shell actions to only those honestly supported by this app/ABI.
    pub fn visible_menu_actions(&self, requested: &[ShellInteropAction]) -> Vec<ShellInteropAction> {
        requested.iter().copied().filter(|&a| self.is_action_supported(a)).collect()
    }
}

/// Per-app shell interop registry with automatic generic-shell fallback (`HKUX-04-19`).
#[derive(Debug, Default, Clone)]
pub struct ShellInteropRegistry {
    overrides: alloc::collections::BTreeMap<alloc::string::String, ShellInteropCaps>,
}

impl ShellInteropRegistry {
    pub fn new() -> Self { Self::default() }

    pub fn register_override(&mut self, app_id: &str, caps: ShellInteropCaps) {
        self.overrides.insert(alloc::string::String::from(app_id), caps);
    }

    pub fn resolve(&self, app_id: &str, abi: CompatAbi) -> ShellInteropCaps {
        self.overrides.get(app_id).copied().unwrap_or_else(|| ShellInteropCaps::for_abi(abi))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_pe(opt_magic: u16, clr: bool) -> Vec<u8> {
        let mut buf = vec![0u8; 512];
        buf[0..2].copy_from_slice(b"MZ");
        let pe_off: u32 = 0x80;
        buf[0x3C..0x40].copy_from_slice(&pe_off.to_le_bytes());
        let p = pe_off as usize;
        buf[p..p + 4].copy_from_slice(b"PE\0\0");
        let opt = p + 24;
        buf[opt..opt + 2].copy_from_slice(&opt_magic.to_le_bytes());
        if clr {
            let (cnt_rel, clr_rel) = if opt_magic == 0x010b { (92, 208) } else { (108, 224) };
            buf[opt + cnt_rel..opt + cnt_rel + 4].copy_from_slice(&16u32.to_le_bytes());
            buf[opt + clr_rel..opt + clr_rel + 4].copy_from_slice(&0x2000u32.to_le_bytes());
            buf[opt + clr_rel + 4..opt + clr_rel + 8].copy_from_slice(&72u32.to_le_bytes());
        }
        buf
    }

    fn make_mz() -> Vec<u8> {
        let mut buf = vec![0u8; 64];
        buf[0..2].copy_from_slice(b"MZ");
        buf[2..4].copy_from_slice(&64u16.to_le_bytes()); // bytes_in_last_page
        buf[4..6].copy_from_slice(&1u16.to_le_bytes());  // pages_in_file
        buf[6..8].copy_from_slice(&1u16.to_le_bytes());  // relocations
        buf[8..10].copy_from_slice(&2u16.to_le_bytes()); // header_paragraphs = 32 bytes
        buf[24..26].copy_from_slice(&28u16.to_le_bytes()); // reloc_table_offset
        buf
    }

    #[test]
    fn detects_pe_and_clr_formats() {
        assert_eq!(detect_executable(&make_pe(0x010b, false)), ExecFormat::Pe32);
        assert_eq!(detect_executable(&make_pe(0x020b, false)), ExecFormat::Pe32Plus);
        assert_eq!(detect_executable(&make_pe(0x010b, true)), ExecFormat::ClrManaged);
        assert_eq!(detect_executable(&make_pe(0x020b, true)), ExecFormat::ClrManaged);
    }

    #[test]
    fn detects_elf_dos_and_unknown() {
        assert_eq!(detect_executable(b"\x7FELF\x01\x01\x01\x00"), ExecFormat::Elf32);
        assert_eq!(detect_executable(b"\x7FELF\x02\x01\x01\x00"), ExecFormat::Elf64);
        assert_eq!(detect_executable(&make_mz()), ExecFormat::DosMz);
        assert_eq!(detect_executable(&[0xB4, 0x09, 0xCD, 0x21, 0xC3]), ExecFormat::DosCom);
        assert_eq!(detect_executable(b"NOT_A_BIN"), ExecFormat::Unknown);
    }

    #[test]
    fn validates_mz_header_bounds() {
        let hdr = parse_mz_header(&make_mz()).expect("valid MZ");
        assert_eq!(hdr.image_size, 64);
        assert_eq!(hdr.header_size, 32);
        assert_eq!(hdr.payload_size(), Some(32));

        assert_eq!(parse_mz_header(b"MZ"), Err(MzError::TooShort));
        assert_eq!(parse_mz_header(&[0u8; 32]), Err(MzError::BadMagic));

        let mut bad_pages = make_mz();
        bad_pages[4..6].copy_from_slice(&0u16.to_le_bytes());
        assert_eq!(parse_mz_header(&bad_pages), Err(MzError::InvalidSize));

        let mut bad_reloc = make_mz();
        bad_reloc[6..8].copy_from_slice(&4u16.to_le_bytes());
        assert_eq!(parse_mz_header(&bad_reloc), Err(MzError::InvalidRelocations));
    }

    #[test]
    fn compat_manager_reports_honest_diagnostics() {
        let elf64 = CompatManager::analyze(b"\x7FELF\x02\x01\x01\x00");
        assert_eq!(elf64.readiness, Readiness::Partial);
        assert_eq!(elf64.requirements, vec![RuntimeRequirement::LinuxElf64]);
        assert!(!elf64.missing_dependencies.is_empty());

        let pe32 = CompatManager::analyze(&make_pe(0x010b, false));
        assert_eq!(pe32.readiness, Readiness::Partial);
        assert!(pe32.requirements.contains(&RuntimeRequirement::Wow64));

        let elf32 = CompatManager::analyze(b"\x7FELF\x01\x01\x01\x00");
        assert_eq!(elf32.readiness, Readiness::Partial);
        assert!(elf32.requirements.contains(&RuntimeRequirement::LinuxElf32));

        let mz = CompatManager::analyze(&make_mz());
        assert_eq!(mz.format, ExecFormat::DosMz);
        assert_eq!(mz.readiness, Readiness::Unsupported);
        assert_eq!(mz.requirements, vec![RuntimeRequirement::DosRealMode]);

        let (dx_state, _) = CompatManager::check_requirement(RuntimeRequirement::DirectX);
        assert_eq!(dx_state, Readiness::Unsupported);
    }

    #[test]
    fn compat_session_table_tracks_mixed_abis_and_contains_faults() {
        let mut tbl = CompatSessionTable::new(8);
        tbl.spawn(1, CompatAbi::NativeHkos).unwrap();
        tbl.spawn(2, CompatAbi::Win32).unwrap();
        tbl.spawn(3, CompatAbi::Win64).unwrap();
        tbl.spawn(4, CompatAbi::LinuxElf32).unwrap();
        tbl.spawn(5, CompatAbi::LinuxElf64).unwrap();
        assert_eq!(tbl.spawn(3, CompatAbi::Win64), Err(SessionError::DuplicatePid));
        assert_eq!(tbl.running_count(), 5);
        assert_eq!(tbl.count_by_abi(CompatAbi::Win64), 1);

        // Faulting Win32 app (pid 2) must not affect any sibling process.
        tbl.contain_fault(2, 0xC000_0005).unwrap();
        assert_eq!(
            tbl.get(2).unwrap().state,
            SessionState::Faulted { fault_code: 0xC000_0005 }
        );
        assert_eq!(tbl.get(2).unwrap().fault_count, 1);
        assert_eq!(tbl.faulted_count(), 1);
        assert_eq!(tbl.running_count(), 4);
        assert_eq!(tbl.get(1).unwrap().state, SessionState::Running);
        assert_eq!(tbl.get(3).unwrap().state, SessionState::Running);
        assert_eq!(tbl.get(4).unwrap().state, SessionState::Running);
        assert_eq!(tbl.get(5).unwrap().state, SessionState::Running);

        // Clean exit on LinuxElf64 sibling succeeds independently.
        tbl.mark_exited(5, 0).unwrap();
        assert_eq!(tbl.get(5).unwrap().state, SessionState::Exited(0));
        assert_eq!(tbl.mark_exited(2, 1), Err(SessionError::NotRunning));
        assert_eq!(tbl.running_count(), 3);
    }

    #[test]
    fn builtin_app_catalog_covers_curated_apps_and_packages() {
        let catalog = builtin_app_catalog();
        assert_eq!(catalog.len(), 7);

        for id in [
            "mc",
            "openoffice",
            "firefox",
            "thunderbird",
            "chrome",
            "dx-games",
            "linux-packages",
        ] {
            let p = lookup_app_profile(id).expect("expected curated profile");
            assert!(!p.name.is_empty());
            assert!(!p.install_cmd.is_empty());
            assert!(!p.launch_cmd.is_empty());
            assert!(!p.update_cmd.is_empty());
            assert!(!p.required_runtimes.is_empty());
            assert!(!p.sandbox_caps.is_empty());
        }

        let mc = lookup_app_profile("mc").unwrap();
        assert_eq!(mc.abi, CompatAbi::LinuxElf64);
        assert!(mc.sandbox_caps.contains(&SandboxCap::TerminalTty));

        let dx = lookup_app_profile("dx-games").unwrap();
        assert_eq!(dx.abi, CompatAbi::Win64);
        assert!(dx.required_runtimes.contains(&RuntimeRequirement::DirectX));
        assert!(dx.required_runtimes.contains(&RuntimeRequirement::Vulkan));

        let pkgs = lookup_app_profile("linux-packages").unwrap();
        assert_eq!(pkgs.package_source, PackageSource::HkRepo);
        assert_eq!(pkgs.readiness, Readiness::Supported);
        assert!(lookup_app_profile("nonexistent-app").is_none());
    }

    #[test]
    fn default_initial_foss_bundle_is_license_audited_and_complete() {
        let bundle = default_initial_foss_bundle();
        assert_eq!(bundle.len(), 8);

        let osi_licenses = [
            "GPL-2.0-or-later",
            "GPL-3.0-or-later",
            "MPL-2.0",
            "Apache-2.0",
            "LGPL-2.1",
        ];
        let mut seen = alloc::collections::BTreeSet::new();
        for entry in &bundle {
            assert!(!entry.id.is_empty());
            assert!(seen.insert(entry.id), "duplicate bundle id: {}", entry.id);
            assert!(!entry.name.is_empty());
            assert!(!entry.license.is_empty());
            assert!(
                osi_licenses.contains(&entry.license),
                "unexpected non-OSI license {} for {}",
                entry.license,
                entry.id
            );
            assert!(entry.upstream_url.starts_with("https://"));
            assert!(matches!(
                entry.package_source,
                PackageSource::HkRepo
                    | PackageSource::DebianApt
                    | PackageSource::WindowsInstaller
                    | PackageSource::PortableArchive
            ));
            assert!(entry.install_on_first_boot);
        }

        for (id, lic) in [
            ("vlc", "GPL-2.0-or-later"),
            ("firefox", "MPL-2.0"),
            ("thunderbird", "MPL-2.0"),
            ("openoffice", "Apache-2.0"),
            ("mc", "GPL-3.0-or-later"),
            ("gimp", "GPL-3.0-or-later"),
            ("p7zip", "LGPL-2.1"),
            ("htop", "GPL-2.0-or-later"),
        ] {
            let e = bundle.iter().find(|e| e.id == id).expect("missing bundle entry");
            assert_eq!(e.license, lic);
        }
    }

    #[test]
    fn default_developer_toolchain_catalog_covers_all_required_tools() {
        let tools = default_developer_toolchain_catalog();
        assert_eq!(tools.len(), 10);

        let expected = [
            "vscode",
            "android-studio",
            "git",
            "rust",
            "python3",
            "nodejs",
            "go",
            "dotnet-sdk",
            "openjdk",
            "clang-gcc",
        ];
        let mut seen = alloc::collections::BTreeSet::new();
        for t in &tools {
            assert!(!t.id.is_empty());
            assert!(seen.insert(t.id), "duplicate devtool id: {}", t.id);
            assert!(!t.name.is_empty());
            assert!(!t.license.is_empty());
            assert!(!t.install_cmd.is_empty());
            assert!(!t.launch_cmd.is_empty());
            assert!(t.offline_ready);
        }
        for id in expected {
            assert!(
                tools.iter().any(|t| t.id == id),
                "missing developer tool: {}",
                id
            );
        }
    }

    #[test]
    fn verify_offline_bundle_ready_passes_for_default_bundle() {
        let count = verify_offline_bundle_ready().expect("default FOSS bundle must be offline-ready");
        assert_eq!(count, default_initial_foss_bundle().len());
        assert_eq!(count, 8);
    }

    #[test]
    fn hkux_04_19_shell_interop_caps_and_honest_menu_filtering() {
        let mut reg = ShellInteropRegistry::new();
        let all = [
            ShellInteropAction::TaskbarProgress,
            ShellInteropAction::Notifications,
            ShellInteropAction::JumpRecentList,
            ShellInteropAction::CustomIcon,
            ShellInteropAction::FileAssociations,
            ShellInteropAction::GenericWindowMenu,
        ];

        // Unknown Windows PE32 app falls back to generic shell capabilities without inert progress/jump items.
        let pe = reg.resolve("unknown.win32.app", CompatAbi::Win32);
        assert!(pe.uses_generic_fallback);
        assert!(!pe.is_action_supported(ShellInteropAction::TaskbarProgress));
        assert!(!pe.is_action_supported(ShellInteropAction::JumpRecentList));
        assert!(pe.is_action_supported(ShellInteropAction::GenericWindowMenu));
        let pe_menu = pe.visible_menu_actions(&all);
        assert!(!pe_menu.contains(&ShellInteropAction::TaskbarProgress));
        assert!(pe_menu.contains(&ShellInteropAction::Notifications));
        assert!(pe_menu.contains(&ShellInteropAction::GenericWindowMenu));

        // Linux ELF32 app uses generic fallback without inert jump lists.
        let elf32 = reg.resolve("legacy.elf32", CompatAbi::LinuxElf32);
        assert!(elf32.uses_generic_fallback);
        assert!(!elf32.is_action_supported(ShellInteropAction::JumpRecentList));

        // Native app supports full shell interop.
        let nat = reg.resolve("hkos.explorer", CompatAbi::NativeHkos);
        assert!(!nat.uses_generic_fallback);
        assert_eq!(nat.visible_menu_actions(&all).len(), all.len());

        // App-specific override enables taskbar progress for a qualified Win64 app.
        let mut custom = ShellInteropCaps::for_abi(CompatAbi::Win64);
        custom.taskbar_progress = true;
        reg.register_override("qualified.archiver", custom);
        assert!(reg.resolve("qualified.archiver", CompatAbi::Win64).is_action_supported(ShellInteropAction::TaskbarProgress));
    }
}
