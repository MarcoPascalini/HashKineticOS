// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
#![no_std]
#![no_main]
//! Legacy BIOS loader, stage 3 (64-bit): loads the kernel ELF, builds BootInfo v2 and jumps.
use core::panic::PanicInfo;
use hkos_bios::{build, elf_segments, E820, Range};
use hkos_boot_abi::{memory_type as mt, BootInfo, MemoryDescriptor, BOOT_INFO_VERSION};

core::arch::global_asm!(include_str!("boot.s"), options(att_syntax));

#[repr(C)] struct Header { magic: [u8; 8], kernel_lba: u32, kernel_sectors: u32, initrd_lba: u32, initrd_sectors: u32, kernel_bytes: u32, initrd_bytes: u32 }
extern "C" { static hk_header: Header; static hk_initrd_addr: u32; static hk_vbe_ok: u8; }
const KERNEL_FILE: u64 = 0x0800_0000; // staging above the kernel load window (32 MiB..)

static mut MAP: [MemoryDescriptor; 256] = [MemoryDescriptor { kind: 0, pad: 0, physical: 0, virtual_address: 0, pages: 0, attributes: 0 }; 256];
static mut INFO: BootInfo = BootInfo { version: 0, size: 0, memory_map_address: 0, memory_map_bytes: 0, memory_descriptor_size: 0, framebuffer_address: 0,
    framebuffer_bytes: 0, framebuffer_width: 0, framebuffer_height: 0, framebuffer_stride: 0, framebuffer_format: 0, initramfs_address: 0, initramfs_bytes: 0, acpi_rsdp_address: 0, live_esp_address: 0, live_esp_bytes: 0 };

unsafe fn outb(p: u16, v: u8) { core::arch::asm!("out dx, al", in("dx") p, in("al") v, options(nomem, nostack)); }
unsafe fn inb(p: u16) -> u8 { let v: u8; core::arch::asm!("in al, dx", in("dx") p, out("al") v, options(nomem, nostack)); v }
fn log(s: &[u8]) { for &b in s { unsafe { while inb(0x3fd) & 0x20 == 0 {} outb(0x3f8, b); } } }
fn hex(v: u64) { let mut b = [0u8; 18]; b[0] = b'0'; b[1] = b'x'; for i in 0..16 { let d = (v >> ((15 - i) * 4)) as u8 & 15; b[2 + i] = if d < 10 { b'0' + d } else { b'a' + d - 10 }; } log(&b); }
fn die(s: &[u8]) -> ! { log(s); loop { unsafe { core::arch::asm!("cli; hlt"); } } }

fn find_rsdp() -> u64 {
    let ebda = unsafe { core::ptr::read_volatile(0x40e as *const u16) } as u64 * 16;
    let check = |a: u64| -> bool { let s = unsafe { core::slice::from_raw_parts(a as *const u8, 20) }; &s[..8] == b"RSD PTR " && s.iter().fold(0u8, |x, &y| x.wrapping_add(y)) == 0 };
    if ebda >= 0x80000 && ebda < 0xa0000 { let mut a = ebda; while a + 20 <= (ebda + 1024).min(0xa0000) { if check(a) { return a; } a += 16; } }
    let mut a = 0xe0000u64; while a + 20 <= 0x100000 { if check(a) { return a; } a += 16; }
    0
}

/// Identity-map RAM above 4 GiB (the boot tables cover only the first 4 GiB).
fn extend_identity(top: u64) {
    if top <= 1 << 32 { return; }
    let gib = ((top + (1 << 30) - 1) >> 30).min(512);
    let pdpt = 0x31000 as *mut u64;
    let r = core::arch::x86_64::__cpuid(0x8000_0001);
    if r.edx & (1 << 26) != 0 {
        for i in 4..gib { unsafe { pdpt.add(i as usize).write_volatile((i << 30) | 0x83); } }
    } else {
        for i in 4..gib.min(4 + 32) {
            let pd = 0x40000 + (i - 4) * 4096;
            for j in 0..512u64 { unsafe { (pd as *mut u64).add(j as usize).write_volatile((i << 30) + (j << 21) | 0x83); } }
            unsafe { pdpt.add(i as usize).write_volatile(pd | 3); }
        }
    }
    unsafe { core::arch::asm!("mov {0}, cr3", "mov cr3, {0}", out(reg) _); }
}

#[no_mangle]
extern "C" fn stage3_main() -> ! {
    unsafe { outb(0x3f9, 0); outb(0x3fb, 0x80); outb(0x3f8, 1); outb(0x3f9, 0); outb(0x3fb, 3); outb(0x3fa, 0xc7); outb(0x3fc, 0x0b); }
    log(b"HKOS_BIOS_LONG_MODE\r\n");
    let h = unsafe { &*core::ptr::addr_of!(hk_header) };
    if &h.magic != b"HKBIOS01" || h.kernel_bytes == 0 { die(b"HKOS_BIOS_HEADER_ERROR\r\n"); }
    // Memory map.
    let count = (unsafe { core::ptr::read_volatile(0x5000 as *const u16) } as usize).min(128);
    let mut e820 = [E820 { base: 0, len: 0, kind: 0 }; 128];
    for i in 0..count { let p = (0x5008 + i * 24) as *const u8; unsafe { e820[i] = E820 { base: (p as *const u64).read_unaligned(), len: (p.add(8) as *const u64).read_unaligned(), kind: (p.add(16) as *const u32).read_unaligned() }; } }
    let file = unsafe { core::slice::from_raw_parts(KERNEL_FILE as *const u8, h.kernel_bytes as usize) };
    let Some((entry, segs, n)) = elf_segments(file) else {
        log(b"HKOS_BIOS_ELF staging="); hex(KERNEL_FILE); log(b" bytes="); hex(h.kernel_bytes as u64); log(b"\r\n");
        die(b"HKOS_BIOS_KERNEL_ELF_ERROR\r\n")
    };
    let (mut lo, mut hi) = (u64::MAX, 0u64);
    for s in &segs[..n] {
        let Some(end) = s.paddr.checked_add(s.mem_size) else { die(b"HKOS_BIOS_KERNEL_RANGE_ERROR\r\n") };
        if s.paddr < 0x100000 || end > KERNEL_FILE || !hkos_bios::usable_range(&e820[..count], s.paddr, end) {
            log(b"HKOS_BIOS_SEGMENT start="); hex(s.paddr); log(b" end="); hex(end); log(b"\r\n");
            die(b"HKOS_BIOS_KERNEL_RANGE_ERROR\r\n");
        }
        lo = lo.min(s.paddr & !4095); hi = hi.max((s.paddr + s.mem_size + 4095) & !4095);
    }
    if !segs[..n].iter().any(|s| entry >= s.paddr && entry - s.paddr < s.file_size) { die(b"HKOS_BIOS_KERNEL_ENTRY_ERROR\r\n"); }
    for s in &segs[..n] {
        unsafe {
            core::ptr::copy(file.as_ptr().add(s.offset as usize), s.paddr as *mut u8, s.file_size as usize);
            core::ptr::write_bytes((s.paddr + s.file_size) as *mut u8, 0, (s.mem_size - s.file_size) as usize);
        }
    }
    log(b"HKOS_KERNEL_LOADED\r\n");
    let initrd = unsafe { core::ptr::read_volatile(core::ptr::addr_of!(hk_initrd_addr)) } as u64;
    let initrd_end = (initrd + h.initrd_bytes as u64 + 4095) & !4095;
    let over = [Range { start: 0, end: 0x1000, kind: 0 }, Range { start: 0x7000, end: 0x100000, kind: mt::LOADER_DATA },
                Range { start: lo, end: hi, kind: mt::LOADER_CODE }, Range { start: initrd, end: initrd_end, kind: mt::LOADER_DATA }];
    let map = unsafe { &mut *core::ptr::addr_of_mut!(MAP) };
    let mut nd = build(&e820[..count], &over, map);
    let rsdp = find_rsdp();
    if rsdp != 0 {
        // find_rsdp already checked the first 20 bytes and legacy checksum.
        let limit = if rsdp < 0xa0000 { 0xa0000 } else { 0x100000 };
        let revision = unsafe { ((rsdp + 15) as *const u8).read_volatile() };
        let len = if revision < 2 { 20 } else if rsdp + 36 <= limit {
            unsafe { ((rsdp + 20) as *const u32).read_unaligned() as u64 }
        } else { 0 };
        log(b"HKOS_BIOS_RSDP address="); hex(rsdp); log(b" bytes="); hex(len); log(b"\r\n");
        if let Some(new_count) = hkos_bios::reserve_rsdp(map,nd,rsdp,len) {
            if new_count > nd { log(b"HKOS_BIOS_RSDP_RESERVED_GAP\r\n"); }
            nd = new_count;
        }
    }
    let top = map[..nd].iter().map(|d| d.physical + d.pages * 4096).max().unwrap_or(0);
    let conv: u64 = map[..nd].iter().filter(|d| d.kind == mt::CONVENTIONAL).map(|d| d.pages).sum();
    log(b"HKOS_CONVENTIONAL_PAGES="); hex(conv); log(b"\r\n");
    extend_identity(top);
    let info = unsafe { &mut *core::ptr::addr_of_mut!(INFO) };
    *info = BootInfo { version: BOOT_INFO_VERSION, size: core::mem::size_of::<BootInfo>() as u32, memory_map_address: map.as_ptr() as u64,
        memory_map_bytes: (nd * core::mem::size_of::<MemoryDescriptor>()) as u64, memory_descriptor_size: core::mem::size_of::<MemoryDescriptor>() as u64,
        framebuffer_address: 0, framebuffer_bytes: 0, framebuffer_width: 0, framebuffer_height: 0, framebuffer_stride: 0, framebuffer_format: 0,
        initramfs_address: if h.initrd_bytes > 0 { initrd } else { 0 }, initramfs_bytes: h.initrd_bytes as u64, acpi_rsdp_address: rsdp, live_esp_address: 0, live_esp_bytes: 0 };
    if info.acpi_rsdp_address != 0 { log(b"HKOS_ACPI_RSDP_OK\r\n"); }
    if unsafe { core::ptr::read_volatile(core::ptr::addr_of!(hk_vbe_ok)) } != 0 {
        let m = 0x6200 as *const u8;
        unsafe {
            let w = (m.add(18) as *const u16).read_unaligned() as u32; let hgt = (m.add(20) as *const u16).read_unaligned() as u32;
            let mut pitch = (m.add(16) as *const u16).read_unaligned() as u32; let lin = (m.add(50) as *const u16).read_unaligned() as u32;
            if lin >= w * 4 { pitch = lin; }
            let base = (m.add(40) as *const u32).read_unaligned() as u64;
            if base != 0 && pitch >= w * 4 {
                info.framebuffer_address = base; info.framebuffer_width = w; info.framebuffer_height = hgt; info.framebuffer_stride = pitch / 4;
                info.framebuffer_bytes = pitch as u64 * hgt as u64; info.framebuffer_format = if *m.add(32) == 16 { 1 } else { 0 };
                log(b"HKOS_FRAMEBUFFER_OK\r\n");
            }
        }
    }
    if !info.valid() { die(b"HKOS_BIOS_BOOT_INFO_ERROR\r\n"); }
    log(b"HKOS_KERNEL_HANDOFF\r\n");
    let k: extern "sysv64" fn(*const BootInfo) -> ! = unsafe { core::mem::transmute(entry as usize) };
    k(info)
}

#[panic_handler]
fn panic(_: &PanicInfo) -> ! { die(b"HKOS_BIOS_PANIC\r\n") }
