// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! One wired network adapter behind a common send/receive interface.
//! Probe order: Intel e1000 family, virtio-net (legacy/transitional), Realtek RTL8139.
use crate::sync::SpinLock;

pub enum Nic { Pcnet(super::pcnet::Nic), E1000(super::e1000::Nic), Virtio(super::virtio_net::Nic), Rtl8139(super::rtl8139::Nic) }
pub static NIC: SpinLock<Option<Nic>> = SpinLock::new(None);

impl Nic {
    pub fn send(&mut self, f: &[u8]) -> bool { match self { Nic::Pcnet(n) => n.send(f), Nic::E1000(n) => n.send(f), Nic::Virtio(n) => n.send(f), Nic::Rtl8139(n) => n.send(f) } }
    pub fn recv(&mut self, out: &mut alloc::vec::Vec<u8>) -> bool { match self { Nic::Pcnet(n) => n.recv(out), Nic::E1000(n) => n.recv(out), Nic::Virtio(n) => n.recv(out), Nic::Rtl8139(n) => n.recv(out) } }
    pub fn link_up(&self) -> bool { match self { Nic::Pcnet(n) => n.link_up(), Nic::E1000(n) => n.link_up(), Nic::Virtio(n) => n.link_up(), Nic::Rtl8139(n) => n.link_up() } }
    pub fn mac(&self) -> [u8; 6] { match self { Nic::Pcnet(n) => n.mac, Nic::E1000(n) => n.mac, Nic::Virtio(n) => n.mac, Nic::Rtl8139(n) => n.mac } }
    pub fn driver(&self) -> &'static str { match self { Nic::Pcnet(_) => "pcnet", Nic::E1000(_) => "e1000", Nic::Virtio(_) => "virtio-net", Nic::Rtl8139(_) => "rtl8139" } }
}

pub fn init() -> bool {
    let n = super::e1000::init().map(Nic::E1000)
        .or_else(|| super::virtio_net::init().map(Nic::Virtio))
        .or_else(|| super::rtl8139::init().map(Nic::Rtl8139))
        .or_else(|| super::pcnet::init().map(Nic::Pcnet));
    let found = n.is_some(); *NIC.lock() = n; found
}
pub fn driver() -> Option<&'static str> { NIC.lock().as_ref().map(|n| n.driver()) }
