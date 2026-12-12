// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Kernel module management: built-in subsystem registry and validated relocatable ELF64 module lifecycle.
use crate::sync::SpinLock;
use alloc::{format, string::String};
use hkos_kernel::events::EventTopic;
use hkos_kernel::kmod::{validate_elf64_module, KmodError, ModuleTable};

static MODULES: SpinLock<ModuleTable> = SpinLock::new(ModuleTable::new());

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
