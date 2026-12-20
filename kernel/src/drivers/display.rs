//! Display capability dispatch. Firmware scanout is fixed-mode, not a native GPU driver.
use super::{pci, virtio_gpu};
use alloc::vec::Vec;
use crate::arch::cpu::{inw, outw, inl};
use crate::sync::SpinLock;
static PROBE_REASON: SpinLock<&'static str> = SpinLock::new("Not probed");
pub fn probe_reason() -> &'static str { *PROBE_REASON.lock() }
fn reject(reason: &'static str) -> Option<(usize, usize, usize)> { *PROBE_REASON.lock() = reason; None }
static DISPI: SpinLock<Option<(usize, usize, usize)>> = SpinLock::new(None);
fn read_reg(i: u16) -> u16 { unsafe { outw(0x1ce, i); inw(0x1cf) } }
fn write_reg(i: u16, v: u16) { unsafe { outw(0x1ce, i); outw(0x1cf, v); } }
// Only bind known DISPI adapters with an existing linear 32-bit firmware scanout.
fn probe() -> Option<(usize, usize, usize)> {
    let mut state = DISPI.lock();
    if state.is_some() { return *state; }
    let Some(dev) = pci::DEVICES.lock().iter().find(|d| d.class == 3 && matches!((d.vendor,d.device),(0x80ee,0xbeef)|(0x1234,0x1111))).copied() else { return reject("No DISPI adapter; use VBoxSVGA or VBoxVGA"); };
    let fb = crate::ui::fb::FB.lock(); let Some(f) = fb.as_ref() else { return reject("No firmware framebuffer"); };
    let bar = pci::read32(dev.bus,dev.dev,dev.func,0x10);
    if bar & 1 != 0 || !matches!(bar & 6, 0 | 4) { return reject("Unsupported PCI framebuffer BAR"); }
    let base = ((bar & !15) as u64) | if bar & 6 == 4 { (pci::read32(dev.bus,dev.dev,dev.func,0x14) as u64) << 32 } else { 0 };
    if base == 0 || crate::mm::phys_to_virt(base) != f.addr { return reject("Firmware framebuffer differs from PCI BAR"); }
    if f.rgb { return reject("Firmware RGB format unsupported by DISPI"); }
    // EFI may leave virtual width zero (implicit visible width) or the
    // linear-enable bit clear even though the PCI aperture is the scanout.
    // Keep the active geometry and pixel depth checks before allowing writes.
    let virtual_width = read_reg(6) as usize;
    if !matches!(read_reg(0),0xb0c0..=0xb0c5) { return reject("DISPI register interface unavailable"); }
    if read_reg(4) & 1 == 0 { return reject("DISPI scanout disabled by firmware"); }
    if read_reg(3)!=32 { return reject("DISPI scanout is not 32-bit"); }
    if read_reg(1) as usize != f.width || read_reg(2) as usize != f.height { return reject("DISPI and EFI dimensions differ"); }
    if virtual_width != f.stride && !(virtual_width == 0 && f.stride == f.width) { return reject("DISPI and EFI stride differ"); }
    if read_reg(8)!=0 || read_reg(9)!=0 { return reject("DISPI scanout has nonzero offset"); }
    // DISPI video-memory register reports 64 KiB units. Only extend within
    // the already mapped low 4 GiB direct-map aperture; never infer VRAM from RAM.
    let units=read_reg(10) as usize;
    let original=f.stride.checked_mul(f.height)?.checked_mul(4)?;
    // VirtualBox also exposes the byte-sized VRAM capacity via a dword
    // read of index 10. Do not interpret that value as 64 KiB units.
    let vbox_bytes = if dev.vendor == 0x80ee {
        unsafe { outw(0x1ce, 10); inl(0x1cf) as usize }
    } else { 0 };
    let valid = |bytes: usize| bytes >= original && bytes <= 256 * 1024 * 1024
        && bytes % 65536 == 0 && base.checked_add(bytes as u64).is_some_and(|end| end <= (4u64 << 30));
    let word_bytes = units.checked_mul(65536)?;
    let capacity = if valid(vbox_bytes) { vbox_bytes }
        else if units != 0xffff && valid(word_bytes) { word_bytes } else { original };
    *PROBE_REASON.lock() = if capacity > original { "DISPI ready (VRAM detected)" } else { "DISPI limited to firmware aperture" };
    crate::kprintln!("HKOS_DISPI_VRAM word_units={} dword_bytes={} usable_bytes={}", units, vbox_bytes, capacity);
    *state=Some((capacity, f.width, f.height)); *state
}
fn dispi_mode(w:usize,h:usize)->bool {
    let Some((capacity,_,_))=probe() else { return false; };
    if w<640 || h<480 || w>3840 || h>2160 || w%8!=0 || w.checked_mul(h).and_then(|n|n.checked_mul(4)).is_none_or(|n|n>capacity) { return false; }
    let _guard=DISPI.lock();
    let mut fb=crate::ui::fb::FB.lock(); let Some(f)=fb.as_mut() else { return false; };
    let old=(f.width,f.height,f.stride); let enable=read_reg(4); let old_virtual=read_reg(6);
    let program=|x:usize,y:usize,stride:usize,flags:u16| { write_reg(4,0); write_reg(1,x as u16); write_reg(2,y as u16); write_reg(3,32); write_reg(4,flags|0x80); if stride != 0 { write_reg(6,stride as u16); } write_reg(8,0); write_reg(9,0); };
    program(w,h,w,enable|0x41);
    if read_reg(1) as usize!=w || read_reg(2) as usize!=h || !matches!(read_reg(6) as usize, 0) && read_reg(6) as usize!=w || read_reg(3)!=32 || read_reg(4)&0x41!=0x41 || read_reg(8)!=0 || read_reg(9)!=0 { program(old.0,old.1,old_virtual as usize,enable); crate::kprintln!("HKOS_DISPI_MODE_REJECT requested={}x{} restored={}x{} stride={} flags={:#x}", w,h,read_reg(1),read_reg(2),read_reg(6),read_reg(4)); return false; }
    f.width=w; f.height=h; f.stride=w; f.rgb=false; true
}
pub fn adapter_name(d: &pci::Device) -> &'static str {
    match (d.vendor,d.device) {
        (0x80ee,0xbeef) => "VirtualBox VGA/SVGA",
        (0x15ad,0x0405) => "VMware/VirtualBox VMSVGA",
        (0x1234,0x1111) => "Bochs/QEMU VGA",
        (0x1af4,0x1050) => "VirtIO GPU",
        (0x8086,_) => "Intel graphics",
        (0x1002,_) => "AMD graphics",
        (0x10de,_) => "NVIDIA graphics",
        (0x1414,_) => "Microsoft virtual graphics",
        (0x1b36,0x0100) => "QXL virtual graphics",
        (0x102b,_) => "Matrox graphics",
        (0x1a03,_) => "ASPEED graphics",
        (0x126f,_) => "Silicon Motion graphics",
        _ => "PCI graphics adapter",
    }
}
pub fn modes() -> Vec<(usize,usize)> {
    let mut modes = virtio_gpu::modes();
    modes.sort_unstable(); modes.dedup();
    if !modes.is_empty() { return modes; }
    let mut modes: Vec<_> = crate::ui::fb::size().into_iter().collect();
    if let Some((capacity,_,_))=probe() { for m in [(640,480),(800,600),(1024,768),(1280,720),(1280,800),(1280,1024),(1360,768),(1368,768),(1440,900),(1600,900),(1680,1050),(1920,1080),(1920,1200),(2560,1440),(3840,2160)] { if m.0*m.1*4<=capacity && !modes.contains(&m) { modes.push(m); } } }
    modes.sort_unstable(); modes.dedup();
    modes
}
pub use hkos_kernel::dx_compat::{ActiveBackend, BackendStatus, FallbackReason};
static BACKEND_STATE: SpinLock<hkos_kernel::dx_compat::GpuFallbackState> =
    SpinLock::new(hkos_kernel::dx_compat::GpuFallbackState::new());

pub fn active_backend() -> ActiveBackend {
    if virtio_gpu::size().is_some() && BACKEND_STATE.lock().active() == ActiveBackend::VirtioGpu2d {
        ActiveBackend::VirtioGpu2d
    } else {
        ActiveBackend::SoftwareFb
    }
}

pub fn backend_status() -> BackendStatus {
    let mut st = BACKEND_STATE.lock().status();
    if virtio_gpu::size().is_none() {
        st.active = ActiveBackend::SoftwareFb;
    }
    st
}

pub(crate) fn sync_virtio_ready(w: usize, h: usize) {
    BACKEND_STATE.lock().mark_virtio_ready(w as u32, h as u32);
    super::gpu_hw::clear_device_loss();
}

pub(crate) fn sync_virtio_absent() {
    BACKEND_STATE.lock().mark_init_failed(FallbackReason::NoVirtioDevice);
    crate::kprintln!("HKOS_GPU_FALLBACK backend=software_fb reason=no_virtio_device");
}

pub(crate) fn sync_virtio_init_failed() {
    BACKEND_STATE.lock().mark_init_failed(FallbackReason::InitFailed);
    crate::kprintln!("HKOS_GPU_FALLBACK backend=software_fb reason=init_failed");
}

/// Explicitly report GPU device loss and switch cleanly to the software framebuffer
/// without panicking or terminating running applications.
pub fn report_device_loss() -> ActiveBackend {
    report_device_loss_with_reason(FallbackReason::DeviceLost)
}

pub fn report_device_loss_with_reason(reason: FallbackReason) -> ActiveBackend {
    let _ = virtio_gpu::force_device_loss();
    super::gpu_hw::mark_device_loss(reason.as_str());
    let losses = {
        let mut st = BACKEND_STATE.lock();
        let _ = st.report_device_loss(reason);
        st.status().device_losses
    };
    crate::kprintln!(
        "HKOS_GPU_FALLBACK backend=software_fb reason={} losses={}",
        reason.as_str(),
        losses
    );
    ActiveBackend::SoftwareFb
}

/// Attempt non-blocking GPU backend recovery; stays cleanly on software framebuffer if unavailable.
pub fn recover_gpu() -> ActiveBackend {
    let recovered = virtio_gpu::try_reinit();
    let active = {
        let mut st = BACKEND_STATE.lock();
        match recovered {
            Some((w, h)) => st.attempt_recovery(true, w as u32, h as u32),
            None => st.attempt_recovery(false, 0, 0),
        }
    };
    if active == ActiveBackend::VirtioGpu2d {
        super::gpu_hw::clear_device_loss();
        crate::kprintln!("HKOS_GPU_RECOVERED backend=virtio_gpu_2d");
    } else {
        crate::kprintln!("HKOS_GPU_FALLBACK backend=software_fb reason=recovery_unavailable");
    }
    active
}

pub fn set_mode(w:usize,h:usize)->bool {
    if active_backend() == ActiveBackend::VirtioGpu2d { return virtio_gpu::set_mode(w,h); }
    crate::ui::fb::size()==Some((w,h)) || dispi_mode(w,h)
}
pub fn backend_name()-> &'static str {
    if active_backend() == ActiveBackend::VirtioGpu2d { "VirtIO 2D" } else if probe().is_some() { "DISPI linear framebuffer" } else { "Firmware framebuffer" }
}
