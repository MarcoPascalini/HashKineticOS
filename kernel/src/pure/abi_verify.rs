// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! `#![no_std]` ABI layout verification structs for Win64, Win32, Linux x86-64, and Linux i386.
//! Host unit tests assert exact `core::mem::size_of` and `core::mem::offset_of!` invariants.

/// Windows `FILETIME` (two 32-bit halves; 4-byte aligned).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FileTime {
    pub dw_low_date_time: u32,
    pub dw_high_date_time: u32,
}

/// Windows x64 `OVERLAPPED` (32 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Overlapped64 {
    pub internal: u64,
    pub internal_high: u64,
    pub offset: u32,
    pub offset_high: u32,
    pub h_event: u64,
}

/// Windows x64 `EXCEPTION_RECORD64` (152 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExceptionRecord64 {
    pub exception_code: u32,
    pub exception_flags: u32,
    pub exception_record: u64,
    pub exception_address: u64,
    pub number_parameters: u32,
    pub unused_alignment: u32,
    pub exception_information: [u64; 15],
}

/// Windows `WIN32_FILE_ATTRIBUTE_DATA` (36 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Win32FileAttributeData {
    pub dw_file_attributes: u32,
    pub ft_creation_time: FileTime,
    pub ft_last_access_time: FileTime,
    pub ft_last_write_time: FileTime,
    pub n_file_size_high: u32,
    pub n_file_size_low: u32,
}

/// Windows x64 `SYSTEM_INFO` (48 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SystemInfo64 {
    pub w_processor_architecture: u16,
    pub w_reserved: u16,
    pub dw_page_size: u32,
    pub lp_minimum_application_address: u64,
    pub lp_maximum_application_address: u64,
    pub dw_active_processor_mask: u64,
    pub dw_number_of_processors: u32,
    pub dw_processor_type: u32,
    pub dw_allocation_granularity: u32,
    pub w_processor_level: u16,
    pub w_processor_revision: u16,
}

/// Windows x86 (Win32) `TEB` header up through `LastErrorValue` (56 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Teb32Header {
    pub nt_tib: [u32; 7],
    pub environment_pointer: u32,
    pub client_id_process: u32,
    pub client_id_thread: u32,
    pub active_rpc_handle: u32,
    pub thread_local_storage_pointer: u32,
    pub peb: u32,
    pub last_error: u32,
}

/// Windows x86 (Win32) `SYSTEM_INFO` (36 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SystemInfo32 {
    pub w_processor_architecture: u16,
    pub w_reserved: u16,
    pub dw_page_size: u32,
    pub lp_minimum_application_address: u32,
    pub lp_maximum_application_address: u32,
    pub dw_active_processor_mask: u32,
    pub dw_number_of_processors: u32,
    pub dw_processor_type: u32,
    pub dw_allocation_granularity: u32,
    pub w_processor_level: u16,
    pub w_processor_revision: u16,
}

/// Windows x86 (Win32) `OVERLAPPED` (20 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Overlapped32 {
    pub internal: u32,
    pub internal_high: u32,
    pub offset: u32,
    pub offset_high: u32,
    pub h_event: u32,
}

/// Linux x86-64 `struct timespec` (16 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Timespec64 {
    pub tv_sec: i64,
    pub tv_nsec: i64,
}

/// Linux x86-64 `struct stat` (144 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LinuxStat64 {
    pub st_dev: u64,
    pub st_ino: u64,
    pub st_nlink: u64,
    pub st_mode: u32,
    pub st_uid: u32,
    pub st_gid: u32,
    pub pad0: u32,
    pub st_rdev: u64,
    pub st_size: i64,
    pub st_blksize: i64,
    pub st_blocks: i64,
    pub st_atim: Timespec64,
    pub st_mtim: Timespec64,
    pub st_ctim: Timespec64,
    pub glibc_reserved: [i64; 3],
}

/// Linux `struct statx_timestamp` (16 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StatxTimestamp {
    pub tv_sec: i64,
    pub tv_nsec: u32,
    pub reserved: i32,
}

/// Linux `struct statx` (256 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LinuxStatx {
    pub stx_mask: u32,
    pub stx_blksize: u32,
    pub stx_attributes: u64,
    pub stx_nlink: u32,
    pub stx_uid: u32,
    pub stx_gid: u32,
    pub stx_mode: u16,
    pub spare0: [u16; 1],
    pub stx_ino: u64,
    pub stx_size: u64,
    pub stx_blocks: u64,
    pub stx_attributes_mask: u64,
    pub stx_atime: StatxTimestamp,
    pub stx_btime: StatxTimestamp,
    pub stx_ctime: StatxTimestamp,
    pub stx_mtime: StatxTimestamp,
    pub stx_rdev_major: u32,
    pub stx_rdev_minor: u32,
    pub stx_dev_major: u32,
    pub stx_dev_minor: u32,
    pub stx_mnt_id: u64,
    pub stx_dio_mem_align: u32,
    pub stx_dio_offset_align: u32,
    pub spare3: [u64; 12],
}

/// Linux x86-64 `struct cmsghdr` (16 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Cmsghdr64 {
    pub cmsg_len: u64,
    pub cmsg_level: i32,
    pub cmsg_type: i32,
}

/// Linux x86-64 `struct msghdr` (56 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Msghdr64 {
    pub msg_name: u64,
    pub msg_namelen: u32,
    pub pad0: u32,
    pub msg_iov: u64,
    pub msg_iovlen: u64,
    pub msg_control: u64,
    pub msg_controllen: u64,
    pub msg_flags: i32,
    pub pad1: i32,
}

/// Linux i386 `struct stat64` (96 bytes).
/// Uses `[u32; 2]` for 64-bit fields because i386 SysV ABI aligns `long long` to 4 bytes.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LinuxI386Stat64 {
    pub st_dev: [u32; 2],
    pub pad0: [u8; 4],
    pub __st_ino: u32,
    pub st_mode: u32,
    pub st_nlink: u32,
    pub st_uid: u32,
    pub st_gid: u32,
    pub st_rdev: [u32; 2],
    pub pad3: [u8; 4],
    pub st_size: [u32; 2],
    pub st_blksize: u32,
    pub st_blocks: [u32; 2],
    pub st_atime: u32,
    pub st_atime_nsec: u32,
    pub st_mtime: u32,
    pub st_mtime_nsec: u32,
    pub st_ctime: u32,
    pub st_ctime_nsec: u32,
    pub st_ino: [u32; 2],
}

/// Linux i386 `struct timespec` / `old_timespec32` (8 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Timespec32 {
    pub tv_sec: i32,
    pub tv_nsec: i32,
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::mem::{offset_of, size_of};

    #[test]
    fn win64_layouts() {
        assert_eq!(size_of::<Overlapped64>(), 32);
        assert_eq!(offset_of!(Overlapped64, internal), 0x00);
        assert_eq!(offset_of!(Overlapped64, internal_high), 0x08);
        assert_eq!(offset_of!(Overlapped64, offset), 0x10);
        assert_eq!(offset_of!(Overlapped64, offset_high), 0x14);
        assert_eq!(offset_of!(Overlapped64, h_event), 0x18);

        assert_eq!(size_of::<ExceptionRecord64>(), 152);
        assert_eq!(offset_of!(ExceptionRecord64, exception_code), 0x00);
        assert_eq!(offset_of!(ExceptionRecord64, exception_flags), 0x04);
        assert_eq!(offset_of!(ExceptionRecord64, exception_record), 0x08);
        assert_eq!(offset_of!(ExceptionRecord64, exception_address), 0x10);
        assert_eq!(offset_of!(ExceptionRecord64, number_parameters), 0x18);
        assert_eq!(offset_of!(ExceptionRecord64, exception_information), 0x20);

        assert_eq!(size_of::<Win32FileAttributeData>(), 36);
        assert_eq!(offset_of!(Win32FileAttributeData, dw_file_attributes), 0x00);
        assert_eq!(offset_of!(Win32FileAttributeData, ft_creation_time), 0x04);
        assert_eq!(offset_of!(Win32FileAttributeData, ft_last_access_time), 0x0c);
        assert_eq!(offset_of!(Win32FileAttributeData, ft_last_write_time), 0x14);
        assert_eq!(offset_of!(Win32FileAttributeData, n_file_size_high), 0x1c);
        assert_eq!(offset_of!(Win32FileAttributeData, n_file_size_low), 0x20);

        assert_eq!(size_of::<SystemInfo64>(), 48);
        assert_eq!(offset_of!(SystemInfo64, w_processor_architecture), 0x00);
        assert_eq!(offset_of!(SystemInfo64, dw_page_size), 0x04);
        assert_eq!(offset_of!(SystemInfo64, lp_minimum_application_address), 0x08);
        assert_eq!(offset_of!(SystemInfo64, lp_maximum_application_address), 0x10);
        assert_eq!(offset_of!(SystemInfo64, dw_active_processor_mask), 0x18);
        assert_eq!(offset_of!(SystemInfo64, dw_number_of_processors), 0x20);
        assert_eq!(offset_of!(SystemInfo64, dw_allocation_granularity), 0x28);
        assert_eq!(offset_of!(SystemInfo64, w_processor_level), 0x2c);
        assert_eq!(offset_of!(SystemInfo64, w_processor_revision), 0x2e);
    }

    #[test]
    fn win32_layouts() {
        assert_eq!(offset_of!(Teb32Header, client_id_process), 0x20);
        assert_eq!(offset_of!(Teb32Header, client_id_thread), 0x24);
        assert_eq!(offset_of!(Teb32Header, peb), 0x30);
        assert_eq!(offset_of!(Teb32Header, last_error), 0x34);

        assert_eq!(size_of::<SystemInfo32>(), 36);
        assert_eq!(offset_of!(SystemInfo32, w_processor_architecture), 0x00);
        assert_eq!(offset_of!(SystemInfo32, dw_page_size), 0x04);
        assert_eq!(offset_of!(SystemInfo32, lp_minimum_application_address), 0x08);
        assert_eq!(offset_of!(SystemInfo32, lp_maximum_application_address), 0x0c);
        assert_eq!(offset_of!(SystemInfo32, dw_active_processor_mask), 0x10);
        assert_eq!(offset_of!(SystemInfo32, dw_number_of_processors), 0x14);
        assert_eq!(offset_of!(SystemInfo32, dw_allocation_granularity), 0x1c);
        assert_eq!(offset_of!(SystemInfo32, w_processor_level), 0x20);
        assert_eq!(offset_of!(SystemInfo32, w_processor_revision), 0x22);

        assert_eq!(size_of::<Overlapped32>(), 20);
        assert_eq!(offset_of!(Overlapped32, internal), 0x00);
        assert_eq!(offset_of!(Overlapped32, internal_high), 0x04);
        assert_eq!(offset_of!(Overlapped32, offset), 0x08);
        assert_eq!(offset_of!(Overlapped32, offset_high), 0x0c);
        assert_eq!(offset_of!(Overlapped32, h_event), 0x10);
    }

    #[test]
    fn linux_x86_64_layouts() {
        assert_eq!(size_of::<LinuxStat64>(), 144);
        assert_eq!(offset_of!(LinuxStat64, st_dev), 0x00);
        assert_eq!(offset_of!(LinuxStat64, st_ino), 0x08);
        assert_eq!(offset_of!(LinuxStat64, st_nlink), 0x10);
        assert_eq!(offset_of!(LinuxStat64, st_mode), 0x18);
        assert_eq!(offset_of!(LinuxStat64, st_uid), 0x1c);
        assert_eq!(offset_of!(LinuxStat64, st_gid), 0x20);
        assert_eq!(offset_of!(LinuxStat64, st_rdev), 0x28);
        assert_eq!(offset_of!(LinuxStat64, st_size), 0x30);
        assert_eq!(offset_of!(LinuxStat64, st_blksize), 0x38);
        assert_eq!(offset_of!(LinuxStat64, st_blocks), 0x40);
        assert_eq!(offset_of!(LinuxStat64, st_atim), 0x48);
        assert_eq!(offset_of!(LinuxStat64, st_mtim), 0x58);
        assert_eq!(offset_of!(LinuxStat64, st_ctim), 0x68);
        assert_eq!(offset_of!(LinuxStat64, glibc_reserved), 0x78);

        assert_eq!(size_of::<LinuxStatx>(), 256);
        assert_eq!(offset_of!(LinuxStatx, stx_mask), 0x00);
        assert_eq!(offset_of!(LinuxStatx, stx_blksize), 0x04);
        assert_eq!(offset_of!(LinuxStatx, stx_attributes), 0x08);
        assert_eq!(offset_of!(LinuxStatx, stx_nlink), 0x10);
        assert_eq!(offset_of!(LinuxStatx, stx_mode), 0x1c);
        assert_eq!(offset_of!(LinuxStatx, stx_ino), 0x20);
        assert_eq!(offset_of!(LinuxStatx, stx_size), 0x28);
        assert_eq!(offset_of!(LinuxStatx, stx_blocks), 0x30);
        assert_eq!(offset_of!(LinuxStatx, stx_atime), 0x40);
        assert_eq!(offset_of!(LinuxStatx, stx_btime), 0x50);
        assert_eq!(offset_of!(LinuxStatx, stx_ctime), 0x60);
        assert_eq!(offset_of!(LinuxStatx, stx_mtime), 0x70);
        assert_eq!(offset_of!(LinuxStatx, stx_rdev_major), 0x80);
        assert_eq!(offset_of!(LinuxStatx, stx_dev_major), 0x88);
        assert_eq!(offset_of!(LinuxStatx, stx_mnt_id), 0x90);
        assert_eq!(offset_of!(LinuxStatx, spare3), 0xa0);

        assert_eq!(size_of::<Cmsghdr64>(), 16);
        assert_eq!(offset_of!(Cmsghdr64, cmsg_len), 0x00);
        assert_eq!(offset_of!(Cmsghdr64, cmsg_level), 0x08);
        assert_eq!(offset_of!(Cmsghdr64, cmsg_type), 0x0c);

        assert_eq!(size_of::<Msghdr64>(), 56);
        assert_eq!(offset_of!(Msghdr64, msg_name), 0x00);
        assert_eq!(offset_of!(Msghdr64, msg_namelen), 0x08);
        assert_eq!(offset_of!(Msghdr64, msg_iov), 0x10);
        assert_eq!(offset_of!(Msghdr64, msg_iovlen), 0x18);
        assert_eq!(offset_of!(Msghdr64, msg_control), 0x20);
        assert_eq!(offset_of!(Msghdr64, msg_controllen), 0x28);
        assert_eq!(offset_of!(Msghdr64, msg_flags), 0x30);
    }

    #[test]
    fn linux_i386_layouts() {
        assert_eq!(size_of::<LinuxI386Stat64>(), 96);
        assert_eq!(offset_of!(LinuxI386Stat64, st_dev), 0x00);
        assert_eq!(offset_of!(LinuxI386Stat64, __st_ino), 0x0c);
        assert_eq!(offset_of!(LinuxI386Stat64, st_mode), 0x10);
        assert_eq!(offset_of!(LinuxI386Stat64, st_nlink), 0x14);
        assert_eq!(offset_of!(LinuxI386Stat64, st_uid), 0x18);
        assert_eq!(offset_of!(LinuxI386Stat64, st_gid), 0x1c);
        assert_eq!(offset_of!(LinuxI386Stat64, st_rdev), 0x20);
        assert_eq!(offset_of!(LinuxI386Stat64, st_size), 0x2c);
        assert_eq!(offset_of!(LinuxI386Stat64, st_blksize), 0x34);
        assert_eq!(offset_of!(LinuxI386Stat64, st_blocks), 0x38);
        assert_eq!(offset_of!(LinuxI386Stat64, st_atime), 0x40);
        assert_eq!(offset_of!(LinuxI386Stat64, st_mtime), 0x48);
        assert_eq!(offset_of!(LinuxI386Stat64, st_ctime), 0x50);
        assert_eq!(offset_of!(LinuxI386Stat64, st_ino), 0x58);

        assert_eq!(size_of::<Timespec32>(), 8);
        assert_eq!(offset_of!(Timespec32, tv_sec), 0x00);
        assert_eq!(offset_of!(Timespec32, tv_nsec), 0x04);
    }
}
