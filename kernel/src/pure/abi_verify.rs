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

/// Sentinel value terminating a Win32 SEH `EXCEPTION_REGISTRATION_RECORD` chain.
pub const EXCEPTION_CHAIN_END_32: u32 = 0xFFFF_FFFF;

/// Windows x86 (Win32) SEH `EXCEPTION_REGISTRATION_RECORD` (8 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ExceptionRegistrationRecord32 {
    pub next: u32,
    pub handler: u32,
}

/// COM `IUnknown` vtable for Win64 (3 slots, 24 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct IUnknownVtbl64 {
    pub query_interface: u64,
    pub add_ref: u64,
    pub release: u64,
}

/// COM `IUnknown` vtable for Win32 (3 slots, 12 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct IUnknownVtbl32 {
    pub query_interface: u32,
    pub add_ref: u32,
    pub release: u32,
}

/// COM `IStream` vtable for Win64 (14 slots, 112 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct IStreamVtbl64 {
    pub query_interface: u64,
    pub add_ref: u64,
    pub release: u64,
    pub read: u64,
    pub write: u64,
    pub seek: u64,
    pub set_size: u64,
    pub copy_to: u64,
    pub commit: u64,
    pub revert: u64,
    pub lock_region: u64,
    pub unlock_region: u64,
    pub stat: u64,
    pub clone: u64,
}

/// COM `IStream` vtable for Win32 (14 slots, 56 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct IStreamVtbl32 {
    pub query_interface: u32,
    pub add_ref: u32,
    pub release: u32,
    pub read: u32,
    pub write: u32,
    pub seek: u32,
    pub set_size: u32,
    pub copy_to: u32,
    pub commit: u32,
    pub revert: u32,
    pub lock_region: u32,
    pub unlock_region: u32,
    pub stat: u32,
    pub clone: u32,
}

/// COM `IDispatch` vtable for Win64 (7 slots, 56 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct IDispatchVtbl64 {
    pub query_interface: u64,
    pub add_ref: u64,
    pub release: u64,
    pub get_type_info_count: u64,
    pub get_type_info: u64,
    pub get_ids_of_names: u64,
    pub invoke: u64,
}

/// COM `IDispatch` vtable for Win32 (7 slots, 28 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct IDispatchVtbl32 {
    pub query_interface: u32,
    pub add_ref: u32,
    pub release: u32,
    pub get_type_info_count: u32,
    pub get_type_info: u32,
    pub get_ids_of_names: u32,
    pub invoke: u32,
}

/// Linux x32 / compat `struct iovec` (`iovec32`, 8 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Iovec32 {
    pub iov_base: u32,
    pub iov_len: u32,
}

/// Windows x64 `OVERLAPPED_ENTRY` (32 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct OverlappedEntry64 {
    pub lp_completion_key: u64,
    pub lp_overlapped: u64,
    pub internal: u64,
    pub dw_number_of_bytes_transferred: u32,
}

/// Windows x86 (Win32) `OVERLAPPED_ENTRY` (16 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct OverlappedEntry32 {
    pub lp_completion_key: u32,
    pub lp_overlapped: u32,
    pub internal: u32,
    pub dw_number_of_bytes_transferred: u32,
}

/// Windows x64 `SRWLOCK` (8 bytes, pointer-sized; zero-initialized).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Srwlock64 {
    pub ptr: u64,
}

/// Windows x86 (Win32) `SRWLOCK` (4 bytes, pointer-sized; zero-initialized).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Srwlock32 {
    pub ptr: u32,
}

/// Windows x64 `CONDITION_VARIABLE` (8 bytes, pointer-sized; zero-initialized).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ConditionVariable64 {
    pub ptr: u64,
}

/// Windows x86 (Win32) `CONDITION_VARIABLE` (4 bytes, pointer-sized; zero-initialized).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ConditionVariable32 {
    pub ptr: u32,
}

/// Windows x64 `JOBOBJECT_BASIC_LIMIT_INFORMATION` (64 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct JobobjectBasicLimitInformation64 {
    pub per_process_user_time_limit: i64,
    pub per_job_user_time_limit: i64,
    pub limit_flags: u32,
    pub minimum_working_set_size: u64,
    pub maximum_working_set_size: u64,
    pub active_process_limit: u32,
    pub affinity: u64,
    pub priority_class: u32,
    pub scheduling_class: u32,
}

/// Windows x86 (Win32) `JOBOBJECT_BASIC_LIMIT_INFORMATION` (48 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct JobobjectBasicLimitInformation32 {
    pub per_process_user_time_limit: i64,
    pub per_job_user_time_limit: i64,
    pub limit_flags: u32,
    pub minimum_working_set_size: u32,
    pub maximum_working_set_size: u32,
    pub active_process_limit: u32,
    pub affinity: u32,
    pub priority_class: u32,
    pub scheduling_class: u32,
}

/// Windows `IO_COUNTERS` (48 bytes, 8-byte aligned).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct IoCounters {
    pub read_operation_count: u64,
    pub write_operation_count: u64,
    pub other_operation_count: u64,
    pub read_transfer_count: u64,
    pub write_transfer_count: u64,
    pub other_transfer_count: u64,
}

/// Windows x64 `JOBOBJECT_EXTENDED_LIMIT_INFORMATION` (144 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct JobobjectExtendedLimitInformation64 {
    pub basic_limit_information: JobobjectBasicLimitInformation64,
    pub io_info: IoCounters,
    pub process_memory_limit: u64,
    pub job_memory_limit: u64,
    pub peak_process_memory_used: u64,
    pub peak_job_memory_used: u64,
}

/// Windows x86 (Win32) `JOBOBJECT_EXTENDED_LIMIT_INFORMATION` (112 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct JobobjectExtendedLimitInformation32 {
    pub basic_limit_information: JobobjectBasicLimitInformation32,
    pub io_info: IoCounters,
    pub process_memory_limit: u32,
    pub job_memory_limit: u32,
    pub peak_process_memory_used: u32,
    pub peak_job_memory_used: u32,
}

/// Windows `SID_IDENTIFIER_AUTHORITY` (6 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SidIdentifierAuthority {
    pub value: [u8; 6],
}

/// Windows `TOKEN_ELEVATION` (4 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TokenElevation {
    pub token_is_elevated: u32,
}

/// Windows x64 `SID_AND_ATTRIBUTES` (16 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SidAndAttributes64 {
    pub sid: u64,
    pub attributes: u32,
}

/// Windows x86 (Win32) `SID_AND_ATTRIBUTES` (8 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SidAndAttributes32 {
    pub sid: u32,
    pub attributes: u32,
}

/// Windows x64 `TOKEN_USER` (16 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TokenUser64 {
    pub user: SidAndAttributes64,
}

/// Windows x86 (Win32) `TOKEN_USER` (8 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TokenUser32 {
    pub user: SidAndAttributes32,
}

/// Linux x86-64 `struct mmsghdr` (64 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Mmsghdr64 {
    pub msg_hdr: Msghdr64,
    pub msg_len: u32,
}

/// Linux i386 / x32 `struct msghdr` (28 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Msghdr32 {
    pub msg_name: u32,
    pub msg_namelen: u32,
    pub msg_iov: u32,
    pub msg_iovlen: u32,
    pub msg_control: u32,
    pub msg_controllen: u32,
    pub msg_flags: i32,
}

/// Linux i386 / x32 `struct mmsghdr` (32 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Mmsghdr32 {
    pub msg_hdr: Msghdr32,
    pub msg_len: u32,
}

/// Linux x86-64 `struct sock_fprog` (16 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SockFprog64 {
    pub len: u16,
    pub filter: u64,
}

/// Linux i386 / x32 `struct sock_fprog` (8 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SockFprog32 {
    pub len: u16,
    pub filter: u32,
}

/// Windows x64 `PROCESS_MEMORY_COUNTERS` (72 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ProcessMemoryCounters64 {
    pub cb: u32,
    pub page_fault_count: u32,
    pub peak_working_set_size: u64,
    pub working_set_size: u64,
    pub quota_peak_paged_pool_usage: u64,
    pub quota_paged_pool_usage: u64,
    pub quota_peak_non_paged_pool_usage: u64,
    pub quota_non_paged_pool_usage: u64,
    pub pagefile_usage: u64,
    pub peak_pagefile_usage: u64,
}

/// Windows x86 (Win32) `PROCESS_MEMORY_COUNTERS` (40 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ProcessMemoryCounters32 {
    pub cb: u32,
    pub page_fault_count: u32,
    pub peak_working_set_size: u32,
    pub working_set_size: u32,
    pub quota_peak_paged_pool_usage: u32,
    pub quota_paged_pool_usage: u32,
    pub quota_peak_non_paged_pool_usage: u32,
    pub quota_non_paged_pool_usage: u32,
    pub pagefile_usage: u32,
    pub peak_pagefile_usage: u32,
}

/// Windows x64 `PROCESS_MEMORY_COUNTERS_EX` (80 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ProcessMemoryCountersEx64 {
    pub cb: u32,
    pub page_fault_count: u32,
    pub peak_working_set_size: u64,
    pub working_set_size: u64,
    pub quota_peak_paged_pool_usage: u64,
    pub quota_paged_pool_usage: u64,
    pub quota_peak_non_paged_pool_usage: u64,
    pub quota_non_paged_pool_usage: u64,
    pub pagefile_usage: u64,
    pub peak_pagefile_usage: u64,
    pub private_usage: u64,
}

/// Windows x86 (Win32) `PROCESS_MEMORY_COUNTERS_EX` (44 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ProcessMemoryCountersEx32 {
    pub cb: u32,
    pub page_fault_count: u32,
    pub peak_working_set_size: u32,
    pub working_set_size: u32,
    pub quota_peak_paged_pool_usage: u32,
    pub quota_paged_pool_usage: u32,
    pub quota_peak_non_paged_pool_usage: u32,
    pub quota_non_paged_pool_usage: u32,
    pub pagefile_usage: u32,
    pub peak_pagefile_usage: u32,
    pub private_usage: u32,
}

/// Windows x64 `DATA_BLOB` / `CRYPTOAPI_BLOB` (16 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DataBlob64 {
    pub cb_data: u32,
    pub pb_data: u64,
}

/// Windows x86 (Win32) `DATA_BLOB` / `CRYPTOAPI_BLOB` (8 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DataBlob32 {
    pub cb_data: u32,
    pub pb_data: u32,
}

/// Windows `VS_FIXEDFILEINFO` (52 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct VsFixedFileInfo {
    pub dw_signature: u32,
    pub dw_struc_version: u32,
    pub dw_file_version_ms: u32,
    pub dw_file_version_ls: u32,
    pub dw_product_version_ms: u32,
    pub dw_product_version_ls: u32,
    pub dw_file_flags_mask: u32,
    pub dw_file_flags: u32,
    pub dw_file_os: u32,
    pub dw_file_type: u32,
    pub dw_file_subtype: u32,
    pub dw_file_date_ms: u32,
    pub dw_file_date_ls: u32,
}

/// Linux x86-64 `struct flock` (32 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LinuxFlock {
    pub l_type: i16,
    pub l_whence: i16,
    pub l_start: i64,
    pub l_len: i64,
    pub l_pid: i32,
}

/// Linux x86-64 `struct flock64` (32 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LinuxFlock64 {
    pub l_type: i16,
    pub l_whence: i16,
    pub l_start: i64,
    pub l_len: i64,
    pub l_pid: i32,
}

/// Linux `struct nlmsghdr` (16 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Nlmsghdr {
    pub nlmsg_len: u32,
    pub nlmsg_type: u16,
    pub nlmsg_flags: u16,
    pub nlmsg_seq: u32,
    pub nlmsg_pid: u32,
}

/// Windows `SYMBOL_INFO` (DbgHelp, 88 bytes on both Win32 and Win64).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SymbolInfo {
    pub size_of_struct: u32,
    pub type_index: u32,
    pub reserved: [u64; 2],
    pub index: u32,
    pub size: u32,
    pub mod_base: u64,
    pub flags: u32,
    pub value: u64,
    pub address: u64,
    pub register: u32,
    pub scope: u32,
    pub tag: u32,
    pub name_len: u32,
    pub max_name_len: u32,
    pub name: [u8; 1],
}

/// Windows x86 (Win32) `DNS_RECORDW` (40 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DnsRecordW32 {
    pub p_next: u32,
    pub p_name: u32,
    pub w_type: u16,
    pub w_data_length: u16,
    pub flags: u32,
    pub dw_ttl: u32,
    pub dw_reserved: u32,
    pub data: [u32; 4],
}

/// Windows x64 `DNS_RECORDW` (56 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DnsRecordW64 {
    pub p_next: u64,
    pub p_name: u64,
    pub w_type: u16,
    pub w_data_length: u16,
    pub flags: u32,
    pub dw_ttl: u32,
    pub dw_reserved: u32,
    pub data: [u64; 3],
}

/// Windows `MARGINS` (DWM / UxTheme, 16 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Margins {
    pub cx_left_width: i32,
    pub cx_right_width: i32,
    pub cy_top_height: i32,
    pub cy_bottom_height: i32,
}

/// Linux x86-64 `struct timeval` (16 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LinuxTimeval64 {
    pub tv_sec: i64,
    pub tv_usec: i64,
}

/// Linux i386 `struct timeval` (8 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LinuxTimeval32 {
    pub tv_sec: i32,
    pub tv_usec: i32,
}

/// Linux x86-64 `struct rusage` (144 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LinuxRusage64 {
    pub ru_utime: LinuxTimeval64,
    pub ru_stime: LinuxTimeval64,
    pub ru_maxrss: i64,
    pub ru_ixrss: i64,
    pub ru_idrss: i64,
    pub ru_isrss: i64,
    pub ru_minflt: i64,
    pub ru_majflt: i64,
    pub ru_nswap: i64,
    pub ru_inblock: i64,
    pub ru_oublock: i64,
    pub ru_msgsnd: i64,
    pub ru_msgrcv: i64,
    pub ru_nsignals: i64,
    pub ru_nvcsw: i64,
    pub ru_nivcsw: i64,
}

/// Linux i386 `struct rusage` (72 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LinuxRusage32 {
    pub ru_utime: LinuxTimeval32,
    pub ru_stime: LinuxTimeval32,
    pub ru_maxrss: i32,
    pub ru_ixrss: i32,
    pub ru_idrss: i32,
    pub ru_isrss: i32,
    pub ru_minflt: i32,
    pub ru_majflt: i32,
    pub ru_nswap: i32,
    pub ru_inblock: i32,
    pub ru_oublock: i32,
    pub ru_msgsnd: i32,
    pub ru_msgrcv: i32,
    pub ru_nsignals: i32,
    pub ru_nvcsw: i32,
    pub ru_nivcsw: i32,
}

/// Linux `struct rlimit64` (16 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LinuxRlimit64 {
    pub rlim_cur: u64,
    pub rlim_max: u64,
}

/// Linux x86-64 `cpu_set_t` (128 bytes, 1024 CPUs).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CpuSet64 {
    pub bits: [u64; 16],
}

/// Linux i386 `cpu_set_t` (128 bytes, 1024 CPUs).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CpuSet32 {
    pub bits: [u32; 32],
}

/// Windows x64 `RUNTIME_FUNCTION` (`.pdata` entry, 12 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RuntimeFunction64 {
    pub begin_address: u32,
    pub end_address: u32,
    pub unwind_info_address: u32,
}

/// Windows x64 `UNWIND_INFO` fixed header (4 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct UnwindInfoHeader {
    pub version_and_flags: u8,
    pub size_of_prolog: u8,
    pub count_of_codes: u8,
    pub frame_register_and_offset: u8,
}

/// Windows x86 (Win32) `EXCEPTION_RECORD32` (80 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ExceptionRecord32 {
    pub exception_code: u32,
    pub exception_flags: u32,
    pub exception_record: u32,
    pub exception_address: u32,
    pub number_parameters: u32,
    pub exception_information: [u32; 15],
}

/// Windows x86 (Win32) `EXCEPTION_POINTERS` (8 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ExceptionPointers32 {
    pub exception_record: u32,
    pub context_record: u32,
}

/// Windows x64 `EXCEPTION_POINTERS` (16 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ExceptionPointers64 {
    pub exception_record: u64,
    pub context_record: u64,
}

/// Linux `struct clone_args` (`clone3` syscall, 88 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LinuxCloneArgs {
    pub flags: u64,
    pub pidfd: u64,
    pub child_tid: u64,
    pub parent_tid: u64,
    pub exit_signal: u64,
    pub stack: u64,
    pub stack_size: u64,
    pub tls: u64,
    pub set_tid: u64,
    pub set_tid_size: u64,
    pub cgroup: u64,
}

/// Linux x86-64 `struct robust_list_head` (24 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RobustListHead64 {
    pub list_next: u64,
    pub futex_offset: i64,
    pub list_op_pending: u64,
}

/// Linux i386 `struct robust_list_head` (12 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RobustListHead32 {
    pub list_next: u32,
    pub futex_offset: i32,
    pub list_op_pending: u32,
}

/// Linux `struct rseq` (32 bytes, 32-byte aligned).
#[repr(C, align(32))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LinuxRseq {
    pub cpu_id_start: u32,
    pub cpu_id: u32,
    pub rseq_cs: u64,
    pub flags: u32,
    pub node_id: u32,
    pub mm_cid: u32,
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
        assert_eq!(offset_of!(LinuxStatx, stx_uid), 0x14);
        assert_eq!(offset_of!(LinuxStatx, stx_gid), 0x18);
        assert_eq!(offset_of!(LinuxStatx, stx_mode), 0x1c);
        assert_eq!(offset_of!(LinuxStatx, stx_ino), 0x20);
        assert_eq!(offset_of!(LinuxStatx, stx_size), 0x28);
        assert_eq!(offset_of!(LinuxStatx, stx_blocks), 0x30);
        assert_eq!(offset_of!(LinuxStatx, stx_attributes_mask), 0x38);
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

    #[test]
    fn overlapped_layouts_and_contract() {
        assert_eq!(size_of::<Overlapped32>(), 20);
        assert_eq!(core::mem::align_of::<Overlapped32>(), 4);
        assert_eq!(offset_of!(Overlapped32, internal), 0x00);
        assert_eq!(offset_of!(Overlapped32, internal_high), 0x04);
        assert_eq!(offset_of!(Overlapped32, offset), 0x08);
        assert_eq!(offset_of!(Overlapped32, offset_high), 0x0c);
        assert_eq!(offset_of!(Overlapped32, h_event), 0x10);

        assert_eq!(size_of::<Overlapped64>(), 32);
        assert_eq!(core::mem::align_of::<Overlapped64>(), 8);
        assert_eq!(offset_of!(Overlapped64, internal), 0x00);
        assert_eq!(offset_of!(Overlapped64, internal_high), 0x08);
        assert_eq!(offset_of!(Overlapped64, offset), 0x10);
        assert_eq!(offset_of!(Overlapped64, offset_high), 0x14);
        assert_eq!(offset_of!(Overlapped64, h_event), 0x18);

        let full_offset: u64 = 0x0000_0003_8000_1234;
        let ov32 = Overlapped32 {
            offset: full_offset as u32,
            offset_high: (full_offset >> 32) as u32,
            ..Default::default()
        };
        let ov64 = Overlapped64 {
            offset: full_offset as u32,
            offset_high: (full_offset >> 32) as u32,
            ..Default::default()
        };
        assert_eq!(((ov32.offset_high as u64) << 32) | (ov32.offset as u64), full_offset);
        assert_eq!(((ov64.offset_high as u64) << 32) | (ov64.offset as u64), full_offset);
    }

    #[test]
    fn win32_seh_registration_record_layout() {
        assert_eq!(size_of::<ExceptionRegistrationRecord32>(), 8);
        assert_eq!(core::mem::align_of::<ExceptionRegistrationRecord32>(), 4);
        assert_eq!(offset_of!(ExceptionRegistrationRecord32, next), 0x00);
        assert_eq!(offset_of!(ExceptionRegistrationRecord32, handler), 0x04);
        assert_eq!(EXCEPTION_CHAIN_END_32, 0xFFFF_FFFF);
    }

    #[test]
    fn com_vtable_layouts() {
        // IUnknown: 3 slots (24B on Win64, 12B on Win32)
        assert_eq!(size_of::<IUnknownVtbl64>(), 24);
        assert_eq!(offset_of!(IUnknownVtbl64, query_interface), 0 * 8);
        assert_eq!(offset_of!(IUnknownVtbl64, add_ref), 1 * 8);
        assert_eq!(offset_of!(IUnknownVtbl64, release), 2 * 8);

        assert_eq!(size_of::<IUnknownVtbl32>(), 12);
        assert_eq!(offset_of!(IUnknownVtbl32, query_interface), 0 * 4);
        assert_eq!(offset_of!(IUnknownVtbl32, add_ref), 1 * 4);
        assert_eq!(offset_of!(IUnknownVtbl32, release), 2 * 4);

        // IStream: 14 slots (112B on Win64, 56B on Win32)
        assert_eq!(size_of::<IStreamVtbl64>(), 112);
        assert_eq!(offset_of!(IStreamVtbl64, query_interface), 0 * 8);
        assert_eq!(offset_of!(IStreamVtbl64, add_ref), 1 * 8);
        assert_eq!(offset_of!(IStreamVtbl64, release), 2 * 8);
        assert_eq!(offset_of!(IStreamVtbl64, read), 3 * 8);
        assert_eq!(offset_of!(IStreamVtbl64, write), 4 * 8);
        assert_eq!(offset_of!(IStreamVtbl64, seek), 5 * 8);
        assert_eq!(offset_of!(IStreamVtbl64, set_size), 6 * 8);
        assert_eq!(offset_of!(IStreamVtbl64, copy_to), 7 * 8);
        assert_eq!(offset_of!(IStreamVtbl64, commit), 8 * 8);
        assert_eq!(offset_of!(IStreamVtbl64, revert), 9 * 8);
        assert_eq!(offset_of!(IStreamVtbl64, lock_region), 10 * 8);
        assert_eq!(offset_of!(IStreamVtbl64, unlock_region), 11 * 8);
        assert_eq!(offset_of!(IStreamVtbl64, stat), 12 * 8);
        assert_eq!(offset_of!(IStreamVtbl64, clone), 13 * 8);

        assert_eq!(size_of::<IStreamVtbl32>(), 56);
        assert_eq!(offset_of!(IStreamVtbl32, query_interface), 0 * 4);
        assert_eq!(offset_of!(IStreamVtbl32, add_ref), 1 * 4);
        assert_eq!(offset_of!(IStreamVtbl32, release), 2 * 4);
        assert_eq!(offset_of!(IStreamVtbl32, read), 3 * 4);
        assert_eq!(offset_of!(IStreamVtbl32, write), 4 * 4);
        assert_eq!(offset_of!(IStreamVtbl32, seek), 5 * 4);
        assert_eq!(offset_of!(IStreamVtbl32, set_size), 6 * 4);
        assert_eq!(offset_of!(IStreamVtbl32, copy_to), 7 * 4);
        assert_eq!(offset_of!(IStreamVtbl32, commit), 8 * 4);
        assert_eq!(offset_of!(IStreamVtbl32, revert), 9 * 4);
        assert_eq!(offset_of!(IStreamVtbl32, lock_region), 10 * 4);
        assert_eq!(offset_of!(IStreamVtbl32, unlock_region), 11 * 4);
        assert_eq!(offset_of!(IStreamVtbl32, stat), 12 * 4);
        assert_eq!(offset_of!(IStreamVtbl32, clone), 13 * 4);

        // IDispatch: 7 slots (56B on Win64, 28B on Win32)
        assert_eq!(size_of::<IDispatchVtbl64>(), 56);
        assert_eq!(offset_of!(IDispatchVtbl64, query_interface), 0 * 8);
        assert_eq!(offset_of!(IDispatchVtbl64, add_ref), 1 * 8);
        assert_eq!(offset_of!(IDispatchVtbl64, release), 2 * 8);
        assert_eq!(offset_of!(IDispatchVtbl64, get_type_info_count), 3 * 8);
        assert_eq!(offset_of!(IDispatchVtbl64, get_type_info), 4 * 8);
        assert_eq!(offset_of!(IDispatchVtbl64, get_ids_of_names), 5 * 8);
        assert_eq!(offset_of!(IDispatchVtbl64, invoke), 6 * 8);

        assert_eq!(size_of::<IDispatchVtbl32>(), 28);
        assert_eq!(offset_of!(IDispatchVtbl32, query_interface), 0 * 4);
        assert_eq!(offset_of!(IDispatchVtbl32, add_ref), 1 * 4);
        assert_eq!(offset_of!(IDispatchVtbl32, release), 2 * 4);
        assert_eq!(offset_of!(IDispatchVtbl32, get_type_info_count), 3 * 4);
        assert_eq!(offset_of!(IDispatchVtbl32, get_type_info), 4 * 4);
        assert_eq!(offset_of!(IDispatchVtbl32, get_ids_of_names), 5 * 4);
        assert_eq!(offset_of!(IDispatchVtbl32, invoke), 6 * 4);
    }

    #[test]
    fn linux_x32_layouts() {
        assert_eq!(size_of::<Iovec32>(), 8);
        assert_eq!(core::mem::align_of::<Iovec32>(), 4);
        assert_eq!(offset_of!(Iovec32, iov_base), 0x00);
        assert_eq!(offset_of!(Iovec32, iov_len), 0x04);

        assert_eq!(size_of::<Timespec64>(), 16);
        assert_eq!(core::mem::align_of::<Timespec64>(), 8);
        assert_eq!(offset_of!(Timespec64, tv_sec), 0x00);
        assert_eq!(offset_of!(Timespec64, tv_nsec), 0x08);
    }

    #[test]
    fn linux_statx_layout_and_contract() {
        assert_eq!(size_of::<StatxTimestamp>(), 16);
        assert_eq!(core::mem::align_of::<StatxTimestamp>(), 8);
        assert_eq!(offset_of!(StatxTimestamp, tv_sec), 0x00);
        assert_eq!(offset_of!(StatxTimestamp, tv_nsec), 0x08);
        assert_eq!(offset_of!(StatxTimestamp, reserved), 0x0c);

        assert_eq!(size_of::<LinuxStatx>(), 256);
        assert_eq!(core::mem::align_of::<LinuxStatx>(), 8);
        assert_eq!(offset_of!(LinuxStatx, stx_mask), 0x00);
        assert_eq!(offset_of!(LinuxStatx, stx_blksize), 0x04);
        assert_eq!(offset_of!(LinuxStatx, stx_nlink), 0x10);
        assert_eq!(offset_of!(LinuxStatx, stx_uid), 0x14);
        assert_eq!(offset_of!(LinuxStatx, stx_gid), 0x18);
        assert_eq!(offset_of!(LinuxStatx, stx_mode), 0x1c);
        assert_eq!(offset_of!(LinuxStatx, stx_ino), 0x20);
        assert_eq!(offset_of!(LinuxStatx, stx_size), 0x28);
        assert_eq!(offset_of!(LinuxStatx, stx_blocks), 0x30);
        assert_eq!(offset_of!(LinuxStatx, stx_atime), 0x40);
        assert_eq!(offset_of!(LinuxStatx, stx_btime), 0x50);
        assert_eq!(offset_of!(LinuxStatx, stx_ctime), 0x60);
        assert_eq!(offset_of!(LinuxStatx, stx_mtime), 0x70);

        let stx = LinuxStatx {
            stx_mask: 0x0000_07ff,
            stx_blksize: 4096,
            stx_nlink: 1,
            stx_uid: 1000,
            stx_gid: 1000,
            stx_mode: 0o100644,
            stx_ino: 42,
            stx_size: 8192,
            stx_blocks: 16,
            stx_mtime: StatxTimestamp {
                tv_sec: 1_700_000_000,
                tv_nsec: 123_456_789,
                reserved: 0,
            },
            ..Default::default()
        };
        assert_eq!(stx.stx_uid, 1000);
        assert_eq!(stx.stx_gid, 1000);
        assert_eq!(stx.stx_mtime.tv_nsec, 123_456_789);
    }

    #[test]
    fn windows_overlapped_entry_layouts() {
        assert_eq!(size_of::<OverlappedEntry32>(), 16);
        assert_eq!(core::mem::align_of::<OverlappedEntry32>(), 4);
        assert_eq!(offset_of!(OverlappedEntry32, lp_completion_key), 0x00);
        assert_eq!(offset_of!(OverlappedEntry32, lp_overlapped), 0x04);
        assert_eq!(offset_of!(OverlappedEntry32, internal), 0x08);
        assert_eq!(offset_of!(OverlappedEntry32, dw_number_of_bytes_transferred), 0x0c);

        assert_eq!(size_of::<OverlappedEntry64>(), 32);
        assert_eq!(core::mem::align_of::<OverlappedEntry64>(), 8);
        assert_eq!(offset_of!(OverlappedEntry64, lp_completion_key), 0x00);
        assert_eq!(offset_of!(OverlappedEntry64, lp_overlapped), 0x08);
        assert_eq!(offset_of!(OverlappedEntry64, internal), 0x10);
        assert_eq!(offset_of!(OverlappedEntry64, dw_number_of_bytes_transferred), 0x18);
    }

    #[test]
    fn windows_srwlock_and_condition_variable_layouts() {
        assert_eq!(size_of::<Srwlock32>(), 4);
        assert_eq!(core::mem::align_of::<Srwlock32>(), 4);
        assert_eq!(offset_of!(Srwlock32, ptr), 0x00);
        assert_eq!(Srwlock32::default().ptr, 0);

        assert_eq!(size_of::<Srwlock64>(), 8);
        assert_eq!(core::mem::align_of::<Srwlock64>(), 8);
        assert_eq!(offset_of!(Srwlock64, ptr), 0x00);
        assert_eq!(Srwlock64::default().ptr, 0);

        assert_eq!(size_of::<ConditionVariable32>(), 4);
        assert_eq!(core::mem::align_of::<ConditionVariable32>(), 4);
        assert_eq!(offset_of!(ConditionVariable32, ptr), 0x00);
        assert_eq!(ConditionVariable32::default().ptr, 0);

        assert_eq!(size_of::<ConditionVariable64>(), 8);
        assert_eq!(core::mem::align_of::<ConditionVariable64>(), 8);
        assert_eq!(offset_of!(ConditionVariable64, ptr), 0x00);
        assert_eq!(ConditionVariable64::default().ptr, 0);
    }

    #[test]
    fn windows_job_object_limit_layouts_and_contract() {
        assert_eq!(size_of::<IoCounters>(), 48);
        assert_eq!(core::mem::align_of::<IoCounters>(), 8);
        assert_eq!(offset_of!(IoCounters, read_operation_count), 0x00);
        assert_eq!(offset_of!(IoCounters, write_operation_count), 0x08);
        assert_eq!(offset_of!(IoCounters, other_operation_count), 0x10);
        assert_eq!(offset_of!(IoCounters, read_transfer_count), 0x18);
        assert_eq!(offset_of!(IoCounters, write_transfer_count), 0x20);
        assert_eq!(offset_of!(IoCounters, other_transfer_count), 0x28);

        assert_eq!(size_of::<JobobjectBasicLimitInformation32>(), 48);
        assert_eq!(core::mem::align_of::<JobobjectBasicLimitInformation32>(), 8);
        assert_eq!(offset_of!(JobobjectBasicLimitInformation32, per_process_user_time_limit), 0x00);
        assert_eq!(offset_of!(JobobjectBasicLimitInformation32, per_job_user_time_limit), 0x08);
        assert_eq!(offset_of!(JobobjectBasicLimitInformation32, limit_flags), 0x10);
        assert_eq!(offset_of!(JobobjectBasicLimitInformation32, minimum_working_set_size), 0x14);
        assert_eq!(offset_of!(JobobjectBasicLimitInformation32, maximum_working_set_size), 0x18);
        assert_eq!(offset_of!(JobobjectBasicLimitInformation32, active_process_limit), 0x1c);
        assert_eq!(offset_of!(JobobjectBasicLimitInformation32, affinity), 0x20);
        assert_eq!(offset_of!(JobobjectBasicLimitInformation32, priority_class), 0x24);
        assert_eq!(offset_of!(JobobjectBasicLimitInformation32, scheduling_class), 0x28);

        assert_eq!(size_of::<JobobjectBasicLimitInformation64>(), 64);
        assert_eq!(core::mem::align_of::<JobobjectBasicLimitInformation64>(), 8);
        assert_eq!(offset_of!(JobobjectBasicLimitInformation64, per_process_user_time_limit), 0x00);
        assert_eq!(offset_of!(JobobjectBasicLimitInformation64, per_job_user_time_limit), 0x08);
        assert_eq!(offset_of!(JobobjectBasicLimitInformation64, limit_flags), 0x10);
        assert_eq!(offset_of!(JobobjectBasicLimitInformation64, minimum_working_set_size), 0x18);
        assert_eq!(offset_of!(JobobjectBasicLimitInformation64, maximum_working_set_size), 0x20);
        assert_eq!(offset_of!(JobobjectBasicLimitInformation64, active_process_limit), 0x28);
        assert_eq!(offset_of!(JobobjectBasicLimitInformation64, affinity), 0x30);
        assert_eq!(offset_of!(JobobjectBasicLimitInformation64, priority_class), 0x38);
        assert_eq!(offset_of!(JobobjectBasicLimitInformation64, scheduling_class), 0x3c);

        assert_eq!(size_of::<JobobjectExtendedLimitInformation32>(), 112);
        assert_eq!(core::mem::align_of::<JobobjectExtendedLimitInformation32>(), 8);
        assert_eq!(offset_of!(JobobjectExtendedLimitInformation32, basic_limit_information), 0x00);
        assert_eq!(offset_of!(JobobjectExtendedLimitInformation32, io_info), 0x30);
        assert_eq!(offset_of!(JobobjectExtendedLimitInformation32, process_memory_limit), 0x60);
        assert_eq!(offset_of!(JobobjectExtendedLimitInformation32, job_memory_limit), 0x64);
        assert_eq!(offset_of!(JobobjectExtendedLimitInformation32, peak_process_memory_used), 0x68);
        assert_eq!(offset_of!(JobobjectExtendedLimitInformation32, peak_job_memory_used), 0x6c);

        assert_eq!(size_of::<JobobjectExtendedLimitInformation64>(), 144);
        assert_eq!(core::mem::align_of::<JobobjectExtendedLimitInformation64>(), 8);
        assert_eq!(offset_of!(JobobjectExtendedLimitInformation64, basic_limit_information), 0x00);
        assert_eq!(offset_of!(JobobjectExtendedLimitInformation64, io_info), 0x40);
        assert_eq!(offset_of!(JobobjectExtendedLimitInformation64, process_memory_limit), 0x70);
        assert_eq!(offset_of!(JobobjectExtendedLimitInformation64, job_memory_limit), 0x78);
        assert_eq!(offset_of!(JobobjectExtendedLimitInformation64, peak_process_memory_used), 0x80);
        assert_eq!(offset_of!(JobobjectExtendedLimitInformation64, peak_job_memory_used), 0x88);

        let ext64 = JobobjectExtendedLimitInformation64 {
            basic_limit_information: JobobjectBasicLimitInformation64 {
                limit_flags: 0x0000_2000, // JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
                active_process_limit: 4,
                ..Default::default()
            },
            job_memory_limit: 256 * 1024 * 1024,
            ..Default::default()
        };
        assert_eq!(ext64.basic_limit_information.limit_flags, 0x2000);
        assert_eq!(ext64.basic_limit_information.active_process_limit, 4);
        assert_eq!(ext64.job_memory_limit, 256 * 1024 * 1024);
    }

    #[test]
    fn windows_sid_and_token_layouts_and_contract() {
        assert_eq!(size_of::<SidIdentifierAuthority>(), 6);
        assert_eq!(core::mem::align_of::<SidIdentifierAuthority>(), 1);
        assert_eq!(offset_of!(SidIdentifierAuthority, value), 0x00);
        let nt_auth = SidIdentifierAuthority { value: [0, 0, 0, 0, 0, 5] };
        assert_eq!(nt_auth.value[5], 5);

        assert_eq!(size_of::<TokenElevation>(), 4);
        assert_eq!(core::mem::align_of::<TokenElevation>(), 4);
        assert_eq!(offset_of!(TokenElevation, token_is_elevated), 0x00);
        assert_eq!(TokenElevation::default().token_is_elevated, 0);
        assert_eq!(TokenElevation { token_is_elevated: 1 }.token_is_elevated, 1);

        assert_eq!(size_of::<SidAndAttributes32>(), 8);
        assert_eq!(core::mem::align_of::<SidAndAttributes32>(), 4);
        assert_eq!(offset_of!(SidAndAttributes32, sid), 0x00);
        assert_eq!(offset_of!(SidAndAttributes32, attributes), 0x04);

        assert_eq!(size_of::<SidAndAttributes64>(), 16);
        assert_eq!(core::mem::align_of::<SidAndAttributes64>(), 8);
        assert_eq!(offset_of!(SidAndAttributes64, sid), 0x00);
        assert_eq!(offset_of!(SidAndAttributes64, attributes), 0x08);

        assert_eq!(size_of::<TokenUser32>(), 8);
        assert_eq!(core::mem::align_of::<TokenUser32>(), 4);
        assert_eq!(offset_of!(TokenUser32, user), 0x00);

        assert_eq!(size_of::<TokenUser64>(), 16);
        assert_eq!(core::mem::align_of::<TokenUser64>(), 8);
        assert_eq!(offset_of!(TokenUser64, user), 0x00);

        let tu64 = TokenUser64 {
            user: SidAndAttributes64 {
                sid: 0x0000_0123_4567_89A0,
                attributes: 0,
            },
        };
        assert_eq!(tu64.user.sid, 0x0000_0123_4567_89A0);
        assert_eq!(tu64.user.attributes, 0);
    }

    #[test]
    fn linux_mmsghdr_and_sock_fprog_layouts_and_contract() {
        assert_eq!(size_of::<Mmsghdr64>(), 64);
        assert_eq!(core::mem::align_of::<Mmsghdr64>(), 8);
        assert_eq!(offset_of!(Mmsghdr64, msg_hdr), 0x00);
        assert_eq!(offset_of!(Mmsghdr64, msg_len), 0x38);

        assert_eq!(size_of::<Msghdr32>(), 28);
        assert_eq!(core::mem::align_of::<Msghdr32>(), 4);
        assert_eq!(offset_of!(Msghdr32, msg_name), 0x00);
        assert_eq!(offset_of!(Msghdr32, msg_namelen), 0x04);
        assert_eq!(offset_of!(Msghdr32, msg_iov), 0x08);
        assert_eq!(offset_of!(Msghdr32, msg_iovlen), 0x0c);
        assert_eq!(offset_of!(Msghdr32, msg_control), 0x10);
        assert_eq!(offset_of!(Msghdr32, msg_controllen), 0x14);
        assert_eq!(offset_of!(Msghdr32, msg_flags), 0x18);

        assert_eq!(size_of::<Mmsghdr32>(), 32);
        assert_eq!(core::mem::align_of::<Mmsghdr32>(), 4);
        assert_eq!(offset_of!(Mmsghdr32, msg_hdr), 0x00);
        assert_eq!(offset_of!(Mmsghdr32, msg_len), 0x1c);

        assert_eq!(size_of::<SockFprog64>(), 16);
        assert_eq!(core::mem::align_of::<SockFprog64>(), 8);
        assert_eq!(offset_of!(SockFprog64, len), 0x00);
        assert_eq!(offset_of!(SockFprog64, filter), 0x08);

        assert_eq!(size_of::<SockFprog32>(), 8);
        assert_eq!(core::mem::align_of::<SockFprog32>(), 4);
        assert_eq!(offset_of!(SockFprog32, len), 0x00);
        assert_eq!(offset_of!(SockFprog32, filter), 0x04);

        let mmsg = Mmsghdr64 {
            msg_hdr: Msghdr64 {
                msg_iovlen: 2,
                ..Default::default()
            },
            msg_len: 128,
        };
        assert_eq!(mmsg.msg_hdr.msg_iovlen, 2);
        assert_eq!(mmsg.msg_len, 128);

        let prog = SockFprog64 {
            len: 4,
            filter: 0x7fff_0000_1000,
        };
        assert_eq!(prog.len, 4);
        assert_eq!(prog.filter, 0x7fff_0000_1000);
    }

    #[test]
    fn windows_memory_counters_datablob_and_version_layouts() {
        assert_eq!(size_of::<ProcessMemoryCounters32>(), 40);
        assert_eq!(core::mem::align_of::<ProcessMemoryCounters32>(), 4);
        assert_eq!(offset_of!(ProcessMemoryCounters32, cb), 0x00);
        assert_eq!(offset_of!(ProcessMemoryCounters32, page_fault_count), 0x04);
        assert_eq!(offset_of!(ProcessMemoryCounters32, peak_working_set_size), 0x08);
        assert_eq!(offset_of!(ProcessMemoryCounters32, working_set_size), 0x0c);
        assert_eq!(offset_of!(ProcessMemoryCounters32, quota_peak_paged_pool_usage), 0x10);
        assert_eq!(offset_of!(ProcessMemoryCounters32, quota_paged_pool_usage), 0x14);
        assert_eq!(offset_of!(ProcessMemoryCounters32, quota_peak_non_paged_pool_usage), 0x18);
        assert_eq!(offset_of!(ProcessMemoryCounters32, quota_non_paged_pool_usage), 0x1c);
        assert_eq!(offset_of!(ProcessMemoryCounters32, pagefile_usage), 0x20);
        assert_eq!(offset_of!(ProcessMemoryCounters32, peak_pagefile_usage), 0x24);

        assert_eq!(size_of::<ProcessMemoryCounters64>(), 72);
        assert_eq!(core::mem::align_of::<ProcessMemoryCounters64>(), 8);
        assert_eq!(offset_of!(ProcessMemoryCounters64, cb), 0x00);
        assert_eq!(offset_of!(ProcessMemoryCounters64, page_fault_count), 0x04);
        assert_eq!(offset_of!(ProcessMemoryCounters64, peak_working_set_size), 0x08);
        assert_eq!(offset_of!(ProcessMemoryCounters64, working_set_size), 0x10);
        assert_eq!(offset_of!(ProcessMemoryCounters64, quota_peak_paged_pool_usage), 0x18);
        assert_eq!(offset_of!(ProcessMemoryCounters64, quota_paged_pool_usage), 0x20);
        assert_eq!(offset_of!(ProcessMemoryCounters64, quota_peak_non_paged_pool_usage), 0x28);
        assert_eq!(offset_of!(ProcessMemoryCounters64, quota_non_paged_pool_usage), 0x30);
        assert_eq!(offset_of!(ProcessMemoryCounters64, pagefile_usage), 0x38);
        assert_eq!(offset_of!(ProcessMemoryCounters64, peak_pagefile_usage), 0x40);

        assert_eq!(size_of::<ProcessMemoryCountersEx32>(), 44);
        assert_eq!(core::mem::align_of::<ProcessMemoryCountersEx32>(), 4);
        assert_eq!(offset_of!(ProcessMemoryCountersEx32, cb), 0x00);
        assert_eq!(offset_of!(ProcessMemoryCountersEx32, page_fault_count), 0x04);
        assert_eq!(offset_of!(ProcessMemoryCountersEx32, peak_pagefile_usage), 0x24);
        assert_eq!(offset_of!(ProcessMemoryCountersEx32, private_usage), 0x28);

        assert_eq!(size_of::<ProcessMemoryCountersEx64>(), 80);
        assert_eq!(core::mem::align_of::<ProcessMemoryCountersEx64>(), 8);
        assert_eq!(offset_of!(ProcessMemoryCountersEx64, cb), 0x00);
        assert_eq!(offset_of!(ProcessMemoryCountersEx64, page_fault_count), 0x04);
        assert_eq!(offset_of!(ProcessMemoryCountersEx64, peak_pagefile_usage), 0x40);
        assert_eq!(offset_of!(ProcessMemoryCountersEx64, private_usage), 0x48);

        let pmc = ProcessMemoryCountersEx64 {
            cb: size_of::<ProcessMemoryCountersEx64>() as u32,
            page_fault_count: 12,
            working_set_size: 4096 * 64,
            private_usage: 4096 * 32,
            ..Default::default()
        };
        assert_eq!(pmc.cb, 80);
        assert_eq!(pmc.private_usage, 4096 * 32);

        assert_eq!(size_of::<DataBlob32>(), 8);
        assert_eq!(core::mem::align_of::<DataBlob32>(), 4);
        assert_eq!(offset_of!(DataBlob32, cb_data), 0x00);
        assert_eq!(offset_of!(DataBlob32, pb_data), 0x04);

        assert_eq!(size_of::<DataBlob64>(), 16);
        assert_eq!(core::mem::align_of::<DataBlob64>(), 8);
        assert_eq!(offset_of!(DataBlob64, cb_data), 0x00);
        assert_eq!(offset_of!(DataBlob64, pb_data), 0x08);

        let blob = DataBlob64 {
            cb_data: 32,
            pb_data: 0x0000_0200_0000_1000,
        };
        assert_eq!(blob.cb_data, 32);
        assert_eq!(blob.pb_data, 0x0000_0200_0000_1000);

        assert_eq!(size_of::<VsFixedFileInfo>(), 52);
        assert_eq!(core::mem::align_of::<VsFixedFileInfo>(), 4);
        assert_eq!(offset_of!(VsFixedFileInfo, dw_signature), 0x00);
        assert_eq!(offset_of!(VsFixedFileInfo, dw_struc_version), 0x04);
        assert_eq!(offset_of!(VsFixedFileInfo, dw_file_version_ms), 0x08);
        assert_eq!(offset_of!(VsFixedFileInfo, dw_file_version_ls), 0x0c);
        assert_eq!(offset_of!(VsFixedFileInfo, dw_product_version_ms), 0x10);
        assert_eq!(offset_of!(VsFixedFileInfo, dw_product_version_ls), 0x14);
        assert_eq!(offset_of!(VsFixedFileInfo, dw_file_flags_mask), 0x18);
        assert_eq!(offset_of!(VsFixedFileInfo, dw_file_flags), 0x1c);
        assert_eq!(offset_of!(VsFixedFileInfo, dw_file_os), 0x20);
        assert_eq!(offset_of!(VsFixedFileInfo, dw_file_type), 0x24);
        assert_eq!(offset_of!(VsFixedFileInfo, dw_file_subtype), 0x28);
        assert_eq!(offset_of!(VsFixedFileInfo, dw_file_date_ms), 0x2c);
        assert_eq!(offset_of!(VsFixedFileInfo, dw_file_date_ls), 0x30);

        let ffi = VsFixedFileInfo {
            dw_signature: 0xFEEF_04BD,
            dw_struc_version: 0x0001_0000,
            dw_file_version_ms: 0x0001_0002,
            dw_file_version_ls: 0x0003_0004,
            ..Default::default()
        };
        assert_eq!(ffi.dw_signature, 0xFEEF_04BD);
        assert_eq!(ffi.dw_struc_version, 0x0001_0000);
    }

    #[test]
    fn linux_flock_and_nlmsghdr_layouts_and_contract() {
        assert_eq!(size_of::<LinuxFlock>(), 32);
        assert_eq!(core::mem::align_of::<LinuxFlock>(), 8);
        assert_eq!(offset_of!(LinuxFlock, l_type), 0x00);
        assert_eq!(offset_of!(LinuxFlock, l_whence), 0x02);
        assert_eq!(offset_of!(LinuxFlock, l_start), 0x08);
        assert_eq!(offset_of!(LinuxFlock, l_len), 0x10);
        assert_eq!(offset_of!(LinuxFlock, l_pid), 0x18);

        assert_eq!(size_of::<LinuxFlock64>(), 32);
        assert_eq!(core::mem::align_of::<LinuxFlock64>(), 8);
        assert_eq!(offset_of!(LinuxFlock64, l_type), 0x00);
        assert_eq!(offset_of!(LinuxFlock64, l_whence), 0x02);
        assert_eq!(offset_of!(LinuxFlock64, l_start), 0x08);
        assert_eq!(offset_of!(LinuxFlock64, l_len), 0x10);
        assert_eq!(offset_of!(LinuxFlock64, l_pid), 0x18);

        let fl = LinuxFlock64 {
            l_type: 1,   // F_WRLCK
            l_whence: 0, // SEEK_SET
            l_start: 0,
            l_len: 4096,
            l_pid: 42,
        };
        assert_eq!(fl.l_type, 1);
        assert_eq!(fl.l_len, 4096);
        assert_eq!(fl.l_pid, 42);

        assert_eq!(size_of::<Nlmsghdr>(), 16);
        assert_eq!(core::mem::align_of::<Nlmsghdr>(), 4);
        assert_eq!(offset_of!(Nlmsghdr, nlmsg_len), 0x00);
        assert_eq!(offset_of!(Nlmsghdr, nlmsg_type), 0x04);
        assert_eq!(offset_of!(Nlmsghdr, nlmsg_flags), 0x06);
        assert_eq!(offset_of!(Nlmsghdr, nlmsg_seq), 0x08);
        assert_eq!(offset_of!(Nlmsghdr, nlmsg_pid), 0x0c);

        let nlh = Nlmsghdr {
            nlmsg_len: 16,
            nlmsg_type: 2,  // NLMSG_ERROR
            nlmsg_flags: 1, // NLM_F_REQUEST
            nlmsg_seq: 100,
            nlmsg_pid: 1000,
        };
        assert_eq!(nlh.nlmsg_len, 16);
        assert_eq!(nlh.nlmsg_type, 2);
        assert_eq!(nlh.nlmsg_seq, 100);
    }

    #[test]
    fn windows_symbol_info_dns_recordw_and_margins_layouts_and_contract() {
        assert_eq!(size_of::<SymbolInfo>(), 88);
        assert_eq!(core::mem::align_of::<SymbolInfo>(), 8);
        assert_eq!(offset_of!(SymbolInfo, size_of_struct), 0x00);
        assert_eq!(offset_of!(SymbolInfo, type_index), 0x04);
        assert_eq!(offset_of!(SymbolInfo, reserved), 0x08);
        assert_eq!(offset_of!(SymbolInfo, index), 0x18);
        assert_eq!(offset_of!(SymbolInfo, size), 0x1c);
        assert_eq!(offset_of!(SymbolInfo, mod_base), 0x20);
        assert_eq!(offset_of!(SymbolInfo, flags), 0x28);
        assert_eq!(offset_of!(SymbolInfo, value), 0x30);
        assert_eq!(offset_of!(SymbolInfo, address), 0x38);
        assert_eq!(offset_of!(SymbolInfo, register), 0x40);
        assert_eq!(offset_of!(SymbolInfo, scope), 0x44);
        assert_eq!(offset_of!(SymbolInfo, tag), 0x48);
        assert_eq!(offset_of!(SymbolInfo, name_len), 0x4c);
        assert_eq!(offset_of!(SymbolInfo, max_name_len), 0x50);
        assert_eq!(offset_of!(SymbolInfo, name), 0x54);

        let sym = SymbolInfo {
            size_of_struct: size_of::<SymbolInfo>() as u32,
            mod_base: 0x0000_7ff6_0000_0000,
            address: 0x0000_7ff6_0001_2340,
            max_name_len: 256,
            ..Default::default()
        };
        assert_eq!(sym.size_of_struct, 88);
        assert_eq!(sym.max_name_len, 256);

        assert_eq!(size_of::<DnsRecordW32>(), 40);
        assert_eq!(core::mem::align_of::<DnsRecordW32>(), 4);
        assert_eq!(offset_of!(DnsRecordW32, p_next), 0x00);
        assert_eq!(offset_of!(DnsRecordW32, p_name), 0x04);
        assert_eq!(offset_of!(DnsRecordW32, w_type), 0x08);
        assert_eq!(offset_of!(DnsRecordW32, w_data_length), 0x0a);
        assert_eq!(offset_of!(DnsRecordW32, flags), 0x0c);
        assert_eq!(offset_of!(DnsRecordW32, dw_ttl), 0x10);
        assert_eq!(offset_of!(DnsRecordW32, dw_reserved), 0x14);
        assert_eq!(offset_of!(DnsRecordW32, data), 0x18);

        assert_eq!(size_of::<DnsRecordW64>(), 56);
        assert_eq!(core::mem::align_of::<DnsRecordW64>(), 8);
        assert_eq!(offset_of!(DnsRecordW64, p_next), 0x00);
        assert_eq!(offset_of!(DnsRecordW64, p_name), 0x08);
        assert_eq!(offset_of!(DnsRecordW64, w_type), 0x10);
        assert_eq!(offset_of!(DnsRecordW64, w_data_length), 0x12);
        assert_eq!(offset_of!(DnsRecordW64, flags), 0x14);
        assert_eq!(offset_of!(DnsRecordW64, dw_ttl), 0x18);
        assert_eq!(offset_of!(DnsRecordW64, dw_reserved), 0x1c);
        assert_eq!(offset_of!(DnsRecordW64, data), 0x20);

        let rec = DnsRecordW64 {
            w_type: 1, // DNS_TYPE_A
            w_data_length: 4,
            dw_ttl: 300,
            data: [0x0100_007f, 0, 0],
            ..Default::default()
        };
        assert_eq!(rec.w_type, 1);
        assert_eq!(rec.w_data_length, 4);
        assert_eq!(rec.dw_ttl, 300);

        assert_eq!(size_of::<Margins>(), 16);
        assert_eq!(core::mem::align_of::<Margins>(), 4);
        assert_eq!(offset_of!(Margins, cx_left_width), 0x00);
        assert_eq!(offset_of!(Margins, cx_right_width), 0x04);
        assert_eq!(offset_of!(Margins, cy_top_height), 0x08);
        assert_eq!(offset_of!(Margins, cy_bottom_height), 0x0c);

        let margins = Margins {
            cx_left_width: -1,
            cx_right_width: -1,
            cy_top_height: -1,
            cy_bottom_height: -1,
        };
        assert_eq!(margins.cx_left_width, -1);
        assert_eq!(margins.cy_bottom_height, -1);
    }

    #[test]
    fn linux_rusage_rlimit64_and_cpuset_layouts_and_contract() {
        assert_eq!(size_of::<LinuxTimeval64>(), 16);
        assert_eq!(core::mem::align_of::<LinuxTimeval64>(), 8);
        assert_eq!(offset_of!(LinuxTimeval64, tv_sec), 0x00);
        assert_eq!(offset_of!(LinuxTimeval64, tv_usec), 0x08);

        assert_eq!(size_of::<LinuxTimeval32>(), 8);
        assert_eq!(core::mem::align_of::<LinuxTimeval32>(), 4);
        assert_eq!(offset_of!(LinuxTimeval32, tv_sec), 0x00);
        assert_eq!(offset_of!(LinuxTimeval32, tv_usec), 0x04);

        assert_eq!(size_of::<LinuxRusage64>(), 144);
        assert_eq!(core::mem::align_of::<LinuxRusage64>(), 8);
        assert_eq!(offset_of!(LinuxRusage64, ru_utime), 0x00);
        assert_eq!(offset_of!(LinuxRusage64, ru_stime), 0x10);
        assert_eq!(offset_of!(LinuxRusage64, ru_maxrss), 0x20);
        assert_eq!(offset_of!(LinuxRusage64, ru_ixrss), 0x28);
        assert_eq!(offset_of!(LinuxRusage64, ru_idrss), 0x30);
        assert_eq!(offset_of!(LinuxRusage64, ru_isrss), 0x38);
        assert_eq!(offset_of!(LinuxRusage64, ru_minflt), 0x40);
        assert_eq!(offset_of!(LinuxRusage64, ru_majflt), 0x48);
        assert_eq!(offset_of!(LinuxRusage64, ru_nswap), 0x50);
        assert_eq!(offset_of!(LinuxRusage64, ru_inblock), 0x58);
        assert_eq!(offset_of!(LinuxRusage64, ru_oublock), 0x60);
        assert_eq!(offset_of!(LinuxRusage64, ru_msgsnd), 0x68);
        assert_eq!(offset_of!(LinuxRusage64, ru_msgrcv), 0x70);
        assert_eq!(offset_of!(LinuxRusage64, ru_nsignals), 0x78);
        assert_eq!(offset_of!(LinuxRusage64, ru_nvcsw), 0x80);
        assert_eq!(offset_of!(LinuxRusage64, ru_nivcsw), 0x88);

        assert_eq!(size_of::<LinuxRusage32>(), 72);
        assert_eq!(core::mem::align_of::<LinuxRusage32>(), 4);
        assert_eq!(offset_of!(LinuxRusage32, ru_utime), 0x00);
        assert_eq!(offset_of!(LinuxRusage32, ru_stime), 0x08);
        assert_eq!(offset_of!(LinuxRusage32, ru_maxrss), 0x10);
        assert_eq!(offset_of!(LinuxRusage32, ru_ixrss), 0x14);
        assert_eq!(offset_of!(LinuxRusage32, ru_idrss), 0x18);
        assert_eq!(offset_of!(LinuxRusage32, ru_isrss), 0x1c);
        assert_eq!(offset_of!(LinuxRusage32, ru_minflt), 0x20);
        assert_eq!(offset_of!(LinuxRusage32, ru_majflt), 0x24);
        assert_eq!(offset_of!(LinuxRusage32, ru_nswap), 0x28);
        assert_eq!(offset_of!(LinuxRusage32, ru_inblock), 0x2c);
        assert_eq!(offset_of!(LinuxRusage32, ru_oublock), 0x30);
        assert_eq!(offset_of!(LinuxRusage32, ru_msgsnd), 0x34);
        assert_eq!(offset_of!(LinuxRusage32, ru_msgrcv), 0x38);
        assert_eq!(offset_of!(LinuxRusage32, ru_nsignals), 0x3c);
        assert_eq!(offset_of!(LinuxRusage32, ru_nvcsw), 0x40);
        assert_eq!(offset_of!(LinuxRusage32, ru_nivcsw), 0x44);

        let ru = LinuxRusage64 {
            ru_utime: LinuxTimeval64 {
                tv_sec: 1,
                tv_usec: 500_000,
            },
            ru_maxrss: 4096,
            ..Default::default()
        };
        assert_eq!(ru.ru_utime.tv_sec, 1);
        assert_eq!(ru.ru_maxrss, 4096);

        assert_eq!(size_of::<LinuxRlimit64>(), 16);
        assert_eq!(core::mem::align_of::<LinuxRlimit64>(), 8);
        assert_eq!(offset_of!(LinuxRlimit64, rlim_cur), 0x00);
        assert_eq!(offset_of!(LinuxRlimit64, rlim_max), 0x08);

        let lim = LinuxRlimit64 {
            rlim_cur: 1024,
            rlim_max: u64::MAX, // RLIM_INFINITY
        };
        assert_eq!(lim.rlim_cur, 1024);
        assert_eq!(lim.rlim_max, u64::MAX);

        assert_eq!(size_of::<CpuSet64>(), 128);
        assert_eq!(core::mem::align_of::<CpuSet64>(), 8);
        assert_eq!(offset_of!(CpuSet64, bits), 0x00);

        assert_eq!(size_of::<CpuSet32>(), 128);
        assert_eq!(core::mem::align_of::<CpuSet32>(), 4);
        assert_eq!(offset_of!(CpuSet32, bits), 0x00);

        let mut cpus = CpuSet64::default();
        cpus.bits[0] |= 1u64 << 0;
        cpus.bits[65 / 64] |= 1u64 << (65 % 64);
        assert_ne!(cpus.bits[0] & 1, 0);
        assert_ne!(cpus.bits[1] & (1u64 << 1), 0);
    }

    #[test]
    fn windows_unwind_and_exception_layouts_and_contract() {
        assert_eq!(size_of::<RuntimeFunction64>(), 12);
        assert_eq!(core::mem::align_of::<RuntimeFunction64>(), 4);
        assert_eq!(offset_of!(RuntimeFunction64, begin_address), 0x00);
        assert_eq!(offset_of!(RuntimeFunction64, end_address), 0x04);
        assert_eq!(offset_of!(RuntimeFunction64, unwind_info_address), 0x08);

        assert_eq!(size_of::<UnwindInfoHeader>(), 4);
        assert_eq!(core::mem::align_of::<UnwindInfoHeader>(), 1);
        assert_eq!(offset_of!(UnwindInfoHeader, version_and_flags), 0x00);
        assert_eq!(offset_of!(UnwindInfoHeader, size_of_prolog), 0x01);
        assert_eq!(offset_of!(UnwindInfoHeader, count_of_codes), 0x02);
        assert_eq!(offset_of!(UnwindInfoHeader, frame_register_and_offset), 0x03);

        let rf = RuntimeFunction64 {
            begin_address: 0x1000,
            end_address: 0x1080,
            unwind_info_address: 0x4000,
        };
        assert_eq!(rf.end_address - rf.begin_address, 0x80);

        let ui = UnwindInfoHeader {
            version_and_flags: (1 << 3) | 1, // Version 1, UNW_FLAG_EHANDLER
            size_of_prolog: 12,
            count_of_codes: 4,
            frame_register_and_offset: 0,
        };
        assert_eq!(ui.version_and_flags & 0x7, 1);
        assert_eq!(ui.version_and_flags >> 3, 1);

        assert_eq!(size_of::<ExceptionRecord32>(), 80);
        assert_eq!(core::mem::align_of::<ExceptionRecord32>(), 4);
        assert_eq!(offset_of!(ExceptionRecord32, exception_code), 0x00);
        assert_eq!(offset_of!(ExceptionRecord32, exception_flags), 0x04);
        assert_eq!(offset_of!(ExceptionRecord32, exception_record), 0x08);
        assert_eq!(offset_of!(ExceptionRecord32, exception_address), 0x0c);
        assert_eq!(offset_of!(ExceptionRecord32, number_parameters), 0x10);
        assert_eq!(offset_of!(ExceptionRecord32, exception_information), 0x14);

        assert_eq!(size_of::<ExceptionRecord64>(), 152);
        assert_eq!(core::mem::align_of::<ExceptionRecord64>(), 8);
        assert_eq!(offset_of!(ExceptionRecord64, exception_code), 0x00);
        assert_eq!(offset_of!(ExceptionRecord64, exception_flags), 0x04);
        assert_eq!(offset_of!(ExceptionRecord64, exception_record), 0x08);
        assert_eq!(offset_of!(ExceptionRecord64, exception_address), 0x10);
        assert_eq!(offset_of!(ExceptionRecord64, number_parameters), 0x18);
        assert_eq!(offset_of!(ExceptionRecord64, unused_alignment), 0x1c);
        assert_eq!(offset_of!(ExceptionRecord64, exception_information), 0x20);

        assert_eq!(size_of::<ExceptionPointers32>(), 8);
        assert_eq!(core::mem::align_of::<ExceptionPointers32>(), 4);
        assert_eq!(offset_of!(ExceptionPointers32, exception_record), 0x00);
        assert_eq!(offset_of!(ExceptionPointers32, context_record), 0x04);

        assert_eq!(size_of::<ExceptionPointers64>(), 16);
        assert_eq!(core::mem::align_of::<ExceptionPointers64>(), 8);
        assert_eq!(offset_of!(ExceptionPointers64, exception_record), 0x00);
        assert_eq!(offset_of!(ExceptionPointers64, context_record), 0x08);
    }

    #[test]
    fn linux_clone_args_robust_list_and_rseq_layouts_and_contract() {
        assert_eq!(size_of::<LinuxCloneArgs>(), 88);
        assert_eq!(core::mem::align_of::<LinuxCloneArgs>(), 8);
        assert_eq!(offset_of!(LinuxCloneArgs, flags), 0x00);
        assert_eq!(offset_of!(LinuxCloneArgs, pidfd), 0x08);
        assert_eq!(offset_of!(LinuxCloneArgs, child_tid), 0x10);
        assert_eq!(offset_of!(LinuxCloneArgs, parent_tid), 0x18);
        assert_eq!(offset_of!(LinuxCloneArgs, exit_signal), 0x20);
        assert_eq!(offset_of!(LinuxCloneArgs, stack), 0x28);
        assert_eq!(offset_of!(LinuxCloneArgs, stack_size), 0x30);
        assert_eq!(offset_of!(LinuxCloneArgs, tls), 0x38);
        assert_eq!(offset_of!(LinuxCloneArgs, set_tid), 0x40);
        assert_eq!(offset_of!(LinuxCloneArgs, set_tid_size), 0x48);
        assert_eq!(offset_of!(LinuxCloneArgs, cgroup), 0x50);

        assert_eq!(size_of::<RobustListHead64>(), 24);
        assert_eq!(core::mem::align_of::<RobustListHead64>(), 8);
        assert_eq!(offset_of!(RobustListHead64, list_next), 0x00);
        assert_eq!(offset_of!(RobustListHead64, futex_offset), 0x08);
        assert_eq!(offset_of!(RobustListHead64, list_op_pending), 0x10);

        assert_eq!(size_of::<RobustListHead32>(), 12);
        assert_eq!(core::mem::align_of::<RobustListHead32>(), 4);
        assert_eq!(offset_of!(RobustListHead32, list_next), 0x00);
        assert_eq!(offset_of!(RobustListHead32, futex_offset), 0x04);
        assert_eq!(offset_of!(RobustListHead32, list_op_pending), 0x08);

        assert_eq!(size_of::<LinuxRseq>(), 32);
        assert_eq!(core::mem::align_of::<LinuxRseq>(), 32);
        assert_eq!(offset_of!(LinuxRseq, cpu_id_start), 0x00);
        assert_eq!(offset_of!(LinuxRseq, cpu_id), 0x04);
        assert_eq!(offset_of!(LinuxRseq, rseq_cs), 0x08);
        assert_eq!(offset_of!(LinuxRseq, flags), 0x10);
        assert_eq!(offset_of!(LinuxRseq, node_id), 0x14);
        assert_eq!(offset_of!(LinuxRseq, mm_cid), 0x18);

        let rseq = LinuxRseq {
            cpu_id_start: 0,
            cpu_id: u32::MAX, // RSEQ_CPU_ID_UNINITIALIZED
            ..Default::default()
        };
        assert_eq!(rseq.cpu_id, u32::MAX);
    }
}
