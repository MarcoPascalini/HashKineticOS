// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Pure pagefile / swap manager (`no_std` + `alloc`, zero `unsafe`, checked arithmetic).

extern crate alloc;
use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

pub const DEFAULT_PAGE_SIZE: usize = 4096;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PagefileConfig {
    pub path: String,
    pub max_bytes: u64,
    pub page_size: usize,
}

impl Default for PagefileConfig {
    fn default() -> Self {
        Self {
            path: String::from("/swapfile.sys"),
            max_bytes: 2 * 1024 * 1024 * 1024, // 2 GiB default swap ceiling
            page_size: DEFAULT_PAGE_SIZE,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PagefileError {
    InvalidPageSize,
    SwapFull,
    InvalidSlot,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SwapSlot {
    pub slot_id: u64,
    pub pid: u64,
    pub vaddr: u64,
    pub checksum: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SwapStats {
    pub total_pages: u64,
    pub used_pages: u64,
    pub free_pages: u64,
    pub page_outs: u64,
    pub page_ins: u64,
}

fn fnv1a_32(data: &[u8]) -> u32 {
    let mut h: u32 = 0x811c_9dc5;
    for &b in data {
        h ^= b as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    h
}

/// Bounded in-memory/backing pagefile slot manager for low-memory relief.
#[derive(Debug)]
pub struct PagefileManager {
    config: PagefileConfig,
    total_pages: u64,
    next_slot_id: u64,
    slots: BTreeMap<u64, (SwapSlot, Vec<u8>)>,
    page_outs: u64,
    page_ins: u64,
}

impl PagefileManager {
    pub fn new(config: PagefileConfig) -> Result<Self, PagefileError> {
        if config.page_size == 0 || !config.page_size.is_power_of_two() {
            return Err(PagefileError::InvalidPageSize);
        }
        let total_pages = config.max_bytes / (config.page_size as u64);
        Ok(Self {
            config,
            total_pages,
            next_slot_id: 1,
            slots: BTreeMap::new(),
            page_outs: 0,
            page_ins: 0,
        })
    }

    pub fn config(&self) -> &PagefileConfig { &self.config }

    pub fn stats(&self) -> SwapStats {
        let used = self.slots.len() as u64;
        SwapStats {
            total_pages: self.total_pages,
            used_pages: used,
            free_pages: self.total_pages.saturating_sub(used),
            page_outs: self.page_outs,
            page_ins: self.page_ins,
        }
    }

    pub fn alloc_and_page_out(&mut self, pid: u64, vaddr: u64, page: &[u8]) -> Result<SwapSlot, PagefileError> {
        if page.len() != self.config.page_size {
            return Err(PagefileError::InvalidPageSize);
        }
        if (self.slots.len() as u64) >= self.total_pages {
            return Err(PagefileError::SwapFull);
        }
        let slot_id = self.next_slot_id;
        self.next_slot_id = slot_id.saturating_add(1);
        let slot = SwapSlot { slot_id, pid, vaddr, checksum: fnv1a_32(page) };
        self.slots.insert(slot_id, (slot, page.to_vec()));
        self.page_outs = self.page_outs.saturating_add(1);
        Ok(slot)
    }

    pub fn page_in(&mut self, slot_id: u64) -> Result<(SwapSlot, Vec<u8>), PagefileError> {
        let (slot, data) = self.slots.remove(&slot_id).ok_or(PagefileError::InvalidSlot)?;
        if fnv1a_32(&data) != slot.checksum {
            return Err(PagefileError::InvalidSlot);
        }
        self.page_ins = self.page_ins.saturating_add(1);
        Ok((slot, data))
    }

    pub fn free_slot(&mut self, slot_id: u64) -> bool {
        self.slots.remove(&slot_id).is_some()
    }

    pub fn free_process(&mut self, pid: u64) -> usize {
        let doomed: Vec<u64> = self.slots.iter().filter(|(_, (s, _))| s.pid == pid).map(|(&id, _)| id).collect();
        let n = doomed.len();
        for id in doomed { self.slots.remove(&id); }
        n
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pagefile_roundtrip_full_and_process_cleanup() {
        let cfg = PagefileConfig { path: String::from("/swapfile.sys"), max_bytes: 8192, page_size: 4096 };
        let mut pf = PagefileManager::new(cfg).unwrap();
        let p1 = [0xAA; 4096];
        let p2 = [0x55; 4096];
        let s1 = pf.alloc_and_page_out(10, 0x1000, &p1).unwrap();
        let s2 = pf.alloc_and_page_out(10, 0x2000, &p2).unwrap();
        assert_eq!(pf.alloc_and_page_out(10, 0x3000, &p1), Err(PagefileError::SwapFull));
        assert_eq!(pf.stats().used_pages, 2);

        let (got_slot, got_data) = pf.page_in(s1.slot_id).unwrap();
        assert_eq!(got_slot.vaddr, 0x1000);
        assert_eq!(got_data, p1.to_vec());
        assert_eq!(pf.stats().page_ins, 1);

        assert_eq!(pf.free_process(10), 1);
        assert_eq!(pf.stats().used_pages, 0);
        assert_eq!(pf.page_in(s2.slot_id), Err(PagefileError::InvalidSlot));
    }
}
