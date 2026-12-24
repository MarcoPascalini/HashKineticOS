// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Kernel module management: built-in subsystem registry, validated ELF64 `.ko`
//! and PE32+ `.sys` driver loader, Linux KPI / Windows WDM symbol resolution,
//! and capability-scoped `DriverBroker` lifecycle with fault quarantine & rollback.
use crate::arch::smp;
use crate::drivers::pnp;
use crate::mm::{frame, paging, PAGE};
use crate::sync::SpinLock;
use alloc::{collections::BTreeMap, format, string::String, vec, vec::Vec};
use core::sync::atomic::{AtomicU64, Ordering};
use hkos_kernel::drv_linux_kpi::{KpiRegistry, PciDeviceId};
use hkos_kernel::drv_wdm::{IrpMajor, WdfDeviceConfig, WdmRegistry};
use hkos_kernel::events::EventTopic;
use hkos_kernel::kmod::{
    driver_category_from_hw_key, parse_elf64_ko, parse_pci_instance_id, parse_pe32plus_sys,
    validate_elf64_module, DriverBroker, DriverCaps, DriverFamily, FaultState, IommuPolicy,
    KmodError, ModuleTable, PciAddress,
};
use hkos_kernel::pe::{self, SCN_EXEC};

const KMOD_VM_BASE: u64 = 0xFFFF_C040_0000_0000;
const KMOD_VM_END: u64 = 0xFFFF_C070_0000_0000;
const MAX_EXT_DRV_BYTES: usize = 8 << 20;

static MODULES: SpinLock<ModuleTable> = SpinLock::new(ModuleTable::new());
static BROKER: SpinLock<DriverBroker> = SpinLock::new(DriverBroker::new());
static LINUX_KPI: SpinLock<KpiRegistry> = SpinLock::new(KpiRegistry::new(16 << 20));
static WDM_REG: SpinLock<WdmRegistry> = SpinLock::new(WdmRegistry::new());
static EXT_DRIVERS: SpinLock<BTreeMap<String, ExtDriverRecord>> = SpinLock::new(BTreeMap::new());
static KMOD_NEXT_VA: AtomicU64 = AtomicU64::new(KMOD_VM_BASE);
static NEXT_DEV_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug)]
struct MappedModule {
    base_va: u64,
    pages: Vec<(u64, u64)>, // (va, pa)
}

#[derive(Clone, Debug)]
pub struct ExtDriverRecord {
    pub name: String,
    pub family: DriverFamily,
    pub hw_key: String,
    pub instance_id: String,
    pub category: &'static str,
    pub version: u64,
    pub active: bool,
    pub quarantined: bool,
    pub fault_count: u32,
    pub probe_status: i32,
    pub pci_addr: Option<PciAddress>,
    pub dev_id: u32,
    mapped: Option<MappedModule>,
}

pub fn init() {
    let mut t = MODULES.lock();
    let core = [
        ("hal", "0.1.0", &[][..]),
        ("mm", "0.1.0", &["hal"][..]),
        ("sched", "0.1.0", &["hal", "mm"][..]),
        ("ipc", "0.1.0", &["sched"][..]),
        ("acpi", "0.1.0", &["hal", "mm"][..]),
        ("pci", "0.1.0", &["hal", "acpi"][..]),
        ("ahci", "0.1.0", &["pci", "mm"][..]),
        ("nvme", "0.1.0", &["pci", "mm"][..]),
        ("xhci", "0.1.0", &["pci", "mm"][..]),
        ("nic", "0.1.0", &["pci", "mm"][..]),
        ("hkfs2", "0.2.0", &["mm"][..]),
        ("linux_abi", "0.1.0", &["sched", "ipc", "mm"][..]),
        ("win_abi", "0.1.0", &["sched", "ipc", "mm"][..]),
        ("power_state", "0.1.0", &["acpi", "hal"][..]),
    ];
    for (name, ver, deps) in core {
        let _ = t.register(name, ver, deps, true);
    }
    let count = t.list().len();
    drop(t);
    crate::kprintln!("HKOS_MODULES_OK registered={}", count);
}

pub fn register_module(name: &str, version: &str, deps: &[&str], elf_bytes: Option<&[u8]>) -> Result<(), KmodError> {
    if let Some(bytes) = elf_bytes {
        validate_elf64_module(bytes)?;
    }
    MODULES.lock().register(name, version, deps, false)?;
    let _ = crate::events::publish(
        EventTopic::ModuleLifecycle,
        1,
        format!("module loaded: {} {}", name, version),
    );
    Ok(())
}

pub fn unload_module(name: &str) -> Result<(), KmodError> {
    MODULES.lock().unload(name)?;
    let _ = crate::events::publish(
        EventTopic::ModuleLifecycle,
        0,
        format!("module unloaded: {}", name),
    );
    Ok(())
}

pub fn report() -> String {
    let t = MODULES.lock();
    let mut out = String::new();
    for m in t.list() {
        out += &format!(
            "{} v{} {:?} builtin={} refs={} deps=[{}]\n",
            m.name,
            m.version,
            m.state,
            m.builtin,
            m.refcount,
            m.deps.join(",")
        );
    }
    out
}

pub fn external_report() -> String {
    use core::fmt::Write;
    let map = EXT_DRIVERS.lock();
    let mut out = String::new();
    for r in map.values() {
        let fam = match r.family {
            DriverFamily::Native => "native",
            DriverFamily::LinuxCompat => "linux-ko",
            DriverFamily::WindowsCompat => "windows-sys",
        };
        let _ = writeln!(
            out,
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            r.name,
            fam,
            r.hw_key,
            r.instance_id,
            r.category,
            r.version,
            r.active,
            r.quarantined,
            r.probe_status
        );
    }
    out
}

// ============================================================================
// Linux KPI & Windows WDM Kernel Trampolines
// ============================================================================

fn read_kernel_cstr(ptr: *const u8) -> String {
    if ptr.is_null() {
        return String::new();
    }
    let addr = ptr as u64;
    if addr < 0xFFFF_8000_0000_0000 {
        return String::new();
    }
    let mut bytes = Vec::new();
    for i in 0..128usize {
        let b = unsafe { core::ptr::read_volatile(ptr.add(i)) };
        if b == 0 {
            break;
        }
        if b.is_ascii_graphic() || b == b' ' {
            bytes.push(b);
        }
    }
    String::from_utf8(bytes).unwrap_or_default()
}

extern "C" fn kpi_printk(fmt: *const u8) -> i32 {
    let msg = read_kernel_cstr(fmt);
    if !msg.is_empty() {
        crate::kprintln!("HKOS_KPI_LOG {}", msg);
    }
    0
}

extern "C" fn kpi_kmalloc(size: usize, _flags: u32) -> u64 {
    if size == 0 || size > 65536 {
        return 0;
    }
    let layout = core::alloc::Layout::from_size_align(size, 16).ok();
    let Some(l) = layout else { return 0; };
    let ptr = unsafe { alloc::alloc::alloc_zeroed(l) };
    ptr as u64
}

extern "C" fn kpi_kfree(_ptr: u64) {}

extern "C" fn kpi_pci_register_driver(_drv: u64) -> i32 {
    0
}

extern "C" fn kpi_pci_unregister_driver(_drv: u64) {}

extern "C" fn kpi_dma_alloc_coherent(_dev: u64, _size: usize, _dma_handle: *mut u64, _gfp: u32) -> u64 {
    0
}

extern "C" fn kpi_dma_free_coherent(_dev: u64, _size: usize, _cpu_addr: u64, _dma_handle: u64) {}

extern "C" fn kpi_request_irq(_irq: u32, _handler: u64, _flags: u64, _name: *const u8, _dev: u64) -> i32 {
    0
}

extern "C" fn kpi_free_irq(_irq: u32, _dev: u64) {}

extern "C" fn kpi_ioremap(_phys: u64, _size: usize) -> u64 {
    0
}

extern "C" fn kpi_iounmap(_addr: u64) {}

extern "C" fn kpi_msleep(ms: u32) {
    crate::sched::sleep_ms((ms as u64).min(1000));
}

extern "C" fn kpi_udelay(us: u64) {
    crate::time::busy_wait_us(us.min(10_000));
}

extern "C" fn kpi_probe_ok() -> i32 {
    0
}

fn resolve_linux_kpi_symbol(name: &str) -> Option<u64> {
    match name {
        "printk" | "_printk" | "hkos_kpi_log" => Some(kpi_printk as *const () as u64),
        "kmalloc" | "__kmalloc" | "kzalloc" => Some(kpi_kmalloc as *const () as u64),
        "kfree" => Some(kpi_kfree as *const () as u64),
        "pci_register_driver" | "__pci_register_driver" | "hkos_kpi_register_pci" => {
            Some(kpi_pci_register_driver as *const () as u64)
        }
        "pci_unregister_driver" => Some(kpi_pci_unregister_driver as *const () as u64),
        "dma_alloc_coherent" => Some(kpi_dma_alloc_coherent as *const () as u64),
        "dma_free_coherent" => Some(kpi_dma_free_coherent as *const () as u64),
        "request_irq" => Some(kpi_request_irq as *const () as u64),
        "free_irq" => Some(kpi_free_irq as *const () as u64),
        "ioremap" => Some(kpi_ioremap as *const () as u64),
        "iounmap" => Some(kpi_iounmap as *const () as u64),
        "msleep" => Some(kpi_msleep as *const () as u64),
        "udelay" => Some(kpi_udelay as *const () as u64),
        "hkos_kpi_probe_ok" => Some(kpi_probe_ok as *const () as u64),
        _ => None,
    }
}

extern "win64" fn wdm_dbg_print(fmt: *const u8) -> i32 {
    let msg = read_kernel_cstr(fmt);
    if !msg.is_empty() {
        crate::kprintln!("HKOS_WDM_LOG {}", msg);
    }
    0
}

extern "win64" fn wdm_io_create_device(
    _drv: u64,
    _ext_size: u32,
    _name: u64,
    _dev_type: u32,
    _chars: u32,
    _exclusive: u8,
    dev_obj_out: *mut u64,
) -> i32 {
    if !dev_obj_out.is_null() && (dev_obj_out as u64) >= 0xFFFF_8000_0000_0000 {
        unsafe { core::ptr::write_volatile(dev_obj_out, 0xFFFF_C040_0000_1000) };
    }
    0
}

extern "win64" fn wdm_io_delete_device(_dev: u64) {}

extern "win64" fn wdm_iof_complete_request(_irp: u64, _prio: i8) {}

extern "win64" fn wdm_ex_allocate_pool(_pool_type: u32, size: usize) -> u64 {
    kpi_kmalloc(size, 0)
}

extern "win64" fn wdm_ex_free_pool(_ptr: u64) {}

extern "win64" fn wdm_mm_map_io_space(_pa: u64, _len: usize, _cache: u32) -> u64 {
    0
}

extern "win64" fn wdm_mm_unmap_io_space(_va: u64, _len: usize) {}

extern "win64" fn wdm_ke_stall(us: u32) {
    crate::time::busy_wait_us((us as u64).min(10_000));
}

extern "win64" fn wdm_noop_zero() -> i32 {
    0
}

fn resolve_wdm_symbol(_dll: &str, name: &str) -> Option<u64> {
    match name {
        "DbgPrint" => Some(wdm_dbg_print as *const () as u64),
        "IoCreateDevice" => Some(wdm_io_create_device as *const () as u64),
        "IoDeleteDevice" => Some(wdm_io_delete_device as *const () as u64),
        "IofCompleteRequest" => Some(wdm_iof_complete_request as *const () as u64),
        "ExAllocatePool" | "ExAllocatePool2" | "ExAllocatePoolWithTag" => {
            Some(wdm_ex_allocate_pool as *const () as u64)
        }
        "ExFreePool" | "ExFreePoolWithTag" => Some(wdm_ex_free_pool as *const () as u64),
        "MmMapIoSpace" => Some(wdm_mm_map_io_space as *const () as u64),
        "MmUnmapIoSpace" => Some(wdm_mm_unmap_io_space as *const () as u64),
        "KeStallExecutionProcessor" => Some(wdm_ke_stall as *const () as u64),
        "RtlInitUnicodeString" | "WdfVersionBind" | "WdfVersionUnbind" | "KeInitializeSpinLock" => {
            Some(wdm_noop_zero as *const () as u64)
        }
        _ => None,
    }
}

// ============================================================================
// Kernel W^X Page Allocation & Teardown for Relocated Drivers
// ============================================================================

fn alloc_kmod_va(size_bytes: usize) -> Option<u64> {
    let aligned = ((size_bytes as u64) + PAGE - 1) & !(PAGE - 1);
    if aligned == 0 || aligned > MAX_EXT_DRV_BYTES as u64 {
        return None;
    }
    let va = KMOD_NEXT_VA.fetch_add(aligned + PAGE, Ordering::SeqCst);
    if va.checked_add(aligned)? > KMOD_VM_END {
        return None;
    }
    Some(va)
}

fn map_kmod_pages(base_va: u64, page_count: usize) -> Result<MappedModule, &'static str> {
    let root = paging::kernel_root();
    let mut pages = Vec::with_capacity(page_count);
    for i in 0..page_count {
        let Some(pa) = frame::alloc() else {
            unmap_kmod_pages(&MappedModule { base_va, pages });
            return Err("out of memory for driver pages");
        };
        unsafe { core::ptr::write_bytes(crate::mm::phys_ptr::<u8>(pa), 0, PAGE as usize) };
        let va = base_va + (i as u64) * PAGE;
        if paging::map(root, va, pa, paging::W | paging::G | paging::nx_flag()).is_err() {
            frame::free(pa);
            unmap_kmod_pages(&MappedModule { base_va, pages });
            return Err("failed to map driver page");
        }
        pages.push((va, pa));
    }
    Ok(MappedModule { base_va, pages })
}

fn unmap_kmod_pages(mapped: &MappedModule) {
    let root = paging::kernel_root();
    for &(va, pa) in &mapped.pages {
        let _ = paging::unmap(root, va);
        frame::free(pa);
    }
    smp::shootdown();
}

fn protect_exec_pages(mapped: &MappedModule, exec_page_flags: &[bool]) -> Result<(), &'static str> {
    let root = paging::kernel_root();
    for (idx, &(va, pa)) in mapped.pages.iter().enumerate() {
        if exec_page_flags.get(idx).copied().unwrap_or(false) {
            paging::set_entry(root, va, (pa & paging::ADDR) | paging::G | paging::P)
                .map_err(|_| "failed to set RX permissions on driver code")?;
        }
    }
    smp::shootdown();
    Ok(())
}

// ============================================================================
// ELF64 `.ko` Loader, Relocator & Execution
// ============================================================================

fn u16_le(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}
fn u32_le(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}
fn u64_le(b: &[u8], o: usize) -> u64 {
    u64::from_le_bytes(b[o..o + 8].try_into().unwrap())
}

fn load_and_run_ko(bytes: &[u8]) -> Result<(i32, MappedModule), String> {
    let info = parse_elf64_ko(bytes).map_err(|e| format!("invalid ELF64 .ko ({:?})", e))?;
    let e_shoff = u64_le(bytes, 40) as usize;
    let e_shentsize = u16_le(bytes, 58) as usize;
    let e_shnum = u16_le(bytes, 60) as usize;

    let sh_at = |i: usize| &bytes[e_shoff + i * e_shentsize..e_shoff + i * e_shentsize + 64];

    let mut sec_offsets = vec![0usize; e_shnum];
    let mut sec_exec = vec![false; e_shnum];
    let mut cursor = 0usize;
    let mut symtab_idx = None;
    let mut rela_secs = Vec::new();

    for i in 0..e_shnum {
        let sh = sh_at(i);
        let stype = u32_le(sh, 4);
        let flags = u64_le(sh, 8);
        let size = u64_le(sh, 32) as usize;
        let align = (u64_le(sh, 48) as usize).max(16);
        if stype == 2 {
            symtab_idx = Some(i);
        } else if stype == 4 {
            rela_secs.push(i);
        }
        if (flags & 0x2) != 0 && size > 0 {
            let page_align = if (flags & 0x4) != 0 { PAGE as usize } else { align };
            cursor = (cursor + page_align - 1) & !(page_align - 1);
            sec_offsets[i] = cursor;
            sec_exec[i] = (flags & 0x4) != 0;
            cursor = cursor.checked_add(size).ok_or("module too large")?;
        }
    }

    // Reserve a 16-byte PLT stub per external KPI symbol + 1 page GOT for GOTPCREL/GOTPCRELX.
    let plt_start = (cursor + PAGE as usize - 1) & !(PAGE as usize - 1);
    let plt_bytes = info.undefined_symbols.len().saturating_mul(16).max(16);
    let got_start = ((plt_start + plt_bytes) + PAGE as usize - 1) & !(PAGE as usize - 1);
    let total_size = got_start + PAGE as usize;
    let page_count = total_size / PAGE as usize;
    let base_va = alloc_kmod_va(total_size).ok_or("kernel module VA exhausted")?;
    let mapped = map_kmod_pages(base_va, page_count).map_err(String::from)?;

    let res = (|| -> Result<i32, String> {
        let mut exec_pages = vec![false; page_count];
        for i in 0..e_shnum {
            let sh = sh_at(i);
            let stype = u32_le(sh, 4);
            let flags = u64_le(sh, 8);
            let off = u64_le(sh, 24) as usize;
            let size = u64_le(sh, 32) as usize;
            if (flags & 0x2) == 0 || size == 0 {
                continue;
            }
            let dst_off = sec_offsets[i];
            if stype != 8 {
                let src = bytes.get(off..off + size).ok_or("truncated section")?;
                unsafe {
                    core::ptr::copy_nonoverlapping(
                        src.as_ptr(),
                        (base_va + dst_off as u64) as *mut u8,
                        size,
                    );
                }
            }
            if sec_exec[i] {
                let p0 = dst_off / PAGE as usize;
                let p1 = (dst_off + size + PAGE as usize - 1) / PAGE as usize;
                for p in p0..p1.min(page_count) {
                    exec_pages[p] = true;
                }
            }
        }

        // Build PLT stubs for external KPI symbols (`movabs rax, target; jmp rax`).
        let mut ext_plt_vas: BTreeMap<String, u64> = BTreeMap::new();
        for (idx, sym) in info.undefined_symbols.iter().enumerate() {
            let target = resolve_linux_kpi_symbol(sym).ok_or_else(|| format!("unresolved KPI symbol {}", sym))?;
            let stub_va = base_va + (plt_start + idx * 16) as u64;
            let mut stub = [0x90u8; 16];
            stub[0] = 0x48;
            stub[1] = 0xB8;
            stub[2..10].copy_from_slice(&target.to_le_bytes());
            stub[10] = 0xFF;
            stub[11] = 0xE0;
            unsafe {
                core::ptr::copy_nonoverlapping(stub.as_ptr(), stub_va as *mut u8, 16);
            }
            ext_plt_vas.insert(sym.clone(), stub_va);
        }
        let plt_p0 = plt_start / PAGE as usize;
        let plt_p1 = (plt_start + plt_bytes + PAGE as usize - 1) / PAGE as usize;
        for p in plt_p0..plt_p1.min(page_count) {
            exec_pages[p] = true;
        }

        let sym_idx = symtab_idx.ok_or("missing .symtab")?;
        let sym_sh = sh_at(sym_idx);
        let sym_off = u64_le(sym_sh, 24) as usize;
        let sym_size = u64_le(sym_sh, 32) as usize;
        let str_idx = u32_le(sym_sh, 40) as usize;
        let str_sh = sh_at(str_idx);
        let str_off = u64_le(str_sh, 24) as usize;
        let str_size = u64_le(str_sh, 32) as usize;
        let syms = &bytes[sym_off..sym_off + sym_size];
        let strs = &bytes[str_off..str_off + str_size];

        let sym_name_at = |s_idx: usize| -> Option<&str> {
            let sym = syms.get(s_idx * 24..(s_idx + 1) * 24)?;
            let noff = u32_le(sym, 0) as usize;
            let tail = strs.get(noff..)?;
            let end = tail.iter().position(|&c| c == 0)?;
            core::str::from_utf8(&tail[..end]).ok()
        };

        let mut init_va = None;
        for idx in 0..(syms.len() / 24) {
            let sym = &syms[idx * 24..(idx + 1) * 24];
            let shndx = u16_le(sym, 6) as usize;
            let val = u64_le(sym, 8);
            if sym_name_at(idx) == Some("init_module") && shndx > 0 && shndx < e_shnum {
                init_va = Some(base_va + sec_offsets[shndx] as u64 + val);
            }
        }
        let init_entry = init_va.ok_or("missing init_module address")?;

        let resolve_sym_va = |s_idx: usize| -> Result<u64, String> {
            let sym = syms.get(s_idx * 24..(s_idx + 1) * 24).ok_or("bad symbol index")?;
            let shndx = u16_le(sym, 6) as usize;
            let val = u64_le(sym, 8);
            if shndx == 0 {
                let name = sym_name_at(s_idx).ok_or("bad undef symbol name")?;
                ext_plt_vas
                    .get(name)
                    .copied()
                    .ok_or_else(|| format!("unresolved symbol {}", name))
            } else if shndx < e_shnum {
                Ok(base_va + sec_offsets[shndx] as u64 + val)
            } else {
                Err(String::from("unsupported special symbol index"))
            }
        };

        let resolve_raw_sym_va = |s_idx: usize| -> Result<u64, String> {
            let sym = syms.get(s_idx * 24..(s_idx + 1) * 24).ok_or("bad symbol index")?;
            let shndx = u16_le(sym, 6) as usize;
            let val = u64_le(sym, 8);
            if shndx == 0 {
                let name = sym_name_at(s_idx).ok_or("bad undef symbol name")?;
                resolve_linux_kpi_symbol(name)
                    .ok_or_else(|| format!("unresolved symbol {}", name))
            } else if shndx < e_shnum {
                Ok(base_va + sec_offsets[shndx] as u64 + val)
            } else {
                Err(String::from("unsupported special symbol index"))
            }
        };

        let mut got_slots: BTreeMap<usize, u64> = BTreeMap::new();
        let mut next_got_off = 0usize;

        for r_idx in rela_secs {
            let r_sh = sh_at(r_idx);
            let target_sec = u32_le(r_sh, 44) as usize;
            if target_sec >= e_shnum || (u64_le(sh_at(target_sec), 8) & 0x2) == 0 {
                continue;
            }
            let r_off = u64_le(r_sh, 24) as usize;
            let r_size = u64_le(r_sh, 32) as usize;
            let relas = &bytes[r_off..r_off + r_size];
            for rela in relas.chunks_exact(24) {
                let offset = u64_le(rela, 0) as usize;
                let r_info = u64_le(rela, 8);
                let addend = i64::from_le_bytes(rela[16..24].try_into().unwrap());
                let s_idx = (r_info >> 32) as usize;
                let r_type = (r_info & 0xFFFF_FFFF) as u32;
                let p_va = base_va + sec_offsets[target_sec] as u64 + offset as u64;
                let s_va = resolve_sym_va(s_idx)?;
                match r_type {
                    1 => {
                        let raw_va = resolve_raw_sym_va(s_idx)?;
                        let val = (raw_va as i64).wrapping_add(addend) as u64;
                        unsafe { core::ptr::write_unaligned(p_va as *mut u64, val) };
                    }
                    2 | 4 => {
                        let disp = (s_va as i64).wrapping_add(addend).wrapping_sub(p_va as i64);
                        let disp32 = i32::try_from(disp).map_err(|_| "PC32 relocation overflow")?;
                        unsafe { core::ptr::write_unaligned(p_va as *mut i32, disp32) };
                    }
                    9 | 41 | 42 => {
                        let got_va = if let Some(&existing) = got_slots.get(&s_idx) {
                            existing
                        } else {
                            if next_got_off + 8 > PAGE as usize {
                                return Err(String::from("GOT overflow"));
                            }
                            let slot_va = base_va + (got_start + next_got_off) as u64;
                            next_got_off += 8;
                            let raw_va = resolve_raw_sym_va(s_idx)?;
                            unsafe { core::ptr::write_unaligned(slot_va as *mut u64, raw_va) };
                            got_slots.insert(s_idx, slot_va);
                            slot_va
                        };
                        let disp = (got_va as i64).wrapping_add(addend).wrapping_sub(p_va as i64);
                        let disp32 = i32::try_from(disp).map_err(|_| "GOTPCREL relocation overflow")?;
                        unsafe { core::ptr::write_unaligned(p_va as *mut i32, disp32) };
                    }
                    10 | 11 => {
                        let val = (s_va as i64).wrapping_add(addend) as u32;
                        unsafe { core::ptr::write_unaligned(p_va as *mut u32, val) };
                    }
                    _ => return Err(format!("unsupported ELF64 reloc {}", r_type)),
                }
            }
        }

        protect_exec_pages(&mapped, &exec_pages).map_err(String::from)?;
        let init_fn: extern "C" fn() -> i32 = unsafe { core::mem::transmute(init_entry) };
        Ok(init_fn())
    })();

    match res {
        Ok(rc) => Ok((rc, mapped)),
        Err(e) => {
            unmap_kmod_pages(&mapped);
            Err(e)
        }
    }
}

// ============================================================================
// PE32+ `.sys` Loader, Relocator & Execution
// ============================================================================

fn load_and_run_sys(bytes: &[u8]) -> Result<(i32, MappedModule), String> {
    let _info = parse_pe32plus_sys(bytes).map_err(|e| format!("invalid PE32+ .sys ({:?})", e))?;
    let img = pe::parse(bytes).map_err(|e| format!("PE parse error ({:?})", e))?;
    let page_count = ((img.size_of_image as usize) + PAGE as usize - 1) / PAGE as usize;
    let base_va = alloc_kmod_va(img.size_of_image as usize).ok_or("kernel module VA exhausted")?;
    let mapped = map_kmod_pages(base_va, page_count).map_err(String::from)?;

    let res = (|| -> Result<i32, String> {
        let mut mem = pe::layout(bytes, &img);
        pe::relocate(&mut mem, &img, base_va);

        for imp in &img.imports {
            let pe::Symbol::Name(ref sym) = imp.symbol else {
                return Err(String::from("ordinal WDM import unsupported"));
            };
            let target = resolve_wdm_symbol(&imp.dll, sym)
                .ok_or_else(|| format!("unresolved WDM import {}!{}", imp.dll, sym))?;
            let off = imp.iat_rva as usize;
            if off + 8 > mem.len() {
                return Err(String::from("IAT out of bounds"));
            }
            mem[off..off + 8].copy_from_slice(&target.to_le_bytes());
        }

        unsafe {
            core::ptr::copy_nonoverlapping(mem.as_ptr(), base_va as *mut u8, mem.len());
        }

        let mut exec_pages = vec![false; page_count];
        for s in &img.sections {
            if (s.flags & SCN_EXEC) != 0 {
                let p0 = (s.rva as usize) / PAGE as usize;
                let span = s.vsize.max(s.raw_size) as usize;
                let p1 = ((s.rva as usize) + span + PAGE as usize - 1) / PAGE as usize;
                for p in p0..p1.min(page_count) {
                    exec_pages[p] = true;
                }
            }
        }
        protect_exec_pages(&mapped, &exec_pages).map_err(String::from)?;

        let entry_va = base_va + img.entry_rva as u64;
        let driver_entry: extern "win64" fn(u64, u64) -> i32 =
            unsafe { core::mem::transmute(entry_va) };
        Ok(driver_entry(base_va, 0))
    })();

    match res {
        Ok(rc) => Ok((rc, mapped)),
        Err(e) => {
            unmap_kmod_pages(&mapped);
            Err(e)
        }
    }
}

// ============================================================================
// Unified External Driver Activation (Linux-First, Broker-Scoped, Rollback)
// ============================================================================

pub fn activate_external_driver(
    name: &str,
    hw_key: &str,
    instance_id: &str,
    version: u64,
    image: &[u8],
) -> Result<String, String> {
    if !name.ends_with(".ko") && !name.ends_with(".sys") {
        return Err(String::from("unsupported external driver extension"));
    }
    if !instance_id.is_empty() && pnp::has_native_driver(instance_id) {
        return Err(String::from("native Rust driver already owns device"));
    }
    let is_ko = name.ends_with(".ko");
    let family = if is_ko {
        DriverFamily::LinuxCompat
    } else {
        DriverFamily::WindowsCompat
    };
    let category = driver_category_from_hw_key(hw_key);
    let pci_addr = parse_pci_instance_id(instance_id);

    // Linux-first policy: refuse downgrading an active Linux .ko to a Windows .sys on the same device.
    if !is_ko {
        let map = EXT_DRIVERS.lock();
        if map
            .values()
            .any(|r| r.active && r.instance_id == instance_id && r.family == DriverFamily::LinuxCompat)
        {
            return Err(String::from("Linux .ko driver already active (Linux-first policy)"));
        }
    }

    // Bind in capability-scoped DriverBroker for PCI functions.
    if let Some(addr) = pci_addr {
        let mut broker = BROKER.lock();
        if let Some(existing) = broker.get(addr) {
            if existing.fault_state.is_quarantined() {
                return Err(String::from("device quarantined by DriverBroker"));
            }
            if existing.driver != name {
                broker
                    .update_driver(addr, name, family)
                    .map_err(|e| format!("broker update failed ({:?})", e))?;
            }
        } else {
            broker
                .bind_device(addr, name, family, &[], None, IommuPolicy::RestrictedFallback)
                .map_err(|e| format!("broker bind failed ({:?})", e))?;
            let _ = broker.grant_capabilities(addr, DriverCaps::standard(0x10_0000));
        }
    }

    let dev_id = NEXT_DEV_ID.fetch_add(1, Ordering::Relaxed) as u32;
    let load_res = if is_ko {
        load_and_run_ko(image)
    } else {
        load_and_run_sys(image)
    };

    let (rc, mapped) = match load_res {
        Ok(pair) => pair,
        Err(e) => {
            crate::kprintln!("HKOS_EXTDRV_ERR driver={} hw={} err={}", name, hw_key, e);
            if let Some(addr) = pci_addr {
                let _ = BROKER.lock().record_fault(addr, &e);
            }
            return Err(e);
        }
    };

    if rc != 0 {
        unmap_kmod_pages(&mapped);
        let mut faulted_quarantine = false;
        if let Some(addr) = pci_addr {
            if let Ok(FaultState::Quarantined { .. }) = BROKER.lock().record_fault(addr, "probe failed") {
                faulted_quarantine = true;
            }
        }
        crate::kprintln!(
            "HKOS_EXTDRV_FAULT driver={} hw={} status={} quarantined={}",
            name,
            hw_key,
            rc,
            faulted_quarantine
        );
        return Err(format!("driver entry returned status {}", rc));
    }

    // Register in Linux KPI or Windows WDM registry.
    if is_ko {
        let mut kpi = LINUX_KPI.lock();
        let _ = kpi.register_driver(name, &[PciDeviceId::new(0xFFFF, 0xFFFF)]);
        let _ = kpi.bind_device(dev_id, 0xFFFF, 0xFFFF, 0, 0, 0);
        kpi.create_workqueue(name, 8);
    } else {
        let mut wdm = WDM_REG.lock();
        let _ = wdm.register_driver(
            name,
            &[IrpMajor::Create, IrpMajor::Close, IrpMajor::DeviceControl, IrpMajor::Pnp],
        );
        let cfg = WdfDeviceConfig {
            name: format!("\\Device\\{}", name),
            exclusive: false,
            buffered_io: true,
            max_concurrent_irps: 8,
            power_policy_owner: true,
        };
        let _ = wdm.create_device(name, dev_id, cfg, None);
    }

    let _ = MODULES.lock().register(name, "1.0.0", &["pci"], false);

    if !instance_id.is_empty() {
        let _ = pnp::activate_external(instance_id, name);
    }

    let prev_mapped = EXT_DRIVERS
        .lock()
        .insert(
            String::from(name),
            ExtDriverRecord {
                name: String::from(name),
                family,
                hw_key: String::from(hw_key),
                instance_id: String::from(instance_id),
                category,
                version,
                active: true,
                quarantined: false,
                fault_count: 0,
                probe_status: 0,
                pci_addr,
                dev_id,
                mapped: Some(mapped),
            },
        )
        .and_then(|old| old.mapped);

    if let Some(old_m) = prev_mapped {
        unmap_kmod_pages(&old_m);
    }

    let _ = crate::events::publish(
        EventTopic::ModuleLifecycle,
        1,
        format!("external driver active: {} ({})", name, category),
    );
    crate::kprintln!(
        "HKOS_EXTDRV_ACTIVE driver={} family={} hw={} category={} status=0",
        name,
        if is_ko { "linux-ko" } else { "windows-sys" },
        hw_key,
        category
    );
    Ok(format!("{} active ({})", name, category))
}

pub fn deactivate_external_driver(name: &str) -> Result<(), String> {
    let rec = EXT_DRIVERS
        .lock()
        .remove(name)
        .ok_or_else(|| String::from("external driver not active"))?;
    if let Some(mapped) = rec.mapped {
        unmap_kmod_pages(&mapped);
    }
    if rec.family == DriverFamily::LinuxCompat {
        let mut kpi = LINUX_KPI.lock();
        let _ = kpi.unbind_device(rec.dev_id);
        let _ = kpi.unregister_driver(name);
    } else {
        let _ = WDM_REG.lock().teardown_driver(name);
    }
    if let Some(addr) = rec.pci_addr {
        let _ = BROKER.lock().unbind_device(addr);
    }
    if !rec.instance_id.is_empty() {
        let _ = pnp::deactivate_external(&rec.instance_id, name, None);
    }
    let _ = MODULES.lock().unload(name);
    crate::kprintln!("HKOS_EXTDRV_UNLOADED driver={}", name);
    Ok(())
}
