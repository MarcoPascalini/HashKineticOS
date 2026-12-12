//! Validate ACPI PCI Express configuration allocations before any MMIO access.
use alloc::vec::Vec;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Allocation { pub base: u64, pub segment: u16, pub start: u8, pub end: u8 }
pub fn valid_access(off:u16, width:u16, limit:u16)->bool {
    matches!(width, 1 | 2 | 4) && off % width == 0 && off.checked_add(width).is_some_and(|end| end <= limit)
}
impl Allocation {
    fn range(self) -> Option<(u64,u64)> {
        Some((self.base.checked_add((self.start as u64)<<20)?, self.base.checked_add(((self.end as u64)+1)<<20)?))
    }
    pub fn address(self, segment:u16,bus:u8,dev:u8,func:u8,off:u16)->Option<u64> {
        self.address_width(segment,bus,dev,func,off,4)
    }
    pub fn address_width(self, segment:u16,bus:u8,dev:u8,func:u8,off:u16,width:u16)->Option<u64> {
        if segment != self.segment || bus < self.start || bus > self.end || dev >= 32 || func >= 8 || !valid_access(off,width,4096) { return None; }
        self.base.checked_add(((bus as u64)<<20)|((dev as u64)<<15)|((func as u64)<<12)|off as u64)
    }
}
pub fn parse(t:&[u8])->Option<Vec<Allocation>> {
    if t.len()<60 || &t[..4]!=b"MCFG" || u32::from_le_bytes(t[4..8].try_into().ok()?) as usize != t.len() || !crate::madt::checksum_ok(t) || (t.len()-44)%16!=0 || t[36..44].iter().any(|&v|v!=0) || (t.len()-44)/16>256 {return None;}
    let mut out:Vec<Allocation>=Vec::new();
    for e in t[44..].chunks_exact(16) {
        let a=Allocation{base:u64::from_le_bytes(e[..8].try_into().ok()?),segment:u16::from_le_bytes(e[8..10].try_into().ok()?),start:e[10],end:e[11]};
        if a.base==0 || a.base & 0xfffff !=0 || a.start>a.end || e[12..].iter().any(|&v|v!=0) {return None;}
        let (lo,hi)=a.range()?;
        for b in &out {let (bl,bh)=b.range()?; if (lo<bh && bl<hi) || (a.segment==b.segment && a.start<=b.end && b.start<=a.end) {return None;}}
        out.push(a);
    }
    Some(out)
}
#[cfg(test)] mod tests {
    use super::*;
    fn table(entries:&[(u64,u16,u8,u8)])->Vec<u8>{let mut t=alloc::vec![0;44+16*entries.len()]; t[..4].copy_from_slice(b"MCFG"); let len=t.len() as u32; t[4..8].copy_from_slice(&len.to_le_bytes()); for (e,&(base,seg,start,end)) in t[44..].chunks_exact_mut(16).zip(entries){e[..8].copy_from_slice(&base.to_le_bytes());e[8..10].copy_from_slice(&seg.to_le_bytes());e[10]=start;e[11]=end;} t[9]=0u8.wrapping_sub(t.iter().fold(0u8,|s,b|s.wrapping_add(*b)));t}
    #[test] fn widths(){for w in [1,2,4]{assert!(valid_access(4096-w,w,4096));assert!(!valid_access(4096,w,4096));} assert!(!valid_access(1,2,4096));assert!(!valid_access(2,4,4096));assert!(!valid_access(0,0,4096));assert!(!valid_access(256,1,256));assert!(valid_access(255,1,256));}
    #[test] fn nonzero_bus_segment(){let a=parse(&table(&[(0x80000000,2,64,127)])).unwrap()[0];assert_eq!(a.address(2,64,1,2,0x100),Some(0x8400a100));assert_eq!(a.address(0,64,1,2,0),None);assert_eq!(a.address(2,63,1,2,0),None);assert_eq!(a.address(2,64,1,2,4096),None);}
    #[test] fn reject_overlap(){assert!(parse(&table(&[(0x80000000,0,0,63),(0x90000000,0,32,63)])).is_none());assert!(parse(&table(&[(0x80000000,0,0,63),(0x80000000,1,0,63)])).is_none());}
    #[test] fn reject_bad(){assert!(parse(&table(&[(0x80000001,0,0,63)])).is_none());assert!(parse(&table(&[(0x80000000,0,64,63)])).is_none());assert!(parse(&table(&[(0xfffffffffff00000,0,0,255)])).is_none());let mut t=table(&[(0x80000000,0,0,63)]);t[9]^=1;assert!(parse(&t).is_none());}
}
