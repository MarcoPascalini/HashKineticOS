// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Bounded, read-only parsers for FAT12/16/32, exFAT and NTFS.
//! These parsers have no write operation: dirty or hibernated Windows volumes
//! therefore fail safe by design. Every length and cluster chain is bounded.
use alloc::{collections::BTreeSet, string::String, vec, vec::Vec};

pub trait Source {
    fn len(&self) -> u64;
    fn read_at(&mut self, offset: u64, out: &mut [u8]) -> bool;
}
#[derive(Debug)]
pub struct Entry { pub name: String, pub dir: bool, pub data: Vec<u8>, pub children: Vec<Entry> }
/// NTFS volume boot records also carry 0xaa55. They must not be mistaken
/// for an empty MBR and silently omitted from whole-device probing.
pub fn whole_ntfs_volume(head:&[u8])->bool{head.get(3..11)==Some(b"NTFS    ")&&head.get(510..512)==Some(&[0x55,0xaa])}
#[cfg(test)]
mod preflight_regressions{
    use super::*;
    struct Memory(Vec<u8>);
    impl Source for Memory{fn len(&self)->u64{self.0.len()as u64}fn read_at(&mut self,o:u64,b:&mut[u8])->bool{let Some(s)=self.0.get(o as usize..o as usize+b.len())else{return false;};b.copy_from_slice(s);true}}
    #[test]fn ntfs_superfloppy_is_not_an_empty_partition_table(){let mut b=vec![0;512];b[3..11].copy_from_slice(b"NTFS    ");b[510..512].copy_from_slice(&[0x55,0xaa]);assert!(whole_ntfs_volume(&b));b[510]=0;assert!(!whole_ntfs_volume(&b));}
    #[test]fn readonly_ntfs_run_lengths_vcns_and_eight_byte_offsets_are_bounded(){
        let mut src=Memory(vec![0x71;2048]);let mut n=Ntfs{s:&mut src,bps:512,spc:1,mft:0,record_size:1024};let mut a=vec![0;80];a[14..16].copy_from_slice(&5u16.to_le_bytes());a[32..34].copy_from_slice(&64u16.to_le_bytes());a[56..64].copy_from_slice(&512u64.to_le_bytes());a[64]=0x19;assert!(n.raw_attribute(&a,0,80,true).is_none());a[16..24].fill(255);assert!(n.raw_attribute(&a,0,80,true).is_none());a[16..24].fill(0);a[64]=0x81;a[65]=1;a[66..74].copy_from_slice(&1u64.to_le_bytes());assert_eq!(n.raw_attribute(&a,0,80,true).unwrap(),vec![0x71;512]);
    }
}
fn u16le(b: &[u8], o: usize) -> Option<u16> { Some(u16::from_le_bytes(b.get(o..o + 2)?.try_into().ok()?)) }
fn u32le(b: &[u8], o: usize) -> Option<u32> { Some(u32::from_le_bytes(b.get(o..o + 4)?.try_into().ok()?)) }
fn u64le(b: &[u8], o: usize) -> Option<u64> { Some(u64::from_le_bytes(b.get(o..o + 8)?.try_into().ok()?)) }
fn get<S: Source>(s: &mut S, off: u64, len: usize) -> Option<Vec<u8>> {
    if len > 64 * 1024 * 1024 || off.checked_add(len as u64)? > s.len() { return None; }
    let mut b = vec![0; len]; if s.read_at(off, &mut b) { Some(b) } else { None }
}
fn utf16(b: &[u8]) -> String {
    core::char::decode_utf16(b.chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .take_while(|&c| c != 0 && c != 0xffff))
        .map(|c| c.unwrap_or(core::char::REPLACEMENT_CHARACTER)).collect()
}

struct Fat<'a, S: Source> { s: &'a mut S, bps: u64, spc: u64, reserved: u64, fats: u64, fat_size: u64, active_fat: u64, kind: u16, root_off: u64, root_bytes: usize, cluster_count: u32 }
/// Validated FAT geometry and optional allocation statistics. Scan is bounded to 16 MiB.
pub fn fat_usage<S: Source>(s: &mut S) -> Option<(u16, Option<(u64,u64)>)> {
    let b = get(s, 0, 512)?; if b.get(510..512)? != [0x55, 0xaa] { return None; }
    let bps = u16le(&b, 11)? as u64; let spc = b[13] as u64; let reserved = u16le(&b, 14)? as u64;
    let fats = b[16] as u64; let root_entries = u16le(&b, 17)? as u64; let total16 = u16le(&b, 19)? as u64;
    let fat16 = u16le(&b, 22)? as u64; let total32 = u32le(&b, 32)? as u64; let fat32 = u32le(&b, 36)? as u64;
    if !matches!(bps, 512 | 1024 | 2048 | 4096) || spc == 0 || !spc.is_power_of_two() || reserved == 0 || fats == 0 { return None; }
    let total = if total16 != 0 { total16 } else { total32 }; let fat_size = if fat16 != 0 { fat16 } else { fat32 };
    let root_sectors = (root_entries * 32).div_ceil(bps);
    let data_sector = reserved.checked_add(fats.checked_mul(fat_size)?)?.checked_add(root_sectors)?;
    if fat_size == 0 || data_sector >= total || total.checked_mul(bps)? > s.len() { return None; }
    let cluster_count = ((total - data_sector) / spc).min(u32::MAX as u64) as u32;
    let kind = if cluster_count < 4085 { 12 } else if cluster_count < 65525 { 16 } else { 32 };
    let entries = cluster_count as u64 + 2;
    if (entries * kind as u64).div_ceil(8) > fat_size * bps { return None; }
    let bytes = (entries * kind as u64).div_ceil(8);
    if bytes > 16 * 1024 * 1024 { return Some((kind,None)); }
    let active = if kind == 32 { let flags = u16le(&b,40)?; if flags & 0x80 != 0 { (flags & 15) as u64 } else { 0 } } else { 0 };
    if active >= fats { return Some((kind,None)); }
    let mut table = alloc::vec![0u8; bytes as usize];
    if !s.read_at((reserved + active * fat_size)*bps,&mut table) { return Some((kind,None)); }
    let mut free = 0u64;
    for c in 2..entries as usize {
        let value = match kind {
            12 => { let o=c+c/2; let v=u16::from_le_bytes([table[o],table[o+1]]); if c%2==0 { (v&0xfff) as u32 } else { (v>>4) as u32 } },
            16 => { let o=c*2; u16::from_le_bytes([table[o],table[o+1]]) as u32 },
            _ => { let o=c*4; u32::from_le_bytes(table[o..o+4].try_into().ok()?) & 0x0fff_ffff },
        };
        if value==0 { free+=1; }
    }
    Some((kind,Some(((cluster_count as u64-free)*spc*bps,cluster_count as u64*spc*bps))))
}
pub fn fat<S: Source>(s: &mut S) -> Option<Vec<Entry>> {
    let b = get(s, 0, 512)?; if b.get(510..512)? != [0x55, 0xaa] { return None; }
    let bps = u16le(&b, 11)? as u64; let spc = b[13] as u64; let reserved = u16le(&b, 14)? as u64;
    let fats = b[16] as u64; let root_entries = u16le(&b, 17)? as u64; let total16 = u16le(&b, 19)? as u64;
    let fat16 = u16le(&b, 22)? as u64; let total32 = u32le(&b, 32)? as u64; let fat32 = u32le(&b, 36)? as u64;
    if !matches!(bps, 512 | 1024 | 2048 | 4096) || spc == 0 || !spc.is_power_of_two() || reserved == 0 || fats == 0 { return None; }
    let total = if total16 != 0 { total16 } else { total32 }; let fat_size = if fat16 != 0 { fat16 } else { fat32 };
    let root_sectors = (root_entries * 32).div_ceil(bps);
    let data_sector = reserved.checked_add(fats.checked_mul(fat_size)?)?.checked_add(root_sectors)?;
    if fat_size == 0 || data_sector >= total || total.checked_mul(bps)? > s.len() { return None; }
    let cluster_count = ((total - data_sector) / spc).min(u32::MAX as u64) as u32;
    let kind = if cluster_count < 4085 { 12 } else if cluster_count < 65525 { 16 } else { 32 };
    let entries = cluster_count as u64 + 2;
    if (entries * kind as u64).div_ceil(8) > fat_size * bps { return None; }
    let active_fat = if kind == 32 { let flags = u16le(&b, 40)?; if flags & 0x80 != 0 { (flags & 15) as u64 } else { 0 } } else { 0 };
    if active_fat >= fats { return None; }
    let root = if kind == 32 { u32le(&b, 44)? } else { 0 };
    let mut f = Fat { s, bps, spc, reserved, fats, fat_size, active_fat, kind, root_off: (reserved + fats * fat_size) * bps, root_bytes: (root_sectors * bps) as usize, cluster_count };
    if f.root_off.checked_add(f.root_bytes as u64)? > f.s.len() { return None; }
    let mut seen = BTreeSet::new(); f.directory(root, 0, &mut seen)
}
impl<'a, S: Source> Fat<'a, S> {
    fn cluster_off(&self, c: u32) -> Option<u64> {
        if c < 2 || c >= self.cluster_count.saturating_add(2) { return None; }
        let data = self.reserved + self.fats * self.fat_size + self.root_bytes as u64 / self.bps;
        Some((data + (c as u64 - 2) * self.spc) * self.bps)
    }
    fn next(&mut self, c: u32) -> Option<u32> {
        let off = (self.reserved + self.active_fat * self.fat_size) * self.bps + match self.kind { 12 => c as u64 + c as u64 / 2, 16 => c as u64 * 2, _ => c as u64 * 4 };
        let b = get(self.s, off, if self.kind == 32 { 4 } else { 2 })?;
        let n = match self.kind {
            12 => { let v = u16::from_le_bytes([b[0], b[1]]); if c & 1 == 0 { (v & 0xfff) as u32 } else { (v >> 4) as u32 } },
            16 => u16le(&b, 0)? as u32,
            _ => u32le(&b, 0)? & 0x0fff_ffff,
        };
        let eoc = match self.kind { 12 => 0xff8, 16 => 0xfff8, _ => 0x0fff_fff8 };
        if n >= eoc { None } else if n < 2 { Some(0) } else { Some(n) }
    }
    fn chain(&mut self, start: u32, size_hint: usize) -> Option<Vec<u8>> {
        if start < 2 { return if size_hint == 0 { Some(Vec::new()) } else { None }; }
        let mut out = Vec::new(); let mut c = start; let mut seen = BTreeSet::new();
        let cluster_bytes = usize::try_from(self.bps.checked_mul(self.spc)?).ok()?;
        if size_hint != 0 {
            if size_hint as u64 > self.s.len() || size_hint.div_ceil(cluster_bytes) > self.cluster_count as usize { return None; }
            out.try_reserve_exact(size_hint).ok()?;
        }
        for _ in 0..=self.cluster_count {
            if !seen.insert(c) { return None; }
            let offset = self.cluster_off(c)?;
            let start = out.len();
            let count = if size_hint == 0 { cluster_bytes } else { cluster_bytes.min(size_hint - start) };
            if offset.checked_add(count as u64)? > self.s.len() { return None; }
            out.try_reserve(count).ok()?;
            out.resize(start.checked_add(count)?, 0);
            if !self.s.read_at(offset, &mut out[start..]) { return None; }
            if size_hint != 0 && out.len() == size_hint { break; }
            if size_hint == 0 && out[start..].chunks_exact(32).any(|entry| entry[0] == 0) { break; }
            match self.next(c) { Some(n) if n >= 2 => c = n, Some(_) => break, None => break }
        }
        Some(out)
    }
    fn directory(&mut self, cluster: u32, depth: usize, active: &mut BTreeSet<u32>) -> Option<Vec<Entry>> {
        if depth > 32 || (cluster >= 2 && !active.insert(cluster)) { return None; }
        let data = if self.kind == 32 || cluster >= 2 { self.chain(cluster, 0)? } else { get(self.s, self.root_off, self.root_bytes)? };
        let mut lfn: Vec<(u8, Vec<u8>)> = Vec::new(); let mut out = Vec::new();
        for e in data.chunks_exact(32) {
            if e[0] == 0 { break; } if e[0] == 0xe5 { lfn.clear(); continue; }
            if e[11] == 0x0f {
                let seq = e[0]; if seq & 0x40 != 0 { lfn.clear(); }
                let mut part = Vec::new(); part.extend_from_slice(&e[1..11]); part.extend_from_slice(&e[14..26]); part.extend_from_slice(&e[28..32]);
                lfn.push((seq & 0x1f, part)); continue;
            }
            if e[11] & 0x08 != 0 || e[0] == b'.' { lfn.clear(); continue; }
            let name = if lfn.is_empty() {
                let base = core::str::from_utf8(&e[0..8]).unwrap_or("").trim_end(); let ext = core::str::from_utf8(&e[8..11]).unwrap_or("").trim_end();
                if ext.is_empty() { base.into() } else { alloc::format!("{}.{}", base, ext) }
            } else {
                lfn.sort_by_key(|x| x.0); let mut wide = Vec::new(); for (_, p) in &lfn { wide.extend_from_slice(p); } utf16(&wide)
            };
            lfn.clear(); if name.is_empty() { continue; }
            let dir = e[11] & 0x10 != 0; let first = (if self.kind == 32 { ((u16le(e, 20)? as u32) & 0x0fff) << 16 } else { 0 }) | u16le(e, 26)? as u32; let size = u32le(e, 28)? as usize;
            let children = if dir { self.directory(first, depth + 1, active)? } else { Vec::new() };
            let bytes = if dir { Vec::new() } else { let mut d = if size == 0 { Vec::new() } else { self.chain(first, size)? }; if d.len() < size { return None; } d.truncate(size); d };
            out.push(Entry { name, dir, data: bytes, children });
            if out.len() > 65536 { return None; }
        }
        active.remove(&cluster); Some(out)
    }
}

struct Exfat<'a, S: Source> { s: &'a mut S, fat_off: u64, heap: u64, clusters: u32, cluster_size: u64 }
/// Allocation bitmap statistics for single-FAT exFAT volumes. Unknown on
/// unsupported or inconsistent metadata; never infer usage from imported files.
pub fn exfat_usage<S: Source>(s: &mut S) -> Option<(u64,u64)> {
    let b = get(s, 0, 512)?;
    if b.get(3..11)? != b"EXFAT   " || b[110] != 1 { return None; }
    // Standard Microsoft exFAT stores BytesPerSectorShift at 108 and SectorsPerClusterShift at 109
    // (fallback to 120..122 only for legacy synthetic fixtures whose 108..110 are zero).
    let (bps_shift, spc_shift) = if (9..=12).contains(&b[108]) {
        (b[108], b[109])
    } else if b[108] == 0 && (9..=12).contains(&b[120]) {
        (b[120], b[121])
    } else {
        return None;
    };
    if spc_shift > 25 - bps_shift { return None; }
    let bps = 1u64 << bps_shift; let cs = bps << spc_shift;
    let clusters = u32le(&b,92)?; let root = u32le(&b,96)?;
    if !(2..=0xffff_fff5).contains(&clusters) { return None; }
    let fat_off = u32le(&b,80)? as u64 * bps;
    let fat_len = u32le(&b,84)? as u64 * bps;
    let heap = u32le(&b,88)? as u64 * bps;
    let total = (clusters as u64).checked_mul(cs)?;
    let volume = u64le(&b,72)?.checked_mul(bps)?;
    if fat_len < (clusters as u64+2)*4 || fat_off.checked_add(fat_len)? > heap || heap.checked_add(total)? > volume || volume > s.len() { return None; }
    let bytes = (clusters as u64).div_ceil(8);
    if bytes > 16*1024*1024 || cs > 16*1024*1024 { return None; }
    let mut x = Exfat { s, fat_off, heap, clusters, cluster_size:cs };
    let dir = x.chain(root,false,0)?;
    let mut bitmap = None;
    for e in dir.chunks_exact(32) {
        if e[0] == 0 { break; }
        if e[0] == 0x81 {
            if bitmap.is_some() || e[1] != 0 || u64le(e,24)? != bytes { return None; }
            bitmap = Some(u32le(e,20)?);
        }
    }
    let data = x.chain(bitmap?,false,bytes as usize)?;
    let mut used = 0u64;
    for bit in 0..clusters as usize { if data[bit/8] & (1u8 << (bit%8)) != 0 { used += 1; } }
    Some((used*cs,total))
}
pub fn exfat<S: Source>(s: &mut S) -> Option<Vec<Entry>> {
    let b = get(s, 0, 512)?; if b.get(3..11)? != b"EXFAT   " || b.get(510..512)? != [0x55, 0xaa] { return None; }
    
    let clusters = u32le(&b, 92)?; let root = u32le(&b, 96)?;
    let (bps_shift, spc_shift) = if (9..=12).contains(&b[108]) {
        (b[108], b[109])
    } else if b[108] == 0 && (9..=12).contains(&b[120]) {
        (b[120], b[121])
    } else {
        return None;
    };
    let bps = 1u64.checked_shl(bps_shift as u32)?; let spc = 1u64.checked_shl(spc_shift as u32)?;
    if spc_shift > 25 - bps_shift || clusters < 2 || clusters > 0xffff_fff5 { return None; }
    let fat_off = (u32le(&b, 80)? as u64).checked_mul(bps)?;
    let heap = (u32le(&b, 88)? as u64).checked_mul(bps)?;
    if heap.checked_add((clusters as u64).checked_mul(bps * spc)?)? > s.len() { return None; }
    let mut x = Exfat { s, fat_off, heap, clusters: clusters, cluster_size: bps * spc };
    let mut active = BTreeSet::new(); x.directory(root, 0, &mut active)
}
/// NTFS metadata and file data are read without replaying the log or changing volume state.
pub fn ntfs<S: Source>(s: &mut S) -> Option<Vec<Entry>> {
    let boot = get(s, 0, 512)?; if boot.get(3..11)? != b"NTFS    " { return None; }
    let bps = u16le(&boot, 11)? as u64; let spc = boot[13] as u64;
    if !matches!(bps, 512 | 1024 | 2048 | 4096) || spc == 0 { return None; }
    let mft = u64le(&boot, 48)?.checked_mul(bps * spc)?;
    let raw = boot[64] as i8; let record_size = if raw < 0 { 1usize.checked_shl(raw.unsigned_abs() as u32)? } else { raw as usize * bps as usize * spc as usize };
    if !(256..=65536).contains(&record_size) { return None; }
    let mut n = Ntfs { s, bps, spc, mft, record_size };
    let mut active = BTreeSet::new(); n.directory(5, 0, &mut active)
}
struct Ntfs<'a, S: Source> { s: &'a mut S, bps: u64, spc: u64, mft: u64, record_size: usize }
impl<'a, S: Source> Ntfs<'a, S> {
    fn record(&mut self, number: u64) -> Option<Vec<u8>> {
        let bootstrap=get(self.s,self.mft,4)?;
        let mut r = if bootstrap.as_slice()==b"FILE"{
            crate::ntfs_validate::mapped_mft_record(self.s,number).ok()?
        }else{
            // Retain legacy read-only synthetic/old-layout handling; it is never
            // used by the native write preflight, which requires a valid $MFT.
            get(self.s, self.mft.checked_add(number.checked_mul(self.record_size as u64)?)?, self.record_size)?
        };
        if r.get(0..4)? != b"FILE" { return None; }
        let usa = u16le(&r, 4)? as usize; let count = u16le(&r, 6)? as usize;
        if count == 0 || usa + count * 2 > r.len() || (count as u64).saturating_sub(1) * self.bps > r.len() as u64 { return None; }
        let sequence = u16le(&r, usa)?;
        for i in 1..count {
            let end = i * self.bps as usize; if u16le(&r, end - 2)? != sequence { return None; }
            let replacement = u16le(&r, usa + i * 2)?; r[end - 2..end].copy_from_slice(&replacement.to_le_bytes());
        }
        Some(r)
    }
    fn attributes(r: &[u8]) -> Option<Vec<(u32, usize, usize, bool)>> {
        let mut p = u16le(r, 20)? as usize; let mut out = Vec::new();
        while p + 16 <= r.len() {
            let kind = u32le(r, p)?; if kind == 0xffff_ffff { break; }
            let len = u32le(r, p + 4)? as usize; if len < 24 || p + len > r.len() { return None; }
            let nonresident = r[p + 8] != 0;
            let content = if nonresident { p } else { let off = u16le(r, p + 20)? as usize; if off + 4 > len { return None; } p + off };
            out.push((kind, p, len, nonresident)); let _ = content;
            p += len;
        }
        Some(out)
    }
    fn expanded_records(&mut self, number: u64, base: &[u8]) -> Option<Vec<Vec<u8>>> {
        let mut records = vec![base.to_vec()];
        for (kind, p, len, nonresident) in Self::attributes(base)? {
            if kind != 0x20 || nonresident { continue; }
            let n = u32le(base, p + 16)? as usize; let off = u16le(base, p + 20)? as usize;
            if off + n > len { return None; } let list = &base[p + off..p + off + n]; let mut q = 0;
            while q + 26 <= list.len() {
                let kind = u32le(list, q)?; if kind == 0xffff_ffff { break; }
                let elen = u16le(list, q + 4)? as usize; if elen < 26 || q + elen > list.len() { return None; }
                let parent = u64le(list, q + 16)? & 0x0000_ffff_ffff_ffff;
                if parent != number && parent >= 16 {
                    if records.len() >= 256 { return None; }
                    records.push(self.record(parent)?);
                }
                q += elen;
            }
        }
        Some(records)
    }
    fn raw_attribute(&mut self, record: &[u8], p: usize, len: usize, nonresident: bool) -> Option<Vec<u8>> {
        if !nonresident {
            let n = u32le(record, p + 16)? as usize; let off = u16le(record, p + 20)? as usize;
            if off + n > len { return None; } return Some(record[p + off..p + off + n].to_vec());
        }
        let start_vcn = u64le(record, p + 16)?;
        let size = if start_vcn == 0 { u64le(record, p + 56)? } else { u64le(record, p + 48)? } as usize;
        if size > 16 * 1024 * 1024 { return None; }
        let cluster_size = self.bps * self.spc;
        let runs = u16le(record, p + 32)? as usize; if runs >= len { return None; }
        let flags = u16le(record, p + 12)?; if flags & 0x4000 != 0 { return None; } // EFS needs volume keys.
        let compressed = flags & 1 != 0;
        let prefix=start_vcn.checked_mul(cluster_size)?;
        let total=prefix.checked_add(size as u64)?;
        if total>16*1024*1024{return None;}
        let mut out = vec![0; total as usize];
        let mut q = p + runs; let mut cluster = 0i64; let mut destination = start_vcn * cluster_size;
        while q < p + len && record[q] != 0 {
            let h = record[q]; q += 1; let ll = (h & 15) as usize; let ol = (h >> 4) as usize;
            if ll == 0 || ll > 8 || ol > 8 || q + ll + ol > p + len { return None; }
            let mut count = 0u64; for i in 0..ll { count |= (record[q + i] as u64) << (i * 8); } q += ll;
            let mut delta = 0i64; let mut raw = 0u64; for i in 0..ol { raw |= (record[q + i] as u64) << (i * 8); }
            if ol > 0 { if ol<8 { let shift = ol * 8 - 1; if raw & (1u64 << shift) != 0 { raw |= u64::MAX << (ol * 8); } } delta = raw as i64; } q += ol;
            cluster = cluster.checked_add(delta)?; let bytes = count.checked_mul(cluster_size)?;
            if ol != 0 {
                if cluster < 0 { return None; }
                let source = (cluster as u64).checked_mul(cluster_size)?;
                let copy = bytes.min(out.len().saturating_sub(destination as usize) as u64) as usize;
                if copy > 0 {
                    let b = get(self.s, source, copy)?;
                    if compressed { lznt1_into(&b, &mut out[destination as usize..destination as usize + copy])?; }
                    else { out[destination as usize..destination as usize + copy].copy_from_slice(&b); }
                }
            }
            destination = destination.checked_add(bytes)?; if destination as usize >= out.len() { break; }
        }
        out.truncate(start_vcn as usize * cluster_size as usize + size); Some(out)
    }
    fn data(&mut self, number: u64, record: &[u8]) -> Option<Vec<u8>> {
        let records = self.expanded_records(number, record)?; let mut segments = Vec::new(); let mut size = 0usize;
        for r in &records {
            for (kind, p, len, nonresident) in Self::attributes(r)? {
                if kind != 0x80 || r[p + 9] != 0 { continue; }
                let vcn = if nonresident { u64le(r, p + 16)? } else { 0 };
                if nonresident && vcn == 0 { size = size.max(u64le(r, p + 56)? as usize); }
                else if !nonresident { size = size.max(u32le(r, p + 16)? as usize); }
                segments.push((vcn, p, len, nonresident, r.clone()));
            }
        }
        if size > 8 * 1024 * 1024 { return None; }
        if segments.is_empty() { return Some(Vec::new()); }
        segments.sort_by_key(|s| s.0); let mut out = vec![0; size];
        for (_, p, len, nonresident, r) in segments {
            let bytes = self.raw_attribute(&r, p, len, nonresident)?; let n = bytes.len().min(out.len());
            out[..n].copy_from_slice(&bytes[..n]);
        }
        Some(out)
    }
    fn index_block(&self, data: &[u8], root: bool, refs: &mut BTreeSet<u64>, nodes: &mut Vec<u64>) -> Option<()> {
        let base = if root { 16 } else { 24 };
        if !root && data.get(0..4)? != b"INDX" { return None; }
        let start = base + u32le(data, base)? as usize; let mut q = start;
        while q + 16 <= data.len() {
            let child = u64le(data, q)? & 0x0000_ffff_ffff_ffff; let elen = u16le(data, q + 8)? as usize; let flags = u16le(data, q + 12)?;
            if elen < 16 || q + elen > data.len() || flags & !3 != 0 { return None; }
            if flags & 2 == 0 && elen >= 82 && child >= 16 { refs.insert(child); }
            if flags & 1 != 0 { if elen<24{return None;} nodes.push(u64le(data, q + elen - 8)?); }
            q += elen; if flags & 2 != 0 { break; }
        }
        Some(())
    }
    fn index_fixup(&self, data: &mut [u8]) -> Option<()> {
        let usa = u16le(data, 4)? as usize; let count = u16le(data, 6)? as usize;
        if count == 0 || usa + count * 2 > data.len() { return None; } let sequence = u16le(data, usa)?;
        for i in 1..count {
            let end = i * self.bps as usize; if end > data.len() || u16le(data, end - 2)? != sequence { return None; }
            let replacement = u16le(data, usa + i * 2)?; data[end - 2..end].copy_from_slice(&replacement.to_le_bytes());
        } Some(())
    }
    fn index_nodes(&mut self, allocation: &[u8], block_size: usize, vcn: u64, active: &mut BTreeSet<u64>, refs: &mut BTreeSet<u64>, nodes_seen: &mut BTreeSet<u64>) -> Option<()> {
        if !nodes_seen.insert(vcn) || nodes_seen.len() > 65536 { return None; }
        let off = vcn as usize * block_size; if off + block_size > allocation.len() { return None; }
        let mut block = allocation[off..off + block_size].to_vec(); self.index_fixup(&mut block)?;
        let mut nodes = Vec::new(); self.index_block(&block, false, refs, &mut nodes)?;
        for child in nodes { self.index_nodes(allocation, block_size, child, active, refs, nodes_seen)?; }
        let _ = active; Some(())
    }
    fn directory(&mut self, number: u64, depth: usize, active: &mut BTreeSet<u64>) -> Option<Vec<Entry>> {
        if depth > 32 || !active.insert(number) { return None; }
        let record = self.record(number)?; let mut refs = BTreeSet::new(); let mut roots = Vec::new(); let mut allocations = Vec::new();
        for (kind, p, len, nonresident) in Self::attributes(&record)? {
            if kind == 0x90 && !nonresident {
                let n = u32le(&record, p + 16)? as usize; let off = u16le(&record, p + 20)? as usize;
                if off + n > len || n < 32 { return None; }
                let value = record[p + off..p + off + n].to_vec(); let block_size = u32le(&value, 8)? as usize;
                if !matches!(block_size, 512 | 1024 | 2048 | 4096 | 8192) { return None; }
                let mut nodes = Vec::new(); self.index_block(&value, true, &mut refs, &mut nodes)?; roots.push((block_size, nodes));
            } else if kind == 0xa0 && nonresident {
                allocations.push(self.raw_attribute(&record, p, len, true)?);
            }
        }
        let mut seen_nodes = BTreeSet::new();
        for (block_size, nodes) in roots {
            let Some(allocation) = allocations.first() else { if nodes.is_empty() { continue; } active.remove(&number); return None; };
            for vcn in nodes { self.index_nodes(allocation, block_size, vcn, active, &mut refs, &mut seen_nodes)?; }
        }
        let mut out = Vec::new();
        for child in refs {
            let r = self.record(child)?;
            let mut name = None; let mut directory = false;
            for (kind, p, len, nonresident) in Self::attributes(&r)? {
                if kind == 0x30 && !nonresident {
                    let off = u16le(&r, p + 20)? as usize; let n = u32le(&r, p + 16)? as usize;
                    if off + n > len || n < 66 { continue; } let v = &r[p + off..p + off + n];
                    let nl = v[64] as usize; if 66 + nl * 2 > v.len() { continue; }
                    if v[65] == 2 { continue; } // DOS-only alias
                    name = Some(utf16(&v[66..66 + nl * 2])); directory = u32le(v, 56)? & 0x1000_0000 != 0;
                }
            }
            let Some(name) = name else { continue; };
            let children = if directory { self.directory(child, depth + 1, active)? } else { Vec::new() };
            let data = if directory { Vec::new() } else { self.data(child, &r)? };
            out.push(Entry { name, dir: directory, data, children }); if out.len() > 65536 { return None; }
        }
        active.remove(&number); Some(out)
    }
}

/// Decode independent 4 KiB LZNT1 blocks into a compression run. Trailing zero padding is allowed.
fn lznt1_into(input: &[u8], output: &mut [u8]) -> Option<()> {
    let mut src = 0usize; let mut dst = 0usize;
    while dst < output.len() {
        if src + 2 > input.len() { return None; }
        let header = u16::from_le_bytes([input[src], input[src + 1]]); src += 2;
        if header == 0 { break; }
        let len = (header as usize & 0x0fff) + 1; if src + len > input.len() { return None; }
        let end = src + len; let target = (dst + 4096).min(output.len());
        if header & 0x8000 == 0 {
            let n = len.min(target - dst); output[dst..dst + n].copy_from_slice(&input[src..src + n]); dst += n; src = end; continue;
        }
        while src < end && dst < target {
            let flags = input[src]; src += 1;
            for bit in 0..8 {
                if src >= end || dst >= target { break; }
                if flags & (1 << bit) == 0 { output[dst] = input[src]; src += 1; dst += 1; continue; }
                if src + 2 > end { return None; }
                let token = u16::from_le_bytes([input[src], input[src + 1]]) as usize; src += 2;
                let mut length_bits = 12usize; let mut threshold = 16usize;
                while dst >= threshold && length_bits > 4 { length_bits -= 1; threshold *= 2; }
                let length = (token & ((1usize << length_bits) - 1)) + 3;
                let displacement = (token >> length_bits) + 1;
                if displacement > dst { return None; }
                for _ in 0..length { if dst >= target { break; } output[dst] = output[dst - displacement]; dst += 1; }
            }
        }
        src = end;
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Mem(Vec<u8>);
    impl Source for Mem { fn len(&self) -> u64 { self.0.len() as u64 } fn read_at(&mut self, o: u64, b: &mut [u8]) -> bool { let o = o as usize; if o + b.len() > self.0.len() { return false; } b.copy_from_slice(&self.0[o..o + b.len()]); true } }
    #[test] fn fat12_read_only_tree() {
        let mut b = vec![0u8; 100 * 512]; b[11..13].copy_from_slice(&512u16.to_le_bytes()); b[13] = 1;
        b[14..16].copy_from_slice(&1u16.to_le_bytes()); b[16] = 1; b[17..19].copy_from_slice(&16u16.to_le_bytes());
        b[19..21].copy_from_slice(&100u16.to_le_bytes()); b[22..24].copy_from_slice(&1u16.to_le_bytes()); b[510..512].copy_from_slice(&[0x55, 0xaa]);
        b[512 + 3] = 0xff; b[512 + 4] = 0x0f; b[512 + 6] = 0xff; b[512 + 7] = 0x0f;
        let root = 2 * 512; b[root..root + 11].copy_from_slice(b"HELLO   TXT"); b[root + 11] = 0x20;
        b[root + 20..root + 22].copy_from_slice(&0x1234u16.to_le_bytes());
        b[root +        26..root + 28].copy_from_slice(&2u16.to_le_bytes()); b[root + 28..root + 32].copy_from_slice(&5u32.to_le_bytes());
        b[3 * 512..3 * 512 + 5].copy_from_slice(b"hello");
        let tree = fat(&mut Mem(b)).unwrap(); assert_eq!(tree.len(), 1); assert_eq!(tree[0].name, "HELLO.TXT"); assert_eq!(tree[0].data, b"hello");
    }
    #[test] fn exfat_read_only_tree() {
        let mut b = vec![0u8; 32 * 512]; b[3..11].copy_from_slice(b"EXFAT   "); b[510..512].copy_from_slice(&[0x55, 0xaa]);
        b[80..84].copy_from_slice(&1u32.to_le_bytes()); b[84..88].copy_from_slice(&1u32.to_le_bytes()); b[88..92].copy_from_slice(&2u32.to_le_bytes());
        b[92..96].copy_from_slice(&8u32.to_le_bytes()); b[96..100].copy_from_slice(&2u32.to_le_bytes()); b[120] = 9; b[121] = 0;
        b[512 + 8..512 + 12].copy_from_slice(&0xffff_ffffu32.to_le_bytes()); b[512 + 12..512 + 16].copy_from_slice(&0xffff_ffffu32.to_le_bytes());
        let r = 1024; b[r] = 0x85; b[r + 1] = 2; b[r + 4..r + 6].copy_from_slice(&0x20u16.to_le_bytes());
        b[r + 32] = 0xc0; b[r + 33] = 2; b[r + 35] = 1; b[r + 52..r + 56].copy_from_slice(&3u32.to_le_bytes()); b[r + 56..r + 64].copy_from_slice(&5u64.to_le_bytes());
        b[r + 64] = 0xc1; b[r + 66..r + 68].copy_from_slice(&65u16.to_le_bytes()); b[1536..1541].copy_from_slice(b"exfat");
        let tree = exfat(&mut Mem(b)).unwrap(); assert_eq!(tree[0].name, "A"); assert_eq!(tree[0].data, b"exfat");
    }
    fn fixup(r: &mut [u8]) {
        r[0..4].copy_from_slice(b"FILE"); r[4..6].copy_from_slice(&0x30u16.to_le_bytes()); r[6..8].copy_from_slice(&3u16.to_le_bytes()); r[20..22].copy_from_slice(&0x38u16.to_le_bytes());
        r[0x30..0x32].copy_from_slice(&0xaaaau16.to_le_bytes()); r[510..512].copy_from_slice(&0xaaaau16.to_le_bytes()); r[1022..1024].copy_from_slice(&0xaaaau16.to_le_bytes());
    }
    fn attr(r: &mut [u8], p: usize, kind: u32, value: &[u8]) -> usize {
        let len = (24 + value.len() + 7) & !7; r[p..p + 4].copy_from_slice(&kind.to_le_bytes()); r[p + 4..p + 8].copy_from_slice(&(len as u32).to_le_bytes());
        r[p + 16..p + 20].copy_from_slice(&(value.len() as u32).to_le_bytes()); r[p + 20..p + 22].copy_from_slice(&24u16.to_le_bytes()); r[p + 24..p + 24 + value.len()].copy_from_slice(value); p + len
    }
    #[test] fn ntfs_resident_data_and_index() {
        let mut b = vec![0u8; 64 * 512]; b[3..11].copy_from_slice(b"NTFS    "); b[11..13].copy_from_slice(&512u16.to_le_bytes()); b[13] = 1;
        b[48..56].copy_from_slice(&10u64.to_le_bytes()); b[64] = 0xf6; b[510..512].copy_from_slice(&[0x55, 0xaa]);
        let mft = 10 * 512;
        let mut child = [0u8; 1024]; fixup(&mut child);
        let mut name = vec![0u8; 68]; name[64] = 1; name[66..68].copy_from_slice(&65u16.to_le_bytes());
        let p = attr(&mut child, 0x38, 0x30, &name); let p = attr(&mut child, p, 0x80, b"ntfs!"); child[p..p + 4].copy_from_slice(&0xffff_ffffu32.to_le_bytes());
        b[mft + 24 * 1024..mft + 25 * 1024].copy_from_slice(&child);
        let mut root = [0u8; 1024]; fixup(&mut root);
        let mut entry = vec![0u8; 86]; entry[0..8].copy_from_slice(&24u64.to_le_bytes()); entry[8..10].copy_from_slice(&(86u16).to_le_bytes()); entry[64..66].copy_from_slice(&1u16.to_le_bytes()); entry[66..68].copy_from_slice(&65u16.to_le_bytes());
        let mut last = vec![0u8; 16]; last[8..10].copy_from_slice(&16u16.to_le_bytes()); last[12..14].copy_from_slice(&2u16.to_le_bytes());
        let mut value = vec![0u8; 48]; value[8..12].copy_from_slice(&4096u32.to_le_bytes()); value[16..20].copy_from_slice(&32u32.to_le_bytes()); value.extend_from_slice(&entry); value.extend_from_slice(&last);
        let p = attr(&mut root, 0x38, 0x90, &value); root[p..p + 4].copy_from_slice(&0xffff_ffffu32.to_le_bytes());
        b[mft + 5 * 1024..mft + 6 * 1024].copy_from_slice(&root);
        let tree = ntfs(&mut Mem(b)).unwrap(); assert_eq!(tree[0].name, "A"); assert_eq!(tree[0].data, b"ntfs!");
    }
    #[test] fn ntfs_index_allocation_and_attribute_list() {
        let mut b = vec![0u8; 64 * 512]; b[3..11].copy_from_slice(b"NTFS    "); b[11..13].copy_from_slice(&512u16.to_le_bytes()); b[13] = 1;
        b[48..56].copy_from_slice(&10u64.to_le_bytes()); b[64] = 0xf6; b[510..512].copy_from_slice(&[0x55, 0xaa]); let mft = 10 * 512;
        let mut name = vec![0u8; 68]; name[64] = 1; name[66..68].copy_from_slice(&65u16.to_le_bytes());
        let mut child = [0u8; 1024]; fixup(&mut child); let mut list = vec![0u8; 26];
        list[0..4].copy_from_slice(&0x80u32.to_le_bytes()); list[4..6].copy_from_slice(&26u16.to_le_bytes()); list[16..24].copy_from_slice(&25u64.to_le_bytes());
        let p = attr(&mut child, 0x38, 0x20, &list); let p = attr(&mut child, p, 0x30, &name); child[p..p + 4].copy_from_slice(&0xffff_ffffu32.to_le_bytes());
        b[mft + 24 * 1024..mft + 25 * 1024].copy_from_slice(&child);
        let mut extension = [0u8; 1024]; fixup(&mut extension); let p = attr(&mut extension, 0x38, 0x80, b"ntfs!"); extension[p..p + 4].copy_from_slice(&0xffff_ffffu32.to_le_bytes());
        b[mft + 25 * 1024..mft + 26 * 1024].copy_from_slice(&extension);
        let mut entry = vec![0u8; 86]; entry[0..8].copy_from_slice(&24u64.to_le_bytes()); entry[8..10].copy_from_slice(&86u16.to_le_bytes()); entry[64..66].copy_from_slice(&1u16.to_le_bytes()); entry[66..68].copy_from_slice(&65u16.to_le_bytes());
        let mut last = vec![0u8; 90]; last[8..10].copy_from_slice(&90u16.to_le_bytes()); last[12..14].copy_from_slice(&3u16.to_le_bytes());
        let mut value = vec![0u8; 48]; value[8..12].copy_from_slice(&4096u32.to_le_bytes()); value[16..20].copy_from_slice(&32u32.to_le_bytes()); value.extend_from_slice(&last);
        let mut root = [0u8; 1024]; fixup(&mut root); let mut p = attr(&mut root, 0x38, 0x90, &value);
        root[p..p + 4].copy_from_slice(&0xa0u32.to_le_bytes()); root[p + 4..p + 8].copy_from_slice(&80u32.to_le_bytes()); root[p + 8] = 1;
        root[p + 24..p + 32].copy_from_slice(&0u64.to_le_bytes()); root[p + 32..p + 34].copy_from_slice(&64u16.to_le_bytes());
        root[p + 48..p + 56].copy_from_slice(&4096u64.to_le_bytes()); root[p + 56..p + 64].copy_from_slice(&4096u64.to_le_bytes()); root[p + 64..p + 68].copy_from_slice(&[0x11, 8, 40, 0]); p += 80;
        root[p..p + 4].copy_from_slice(&0xffff_ffffu32.to_le_bytes()); b[mft + 5 * 1024..mft + 6 * 1024].copy_from_slice(&root);
        let mut indx = vec![0u8; 4096]; indx[0..4].copy_from_slice(b"INDX"); indx[4..6].copy_from_slice(&40u16.to_le_bytes()); indx[6..8].copy_from_slice(&3u16.to_le_bytes());
        indx[40..42].copy_from_slice(&0xbbbdu16.to_le_bytes()); indx[510..512].copy_from_slice(&0xbbbdu16.to_le_bytes()); indx[1022..1024].copy_from_slice(&0xbbbdu16.to_le_bytes());
        indx[42..44].copy_from_slice(&0x1111u16.to_le_bytes()); indx[44..46].copy_from_slice(&0x2222u16.to_le_bytes()); indx[24..28].copy_from_slice(&32u32.to_le_bytes());
        indx[56..56 + 86].copy_from_slice(&entry); last[12..14].copy_from_slice(&2u16.to_le_bytes()); indx[142..142 + 82].copy_from_slice(&last[..82]); b[40 * 512..48 * 512].copy_from_slice(&indx);
        let mut src = Mem(b); let mut fs = Ntfs { s: &mut src, bps: 512, spc: 1, mft: mft as u64, record_size: 1024 };
        assert_eq!(fs.data(24, &child).unwrap(), b"ntfs!"); let root_record = fs.record(5).unwrap();
        let allocation = Ntfs::<Mem>::attributes(&root_record).unwrap().into_iter().find(|a| a.0 == 0xa0).unwrap();
        assert_eq!(get(fs.s, 40 * 512, 512).unwrap().len(), 512);
        let mut allocated = fs.raw_attribute(&root_record, allocation.1, allocation.2, true).unwrap(); assert_eq!(allocated.len(), 4096);
        fs.index_fixup(&mut allocated).unwrap(); let mut refs = BTreeSet::new(); let mut nodes = Vec::new(); fs.index_block(&allocated, false, &mut refs, &mut nodes).unwrap();
        assert!(refs.contains(&24) && nodes.is_empty());
        let tree = ntfs(&mut Mem(src.0)).unwrap(); assert_eq!(tree.len(), 1); assert_eq!(tree[0].name, "A"); assert_eq!(tree[0].data, b"ntfs!");
    }
    #[test] fn lznt1_literal_block() {
        let input = [4, 0, b'h', b'e', b'l', b'l', b'o']; let mut out = [0u8; 5]; lznt1_into(&input, &mut out).unwrap(); assert_eq!(&out, b"hello");
    }
}

impl<'a, S: Source> Exfat<'a, S> {
    fn off(&self, c: u32) -> Option<u64> { if c < 2 || c >= self.clusters + 2 { None } else { self.heap.checked_add((c as u64 - 2).checked_mul(self.cluster_size)?) } }
    fn chain(&mut self, start: u32, contiguous: bool, size: usize) -> Option<Vec<u8>> {
        let count = if size == 0 { (16 * 1024 * 1024 / self.cluster_size as usize).max(1) } else { size.div_ceil(self.cluster_size as usize).max(1) };
        let mut out = Vec::new(); let mut c = start; let mut seen = BTreeSet::new();
        for i in 0..count.min(self.clusters as usize + 1) {
            if !seen.insert(c) { return None; }
            out.extend_from_slice(&get(self.s, self.off(c)?, self.cluster_size as usize)?);
            if !contiguous && (size == 0 || i + 1 < count) {
                let fat = get(self.s, self.fat_off + c as u64 * 4, 4)?; c = u32le(&fat, 0)?;
                if c >= 0xffff_fff8 { break; }
                if c < 2 { return None; }
            } else if contiguous { c = c.checked_add(1)?; }
        }
        if size != 0 { if out.len() < size { return None; } out.truncate(size); } Some(out)
    }
    fn directory(&mut self, cluster: u32, depth: usize, active: &mut BTreeSet<u32>) -> Option<Vec<Entry>> {
        if depth > 32 || !active.insert(cluster) { return None; }
        let data = self.chain(cluster, false, 0)?;
        let mut out = Vec::new(); let mut i = 0;
        while i + 32 <= data.len() {
            let kind = data[i]; if kind == 0 { break; }
            if kind != 0x85 { i += 32; continue; }
            let secondary = data[i + 1] as usize;
            if secondary < 2 || i + (secondary + 1) * 32 > data.len() { return None; }
            let stream = &data[i + 32..i + 64]; if stream[0] != 0xc0 { return None; }
            let flags = stream[1]; let name_len = stream[3] as usize; let first = u32le(stream, 20)?; let size = u64le(stream, 24)? as usize;
            let mut wide = Vec::new(); let mut valid = true;
            for n in 2..=secondary {
                let e = &data[i + n * 32..i + (n + 1) * 32]; if e[0] != 0xc1 { valid = false; break; } wide.extend_from_slice(&e[2..32]);
            }
            if !valid || name_len > 15 * (secondary - 1) { return None; }
            let name = utf16(&wide[..name_len * 2]); let dir = u16le(&data[i..i + 32], 4)? & 0x10 != 0;
            if !dir && size > 8 * 1024 * 1024 { i += (secondary + 1) * 32; continue; }
            let children = if dir { self.directory(first, depth + 1, active)? } else { Vec::new() };
            let bytes = if dir || size == 0 { Vec::new() } else { self.chain(first, flags & 2 != 0, size)? };
            out.push(Entry { name, dir, data: bytes, children }); i += (secondary + 1) * 32;
            if out.len() > 65536 { return None; }
        }
        active.remove(&cluster); Some(out)
    }
}

/// Bounded, read-only ISO9660 reader (Primary Volume Descriptor at sector 16).
pub fn iso9660<S: Source>(s: &mut S) -> Option<Vec<Entry>> {
    let pvd = get(s, 16 * 2048, 2048)?;
    if pvd[0] != 1 || pvd.get(1..6)? != b"CD001" || pvd[6] != 1 { return None; }
    let block_size = u16le(&pvd, 128)? as u64;
    if block_size != 2048 { return None; }
    let root = pvd.get(156..190)?;
    if root[0] < 34 { return None; }
    let root_lba = u32le(root, 2)? as u64;
    let root_len = u32le(root, 10)? as usize;
    let mut active = BTreeSet::new();
    iso9660_dir(s, block_size, root_lba, root_len, 0, &mut active)
}
fn iso9660_dir<S: Source>(s: &mut S, bs: u64, lba: u64, len: usize, depth: usize, active: &mut BTreeSet<u64>) -> Option<Vec<Entry>> {
    if depth > 32 || len == 0 || len > 4 * 1024 * 1024 || !active.insert(lba) { return None; }
    let data = get(s, lba.checked_mul(bs)?, len)?;
    let mut out = Vec::new();
    let mut off = 0usize;
    while off < data.len() {
        let rlen = data[off] as usize;
        if rlen == 0 {
            let next = ((off / bs as usize) + 1) * bs as usize;
            if next <= off || next >= data.len() { break; }
            off = next;
            continue;
        }
        if rlen < 34 || off + rlen > data.len() { return None; }
        let rec = &data[off..off + rlen];
        let ext_lba = u32le(rec, 2)? as u64;
        let ext_len = u32le(rec, 10)? as usize;
        let flags = rec[25];
        let name_len = rec[32] as usize;
        if 33 + name_len > rlen { return None; }
        let raw_name = &rec[33..33 + name_len];
        if !(name_len == 1 && (raw_name[0] == 0 || raw_name[0] == 1)) {
            let mut name = core::str::from_utf8(raw_name).ok()?.trim_end_matches('\0');
            if let Some(base) = name.strip_suffix(";1") { name = base; }
            if let Some(base) = name.strip_suffix('.') { name = base; }
            if !name.is_empty() && name != "." && name != ".." && !name.contains('/') {
                let dir = flags & 2 != 0;
                if dir {
                    let children = iso9660_dir(s, bs, ext_lba, ext_len, depth + 1, active)?;
                    out.push(Entry { name: String::from(name), dir: true, data: Vec::new(), children });
                } else if ext_len <= 8 * 1024 * 1024 {
                    let file_data = if ext_len == 0 { Vec::new() } else { get(s, ext_lba.checked_mul(bs)?, ext_len)? };
                    out.push(Entry { name: String::from(name), dir: false, data: file_data, children: Vec::new() });
                }
                if out.len() > 65536 { return None; }
            }
        }
        off += rlen;
    }
    active.remove(&lba);
    Some(out)
}

/// Clean-room read-only HFS+ / HFSX volume header probe and allocation usage.
pub fn hfsplus_usage<S: Source>(s: &mut S) -> Option<(u64, u64)> {
    let vh = get(s, 1024, 512)?;
    let sig = vh.get(0..2)?;
    if sig != b"H+" && sig != b"HX" { return None; }
    let version = u16::from_be_bytes([vh[2], vh[3]]);
    if (sig == b"H+" && version != 4) || (sig == b"HX" && version != 5) { return None; }
    let block_size = u32::from_be_bytes(vh[40..44].try_into().ok()?) as u64;
    let total_blocks = u32::from_be_bytes(vh[44..48].try_into().ok()?) as u64;
    let free_blocks = u32::from_be_bytes(vh[48..52].try_into().ok()?) as u64;
    if !block_size.is_power_of_two() || !(512..=65536).contains(&block_size) || total_blocks == 0 || free_blocks > total_blocks { return None; }
    let total = total_blocks.checked_mul(block_size)?;
    if total > s.len() { return None; }
    Some((total_blocks.checked_sub(free_blocks)?.checked_mul(block_size)?, total))
}

/// Clean-room read-only APFS container superblock probe (returns `(block_size, block_count)`).
pub fn apfs_probe<S: Source>(s: &mut S) -> Option<(u32, u64)> {
    let sb = get(s, 0, 4096)?;
    if sb.get(32..36)? != b"NXSB" { return None; }
    let block_size = u32le(&sb, 36)?;
    let block_count = u64le(&sb, 40)?;
    if !block_size.is_power_of_two() || !(4096..=65536).contains(&block_size) || block_count == 0 { return None; }
    if block_count.checked_mul(block_size as u64)? > s.len() { return None; }
    Some((block_size, block_count))
}

#[cfg(test)]
mod filesystem_read_regressions {
    use super::*;
    struct Mem(Vec<u8>);
    impl Source for Mem {
        fn len(&self) -> u64 { self.0.len() as u64 }
        fn read_at(&mut self, off: u64, out: &mut [u8]) -> bool {
            let Some(end) = off.checked_add(out.len() as u64) else { return false; };
            if end > self.0.len() as u64 { return false; }
            out.copy_from_slice(&self.0[off as usize..end as usize]);
            true
        }
    }
    #[test]
    fn supplementary_unicode_names() {
        assert_eq!(utf16(&[0x3d, 0xd8, 0x00, 0xde, 0, 0]), "😀");
    }
    #[test]
    fn iso9660_read_only_tree_and_rejection() {
        let mut img = vec![0u8; 20 * 2048];
        let pvd = &mut img[16 * 2048..17 * 2048];
        pvd[0] = 1; pvd[1..6].copy_from_slice(b"CD001"); pvd[6] = 1;
        pvd[128..130].copy_from_slice(&2048u16.to_le_bytes());
        // Root directory record at PVD offset 156: LBA 17, length 2048
        pvd[156] = 34;
        pvd[156 + 2..156 + 6].copy_from_slice(&17u32.to_le_bytes());
        pvd[156 + 10..156 + 14].copy_from_slice(&2048u32.to_le_bytes());
        pvd[156 + 25] = 2; pvd[156 + 32] = 1;
        // Root directory at LBA 17: "." entry + "HELLO.TXT;1" at LBA 18 (len 5)
        let dir = &mut img[17 * 2048..18 * 2048];
        dir[0] = 34; dir[2..6].copy_from_slice(&17u32.to_le_bytes()); dir[10..14].copy_from_slice(&2048u32.to_le_bytes()); dir[25] = 2; dir[32] = 1; dir[33] = 0;
        let name = b"HELLO.TXT;1";
        let rlen = (33 + name.len() + 1) & !1;
        dir[34] = rlen as u8;
        dir[34 + 2..34 + 6].copy_from_slice(&18u32.to_le_bytes());
        dir[34 + 10..34 + 14].copy_from_slice(&5u32.to_le_bytes());
        dir[34 + 32] = name.len() as u8;
        dir[34 + 33..34 + 33 + name.len()].copy_from_slice(name);
        img[18 * 2048..18 * 2048 + 5].copy_from_slice(b"iso96");
        let tree = iso9660(&mut Mem(img.clone())).unwrap();
        assert_eq!(tree.len(), 1);
        assert_eq!(tree[0].name, "HELLO.TXT");
        assert_eq!(tree[0].data, b"iso96");
        // Bad magic refused
        img[16 * 2048 + 1] = b'X';
        assert!(iso9660(&mut Mem(img)).is_none());
    }
    #[test]
    fn hfsplus_and_apfs_clean_room_probes() {
        let mut hfs = vec![0u8; 64 * 4096];
        let vh = &mut hfs[1024..1536];
        vh[0..2].copy_from_slice(b"H+");
        vh[2..4].copy_from_slice(&4u16.to_be_bytes());
        vh[40..44].copy_from_slice(&4096u32.to_be_bytes());
        vh[44..48].copy_from_slice(&64u32.to_be_bytes());
        vh[48..52].copy_from_slice(&14u32.to_be_bytes());
        assert_eq!(hfsplus_usage(&mut Mem(hfs.clone())), Some((50 * 4096, 64 * 4096)));
        hfs[1024 + 48..1024 + 52].copy_from_slice(&65u32.to_be_bytes());
        assert_eq!(hfsplus_usage(&mut Mem(hfs)), None);

        let mut apfs = vec![0u8; 32 * 4096];
        apfs[32..36].copy_from_slice(b"NXSB");
        apfs[36..40].copy_from_slice(&4096u32.to_le_bytes());
        apfs[40..48].copy_from_slice(&32u64.to_le_bytes());
        assert_eq!(apfs_probe(&mut Mem(apfs.clone())), Some((4096, 32)));
        apfs[40..48].copy_from_slice(&33u64.to_le_bytes());
        assert_eq!(apfs_probe(&mut Mem(apfs)), None);
    }
    #[test]
    fn real_exfat_boot_layout_and_allocation_usage_interop() {
        struct ExPart(Vec<u8>);
        impl crate::exfat::ExfatPart for ExPart {
            fn sectors(&self) -> u64 { (self.0.len() / 512) as u64 }
            fn read(&mut self, lba: u64, buf: &mut [u8]) -> bool {
                let s = (lba as usize) * 512;
                self.0.get(s..s + buf.len()).map_or(false, |x| { buf.copy_from_slice(x); true })
            }
            fn write(&mut self, lba: u64, buf: &[u8]) -> bool {
                let s = (lba as usize) * 512;
                self.0.get_mut(s..s + buf.len()).map_or(false, |x| { x.copy_from_slice(buf); true })
            }
            fn flush(&mut self) -> bool { true }
        }
        let mut part = ExPart(vec![0u8; 256 * 512]);
        let vol = crate::exfat::format_exfat(&mut part, 256, 2).unwrap(); // 2 KiB clusters
        let (used0, total0) = exfat_usage(&mut Mem(part.0.clone())).unwrap();
        assert_eq!(used0, 2 * 2048); // bitmap + root cluster
        assert_eq!(total0, vol.cluster_count as u64 * 2048);

        vol.mkdir(&mut part, "", "Shared").unwrap();
        vol.create_file(&mut part, "Shared", "hello.txt", b"cross-fs-exfat-ok").unwrap();
        let (used1, total1) = exfat_usage(&mut Mem(part.0.clone())).unwrap();
        assert_eq!(total1, total0);
        assert_eq!(used1, 4 * 2048); // +1 dir cluster, +1 file cluster

        let tree = exfat(&mut Mem(part.0)).unwrap();
        assert_eq!(tree.len(), 1);
        assert_eq!(tree[0].name, "Shared");
        assert!(tree[0].dir);
        assert_eq!(tree[0].children[0].name, "hello.txt");
        assert_eq!(tree[0].children[0].data, b"cross-fs-exfat-ok");
    }
}
