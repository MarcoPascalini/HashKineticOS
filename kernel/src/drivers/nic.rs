// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Wired network adapters behind a common send/receive interface.
//! Probe order: Intel e1000 family, virtio-net (legacy/transitional), Realtek RTL8139, PCnet.
use alloc::vec::Vec;
use crate::sync::{Guard, SpinLock};

const MAX_NICS: usize = 8;

pub enum Nic { Pcnet(super::pcnet::Nic), E1000(super::e1000::Nic), Virtio(super::virtio_net::Nic), Rtl8139(super::rtl8139::Nic) }

pub struct NicEntry {
    pub index: usize,
    pub driver: &'static str,
    pub mac: [u8; 6],
    pub nic: Nic,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NicInfo {
    pub index: usize,
    pub driver: &'static str,
    pub mac: [u8; 6],
    pub link_up: bool,
    pub active: bool,
}

struct NicRegistry {
    entries: Vec<NicEntry>,
    active: usize,
}

impl NicRegistry {
    fn active_entry(&self) -> Option<&NicEntry> {
        self.entries.get(self.active)
    }
    fn active_entry_mut(&mut self) -> Option<&mut NicEntry> {
        self.entries.get_mut(self.active)
    }
}

static REGISTRY: SpinLock<NicRegistry> = SpinLock::new(NicRegistry { entries: Vec::new(), active: 0 });

/// Active primary NIC handle preserving the legacy `NIC.lock().as_ref()` / `as_mut()` / `is_none()` API.
pub struct ActiveNic;
pub static NIC: ActiveNic = ActiveNic;

pub struct ActiveNicGuard<'a>(Guard<'a, NicRegistry>);

impl ActiveNic {
    pub fn lock(&self) -> ActiveNicGuard<'_> { ActiveNicGuard(REGISTRY.lock()) }
}

impl<'a> ActiveNicGuard<'a> {
    pub fn as_ref(&self) -> Option<&Nic> { self.0.active_entry().map(|e| &e.nic) }
    pub fn as_mut(&mut self) -> Option<&mut Nic> { self.0.active_entry_mut().map(|e| &mut e.nic) }
    pub fn is_none(&self) -> bool { self.as_ref().is_none() }
    pub fn is_some(&self) -> bool { self.as_ref().is_some() }
}

impl Nic {
    pub fn send(&mut self, f: &[u8]) -> bool { match self { Nic::Pcnet(n) => n.send(f), Nic::E1000(n) => n.send(f), Nic::Virtio(n) => n.send(f), Nic::Rtl8139(n) => n.send(f) } }
    pub fn recv(&mut self, out: &mut Vec<u8>) -> bool { match self { Nic::Pcnet(n) => n.recv(out), Nic::E1000(n) => n.recv(out), Nic::Virtio(n) => n.recv(out), Nic::Rtl8139(n) => n.recv(out) } }
    pub fn link_up(&self) -> bool { match self { Nic::Pcnet(n) => n.link_up(), Nic::E1000(n) => n.link_up(), Nic::Virtio(n) => n.link_up(), Nic::Rtl8139(n) => n.link_up() } }
    pub fn mac(&self) -> [u8; 6] { match self { Nic::Pcnet(n) => n.mac, Nic::E1000(n) => n.mac, Nic::Virtio(n) => n.mac, Nic::Rtl8139(n) => n.mac } }
    pub fn driver(&self) -> &'static str { match self { Nic::Pcnet(_) => "pcnet", Nic::E1000(_) => "e1000", Nic::Virtio(_) => "virtio-net", Nic::Rtl8139(_) => "rtl8139" } }
}

pub fn init() -> bool {
    let mut entries = Vec::new();
    let probes: [fn(usize) -> Vec<Nic>; 4] = [
        |limit| super::e1000::init_all(limit).into_iter().map(Nic::E1000).collect(),
        |limit| super::virtio_net::init_all(limit).into_iter().map(Nic::Virtio).collect(),
        |limit| super::rtl8139::init_all(limit).into_iter().map(Nic::Rtl8139).collect(),
        |limit| super::pcnet::init_all(limit).into_iter().map(Nic::Pcnet).collect(),
    ];
    for probe in probes {
        if entries.len() >= MAX_NICS { break; }
        for nic in probe(MAX_NICS - entries.len()) {
            if entries.len() >= MAX_NICS { break; }
            let index = entries.len();
            let driver = nic.driver();
            let mac = nic.mac();
            entries.push(NicEntry { index, driver, mac, nic });
        }
    }
    let found = !entries.is_empty();
    let mut reg = REGISTRY.lock();
    reg.entries = entries;
    reg.active = 0;
    found
}

pub fn driver() -> Option<&'static str> { REGISTRY.lock().active_entry().map(|e| e.driver) }

pub fn count() -> usize { REGISTRY.lock().entries.len() }

pub fn list() -> Vec<NicInfo> {
    let reg = REGISTRY.lock();
    reg.entries.iter().enumerate().map(|(i, e)| NicInfo {
        index: e.index,
        driver: e.driver,
        mac: e.mac,
        link_up: e.nic.link_up(),
        active: i == reg.active,
    }).collect()
}

pub fn active_index() -> Option<usize> {
    let reg = REGISTRY.lock();
    if reg.active < reg.entries.len() { Some(reg.active) } else { None }
}

pub fn set_active(index: usize) -> bool {
    let mut reg = REGISTRY.lock();
    if index < reg.entries.len() {
        reg.active = index;
        true
    } else {
        false
    }
}
