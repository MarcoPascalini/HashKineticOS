// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Thin wrappers around x86-64 privileged instructions.
use core::arch::asm;

#[inline] pub fn interrupts_enabled() -> bool { rflags() & (1 << 9) != 0 }
#[inline] pub fn rflags() -> u64 { let r: u64; unsafe { asm!("pushfq; pop {}", out(reg) r, options(nomem, preserves_flags)); } r }
#[inline] pub fn disable_interrupts() { unsafe { asm!("cli", options(nomem, nostack)); } }
#[inline] pub fn enable_interrupts() { unsafe { asm!("sti", options(nomem, nostack)); } }
#[inline] pub fn halt() { unsafe { asm!("hlt", options(nomem, nostack)); } }
/// Atomically enable interrupts and halt until the next one.
#[inline] pub fn enable_and_halt() { unsafe { asm!("sti; hlt", options(nomem, nostack)); } }
pub fn halt_forever() -> ! { loop { disable_interrupts(); halt(); } }

#[inline] pub unsafe fn outb(port: u16, v: u8) { asm!("out dx, al", in("dx") port, in("al") v, options(nomem, nostack, preserves_flags)); }
#[inline] pub unsafe fn inb(port: u16) -> u8 { let v: u8; asm!("in al, dx", in("dx") port, out("al") v, options(nomem, nostack, preserves_flags)); v }
#[inline] pub unsafe fn outw(port: u16, v: u16) { asm!("out dx, ax", in("dx") port, in("ax") v, options(nomem, nostack, preserves_flags)); }
#[inline] pub unsafe fn inw(port: u16) -> u16 { let v: u16; asm!("in ax, dx", in("dx") port, out("ax") v, options(nomem, nostack, preserves_flags)); v }
#[inline] pub unsafe fn outl(port: u16, v: u32) { asm!("out dx, eax", in("dx") port, in("eax") v, options(nomem, nostack, preserves_flags)); }
#[inline] pub unsafe fn inl(port: u16) -> u32 { let v: u32; asm!("in eax, dx", in("dx") port, out("eax") v, options(nomem, nostack, preserves_flags)); v }
pub fn io_wait() { unsafe { outb(0x80, 0); } }

#[inline] pub unsafe fn rdmsr(msr: u32) -> u64 { let (lo, hi): (u32, u32); asm!("rdmsr", in("ecx") msr, out("eax") lo, out("edx") hi, options(nomem, nostack, preserves_flags)); ((hi as u64) << 32) | lo as u64 }
#[inline] pub unsafe fn wrmsr(msr: u32, v: u64) { asm!("wrmsr", in("ecx") msr, in("eax") v as u32, in("edx") (v >> 32) as u32, options(nomem, nostack, preserves_flags)); }

#[inline] pub fn cr0() -> u64 { let v; unsafe { asm!("mov {}, cr0", out(reg) v, options(nomem, nostack)); } v }
#[inline] pub unsafe fn set_cr0(v: u64) { asm!("mov cr0, {}", in(reg) v, options(nostack)); }
#[inline] pub fn cr2() -> u64 { let v; unsafe { asm!("mov {}, cr2", out(reg) v, options(nomem, nostack)); } v }
#[inline] pub fn cr3() -> u64 { let v; unsafe { asm!("mov {}, cr3", out(reg) v, options(nomem, nostack)); } v }
#[inline] pub unsafe fn set_cr3(v: u64) { asm!("mov cr3, {}", in(reg) v, options(nostack)); }
#[inline] pub fn cr4() -> u64 { let v; unsafe { asm!("mov {}, cr4", out(reg) v, options(nomem, nostack)); } v }
#[inline] pub unsafe fn set_cr4(v: u64) { asm!("mov cr4, {}", in(reg) v, options(nostack)); }
#[inline] pub unsafe fn invlpg(addr: u64) { asm!("invlpg [{}]", in(reg) addr, options(nostack)); }
#[inline] pub fn flush_tlb() { unsafe { set_cr3(cr3()); } }
#[inline] pub fn rdtsc() -> u64 { unsafe { core::arch::x86_64::_rdtsc() } }

pub fn cpuid(leaf: u32, sub: u32) -> (u32, u32, u32, u32) {
    #[allow(unused_unsafe)] let r = unsafe { core::arch::x86_64::__cpuid_count(leaf, sub) }; (r.eax, r.ebx, r.ecx, r.edx)
}

pub const MSR_EFER: u32 = 0xC000_0080;
pub const MSR_STAR: u32 = 0xC000_0081;
pub const MSR_LSTAR: u32 = 0xC000_0082;
pub const MSR_SFMASK: u32 = 0xC000_0084;
pub const MSR_FS_BASE: u32 = 0xC000_0100;
pub const MSR_GS_BASE: u32 = 0xC000_0101;
pub const MSR_KERNEL_GS_BASE: u32 = 0xC000_0102;
pub const MSR_APIC_BASE: u32 = 0x1B;

#[derive(Clone, Copy, Debug)]
pub struct Features {
    pub vendor: [u8; 12], pub max_leaf: u32, pub max_ext: u32,
    pub nx: bool, pub syscall: bool, pub pdpe1gb: bool, pub smep: bool, pub smap: bool, pub umip: bool,
    pub x2apic: bool, pub apic: bool, pub tsc: bool, pub invariant_tsc: bool, pub sse2: bool, pub rdrand: bool,
    pub pge: bool, pub family: u32, pub model: u32, pub brand: [u8; 48],
}

impl Default for Features {
    fn default() -> Self { Features { vendor: [0; 12], max_leaf: 0, max_ext: 0, nx: false, syscall: false, pdpe1gb: false, smep: false, smap: false, umip: false,
        x2apic: false, apic: false, tsc: false, invariant_tsc: false, sse2: false, rdrand: false, pge: false, family: 0, model: 0, brand: [0; 48] } }
}

pub fn detect() -> Features {
    let mut f = Features::default();
    let (max, b, c, d) = cpuid(0, 0);
    f.max_leaf = max;
    f.vendor[0..4].copy_from_slice(&b.to_le_bytes()); f.vendor[4..8].copy_from_slice(&d.to_le_bytes()); f.vendor[8..12].copy_from_slice(&c.to_le_bytes());
    if max >= 1 {
        let (a, _, c, d) = cpuid(1, 0);
        f.family = ((a >> 8) & 0xf) + if (a >> 8) & 0xf == 0xf { (a >> 20) & 0xff } else { 0 };
        f.model = ((a >> 4) & 0xf) | (((a >> 16) & 0xf) << 4);
        f.x2apic = c & (1 << 21) != 0; f.rdrand = c & (1 << 30) != 0;
        f.apic = d & (1 << 9) != 0; f.tsc = d & (1 << 4) != 0; f.sse2 = d & (1 << 26) != 0; f.pge = d & (1 << 13) != 0;
    }
    if max >= 7 {
        let (_, b, c, _) = cpuid(7, 0);
        f.smep = b & (1 << 7) != 0; f.smap = b & (1 << 20) != 0; f.umip = c & (1 << 2) != 0;
    }
    let (ext, _, _, _) = cpuid(0x8000_0000, 0);
    f.max_ext = ext;
    if ext >= 0x8000_0001 {
        let (_, _, _, d) = cpuid(0x8000_0001, 0);
        f.nx = d & (1 << 20) != 0; f.syscall = d & (1 << 11) != 0; f.pdpe1gb = d & (1 << 26) != 0;
    }
    if ext >= 0x8000_0004 {
        for (i, leaf) in (0x8000_0002u32..=0x8000_0004).enumerate() {
            let (a, b, c, d) = cpuid(leaf, 0);
            for (j, w) in [a, b, c, d].iter().enumerate() { f.brand[i * 16 + j * 4..i * 16 + j * 4 + 4].copy_from_slice(&w.to_le_bytes()); }
        }
    }
    if ext >= 0x8000_0007 { let (_, _, _, d) = cpuid(0x8000_0007, 0); f.invariant_tsc = d & (1 << 8) != 0; }
    f
}

pub fn brand_str(f: &Features) -> &str {
    let end = f.brand.iter().position(|&b| b == 0).unwrap_or(48);
    core::str::from_utf8(&f.brand[..end]).unwrap_or("?").trim()
}

/// Enable per-CPU protection features: NX, write-protect, SMEP, UMIP, global pages.
pub fn enable_protections(f: &Features) {
    unsafe {
        let mut efer = rdmsr(MSR_EFER);
        if f.nx { efer |= 1 << 11; }
        if f.syscall { efer |= 1; }
        wrmsr(MSR_EFER, efer);
        set_cr0(cr0() | (1 << 16)); // WP: kernel honours read-only pages
        let mut c4 = cr4();
        if f.pge { c4 |= 1 << 7; }
        if f.smep { c4 |= 1 << 20; }
        if f.umip { c4 |= 1 << 11; }
        c4 |= (1 << 9) | (1 << 10); // OSFXSR, OSXMMEXCPT
        set_cr4(c4);
        // FPU/SSE for user threads: no emulation, no lazy-switch traps; state is saved eagerly.
        set_cr0((cr0() & !((1 << 2) | (1 << 3))) | (1 << 1));
        asm!("fninit", options(nomem, nostack));
        enable_xsave();
    }
}

static mut RNG_STATE: u64 = 0x9E37_79B9_7F4A_7C15;
/// Non-cryptographic PRNG (xorshift) mixed with RDRAND/TSC; for fuzzing and ASLR jitter only.
pub fn weak_random() -> u64 {
    unsafe {
        let p = core::ptr::addr_of_mut!(RNG_STATE);
        let mut x = *p ^ rdtsc();
        x ^= x << 13; x ^= x >> 7; x ^= x << 17; *p = x; x
    }
}

/// Bytes of the XSAVE area for the enabled XCR0 components (0 = legacy FXSAVE only).
pub static XSAVE_SIZE: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
pub static XCR0: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// Enable XSAVE with x87, SSE, AVX and (when present) AVX-512 state for user threads. Per CPU.
unsafe fn enable_xsave() {
    let (_, _, c, _) = cpuid(1, 0);
    if c & (1 << 26) == 0 || cpuid(0, 0).0 < 0xD { return; }
    set_cr4(cr4() | (1 << 18)); // OSXSAVE
    let (sup_lo, _, _, sup_hi) = cpuid(0xD, 0);
    let sup = (sup_lo as u64) | ((sup_hi as u64) << 32);
    let mut want = 0b11u64 & sup;
    if sup & 4 != 0 && c & (1 << 28) != 0 { want |= 4; if sup & 0xE0 == 0xE0 { want |= 0xE0; } }
    asm!("xsetbv", in("ecx") 0u32, in("eax") want as u32, in("edx") (want >> 32) as u32, options(nomem, nostack));
    let (_, size, _, _) = cpuid(0xD, 0); // EBX: size for the components now enabled in XCR0
    XCR0.store(want, core::sync::atomic::Ordering::Relaxed);
    XSAVE_SIZE.store(size.max(576) as usize, core::sync::atomic::Ordering::Relaxed);
}

/// Saved x87/SSE/AVX(-512) registers of one user thread: XSAVE area when enabled, else FXSAVE.
pub struct FpuState { ptr: *mut u8, layout: core::alloc::Layout }
unsafe impl Send for FpuState {}
unsafe impl Sync for FpuState {}
impl FpuState {
    /// Initial state: x87 control word 0x37F, MXCSR 0x1F80, every extended component in its init state.
    pub fn new() -> alloc::boxed::Box<Self> {
        let size = XSAVE_SIZE.load(core::sync::atomic::Ordering::Relaxed).max(512);
        let layout = core::alloc::Layout::from_size_align((size + 63) & !63, 64).unwrap();
        let ptr = unsafe { alloc::alloc::alloc_zeroed(layout) };
        if ptr.is_null() { alloc::alloc::handle_alloc_error(layout); }
        unsafe {
            core::ptr::copy_nonoverlapping(0x037Fu16.to_le_bytes().as_ptr(), ptr, 2);
            core::ptr::copy_nonoverlapping(0x1F80u32.to_le_bytes().as_ptr(), ptr.add(24), 4);
        }
        alloc::boxed::Box::new(FpuState { ptr, layout })
    }
    #[inline] pub unsafe fn save(&mut self) {
        if XSAVE_SIZE.load(core::sync::atomic::Ordering::Relaxed) != 0 {
            asm!("xsave64 [{}]", in(reg) self.ptr, in("eax") u32::MAX, in("edx") u32::MAX, options(nostack));
        } else { asm!("fxsave64 [{}]", in(reg) self.ptr, options(nostack)); }
    }
    #[inline] pub unsafe fn restore(&self) {
        if XSAVE_SIZE.load(core::sync::atomic::Ordering::Relaxed) != 0 {
            asm!("xrstor64 [{}]", in(reg) self.ptr, in("eax") u32::MAX, in("edx") u32::MAX, options(nostack));
        } else { asm!("fxrstor64 [{}]", in(reg) self.ptr, options(nostack)); }
    }
}
impl FpuState {
    /// Bytes saved by `save` (XSAVE standard format, or the 512-byte FXSAVE image).
    pub fn area_size() -> usize { let s = XSAVE_SIZE.load(core::sync::atomic::Ordering::Relaxed); if s == 0 { 512 } else { s } }
    pub fn uses_xsave() -> bool { XSAVE_SIZE.load(core::sync::atomic::Ordering::Relaxed) != 0 }
    pub fn bytes(&self) -> &[u8] { unsafe { core::slice::from_raw_parts(self.ptr, Self::area_size()) } }
    pub fn bytes_mut(&mut self) -> &mut [u8] { unsafe { core::slice::from_raw_parts_mut(self.ptr, Self::area_size()) } }
}
/// XCR0: the state components XSAVE/XRSTOR may touch (0 without XSAVE).
pub fn xcr0() -> u64 { XCR0.load(core::sync::atomic::Ordering::Relaxed) }
impl Drop for FpuState { fn drop(&mut self) { unsafe { alloc::alloc::dealloc(self.ptr, self.layout) } } }

pub const MSR_IA32_THERM_STATUS: u32 = 0x19C;
pub const MSR_IA32_PACKAGE_THERM_STATUS: u32 = 0x1B1;
pub const MSR_IA32_ENERGY_PERF_BIAS: u32 = 0x1B0;
pub const MSR_IA32_TEMPERATURE_TARGET: u32 = 0x1A2;

/// Capture CPUID leaves needed for topology and cache decoding on the calling CPU.
pub fn read_topology_input() -> hkos_kernel::topology::TopologyInput {
    use hkos_kernel::topology::{CpuIdRegs, TopologyInput};
    let r = |leaf: u32, sub: u32| -> CpuIdRegs {
        let (eax, ebx, ecx, edx) = cpuid(leaf, sub);
        CpuIdRegs { eax, ebx, ecx, edx }
    };
    let leaf0 = r(0, 0);
    let mut vendor = [0u8; 12];
    vendor[0..4].copy_from_slice(&leaf0.ebx.to_le_bytes());
    vendor[4..8].copy_from_slice(&leaf0.edx.to_le_bytes());
    vendor[8..12].copy_from_slice(&leaf0.ecx.to_le_bytes());
    let max_leaf = leaf0.eax;
    let max_ext_leaf = cpuid(0x8000_0000, 0).0;
    let leaf1 = if max_leaf >= 1 { r(1, 0) } else { CpuIdRegs::default() };
    let (mut leaf4_l1d, mut leaf4_l2, mut leaf4_l3) = (CpuIdRegs::default(), CpuIdRegs::default(), CpuIdRegs::default());
    if max_leaf >= 4 && &vendor != b"AuthenticAMD" {
        for sub in 0..8u32 {
            let c = r(4, sub);
            if (c.eax & 0x1F) == 0 { break; }
            let level = (c.eax >> 5) & 0x7;
            let typ = c.eax & 0x1F;
            match (level, typ) {
                (1, 1) => leaf4_l1d = c,
                (2, 3) => leaf4_l2 = c,
                (3, 3) => leaf4_l3 = c,
                _ => {}
            }
        }
    }
    let uses_leaf_1f = max_leaf >= 0x1F && (r(0x1F, 0).ebx & 0xFFFF) != 0;
    let topo_leaf = if uses_leaf_1f { 0x1F } else { 0x0B };
    let mut ext_topo = [CpuIdRegs::default(); 4];
    if max_leaf >= topo_leaf {
        for (i, slot) in ext_topo.iter_mut().enumerate() {
            *slot = r(topo_leaf, i as u32);
        }
    }
    let ext_8 = if max_ext_leaf >= 0x8000_0008 { r(0x8000_0008, 0) } else { CpuIdRegs::default() };
    let ext_1e = if max_ext_leaf >= 0x8000_001E { r(0x8000_001E, 0) } else { CpuIdRegs::default() };
    TopologyInput {
        max_leaf, max_ext_leaf, leaf1, leaf4_l1d, leaf4_l2, leaf4_l3,
        ext_topo, uses_leaf_1f, ext_8, ext_1e, vendor,
    }
}

/// Capture CPU power-management and thermal sensor capabilities via CPUID leaves 0x05 and 0x06.
pub fn read_power_caps() -> hkos_kernel::power_thermal::CpuPowerCaps {
    let max = cpuid(0, 0).0;
    let (_, _, c5, d5) = if max >= 5 { cpuid(5, 0) } else { (0, 0, 0, 0) };
    let (a6, _, c6, _) = if max >= 6 { cpuid(6, 0) } else { (0, 0, 0, 0) };
    hkos_kernel::power_thermal::CpuPowerCaps::from_cpuid(c5, d5, a6, c6)
}
