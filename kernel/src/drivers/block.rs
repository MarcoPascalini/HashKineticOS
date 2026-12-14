// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Block-device layer: every disk the drivers found, addressed in 512-byte sectors.
use crate::sync::SpinLock;
use alloc::{string::String, vec::Vec};
/// `Removed` is a tombstone for an unplugged device: entries are never deleted or reordered, so a DISKS index is a
/// stable handle and I/O through a stale handle fails instead of reaching another disk.
pub enum Disk { Ahci(super::ahci::Port), Nvme(super::nvme::Nvme), Usb(super::xhci::UsbDisk), Removed(String) }
impl Disk {
    pub fn sectors(&self) -> u64 { match self { Disk::Ahci(p) => p.sectors, Disk::Nvme(n) => n.sectors, Disk::Usb(u) => u.sectors, Disk::Removed(_) => 0 } }
    pub fn read(&mut self, lba: u64, out: &mut [u8]) -> bool {
        if !hkos_kernel::disk_safety::sector_io_valid(lba, out.len(), self.sectors()) { return false; }
        match self { Disk::Ahci(p) => p.read(lba, out), Disk::Nvme(n) => n.read(lba, out), Disk::Usb(u) => u.read(lba, out), Disk::Removed(_) => false }
    }
    pub fn write(&mut self, lba: u64, d: &[u8]) -> bool {
        if !hkos_kernel::disk_safety::sector_io_valid(lba, d.len(), self.sectors()) { return false; }
        match self { Disk::Ahci(p) => p.write(lba, d), Disk::Nvme(n) => n.write(lba, d), Disk::Usb(u) => u.write(lba, d), Disk::Removed(_) => false }
    }
    pub fn model(&self) -> String { match self { Disk::Ahci(p) => p.model.clone(), Disk::Nvme(n) => n.model.clone(), Disk::Usb(u) => u.model.clone(), Disk::Removed(m) => m.clone() } }
    /// Serial reported by the device itself (ATA/NVMe IDENTIFY); empty when the device reports none (USB for now).
    pub fn serial(&self) -> String { match self { Disk::Ahci(p) => p.serial.clone(), Disk::Nvme(n) => n.serial.clone(), Disk::Usb(_) | Disk::Removed(_) => String::new() } }
    pub fn flush(&mut self) -> bool { match self { Disk::Ahci(p) => p.flush(), Disk::Nvme(n) => n.flush(), Disk::Usb(u) => u.flush(), Disk::Removed(_) => false } }
    pub fn describe(&self) -> String { match self { Disk::Ahci(p) => alloc::format!("SATA  {} MiB  {}", p.sectors / 2048, p.model), Disk::Nvme(n) => alloc::format!("NVMe  {} MiB  {}", n.sectors / 2048, n.model), Disk::Usb(u) => alloc::format!("USB   {} MiB  {}", u.sectors / 2048, u.model), Disk::Removed(m) => alloc::format!("removed  {}", m) } }
    pub fn medium_kind(&self) -> hkos_kernel::drive_letters::MediumKind {
        match self {
            Disk::Usb(_) => hkos_kernel::drive_letters::MediumKind::Removable,
            Disk::Ahci(_) | Disk::Nvme(_) => hkos_kernel::drive_letters::MediumKind::Fixed,
            Disk::Removed(_) => hkos_kernel::drive_letters::MediumKind::Unknown,
        }
    }
}
pub fn disk_medium(disk: usize) -> hkos_kernel::drive_letters::MediumKind {
    DISKS.lock().get(disk).map_or(hkos_kernel::drive_letters::MediumKind::Unknown, |d| d.lock().medium_kind())
}
pub static DISKS: SpinLock<Vec<SpinLock<Disk>>> = SpinLock::new(Vec::new());
pub fn init() -> usize {
    let mut v: Vec<SpinLock<Disk>> = super::nvme::init().into_iter().map(|n| SpinLock::new(Disk::Nvme(n))).collect();
    v.extend(super::ahci::init().into_iter().map(|p| SpinLock::new(Disk::Ahci(p))));
    let n = v.len(); *DISKS.lock() = v; n
}
pub fn add(d: Disk) -> usize { let mut g = DISKS.lock(); g.push(SpinLock::new(d)); g.len() - 1 }
pub fn is_removed(i: usize) -> bool { DISKS.lock().get(i).is_none_or(|d| matches!(&*d.lock(), Disk::Removed(_))) }
/// Tombstone the USB disk behind controller `hc`, device `m`; returns its index.
pub fn remove_usb(hc: usize, m: usize) -> Option<usize> {
    let g = DISKS.lock();
    for (i, d) in g.iter().enumerate() {
        let mut d = d.lock();
        if let Disk::Usb(u) = &*d { if u.is(hc, m) { let model = u.model.clone(); *d = Disk::Removed(model); return Some(i); } }
    }
    None
}
