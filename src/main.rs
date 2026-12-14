// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
#![no_std]
#![no_main]

use core::panic::PanicInfo;
use core::ffi::c_void;
/// Largest boot file the loader reads: 64 MiB (debug kernels with the font engine exceed 32 MiB).
const BOOT_FILE_MAX: usize = 64 << 20;
/// Physical window the kernel image is linked into (kernel/linker.ld: 32 MiB); 32 MiB covers debug builds.
const KERNEL_WINDOW: u64 = 32 << 20; const KERNEL_WINDOW_PAGES: usize = (32 << 20) / 4096;

#[repr(C)]
struct Header { signature: u64, revision: u32, size: u32, crc: u32, reserved: u32 }
#[repr(C)]
struct SystemTable {
    header: Header, vendor: *const u16, revision: u32, console_in_handle: usize,
    console_in: usize, console_out_handle: usize, console_out: usize,
    stderr_handle: usize, stderr: usize, runtime: usize, boot: *const BootServices,
    table_count: usize, tables: *const ConfigTable,
}
#[repr(C)]
struct ConfigTable { guid: Guid, table: *const u8 }
#[repr(C)]
struct BootServices {
    header: Header, raise_tpl: usize, restore_tpl: usize,
    allocate_pages: extern "efiapi" fn(u32, u32, usize, *mut u64) -> usize,
    free_pages: extern "efiapi" fn(u64, usize) -> usize,
    get_memory_map: extern "efiapi" fn(*mut usize, *mut u8, *mut usize, *mut usize, *mut u32) -> usize,
    allocate_pool: usize, free_pool: extern "efiapi" fn(*mut c_void) -> usize, after_map: [usize; 9],
    handle_protocol: extern "efiapi" fn(usize, *const Guid, *mut *mut c_void) -> usize,
    after_handle: [usize; 9],
    exit_boot_services: extern "efiapi" fn(usize, usize) -> usize,
    after_exit: [usize; 10],
    locate_protocol: extern "efiapi" fn(*const Guid, *const c_void, *mut *mut c_void) -> usize,
}
#[repr(C)]
struct EfiBlockIoMedia {
    media_id: u32,
    removable_media: u8,
    media_present: u8,
    logical_partition: u8,
    read_only: u8,
    write_caching: u8,
    block_size: u32,
    io_align: u32,
    last_block: u64,
}
#[repr(C)]
struct EfiBlockIo {
    revision: u64,
    media: *const EfiBlockIoMedia,
    reset: extern "efiapi" fn(*mut EfiBlockIo, u8) -> usize,
    read_blocks: extern "efiapi" fn(*mut EfiBlockIo, u32, u64, usize, *mut u8) -> usize,
}
fn capture_live_esp(services: &BootServices, image: usize) -> (u64, u64) {
    const BLOCK_IO_GUID: Guid = Guid { a: 0x964e5b21, b: 0x6459, c: 0x11d2, d: [0x8e, 0x39, 0x00, 0xa0, 0xc9, 0x69, 0x72, 0x3b] };
    let mut loaded = core::ptr::null_mut();
    if (services.handle_protocol)(image, &LOADED_IMAGE_GUID, &mut loaded) != 0 || loaded.is_null() { return (0, 0); }
    let dev = unsafe { (*(loaded as *const LoadedImage)).device };
    let mut bio_ptr = core::ptr::null_mut();
    if (services.handle_protocol)(dev, &BLOCK_IO_GUID, &mut bio_ptr) != 0 || bio_ptr.is_null() { return (0, 0); }
    let bio = bio_ptr as *mut EfiBlockIo;
    let media_ptr = unsafe { (*bio).media };
    if media_ptr.is_null() { return (0, 0); }
    let media = unsafe { &*media_ptr };
    if media.media_present == 0 || media.block_size < 512 || media.block_size % 512 != 0 { return (0, 0); }
    let total_bytes = media.last_block.saturating_add(1).saturating_mul(media.block_size as u64);
    if total_bytes < 512 * 1024 || total_bytes > 128 * 1024 * 1024 { return (0, 0); }
    let mut addr = 0u64;
    if (services.allocate_pages)(0, 2, (total_bytes as usize).div_ceil(4096), &mut addr) != 0 || addr == 0 { return (0, 0); }
    let bsz = media.block_size as usize;
    let chunk_blocks = ((1 << 20) / bsz).max(1);
    let total_blocks = media.last_block + 1;
    let mut lba = 0u64;
    while lba < total_blocks {
        let count = (total_blocks - lba).min(chunk_blocks as u64) as usize;
        let bytes = count * bsz;
        let dst = (addr + lba * bsz as u64) as *mut u8;
        if unsafe { ((*bio).read_blocks)(bio, media.media_id, lba, bytes, dst) } != 0 { return (0, 0); }
        lba += count as u64;
    }
    log(b"HKOS_LIVE_ESP_RAM_OK\r\n");
    (addr, total_bytes)
}
#[repr(C)] struct LoadedImage { revision: u32, parent: usize, system: usize, device: usize, path: usize, reserved: usize, options_size: u32, options: usize, image_base: usize, image_size: u64, code_type: u32, data_type: u32, unload: usize }
#[repr(C)] struct SimpleFs { revision: u64, open_volume: extern "efiapi" fn(*mut SimpleFs, *mut *mut File) -> usize }
#[repr(C)] struct File { revision: u64, open: extern "efiapi" fn(*mut File, *mut *mut File, *const u16, u64, u64) -> usize, close: extern "efiapi" fn(*mut File) -> usize, delete: usize, read: extern "efiapi" fn(*mut File, *mut usize, *mut u8) -> usize,
    write: extern "efiapi" fn(*mut File, *mut usize, *const u8) -> usize, get_position: usize, set_position: extern "efiapi" fn(*mut File, u64) -> usize, get_info: usize, set_info: usize, flush: extern "efiapi" fn(*mut File) -> usize }
const LOADED_IMAGE_GUID: Guid = Guid { a: 0x5b1b31a1, b: 0x9562, c: 0x11d2, d: [0x8e, 0x3f, 0x00, 0xa0, 0xc9, 0x69, 0x72, 0x3b] };
const SIMPLE_FS_GUID: Guid = Guid { a: 0x964e5b22, b: 0x6459, c: 0x11d2, d: [0x8e, 0x39, 0x00, 0xa0, 0xc9, 0x69, 0x72, 0x3b] };
#[repr(C)]
struct RuntimeServices {
    header: Header, time: [usize; 6],
    get_variable: extern "efiapi" fn(*const u16, *const Guid, *mut u32, *mut usize, *mut u8) -> usize,
    get_next_variable_name: usize,
    set_variable: extern "efiapi" fn(*const u16, *const Guid, u32, usize, *const u8) -> usize,
    next_high: usize,
    reset_system: extern "efiapi" fn(u32, usize, usize, *const u8) -> !,
}
const GLOBAL_VAR: Guid = Guid { a: 0x8be4df61, b: 0x93ca, c: 0x11d2, d: [0xaa, 0x0d, 0x00, 0xe0, 0x98, 0x03, 0x2b, 0x8c] };
const DEVICE_PATH_GUID: Guid = Guid { a: 0x09576e91, b: 0x6d3f, c: 0x11d2, d: [0x8e, 0x39, 0x00, 0xa0, 0xc9, 0x69, 0x72, 0x3b] };
/// ASCII -> NUL-terminated UCS-2 in a fixed buffer.
fn ucs2(s: &[u8], out: &mut [u16; 64]) -> usize { let n = s.len().min(63); for i in 0..n { out[i] = s[i] as u16; } out[n] = 0; n + 1 }
static mut OPTION: [u8; 2048] = [0; 2048];
static mut VARBUF: [u8; 2048] = [0; 2048];
/// Dual boot with a shared ESP: when this (live) loader finds another volume holding an HKOS
/// install (\EFI\HKOS\KERNEL.ELF) that the firmware does not know yet, it adds a
/// "HashKineticOS" Boot#### entry (kept first in BootOrder, other entries untouched), sets BootNext
/// and restarts into it. Existing entries are never modified; a matching entry means nothing is done.
fn register_installed(system: &SystemTable, services: &BootServices, image: usize) {
    if system.runtime == 0 { return; }
    let rt = unsafe { &*(system.runtime as *const RuntimeServices) };
    let mut loaded = core::ptr::null_mut();
    if (services.handle_protocol)(image, &LOADED_IMAGE_GUID, &mut loaded) != 0 || loaded.is_null() { return; }
    let own = unsafe { (*(loaded as *const LoadedImage)).device };
    let locate: extern "efiapi" fn(u32, *const Guid, *const c_void, *mut usize, *mut *mut usize) -> usize = unsafe { core::mem::transmute(services.after_exit[9]) };
    // Fast-boot firmware connects only the boot disk: connect every block device so other disks' ESPs get a file system.
    let connect: extern "efiapi" fn(usize, *const usize, *const c_void, u8) -> usize = unsafe { core::mem::transmute(services.after_exit[3]) };
    const BLOCK_IO_GUID: Guid = Guid { a: 0x964e5b21, b: 0x6459, c: 0x11d2, d: [0x8e, 0x39, 0x00, 0xa0, 0xc9, 0x69, 0x72, 0x3b] };
    let (mut bc, mut bh) = (0usize, core::ptr::null_mut());
    let _ = BLOCK_IO_GUID;
    // AllHandles: controllers (e.g. AHCI/NVMe/USB) whose other disks were never enumerated by a targeted fast boot.
    if locate(0, core::ptr::null(), core::ptr::null(), &mut bc, &mut bh) == 0 && !bh.is_null() { for i in 0..bc.min(4096) { let _ = connect(unsafe { *bh.add(i) }, core::ptr::null(), core::ptr::null(), 1); } }
    let (mut count, mut handles) = (0usize, core::ptr::null_mut());
    if locate(2, &SIMPLE_FS_GUID, core::ptr::null(), &mut count, &mut handles) != 0 || handles.is_null() { log(b"HKOS_BOOT_ENTRY_NO_VOLUMES\r\n"); return; }
    log(b"HKOS_BOOT_ENTRY_SCAN volumes="); log_number(count as u64); log(b"\r\n");
    let mut probe = [0u16; 64]; ucs2(b"\\EFI\\HKOS\\KERNEL.ELF", &mut probe);
    for i in 0..count.min(64) {
        let h = unsafe { *handles.add(i) }; if h == own { continue; }
        let mut fs = core::ptr::null_mut();
        if (services.handle_protocol)(h, &SIMPLE_FS_GUID, &mut fs) != 0 || fs.is_null() { continue; }
        let fs = fs as *mut SimpleFs; let mut root = core::ptr::null_mut();
        if unsafe { ((*fs).open_volume)(fs, &mut root) } != 0 || root.is_null() { continue; }
        let mut f = core::ptr::null_mut();
        let found = unsafe { ((*root).open)(root, &mut f, probe.as_ptr(), 1, 0) } == 0 && !f.is_null();
        unsafe { if found { ((*f).close)(f); } ((*root).close)(root); }
        if !found { continue; }
        log(b"HKOS_BOOT_ENTRY_FOUND_INSTALL\r\n");
        let mut dp = core::ptr::null_mut();
        if (services.handle_protocol)(h, &DEVICE_PATH_GUID, &mut dp) != 0 || dp.is_null() { log(b"HKOS_BOOT_ENTRY_NO_PATH\r\n"); continue; }
        // Load option: attributes, path length, description, device path (+ file node + end).
        let opt = unsafe { &mut *core::ptr::addr_of_mut!(OPTION) };
        let mut n = 6usize; for c in b"HashKineticOS\0" { opt[n] = *c; opt[n + 1] = 0; n += 2; }
        let path_start = n; let src = dp as *const u8; let mut o = 0usize;
        loop { let (t, st, len) = unsafe { (*src.add(o), *src.add(o + 1), u16::from_le_bytes([*src.add(o + 2), *src.add(o + 3)]) as usize) };
            if t == 0x7f && st == 0xff { break; } if len < 4 || n + len > 1700 { o = usize::MAX; break; }
            // Short-form path from the HD(partition GUID) node: survives the disk moving to another port/controller.
            if t == 4 && st == 1 { n = path_start; }
            for k in 0..len { opt[n + k] = unsafe { *src.add(o + k) }; } n += len; o += len; }
        if n == path_start || opt[path_start] != 4 || opt[path_start + 1] != 1 { log(b"HKOS_BOOT_ENTRY_NO_HD_NODE\r\n"); continue; }
        if o == usize::MAX { log(b"HKOS_BOOT_ENTRY_BAD_PATH\r\n"); continue; }
        let mut file = [0u16; 64]; let fl = ucs2(b"\\EFI\\HKOS\\BOOTX64.EFI", &mut file);
        opt[n] = 4; opt[n + 1] = 4; opt[n + 2..n + 4].copy_from_slice(&((4 + fl * 2) as u16).to_le_bytes()); n += 4;
        for c in &file[..fl] { opt[n..n + 2].copy_from_slice(&c.to_le_bytes()); n += 2; }
        opt[n..n + 4].copy_from_slice(&[0x7f, 0xff, 4, 0]); n += 4;
        opt[0..4].copy_from_slice(&1u32.to_le_bytes()); opt[4..6].copy_from_slice(&((n - path_start) as u16).to_le_bytes());
        let mut name = [0u16; 64];
        let hex = |v: u16, out: &mut [u16; 64]| { ucs2(b"Boot0000", out); for k in 0..4 { let d = ((v >> (12 - k * 4)) & 0xf) as u8; out[4 + k] = (if d < 10 { b'0' + d } else { b'A' + d - 10 }) as u16; } };
        let var = unsafe { &mut *core::ptr::addr_of_mut!(VARBUF) };
        let mut free = None;
        for num in 0..0x400u16 {
            hex(num, &mut name); let mut attr = 0u32; let mut sz = var.len();
            let st = (rt.get_variable)(name.as_ptr(), &GLOBAL_VAR, &mut attr, &mut sz, var.as_mut_ptr());
            if st == 0 && sz == n && var[..n] == opt[..n] { log(b"HKOS_BOOT_ENTRY_PRESENT\r\n"); free = None; break; }
            if st == 0x8000_0000_0000_000e && free.is_none() { free = Some(num); }
            if st != 0 && st != 0x8000_0000_0000_000e && st != 0x8000_0000_0000_0005 { log(b"HKOS_BOOT_ENTRY_VAR_STATUS="); log_number(st as u64 & 0xff); log(b"\r\n"); free = None; break; }
        }
        let Some(num) = free else { continue; };
        // Reboot-loop guard: firmware that drops new entries (some vendors; QEMU with -boot order) gets ONE attempt per install.
        const HKOS_VAR: Guid = Guid { a: 0x484b4f53, b: 0x4b49, c: 0x4e45, d: [0x54, 0x49, 0x43, 0x4f, 0x53, 0x01, 0x00, 0x01] };
        let mut tried = [0u16; 64]; ucs2(b"HKOSBootEntryTried", &mut tried);
        { let mut attr = 0u32; let mut sz = var.len(); if (rt.get_variable)(tried.as_ptr(), &HKOS_VAR, &mut attr, &mut sz, var.as_mut_ptr()) == 0 && sz == n && var[..n] == opt[..n] {
            log(b"HKOS_BOOT_ENTRY_NOT_KEPT_BY_FIRMWARE (add \\EFI\\HKOS\\BOOTX64.EFI in the firmware boot menu)\r\n"); continue; } }
        let _ = (rt.set_variable)(tried.as_ptr(), &HKOS_VAR, 7, n, opt.as_ptr());
        hex(num, &mut name);
        if (rt.set_variable)(name.as_ptr(), &GLOBAL_VAR, 7, n, opt.as_ptr()) != 0 { log(b"HKOS_BOOT_ENTRY_ERROR\r\n"); continue; }
        { let mut attr = 0u32; let mut sz = var.len(); if (rt.get_variable)(name.as_ptr(), &GLOBAL_VAR, &mut attr, &mut sz, var.as_mut_ptr()) != 0 || sz != n || var[..n] != opt[..n] { log(b"HKOS_BOOT_ENTRY_READBACK_ERROR\r\n"); continue; } }
        let mut order_name = [0u16; 64]; ucs2(b"BootOrder", &mut order_name);
        let mut attr = 0u32; let mut sz = var.len() - 2;
        let st = (rt.get_variable)(order_name.as_ptr(), &GLOBAL_VAR, &mut attr, &mut sz, var[2..].as_mut_ptr());
        if st != 0 { sz = 0; }
        var[0..2].copy_from_slice(&num.to_le_bytes());
        let _ = (rt.set_variable)(order_name.as_ptr(), &GLOBAL_VAR, 7, sz + 2, var.as_ptr());
        let mut next = [0u16; 64]; ucs2(b"BootNext", &mut next);
        let _ = (rt.set_variable)(next.as_ptr(), &GLOBAL_VAR, 7, 2, num.to_le_bytes().as_ptr());
        log(b"HKOS_BOOT_ENTRY_ADDED Boot"); log_number(num as u64); log(b"\r\n");
        (rt.reset_system)(0, 0, 0, core::ptr::null());
    }
}
fn read_boot_file(services: &BootServices, image: usize, name: &[u16], buffer: *mut u8, cap: usize) -> Option<&'static [u8]> {
    let mut loaded = core::ptr::null_mut();
    if (services.handle_protocol)(image, &LOADED_IMAGE_GUID, &mut loaded) != 0 || loaded.is_null() { return None; }
    let device = unsafe { (*(loaded as *const LoadedImage)).device };
    let mut fs = core::ptr::null_mut();
    if (services.handle_protocol)(device, &SIMPLE_FS_GUID, &mut fs) != 0 || fs.is_null() { return None; }
    let mut root = core::ptr::null_mut(); let fs = fs as *mut SimpleFs;
    if unsafe { ((*fs).open_volume)(fs, &mut root) } != 0 || root.is_null() { return None; }
    let mut file = core::ptr::null_mut();
    if unsafe { ((*root).open)(root, &mut file, name.as_ptr(), 1, 0) } != 0 || file.is_null() { unsafe { ((*root).close)(root); } return None; }
    let mut size = cap;
    let status = unsafe { ((*file).read)(file, &mut size, buffer) };
    unsafe { ((*file).close)(file); ((*root).close)(root); }
    if status != 0 || size == 0 || size == cap { return None; }
    Some(unsafe { core::slice::from_raw_parts(buffer, size) })
}
/// Rewrites an existing file's first bytes in place (the fixed-size A/B slot state); never creates files.
fn rewrite_boot_file(services: &BootServices, image: usize, name: &[u16], data: &[u8]) -> bool {
    let mut loaded = core::ptr::null_mut();
    if (services.handle_protocol)(image, &LOADED_IMAGE_GUID, &mut loaded) != 0 || loaded.is_null() { return false; }
    let device = unsafe { (*(loaded as *const LoadedImage)).device };
    let mut fs = core::ptr::null_mut();
    if (services.handle_protocol)(device, &SIMPLE_FS_GUID, &mut fs) != 0 || fs.is_null() { return false; }
    let mut root = core::ptr::null_mut(); let fs = fs as *mut SimpleFs;
    if unsafe { ((*fs).open_volume)(fs, &mut root) } != 0 || root.is_null() { return false; }
    let mut file = core::ptr::null_mut();
    if unsafe { ((*root).open)(root, &mut file, name.as_ptr(), 3, 0) } != 0 || file.is_null() { unsafe { ((*root).close)(root); } return false; }
    let mut n = data.len();
    let ok = unsafe { ((*file).set_position)(file, 0) == 0 && ((*file).write)(file, &mut n, data.as_ptr()) == 0 && n == data.len() && ((*file).flush)(file) == 0 };
    unsafe { ((*file).close)(file); ((*root).close)(root); }
    ok
}
static mut SLOTBUF: [u8; 1024] = [0; 1024];
fn slot_path(prefix: &[u8], slot: u16, file: &[u8], out: &mut [u16; 64]) {
    let mut b = [0u8; 63]; let mut n = 0;
    for part in [prefix, &hkos_boot::slots::dir_name(slot)[..], b"\\", file] { for &c in part { if n < 63 { b[n] = c; n += 1; } } }
    ucs2(&b[..n], out);
}
#[repr(C)]
#[derive(PartialEq, Eq)]
struct Guid { a: u32, b: u16, c: u16, d: [u8; 8] }
#[repr(C)]
struct GraphicsOutput { query_mode: extern "efiapi" fn(*mut GraphicsOutput, u32, *mut usize, *mut *mut GraphicsInfo) -> usize, set_mode: extern "efiapi" fn(*mut GraphicsOutput, u32) -> usize, blt: usize, mode: *const GraphicsMode }
#[repr(C)]
struct GraphicsMode { max_mode: u32, mode: u32, info: *const GraphicsInfo, size: usize, base: u64, framebuffer_size: usize }
#[repr(C)]
struct GraphicsInfo { version: u32, width: u32, height: u32, format: u32, masks: [u32; 4], stride: u32 }
const GOP_GUID: Guid = Guid { a: 0x9042a9de, b: 0x23dc, c: 0x4a38, d: [0x96, 0xfb, 0x7a, 0xde, 0xd0, 0x80, 0x51, 0x6a] };
const ACPI2_GUID: Guid = Guid { a: 0x8868e871, b: 0xe4f1, c: 0x11d3, d: [0xbc, 0x22, 0x00, 0x80, 0xc7, 0x3c, 0x88, 0x81] };
#[repr(align(16))]
struct MapBuffer([u8; 65536]);
static mut MEMORY_MAP: MapBuffer = MapBuffer([0; 65536]);
#[repr(C, packed)]
#[derive(Clone, Copy)]
struct IdtEntry { low: u16, selector: u16, ist: u8, flags: u8, middle: u16, high: u32, zero: u32 }
const EMPTY_IDT: IdtEntry = IdtEntry { low: 0, selector: 0, ist: 0, flags: 0, middle: 0, high: 0, zero: 0 };
#[repr(C, packed)]
struct IdtPointer { limit: u16, base: u64 }
static mut IDT: [IdtEntry; 256] = [EMPTY_IDT; 256];
#[no_mangle]
static HKOS_TICKS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

core::arch::global_asm!(
    ".global hkos_breakpoint",
    "hkos_breakpoint:",
    "push rax", "push rdx",
    "mov dx, 0x3f8", "mov al, 0x42", "out dx, al",
    "pop rdx", "pop rax", "iretq",
    ".global hkos_fatal_exception",
    "hkos_fatal_exception:",
    "cli", "mov dx, 0x3f8", "mov al, 0x46", "out dx, al",
    "2:", "hlt", "jmp 2b",
    ".global hkos_timer_interrupt",
    "hkos_timer_interrupt:",
    "push rax", "push rdx", "lock inc qword ptr [rip + HKOS_TICKS]",
    "mov dx, 0x20", "mov al, 0x20", "out dx, al",
    "pop rdx", "pop rax", "iretq"
);
unsafe extern "C" { fn hkos_breakpoint(); fn hkos_fatal_exception(); fn hkos_timer_interrupt(); }
unsafe fn port_out(port: u16, value: u8) { core::arch::asm!("out dx, al", in("dx") port, in("al") value, options(nomem, nostack)); }
fn init_interrupts() {
    let selector: u16;
    unsafe { core::arch::asm!("mov {0:x}, cs", out(reg) selector, options(nomem, nostack)); }
    let address = hkos_breakpoint as *const () as u64;
    let entry = IdtEntry { low: address as u16, selector, ist: 0, flags: 0x8e, middle: (address >> 16) as u16, high: (address >> 32) as u32, zero: 0 };
    unsafe {
        core::arch::asm!("cli", options(nomem, nostack));
        let fatal = hkos_fatal_exception as *const () as u64;
        let fatal_entry = IdtEntry { low: fatal as u16, selector, ist: 0, flags: 0x8e, middle: (fatal >> 16) as u16, high: (fatal >> 32) as u32, zero: 0 };
        for vector in 0..32 { core::ptr::addr_of_mut!(IDT).cast::<IdtEntry>().add(vector).write(fatal_entry); }
        core::ptr::addr_of_mut!(IDT).cast::<IdtEntry>().add(3).write(entry);
        let timer = hkos_timer_interrupt as *const () as u64;
        let timer_entry = IdtEntry { low: timer as u16, selector, ist: 0, flags: 0x8e, middle: (timer >> 16) as u16, high: (timer >> 32) as u32, zero: 0 };
        core::ptr::addr_of_mut!(IDT).cast::<IdtEntry>().add(32).write(timer_entry);
        let pointer = IdtPointer { limit: (core::mem::size_of::<[IdtEntry; 256]>() - 1) as u16, base: core::ptr::addr_of!(IDT) as u64 };
        core::arch::asm!("lidt [{}]", in(reg) &pointer, options(readonly, nostack));
        core::arch::asm!("int3", options(nomem, nostack));
    }
    log(b"HKOS_BREAKPOINT_RETURN_OK\r\n");
    #[cfg(feature = "fault-test")]
    unsafe { core::arch::asm!("ud2", options(noreturn)); }
    // Remap legacy PIC and mask every source except PIT IRQ0. This test is
    // deliberately temporary; no scheduler or persistent timer exists yet.
    unsafe {
        port_out(0x20, 0x11); port_out(0xa0, 0x11);
        port_out(0x21, 0x20); port_out(0xa1, 0x28);
        port_out(0x21, 4); port_out(0xa1, 2);
        port_out(0x21, 1); port_out(0xa1, 1);
        port_out(0x21, 0xfe); port_out(0xa1, 0xff);
        port_out(0x43, 0x36); port_out(0x40, 0x9b); port_out(0x40, 0x2e);
        core::arch::asm!("sti", options(nomem, nostack));
    }
    let start = HKOS_TICKS.load(core::sync::atomic::Ordering::Relaxed);
    let mut remaining = 100_000_000u64;
    while HKOS_TICKS.load(core::sync::atomic::Ordering::Relaxed).wrapping_sub(start) < 3 && remaining > 0 { remaining -= 1; core::hint::spin_loop(); }
    unsafe { core::arch::asm!("cli", options(nomem, nostack)); port_out(0x21, 0xff); }
    if remaining > 0 { log(b"HKOS_TIMER_OK\r\n"); } else { log(b"HKOS_TIMER_ERROR\r\n"); }
}
#[repr(C)]
struct MemoryDescriptor { kind: u32, pad: u32, physical: u64, virtual_address: u64, pages: u64, attributes: u64 }

fn log(message: &[u8]) { for byte in message { unsafe { serial_byte(*byte) } } }
fn log_number(mut value: u64) {
    let mut digits = [0u8; 20];
    let mut pos = digits.len();
    loop { pos -= 1; digits[pos] = b'0' + (value % 10) as u8; value /= 10; if value == 0 { break; } }
    log(&digits[pos..]);
}

// First-stage UEFI experiment: write diagnostics to COM1.
unsafe fn serial_byte(byte: u8) {
    let mut status: u8;
    loop {
        core::arch::asm!("in al, dx", in("dx") 0x3fdu16, out("al") status, options(nomem, nostack));
        if status & 0x20 != 0 { break; }
    }
    core::arch::asm!("out dx, al", in("dx") 0x3f8u16, in("al") byte, options(nomem, nostack));
}

#[no_mangle]
pub extern "efiapi" fn efi_main(image: usize, system_table: *const c_void) -> usize {
    log(b"HKOS_BOOT_OK\r\n");
    #[cfg(feature = "panic-test")]
    panic!("intentional boot panic test");
    let cpu = core::arch::x86_64::__cpuid(0);
    log(b"HKOS_CPUID_MAX="); log_number(cpu.eax as u64); log(b"\r\n");
    if cpu.eax >= 1 {
        let features = core::arch::x86_64::__cpuid(1);
        log(b"HKOS_CPU_FEATURE_ECX="); log_number(features.ecx as u64);
        log(b"\r\nHKOS_CPU_FEATURE_EDX="); log_number(features.edx as u64); log(b"\r\n");
        log(b"HKOS_CPU_DISCOVERY_OK\r\n");
    } else { log(b"HKOS_CPU_DISCOVERY_ERROR\r\n"); }
    let system = unsafe { &*(system_table as *const SystemTable) };
    let services = unsafe { &*system.boot };
    let kernel_name: [u16; 12] = [92,72,75,79,83,75,69,82,78,69,76,0];
    let init_name: [u16; 11] = [92,73,78,73,84,82,65,77,70,83,0];
    register_installed(system, services, image);
    // A shared ESP (dual boot) keeps HKOS under \\EFI\\HKOS; the live USB / own ESP uses the root files.
    let (mut sk, mut si) = ([0u16; 64], [0u16; 64]); ucs2(b"\\EFI\\HKOS\\KERNEL.ELF", &mut sk); ucs2(b"\\EFI\\HKOS\\INITRD.TAR", &mut si);
    // File buffers come from firmware (AllocateAnyPages) instead of a 96 MiB .bss: a large loader image could
    // otherwise sit on the kernel's fixed physical load range and make that allocation fail.
    // Hold the kernel's load window (32 MiB .. 64 MiB) first so firmware buffers cannot land in it; released just before the exact allocation.
    let mut hold = KERNEL_WINDOW; let held = (services.allocate_pages)(2, 1, KERNEL_WINDOW_PAGES, &mut hold) == 0;
    if !held { log(b"HKOS_KERNEL_WINDOW_BUSY\r\n");
        let mut mm = [0u8; 65536]; let (mut sz, mut key, mut ds, mut ver) = (mm.len(), 0usize, 0usize, 0u32);
        let ms = (services.get_memory_map)(&mut sz, mm.as_mut_ptr(), &mut key, &mut ds, &mut ver); log(b"  map status="); log_number(ms as u64 & 0xFF); log(b" size="); log_number(sz as u64); log(b"\r\n");
        if ms == 0 && ds >= 40 {
            for d in mm[..sz].chunks_exact(ds) { let t = u32::from_le_bytes(d[0..4].try_into().unwrap()); let ph = u64::from_le_bytes(d[8..16].try_into().unwrap()); let n = u64::from_le_bytes(d[24..32].try_into().unwrap());
                if ph < (64 << 20) { log(b"  map type="); log_number(t as u64); log(b" at="); log_number(ph); log(b" pages="); log_number(n); log(b"\r\n"); } } } }
    let (mut kb, mut ib) = (0u64, 0u64);
    if (services.allocate_pages)(0, 2, BOOT_FILE_MAX / 4096, &mut kb) != 0 || (services.allocate_pages)(0, 2, (32 << 20) / 4096, &mut ib) != 0 { log(b"HKOS_BOOT_BUFFER_ALLOC_ERROR\r\n"); return 1; }
    let (kbuf, init_buf) = (kb as *mut u8, ib as *mut u8);
    // M1-B4 A/B slots: \HKOS\SLOTS (or \EFI\HKOS\SLOTS on a shared ESP) picks the system to boot.
    let mut slot_files: Option<(&'static [u8], &'static [u8])> = None;
    for prefix in [&b"\\EFI\\HKOS\\"[..], &b"\\HKOS\\"[..]] {
        let mut sp = [0u16; 64]; let mut pb = [0u8; 40]; pb[..prefix.len()].copy_from_slice(prefix); pb[prefix.len()..prefix.len() + 5].copy_from_slice(b"SLOTS"); ucs2(&pb[..prefix.len() + 5], &mut sp);
        let Some(raw) = read_boot_file(services, image, &sp, core::ptr::addr_of_mut!(SLOTBUF).cast::<u8>(), 1024) else { continue };
        let Some(mut st) = (raw.len() == hkos_boot::slots::SIZE).then(|| hkos_boot::slots::Slots::parse(raw)).flatten() else { log(b"HKOS_SLOTS_INVALID (booting the installed system)\r\n"); break };
        let mut slot = st.boot();
        let trial = st.trial.is_some_and(|t| t.0 == slot);
        loop {
            if slot == 0 { break; }
            let (mut kp, mut ip) = ([0u16; 64], [0u16; 64]); slot_path(prefix, slot, b"KERNEL.ELF", &mut kp); slot_path(prefix, slot, b"INITRD.TAR", &mut ip);
            match (read_boot_file(services, image, &kp, kbuf, BOOT_FILE_MAX), read_boot_file(services, image, &ip, init_buf, 32 << 20)) {
                (Some(k), Some(i)) if hkos_boot::elf::load_range(k).is_some() => { slot_files = Some((k, i)); break; }
                _ if st.trial.is_some() && slot == st.booted && trial => { log(b"HKOS_SLOT_TRIAL_UNLOADABLE rollback\r\n"); st.abandon_trial(); slot = st.active; }
                _ => { log(b"HKOS_SLOT_FILES_MISSING (booting the installed system)\r\n"); st.booted = 0; slot = 0; break; }
            }
        }
        let saved = st.format().is_some_and(|b| rewrite_boot_file(services, image, &sp, &b));
        log(b"HKOS_SLOT_BOOT="); log_number(slot as u64); log(if trial && st.trial.is_some() { b" trial" } else { b"" }); log(b" left="); log_number(st.trial.map_or(0, |t| t.2) as u64); log(if saved { b" saved\r\n" } else { b" state-not-saved\r\n" });
        if !saved && trial && st.trial.is_some() {
            log(b"HKOS_SLOT_STATE_WRITE_FAILED (trial not counted; booting the confirmed system)\r\n"); slot_files = None;
            if st.active != 0 { let (mut kp, mut ip) = ([0u16; 64], [0u16; 64]); slot_path(prefix, st.active, b"KERNEL.ELF", &mut kp); slot_path(prefix, st.active, b"INITRD.TAR", &mut ip);
                if let (Some(k), Some(i)) = (read_boot_file(services, image, &kp, kbuf, BOOT_FILE_MAX), read_boot_file(services, image, &ip, init_buf, 32 << 20)) { slot_files = Some((k, i)); } }
        }
        break;
    }
    let shared = if slot_files.is_some() { None } else { read_boot_file(services, image, &sk, kbuf, BOOT_FILE_MAX) };
    if shared.is_some() { log(b"HKOS_KERNEL_PATH_SHARED_ESP\r\n"); }
    let kernel = match slot_files.map(|f| f.0).or(shared).or_else(|| read_boot_file(services, image, &kernel_name, kbuf, BOOT_FILE_MAX)) { Some(bytes) => bytes, None => { log(b"HKOS_KERNEL_FILE_ERROR\r\n"); return 1; } };
    let initramfs = match slot_files.map(|f| f.1).or_else(|| if shared.is_some() { read_boot_file(services, image, &si, init_buf, 32 << 20) } else { None }).or_else(|| read_boot_file(services, image, &init_name, init_buf, 32 << 20)) { Some(bytes) => bytes, None => { log(b"HKOS_INITRAMFS_FILE_ERROR\r\n"); return 1; } };
    let (kernel_base, kernel_end) = match hkos_boot::elf::load_range(kernel) { Some(range) => range, None => { log(b"HKOS_KERNEL_ELF_ERROR\r\n"); return 1; } };
    let mut allocation = kernel_base;
    let pages = ((kernel_end - kernel_base) / 4096) as usize;
    if held { (services.free_pages)(KERNEL_WINDOW, KERNEL_WINDOW_PAGES); }
    let st = (services.allocate_pages)(2, 1, pages, &mut allocation);
    if st != 0 || allocation != kernel_base {
        log(b"HKOS_KERNEL_ALLOC_ERROR status="); log_number(st as u64 & 0xFF); log(b" base="); log_number(kernel_base); log(b" pages="); log_number(pages as u64); log(b"\r\n"); return 1;
    }
    let destination = unsafe { core::slice::from_raw_parts_mut(kernel_base as *mut u8, pages * 4096) };
    let kernel_entry = match hkos_boot::elf::load_into(kernel, kernel_base, destination) { Some(entry) => entry, None => { log(b"HKOS_KERNEL_LOAD_ERROR\r\n"); return 1; } };
    log(b"HKOS_KERNEL_LOADED\r\n");
    let mut acpi_rsdp = 0u64;
    if system.table_count <= 4096 && !system.tables.is_null() {
        let tables = unsafe { core::slice::from_raw_parts(system.tables, system.table_count) };
        for table in tables {
            if table.guid == ACPI2_GUID && !table.table.is_null() {
                let rsdp = unsafe { core::slice::from_raw_parts(table.table, 20) };
                if &rsdp[..8] == b"RSD PTR " && rsdp.iter().fold(0u8, |sum, &b| sum.wrapping_add(b)) == 0 {
                    log(b"HKOS_ACPI_RSDP_OK\r\n");
                    acpi_rsdp = table.table as u64;
                    if rsdp[15] >= 2 {
                        let length = unsafe { core::ptr::read_unaligned(table.table.add(20).cast::<u32>()) } as usize;
                        if (36..=4096).contains(&length) {
                            let full = unsafe { core::slice::from_raw_parts(table.table, length) };
                            let xsdt = unsafe { core::ptr::read_unaligned(table.table.add(24).cast::<u64>()) };
                            if xsdt != 0 && full.iter().fold(0u8, |sum, &b| sum.wrapping_add(b)) == 0 {
                                let header = unsafe { core::slice::from_raw_parts(xsdt as *const u8, 36) };
                                let xsdt_length = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
                                if &header[..4] == b"XSDT" && (36..=1048576).contains(&xsdt_length) {
                                    let bytes = unsafe { core::slice::from_raw_parts(xsdt as *const u8, xsdt_length) };
                                    if (xsdt_length - 36) % 8 == 0 && bytes.iter().fold(0u8, |sum, &b| sum.wrapping_add(b)) == 0 {
                                        log(b"HKOS_ACPI_XSDT_OK\r\n");
                                        for entry in bytes[36..].chunks_exact(8) {
                                            let address = u64::from_le_bytes(entry.try_into().unwrap());
                                            if address == 0 { continue; }
                                            let child = unsafe { core::slice::from_raw_parts(address as *const u8, 36) };
                                            if &child[..4] != b"APIC" { continue; }
                                            let len = u32::from_le_bytes([child[4], child[5], child[6], child[7]]) as usize;
                                            if !(44..=1048576).contains(&len) { break; }
                                            let madt = unsafe { core::slice::from_raw_parts(address as *const u8, len) };
                                            if madt.iter().fold(0u8, |sum, &b| sum.wrapping_add(b)) != 0 { break; }
                                            if let Some(enabled) = hkos_boot::acpi::enabled_processors(madt) {
                                                if enabled > 0 { log(b"HKOS_ACPI_CPUS="); log_number(enabled as u64); log(b"\r\nHKOS_ACPI_MADT_OK\r\n"); }
                                            }
                                            break;
                                        }
                                    }
                                }
                            }
                        }
                    }
                } else { log(b"HKOS_ACPI_RSDP_ERROR\r\n"); }
                break;
            }
        }
    }
    let mut display_name = [0u16; 64];
    ucs2(b"DISPLAY.CFG", &mut display_name);
    let requested = read_boot_file(services, image, &display_name, core::ptr::addr_of_mut!(SLOTBUF).cast::<u8>(), 1024)
        .and_then(|b| core::str::from_utf8(b).ok()).and_then(|s| s.trim().split_once('x'))
        .and_then(|(w,h)| Some((w.parse::<u32>().ok()?, h.parse::<u32>().ok()?)));
    let mut graphics: *mut c_void = core::ptr::null_mut();
    let mut framebuffer = None;
    if (services.locate_protocol)(&GOP_GUID, core::ptr::null(), &mut graphics) == 0 && !graphics.is_null() {
        let gp = graphics as *mut GraphicsOutput;
        if let Some((w,h)) = requested {
            let mode_ptr = unsafe { (*gp).mode };
            if !mode_ptr.is_null() {
                let count = unsafe { (*mode_ptr).max_mode }.min(4096);
                let mut selected = false;
                for i in 0..count {
                    let mut size = 0usize;
                    let mut info = core::ptr::null_mut();
                    if unsafe { ((*gp).query_mode)(gp, i, &mut size, &mut info) } != 0 || info.is_null() { continue; }
                    let matches = size >= core::mem::size_of::<GraphicsInfo>() && unsafe { (*info).width == w && (*info).height == h && (*info).format <= 1 && (*info).stride >= w };
                    (services.free_pool)(info.cast());
                    if matches && unsafe { ((*gp).set_mode)(gp, i) } == 0 { selected = true; break; }
                }
                if selected { log(b"HKOS_DISPLAY_MODE_SELECTED\r\n"); } else { log(b"HKOS_DISPLAY_MODE_UNAVAILABLE\r\n"); }
            }
        }
        let gop = unsafe { &*(graphics as *const GraphicsOutput) };
        if !gop.mode.is_null() {
            let mode = unsafe { &*gop.mode };
            if !mode.info.is_null() {
                let info = unsafe { &*mode.info };
                if info.format <= 1 && info.width > 0 && info.height > 0 && info.stride >= info.width {
                    framebuffer = Some((mode.base, mode.framebuffer_size, info.width, info.height, info.stride, info.format));
                    log(b"HKOS_FRAMEBUFFER_DISCOVERED\r\n");
                }
            }
        }
    }
    let (live_esp_address, live_esp_bytes) = capture_live_esp(services, image);
    for _ in 0..3 {
        let mut size = 65536usize;
        let mut key = 0usize;
        let mut descriptor_size = 0usize;
        let mut version = 0u32;
        let buffer = unsafe { core::ptr::addr_of_mut!(MEMORY_MAP.0).cast::<u8>() };
        let status = (services.get_memory_map)(&mut size, buffer, &mut key, &mut descriptor_size, &mut version);
        if status != 0 { log(b"HKOS_MEMORY_MAP_ERROR\r\n"); return status; }
        if (services.exit_boot_services)(image, key) == 0 {
            log(b"HKOS_EXIT_BOOT_SERVICES_OK\r\n");
            let (fb_address, fb_size, fb_width, fb_height, fb_stride, fb_format) = framebuffer.unwrap_or((0, 0, 0, 0, 0, 0));
            let boot_info = hkos_boot_abi::BootInfo {
                version: hkos_boot_abi::BOOT_INFO_VERSION,
                size: core::mem::size_of::<hkos_boot_abi::BootInfo>() as u32,
                memory_map_address: buffer as u64, memory_map_bytes: size as u64,
                memory_descriptor_size: descriptor_size as u64,
                framebuffer_address: fb_address, framebuffer_bytes: fb_size as u64,
                framebuffer_width: fb_width, framebuffer_height: fb_height,
                framebuffer_stride: fb_stride, framebuffer_format: fb_format,
                initramfs_address: initramfs.as_ptr() as u64, initramfs_bytes: initramfs.len() as u64,
                acpi_rsdp_address: acpi_rsdp,
                live_esp_address,
                live_esp_bytes,
            };
            if boot_info.valid() {
                log(b"HKOS_BOOT_INFO_OK\r\n");
            } else {
                log(b"HKOS_BOOT_INFO_ERROR\r\n");
                loop { unsafe { core::arch::asm!("cli; hlt", options(nomem, nostack)); } }
            }
            if hkos_boot::initramfs::find(initramfs, b"README.txt") == Some(&b"HashKineticOS boot filesystem\n"[..]) {
                log(b"HKOS_INITRAMFS_OK\r\n");
            } else { log(b"HKOS_INITRAMFS_ERROR\r\n"); }
            init_interrupts();
            if let Some((base, length, width, height, stride, _format)) = framebuffer {
                let pixels = (stride as usize).checked_mul(height as usize);
                if base != 0 && pixels.and_then(|n| n.checked_mul(4)).is_some_and(|n| n <= length) {
                    let rows = height.min(48); let columns = width.min(320);
                    for y in 0..rows { for x in 0..columns {
                        let offset = y as usize * stride as usize + x as usize;
                        unsafe { core::ptr::write_volatile((base as *mut u32).add(offset), 0x003080c0); }
                    } }
                    log(b"HKOS_FRAMEBUFFER_DRAW_OK\r\n");
                }
            }
            if descriptor_size < core::mem::size_of::<MemoryDescriptor>() || size % descriptor_size != 0 {
                log(b"HKOS_MEMORY_MAP_INVALID\r\n");
                loop { unsafe { core::arch::asm!("cli; hlt", options(nomem, nostack)); } }
            }
            let mut conventional_pages = 0u64;
            let mut regions = [hkos_boot::pages::Region { start: 0, pages: 0 }; 256];
            let mut region_count = 0usize;
            for idx in 0..boot_info.descriptor_count() {
                let Some(descriptor) = (unsafe { boot_info.descriptor(idx, 0) }) else {
                    log(b"HKOS_MEMORY_MAP_INVALID\r\n");
                    loop { unsafe { core::arch::asm!("cli; hlt", options(nomem, nostack)); } }
                };
                if !descriptor.is_page_aligned() || descriptor.phys_end().is_none() {
                    log(b"HKOS_MEMORY_MAP_INVALID\r\n");
                    loop { unsafe { core::arch::asm!("cli; hlt", options(nomem, nostack)); } }
                }
                if descriptor.kind == 7 && descriptor.physical != 0 {
                    if region_count == regions.len() { log(b"HKOS_REGION_OVERFLOW\r\n"); loop { unsafe { core::arch::asm!("cli; hlt", options(nomem, nostack)); } } }
                    regions[region_count] = hkos_boot::pages::Region { start: descriptor.physical, pages: descriptor.pages };
                    region_count += 1;
                    conventional_pages = conventional_pages.saturating_add(descriptor.pages);
                }
            }
            log(b"HKOS_CONVENTIONAL_PAGES="); log_number(conventional_pages); log(b"\r\n");
            if !hkos_boot::pages::validate_regions(&regions[..region_count]) {
                log(b"HKOS_REGION_VALIDATION_ERROR\r\n");
                loop { unsafe { core::arch::asm!("cli; hlt", options(nomem, nostack)); } }
            }
            log(b"HKOS_REGIONS_OK\r\n");
            // Exercise allocation without touching physical memory, then discard the test instance.
            let mut allocator = hkos_boot::pages::Allocator::new(&regions[..region_count]);
            let mut allocated = 0u64;
            while allocator.allocate().is_some() { allocated += 1; }
            if allocated == conventional_pages && allocated > 0 && allocator.allocate().is_none() {
                log(b"HKOS_PAGE_ALLOCATOR_OK\r\n");
            } else { log(b"HKOS_PAGE_ALLOCATOR_ERROR\r\n"); }
            // The firmware's identity mapping is still in effect here. Verify
            // one conventional page by saving, writing, reading, and restoring
            // a word; no reference to that page survives this test.
            let mut probe_allocator = hkos_boot::pages::Allocator::new(&regions[..region_count]);
            if let Some(address) = probe_allocator.allocate() {
                let pointer = address as *mut u64;
                let original = unsafe { core::ptr::read_volatile(pointer) };
                let pattern = 0x484b_4f53_5041_4745u64;
                unsafe { core::ptr::write_volatile(pointer, pattern); }
                let observed = unsafe { core::ptr::read_volatile(pointer) };
                unsafe { core::ptr::write_volatile(pointer, original); }
                if observed == pattern { log(b"HKOS_PAGE_ACCESS_OK\r\n"); } else { log(b"HKOS_PAGE_ACCESS_ERROR\r\n"); }
            } else { log(b"HKOS_PAGE_ACCESS_ERROR\r\n"); }
            // Manage a small, explicitly bounded portion of a validated
            // conventional region. Metadata stays on the bootstrap stack.
            let mut real_bits = [0u8; 2];
            let mut real_reserved = [0u8; 2];
            let mut real_ok = false;
            for region in &regions[..region_count] {
                if region.pages < 8 { continue; }
                if let Some(mut pages) = hkos_boot::pages::BitmapAllocator::new(region.start, 8, &mut real_bits, &mut real_reserved) {
                    if let Some(address) = pages.allocate() {
                        let pointer = address as *mut u64;
                        let original = unsafe { core::ptr::read_volatile(pointer) };
                        let pattern = 0x484b_4f53_5245_414cu64;
                        unsafe { core::ptr::write_volatile(pointer, pattern); }
                        let observed = unsafe { core::ptr::read_volatile(pointer) };
                        unsafe { core::ptr::write_volatile(pointer, original); }
                        real_ok = observed == pattern && pages.free(address) && pages.allocate() == Some(address);
                    }
                }
                break;
            }
            if real_ok { log(b"HKOS_REAL_PAGE_REUSE_OK\r\n"); } else { log(b"HKOS_REAL_PAGE_REUSE_ERROR\r\n"); }
            // Use bounded slices of two actual regions when available. This
            // pool is a self-test, not the system-wide owner of these frames.
            let mut sample = [hkos_boot::pages::Region { start: 0, pages: 0 }; 2];
            let mut samples = 0;
            for region in &regions[..region_count] {
                if region.pages >= 2 { sample[samples] = hkos_boot::pages::Region { start: region.start, pages: 2 }; samples += 1; if samples == 2 { break; } }
            }
            let pool_ok = if samples == 2 {
                if let Some(mut pool) = hkos_boot::pages::FramePool::<4>::from_regions(&sample) {
                    let a = pool.allocate(); let b = pool.allocate(); let c = pool.allocate(); let d = pool.allocate();
                    a == Some(sample[0].start) && b == Some(sample[0].start + 4096) && c == Some(sample[1].start) && d == Some(sample[1].start + 4096)
                        && pool.allocate().is_none() && pool.free(sample[1].start) && pool.allocate() == c
                } else { false }
            } else { false };
            if pool_ok { log(b"HKOS_FRAME_POOL_OK\r\n"); } else { log(b"HKOS_FRAME_POOL_ERROR\r\n"); }
            let mut arena_storage = [0u8; 128];
            let mut arena = hkos_boot::arena::Arena::new(&mut arena_storage);
            let arena_ok = if let Some(offset) = arena.allocate(8, 8) {
                arena.write(offset, b"HKOS") && arena.read(offset, 4) == Some(&b"HKOS"[..])
            } else { false };
            if arena_ok { log(b"HKOS_ARENA_OK\r\n"); } else { log(b"HKOS_ARENA_ERROR\r\n"); }
            // A temporary exclusive pool owns the frame until the arena is
            // dropped. Restore its contents before returning it to the pool.
            let mut page_arena_ok = false;
            for region in &regions[..region_count] {
                if region.pages < 1 { continue; }
                let one = [hkos_boot::pages::Region { start: region.start, pages: 1 }];
                if let Some(mut pool) = hkos_boot::pages::FramePool::<1>::from_regions(&one) {
                    if let Some(address) = pool.allocate() {
                        let pointer = address as *mut u8;
                        let mut saved = [0u8; 64];
                        for (i, byte) in saved.iter_mut().enumerate() { *byte = unsafe { core::ptr::read_volatile(pointer.add(i)) }; }
                        {
                            let storage = unsafe { core::slice::from_raw_parts_mut(pointer, 64) };
                            let mut page_arena = hkos_boot::arena::Arena::new(storage);
                            if let Some(offset) = page_arena.allocate(8, 8) {
                                page_arena_ok = page_arena.write(offset, b"HKOSPAGE") && page_arena.read(offset, 8) == Some(&b"HKOSPAGE"[..]);
                            }
                        }
                        {
                            let storage = unsafe { core::slice::from_raw_parts_mut(pointer, 64) };
                            let mut heap = hkos_boot::heap::Heap::<4>::new(storage);
                            let heap_ok = if let (Some(a), Some(b)) = (heap.allocate(16, 8), heap.allocate(16, 8)) {
                                heap.write(a, b"HKOS") && heap.read(a).is_some_and(|s| &s[..4] == b"HKOS")
                                    && heap.free(a) && heap.free(b) && heap.allocate(64, 1).is_some()
                            } else { false };
                            if heap_ok { log(b"HKOS_HEAP_OK\r\n"); } else { log(b"HKOS_HEAP_ERROR\r\n"); }
                        }
                        {
                            let storage = unsafe { core::slice::from_raw_parts_mut(pointer, 64) };
                            let managed_ok = if let Some(mut heap) = hkos_boot::managed::ManagedHeap::<2, 16>::new(storage) {
                                if let (Some(a), Some(b)) = (heap.allocate(), heap.allocate()) {
                                    heap.write(b, b"GC") && heap.set_edge(a, 0, Some(b)) && heap.collect(&[a]) == 0
                                        && heap.read(b).is_some_and(|s| &s[..2] == b"GC") && heap.collect(&[]) == 2 && heap.read(b).is_none()
                                } else { false }
                            } else { false };
                            if managed_ok { log(b"HKOS_MANAGED_HEAP_OK\r\n"); } else { log(b"HKOS_MANAGED_HEAP_ERROR\r\n"); }
                        }
                        for (i, byte) in saved.iter().enumerate() { unsafe { core::ptr::write_volatile(pointer.add(i), *byte); } }
                        page_arena_ok = page_arena_ok && pool.free(address) && pool.allocate() == Some(address);
                    }
                }
                break;
            }
            if page_arena_ok { log(b"HKOS_PAGE_ARENA_OK\r\n"); } else { log(b"HKOS_PAGE_ARENA_ERROR\r\n"); }
            let mut bitmap = [0u8; 1];
            let mut reserved = [0u8; 1];
            let bitmap_ok = if let Some(mut pages) = hkos_boot::pages::BitmapAllocator::new(0x1000, 2, &mut bitmap, &mut reserved) {
                let first = pages.allocate(); let second = pages.allocate();
                first == Some(0x1000) && second == Some(0x2000) && pages.allocate().is_none()
                    && pages.free(0x1000) && !pages.free(0x1000) && pages.allocate() == first
            } else { false };
            if bitmap_ok { log(b"HKOS_PAGE_REUSE_OK\r\n"); } else { log(b"HKOS_PAGE_REUSE_ERROR\r\n"); }
            let mut heap = hkos_boot::Heap::<3>::new();
            if let (Some(a), Some(b), Some(c)) = (heap.allocate(), heap.allocate(), heap.allocate()) {
                if heap.set_edge(a, 0, Some(b)) && heap.set_edge(b, 0, Some(a))
                    && heap.collect(&[a]) == 1 && heap.contains(b) && !heap.contains(c)
                    && heap.collect(&[]) == 2 && !heap.contains(a) {
                    log(b"HKOS_GC_SELFTEST_OK\r\n");
                } else { log(b"HKOS_GC_SELFTEST_ERROR\r\n"); }
            } else { log(b"HKOS_GC_SELFTEST_ERROR\r\n"); }
            log(b"HKOS_KERNEL_HANDOFF\r\n");
            let entry: extern "sysv64" fn(*const hkos_boot_abi::BootInfo) -> ! = unsafe { core::mem::transmute(kernel_entry as usize) };
            entry(&boot_info);
        }
    }
    log(b"HKOS_EXIT_BOOT_SERVICES_ERROR\r\n");
    1
}

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    for byte in b"HKOS_PANIC\r\n" { unsafe { serial_byte(*byte) } }
    loop { core::hint::spin_loop(); }
}
