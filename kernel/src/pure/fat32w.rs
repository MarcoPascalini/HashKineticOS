// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! FAT32 access for EFI System Partitions shared with Windows/Linux (M1-A4).
//! Reads files by path and adds ONE new directory (e.g. \EFI\HKOS) with files.
//!
//! Safety model for the ESP add_dir operation: existing entries are not rewritten.
//! Separate experimental replace/delete operations require exclusive checked volumes.
//! Preflight refuses non-FAT32, non-512-byte sectors, a dirty/hard-error
//! volume, an existing target name, too little space, or a parent directory
//! without a free slot (it is never extended). Then, in order, each flushed:
//! 1. file data + the new directory cluster go into FREE clusters only;
//! 2. FAT entries for exactly those clusters (every FAT copy);
//! 3. the single 32-byte entry in a free slot of the parent (the commit);
//! 4. FSInfo hints (advisory; marked unknown if inconsistent).
//! An interruption before 3 leaves only unreferenced allocated clusters,
//! which chkdsk / fsck.fat reclaim; existing files are never touched.
use alloc::{string::String, vec, vec::Vec};

pub trait Part { fn sectors(&self) -> u64; fn read(&mut self, lba: u64, b: &mut [u8]) -> bool; fn write(&mut self, lba: u64, b: &[u8]) -> bool; fn flush(&mut self) -> bool; }

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FatError { Io, NotFat32, Dirty, NotFound, Exists, NoSpace, NoDirSlot, BadName, TooLarge, Corrupt }

pub struct Vol { spc: u64, reserved: u64, fats: u64, fat_size: u64, root: u32, clusters: u32, fsinfo: u64, bits: u8, root_sectors: u64, root_entries: usize, active: u64, mirrored: bool, legacy_write: bool }
pub struct FileStream { cluster: u32, offset: usize, remaining: usize, size: usize }
impl FileStream { pub fn size(&self) -> usize { self.size } }
const EOC: u32 = 0x0FFF_FFFF;

fn rd(p: &mut dyn Part, lba: u64, n: usize) -> Result<Vec<u8>, FatError> { let mut v = vec![0u8; n * 512]; if lba.checked_add(n as u64).map_or(true, |end| end > p.sectors()) || !p.read(lba, &mut v) { return Err(FatError::Io); } Ok(v) }

impl Vol {
    pub fn is_fat32(&self) -> bool { self.bits == 32 }
    pub fn open(p: &mut dyn Part) -> Result<Vol, FatError> {
        let v = Self::open_read(p)?;
        if v.bits != 32 || !v.mirrored { return Err(FatError::NotFat32); }
        Ok(v)
    }
    /// Experimental legacy mutation engine; caller must own an exclusive offline image.
    pub fn open_legacy_write(p: &mut dyn Part) -> Result<Vol, FatError> {
        let mut v = Self::open_read(p)?;
        if v.bits == 32 || !v.clean(p)? { return Err(FatError::Dirty); }
        v.legacy_write = true;
        Ok(v)
    }
    /// Read-only geometry for FAT12/16/32. Mutation callers must use open().
    pub fn open_read(p: &mut dyn Part) -> Result<Vol, FatError> {
        let b = rd(p, 0, 1)?;
        if b[510..512] != [0x55, 0xAA] { return Err(FatError::NotFat32); }
        let u16a = |o: usize| u16::from_le_bytes([b[o], b[o+1]]) as u64;
        let u32a = |o: usize| u32::from_le_bytes(b[o..o+4].try_into().unwrap()) as u64;
        let (spc,reserved,fats,root_ent,fat16) = (b[13] as u64,u16a(14),b[16] as u64,u16a(17),u16a(22));
        let total = if u16a(19)!=0 { u16a(19) } else { u32a(32) };
        let fat_size = if fat16!=0 { fat16 } else { u32a(36) };
        if u16a(11)!=512 || spc==0 || spc>128 || !spc.is_power_of_two() || reserved==0 || !(1..=2).contains(&fats) || fat_size==0 { return Err(FatError::Corrupt); }
        let root_sectors = (root_ent*32).div_ceil(512);
        let data = reserved+fats*fat_size+root_sectors;
        if total>p.sectors() || data>=total { return Err(FatError::Corrupt); }
        let clusters = (total-data)/spc;
        let bits = if clusters<4085 {12} else if clusters<65525 {16} else {32};
        if clusters==0 || clusters>0x0FFF_FFEE || ((clusters+2)*bits as u64).div_ceil(8)>fat_size*512 { return Err(FatError::Corrupt); }
        if (bits==32 && (root_ent!=0 || fat16!=0)) || (bits!=32 && (root_ent==0 || fat16==0)) { return Err(FatError::Corrupt); }
        let mirrored = bits!=32 || u16a(40)&0x80==0;
        let active = if mirrored {0} else {u16a(40)&15};
        let root = if bits==32 {u32a(44) as u32} else {0};
        if active>=fats || (bits==32 && (root<2 || root as u64>=clusters+2)) { return Err(FatError::Corrupt); }
        Ok(Vol {spc,reserved,fats,fat_size,root,clusters:clusters as u32,fsinfo:u16a(48),bits,root_sectors,root_entries:root_ent as usize,active,mirrored,legacy_write:false})
    }
    /// FAT[1] bit 27 = clean shutdown, bit 26 = no hard error (set by Windows and fsck).
    pub fn clean(&self, p: &mut dyn Part) -> Result<bool, FatError> { if !self.mirrored { return Err(FatError::NotFat32); } if self.bits == 12 { return Ok(self.get(p, 1)? == EOC); } if self.bits == 16 { let b = rd(p, self.reserved, 1)?; return Ok(u16::from_le_bytes([b[2], b[3]]) & 0xc000 == 0xc000); } let f1 = self.get(p, 1)?; Ok(f1 & 0x0800_0000 != 0 && f1 & 0x0400_0000 != 0) }
    fn cbytes(&self) -> usize { (self.spc * 512) as usize }
    fn clba(&self, c: u32) -> u64 { self.reserved + self.fats * self.fat_size + self.root_sectors + (c as u64 - 2) * self.spc }
    fn get(&self, p: &mut dyn Part, c: u32) -> Result<u32, FatError> {
        let o = c as u64 * self.bits as u64 / 8;
        let i = (o % 512) as usize;
        let n = if self.bits==32 {4} else {2};
        let sectors = (i+n).div_ceil(512);
        if o/512+sectors as u64>self.fat_size { return Err(FatError::Corrupt); }
        let s = rd(p,self.reserved+self.active*self.fat_size+o/512,sectors)?;
        Ok(self.decode_entry(c, &s, i))
    }
    fn decode_entry(&self, c: u32, s: &[u8], i: usize) -> u32 {
        let raw = if self.bits==32 {u32::from_le_bytes(s[i..i+4].try_into().unwrap()) & 0x0FFF_FFFF} else {u16::from_le_bytes([s[i],s[i+1]]) as u32};
        let value = if self.bits==12 {if c&1==0 {raw&0xfff} else {raw>>4}} else {raw};
        let end = match self.bits {12=>0xff8,16=>0xfff8,_=>0x0fff_fff8};
        if value>=end {if self.bits==32 {value} else {EOC}} else if self.bits!=32 && value>=end-8 {0x0fff_fff7} else {value}
    }
    fn chain(&self, p: &mut dyn Part, start: u32) -> Result<Vec<u32>, FatError> {
        let mut out = Vec::new(); let mut c = start;
        while c >= 2 && c < 0x0FFF_FFF8 { if c >= self.clusters + 2 || out.len() > self.clusters as usize || out.contains(&c) { return Err(FatError::Corrupt); } out.push(c); c = self.get(p, c)?; }
        if start != 0 && (out.is_empty() || c < 0x0FFF_FFF8) { return Err(FatError::Corrupt); }
        Ok(out)
    }
    fn slot_lba(&self, ch: &[u32], i: usize) -> Result<u64, FatError> {
        if ch.is_empty() && self.bits != 32 {
            let sec = i as u64 / 16;
            if i >= self.root_entries || sec >= self.root_sectors { return Err(FatError::Corrupt); }
            return Ok(self.reserved + self.fats*self.fat_size + sec);
        }
        let per = self.cbytes()/32;
        Ok(self.clba(*ch.get(i/per).ok_or(FatError::Corrupt)?) + ((i%per)*32/512) as u64)
    }
    fn dir_raw(&self, p: &mut dyn Part, start: u32) -> Result<(Vec<u32>, Vec<u8>), FatError> {
        if start==0 && self.bits!=32 { let mut raw = rd(p,self.reserved+self.fats*self.fat_size,self.root_sectors as usize)?; raw.truncate(self.root_entries * 32); return Ok((Vec::new(),raw)); }
        let ch = self.chain(p, start)?; if ch.len() > 4096 { return Err(FatError::TooLarge); }
        let mut d = Vec::new(); for &c in &ch { d.extend(rd(p, self.clba(c), self.spc as usize)?); } Ok((ch, d))
    }
    /// (name, is_dir, first cluster, size) entries, LFN-aware.
    fn list(&self, p: &mut dyn Part, start: u32) -> Result<Vec<(String, bool, u32, u32)>, FatError> {
        let (_, d) = self.dir_raw(p, start)?; let mut out = Vec::new(); let mut lfn: Vec<[u8; 32]> = Vec::new();
        for e in d.chunks_exact(32) {
            if e[0] == 0 { break; } if e[0] == 0xE5 { lfn.clear(); continue; }
            if e[11] == 0x0F { lfn.push(e.try_into().map_err(|_| FatError::Corrupt)?); continue; }
            if e[11] & 0x08 != 0 { lfn.clear(); continue; }
            let short: [u8; 11] = e[..11].try_into().map_err(|_| FatError::Corrupt)?;
            let name = if lfn.is_empty() { short_display(&short) } else {
                decode_lfn_entries(&lfn, &short).unwrap_or_else(|_| short_display(&short))
            };
            lfn.clear();
            let first = (if self.bits==32 { (u16::from_le_bytes([e[20], e[21]]) as u32) << 16 } else {0}) | u16::from_le_bytes([e[26], e[27]]) as u32;
            out.push((name, e[11] & 0x10 != 0, first, u32::from_le_bytes(e[28..32].try_into().unwrap())));
        }
        Ok(out)
    }
    /// Enumerate a directory using current on-disk metadata.
    pub fn directory_entries(&self, p: &mut dyn Part, path: &str) -> Result<Vec<(String, bool, usize)>, FatError> {
        let (dir, first, _) = self.lookup(p, path)?;
        if !dir || (first < 2 && !(first==0 && self.bits!=32 && path.is_empty())) { return Err(FatError::Corrupt); }
        Ok(self.list(p, first)?.into_iter().filter(|(name, _, _, _)|
            !name.is_empty() && name != "." && name != ".." && !name.contains('/') && !name.contains('\\') && !name.contains('\0'))
            .map(|(name, dir, _, size)| (name, dir, size as usize)).collect())
    }
    /// Walk `path` like "EFI/BOOT/BOOTX64.EFI" (case-insensitive).
    pub fn lookup(&self, p: &mut dyn Part, path: &str) -> Result<(bool, u32, u32), FatError> {
        let mut cur = (true, self.root, 0u32);
        for (index, comp) in path.split(['/', '\\']).filter(|s| !s.is_empty()).enumerate() {
            if !cur.0 { return Err(FatError::NotFound); }
            let dir = cur.1; if dir<2 && !(dir==0 && self.bits!=32 && index==0) { return Err(FatError::Corrupt); }
            let e = self.list(p, dir)?.into_iter().find(|e| e.0.eq_ignore_ascii_case(comp)).ok_or(FatError::NotFound)?;
            cur = (e.1, e.2, e.3);
        }
        Ok(cur)
    }
    pub fn read_file(&self, p: &mut dyn Part, path: &str, max: usize) -> Result<Vec<u8>, FatError> {
        let (dir, first, size) = self.lookup(p, path)?; if dir { return Err(FatError::NotFound); }
        if size as usize > max { return Err(FatError::TooLarge); }
        let mut out = Vec::with_capacity(size as usize);
        for c in self.chain(p, first)? { if out.len() >= size as usize { break; } out.extend(rd(p, self.clba(c), self.spc as usize)?); }
        if out.len() < size as usize { return Err(FatError::Corrupt); }
        out.truncate(size as usize); Ok(out)
    }
    /// Bounded preview: validate the chain prefix and never allocate the entire file.
    pub fn read_prefix(&self, p: &mut dyn Part, path: &str, max: usize) -> Result<Vec<u8>, FatError> {
        let (dir, mut c, size) = self.lookup(p,path)?;
        if dir { return Err(FatError::NotFound); }
        let target=(size as usize).min(max);
        let mut out=Vec::new(); let mut seen=Vec::new();
        while out.len()<target {
            if c<2 || c>=self.clusters+2 || seen.contains(&c) { return Err(FatError::Corrupt); }
            seen.push(c);
            let n=(target-out.len()).min(self.cbytes());
            let b=rd(p,self.clba(c),n.div_ceil(512))?;
            out.extend_from_slice(&b[..n]);
            if out.len()<target { c=self.get(p,c)?; }
        }
        Ok(out)
    }
    /// Open a bounded-memory sequential reader. Validate each link before use.
    pub fn stream(&self, p: &mut dyn Part, path: &str) -> Result<FileStream, FatError> {
        let (dir, first, size) = self.lookup(p, path)?;
        if dir { return Err(FatError::NotFound); }
        if size == 0 && first != 0 { return Err(FatError::Corrupt); }
        // Reject impossible logical sizes before returning any file bytes.
        if size as u64 > self.clusters as u64 * self.cbytes() as u64 { return Err(FatError::Corrupt); }
        Ok(FileStream { cluster: first, offset: 0, remaining: size as usize, size: size as usize })
    }
    /// Advance a newly opened stream using only allocation metadata.
    /// Keep a small, per-call FAT window so fragmented chains and FAT12
    /// entries crossing sector boundaries work without caching stale media.
    pub fn stream_position(&self, p: &mut dyn Part, stream: &mut FileStream, pos: usize) -> Result<(), FatError> {
        if pos >= stream.size || stream.remaining != stream.size { return Err(FatError::Corrupt); }
        let mut cluster = stream.cluster;
        let mut start = 0u64;
        let mut window = Vec::new();
        let width = if self.bits == 32 { 4 } else { 2 };
        for _ in 0..pos / self.cbytes() {
            if cluster < 2 || cluster >= self.clusters + 2 { return Err(FatError::Corrupt); }
            let byte = cluster as u64 * self.bits as u64 / 8;
            if byte < start || byte + width > start + window.len() as u64 {
                let sector = byte / 512;
                if sector >= self.fat_size { return Err(FatError::Corrupt); }
                start = sector * 512;
                let count = (self.fat_size - sector).min(8) as usize;
                window = rd(p, self.reserved + self.active*self.fat_size + sector, count)?;
                if byte + width > start + window.len() as u64 { return Err(FatError::Corrupt); }
            }
            cluster = self.decode_entry(cluster, &window, (byte-start) as usize);
        }
        if cluster < 2 || cluster >= self.clusters + 2 { return Err(FatError::Corrupt); }
        stream.cluster = cluster;
        stream.offset = pos % self.cbytes();
        stream.remaining = stream.size - pos;
        Ok(())
    }

    pub fn stream_next(&self, p: &mut dyn Part, stream: &mut FileStream, max: usize) -> Result<Vec<u8>, FatError> {
        let mut out = Vec::new();
        // Work on a local cursor: an I/O failure must not silently skip bytes on retry.
        let mut next = FileStream { cluster: stream.cluster, offset: stream.offset, remaining: stream.remaining, size: stream.size };
        let target = next.remaining.min(max).min(65536);
        while out.len() < target {
            let c = next.cluster;
            if c < 2 || c >= self.clusters + 2 { return Err(FatError::Corrupt); }
            let n = (target - out.len()).min(self.cbytes() - next.offset);
            let within = next.offset % 512;
            let b = rd(p, self.clba(c) + (next.offset / 512) as u64, (within+n).div_ceil(512))?;
            out.extend_from_slice(&b[within..within+n]);
            next.offset += n;
            next.remaining -= n;
            if next.remaining == 0 {
                // A deterministic cyclic chain cannot terminate at EOC.
                if self.get(p,c)? < 0x0FFF_FFF8 { return Err(FatError::Corrupt); }
            } else if next.offset == self.cbytes() {
                next.cluster = self.get(p,c)?;
                next.offset = 0;
            }
        }
        *stream = next;
        Ok(out)
    }
    /// Rewrites an existing file of exactly `data.len()` bytes in place (same clusters, no metadata change),
    /// then reads it back. Used for the fixed-size A/B slot state shared with the loader.
    pub fn overwrite_in_place(&self, p: &mut dyn Part, path: &str, data: &[u8]) -> Result<(), FatError> {
        if self.bits!=32 || !self.mirrored { return Err(FatError::NotFat32); }
        let (dir, first, size) = self.lookup(p, path)?; if dir || size as usize != data.len() || data.is_empty() { return Err(FatError::NotFound); }
        let cb = self.cbytes(); let ch = self.chain(p, first)?; if ch.len() < data.len().div_ceil(cb) { return Err(FatError::Corrupt); }
        for (i, part) in data.chunks(cb).enumerate() {
            let sectors = part.len().div_ceil(512); let mut b = rd(p, self.clba(ch[i]), sectors)?; b[..part.len()].copy_from_slice(part);
            if !p.write(self.clba(ch[i]), &b) { return Err(FatError::Io); }
        }
        if !p.flush() { return Err(FatError::Io); }
        if self.read_file(p, path, data.len())? != data { return Err(FatError::Corrupt); }
        Ok(())
    }
    fn free_clusters(&self, p: &mut dyn Part, need: usize) -> Result<Vec<u32>, FatError> {
        if need == 0 { return Ok(Vec::new()); }
        let mut out = Vec::new();
        if self.bits != 32 {
            for c in 2..self.clusters+2 { if self.get(p,c)? == 0 { out.push(c); if out.len()==need { return Ok(out); } } }
            return Err(FatError::NoSpace);
        }
        let per = 128u64; let n = (self.clusters as u64 + 2).div_ceil(per);
        for s in 0..n { let b = rd(p, self.reserved + s, 1)?; for i in 0..per { let c = (s * per + i) as u32; if c < 2 || c >= self.clusters + 2 { continue; } if u32::from_le_bytes(b[i as usize * 4..i as usize * 4 + 4].try_into().unwrap()) & 0x0FFF_FFFF == 0 { out.push(c); if out.len() == need { return Ok(out); } } } }
        Err(FatError::NoSpace)
    }
}

fn find_directory_slots(raw: &[u8], need: usize) -> Option<Vec<usize>> {
    let total = raw.len() / 32;
    if need == 0 || need > total { return None; }
    if let Some(end) = raw.chunks_exact(32).position(|entry| entry[0] == 0) {
        if end + need <= total {
            return Some((end..end + need).collect());
        }
    }
    let end = raw.chunks_exact(32).position(|entry| entry[0] == 0).unwrap_or(total);
    for start in 0..end {
        let finish = start.checked_add(need)?;
        if finish <= end
            && (start == 0 || raw[(start - 1) * 32] == 0xE5 || raw[(start - 1) * 32 + 11] != 0x0F)
            && raw[start * 32..finish * 32].chunks_exact(32).all(|entry| entry[0] == 0xE5)
        {
            return Some((start..finish).collect());
        }
    }
    None
}

// Grow a non-root legacy directory by one zeroed cluster. The fixed root
// cannot grow. Validate ownership before modifying the existing chain.
fn grow_legacy_directory(p: &mut dyn Part, v: &Vol, pc: u32, ch: &mut Vec<u32>, raw: &mut Vec<u8>) -> Result<(),FatError> {
    if pc == 0 || ch.is_empty() || ch.len() >= 4096 { return Err(FatError::NoDirSlot); }
    if raw.chunks_exact(32).last().is_some_and(|e| e[0]!=0xe5 && e[11]==0x0f) { return Err(FatError::Corrupt); }
    // Find the unique parent entry through the directory's dotdot pointer.
    if raw.len()<64 || &raw[..11]!=b".          " || &raw[32..43]!=b"..         " || u16::from_le_bytes([raw[26],raw[27]]) as u32 != pc { return Err(FatError::Corrupt); }
    let parent=u16::from_le_bytes([raw[58],raw[59]]) as u32;
    if parent==pc { return Err(FatError::Corrupt); }
    let (pch,pr)=v.dir_raw(p,parent)?;
    let mut owner=None;
    for (i,e) in pr.chunks_exact(32).take_while(|e|e[0]!=0).enumerate() {
        if e[0]!=0xe5 && e[11]&0x18==0x10 && &e[..11]!=b".          " && &e[..11]!=b"..         " && u16::from_le_bytes([e[26],e[27]]) as u32==pc {
            if owner.is_some() { return Err(FatError::Corrupt); }
            owner=Some((v.slot_lba(&pch,i)?,i*32%512));
        }
    }
    exclusive_chain(p,v,owner.ok_or(FatError::Corrupt)?,ch)?;
    let last=*ch.last().ok_or(FatError::Corrupt)?;
    let fresh=v.free_clusters(p,1)?[0];
    let fat=mutation_fat(p,v,&[(last,EOC,fresh),(fresh,0,EOC)])?;
    if !p.write(v.clba(fresh),&vec![0;v.cbytes()]) || !p.flush() { return Err(FatError::Io); }
    commit_fat(p,v,&fat)?;
    ch.push(fresh); raw.resize(raw.len()+v.cbytes(),0);
    Ok(())
}

fn writable_directory_slots(p: &mut dyn Part, v: &Vol, pc: u32, ch: &mut Vec<u32>, raw: &mut Vec<u8>, need: usize) -> Result<Vec<usize>,FatError> {
    loop {
        if let Some(slots) = find_directory_slots(raw, need) { return Ok(slots); }
        if v.bits == 32 { return Err(FatError::NoDirSlot); }
        grow_legacy_directory(p, v, pc, ch, raw)?;
    }
}

fn write_directory_entry(p: &mut dyn Part, v: &Vol, ch: &[u32], raw: &mut [u8], index: usize, entry: &[u8; 32]) -> Result<(),FatError> {
    let lba = v.slot_lba(ch, index)?;
    let offset = index * 32 % 512;
    let mut sector = rd(p, lba, 1)?;
    if sector[offset..offset + 32] != raw[index * 32..index * 32 + 32] { return Err(FatError::Corrupt); }
    sector[offset..offset + 32].copy_from_slice(entry);
    if !p.write(lba, &sector) || !p.flush() { return Err(FatError::Io); }
    if rd(p, lba, 1)? != sector { return Err(FatError::Corrupt); }
    raw[index * 32..index * 32 + 32].copy_from_slice(entry);
    Ok(())
}

fn lfn_before(raw: &[u8], index: usize, alias: &[u8; 11]) -> Result<(usize, Vec<[u8; 32]>),FatError> {
    let mut start = index;
    while start > 0 {
        let entry = &raw[(start - 1) * 32..start * 32];
        if entry[0] == 0xE5 || entry[11] != 0x0F { break; }
        start -= 1;
        if index - start > 20 { return Err(FatError::Corrupt); }
    }
    let entries: Vec<[u8; 32]> = raw[start * 32..index * 32].chunks_exact(32)
        .map(|entry| entry.try_into().map_err(|_| FatError::Corrupt))
        .collect::<Result<_, _>>()?;
    if !entries.is_empty() { decode_lfn_entries(&entries, alias)?; }
    Ok((start, entries))
}

/// Create a file in an existing directory. Caller must hold
/// exclusive volume access. Existing files are never replaced. A failed
/// commit may leave orphan clusters requiring offline filesystem repair.
pub fn create_file(p: &mut dyn Part, v: &Vol, parent: &str, name: &str, data: &[u8]) -> Result<(), FatError> {
    if v.bits != 32 && !v.legacy_write { return Err(FatError::NotFat32); }
    if !v.clean(p)? { return Err(FatError::Dirty); }
    if data.len() > u32::MAX as usize { return Err(FatError::TooLarge); }
    let (is_dir, pc, _) = v.lookup(p, parent)?;
    if !is_dir { return Err(FatError::NotFound); }
    let pc = if pc == 0 { v.root } else { pc };
    if v.list(p, pc)?.iter().any(|e| e.0.eq_ignore_ascii_case(name)) { return Err(FatError::Exists); }
    let (mut chain, mut raw) = v.dir_raw(p, pc)?;
    let (alias, lfn) = make_name_entries(name, &raw, None)?;
    let slots = writable_directory_slots(p, v, pc, &mut chain, &mut raw, lfn.len() + 1)?;
    let short_slot = *slots.last().ok_or(FatError::Corrupt)?;
    let first_end = raw.chunks_exact(32).position(|entry| entry[0] == 0);
    if first_end == Some(slots[0]) {
        let marker = short_slot + 1;
        if marker < raw.len() / 32 {
            write_directory_entry(p, v, &chain, &mut raw, marker, &[0; 32])?;
        }
    }
    let cb = v.cbytes();
    let clusters = v.free_clusters(p, data.len().div_ceil(cb))?;
    // Validate all affected FAT sectors before any writes.
    let changes: Vec<_> = clusters.iter().enumerate().map(|(i,&c)|(c,0,clusters.get(i+1).copied().unwrap_or(EOC))).collect();
    let sectors = mutation_fat(p,v,&changes)?;
    for (&c, chunk) in clusters.iter().zip(data.chunks(cb)) {
        let mut b = vec![0;cb]; b[..chunk.len()].copy_from_slice(chunk);
        if !p.write(v.clba(c),&b) { return Err(FatError::Io); }
    }
    if !p.flush() { return Err(FatError::Io); }
    // Invalidate advisory free-space hints before allocating clusters.
    if v.bits == 32 && !clusters.is_empty() && v.fsinfo >= 1 && v.fsinfo < v.reserved {
        let mut f = rd(p,v.fsinfo,1)?;
        if &f[..4] == b"RRaA" && &f[484..488] == b"rrAa" {
            f[488..496].fill(0xFF);
            if !p.write(v.fsinfo,&f) || !p.flush() { return Err(FatError::Io); }
        }
    }
    for (sec,b) in sectors { for f in 0..v.fats { if !p.write(v.reserved+f*v.fat_size+sec,&b) { return Err(FatError::Io); } } }
    if !p.flush() { return Err(FatError::Io); }
    for (slot, entry) in slots.iter().copied().zip(lfn.iter()) {
        write_directory_entry(p, v, &chain, &mut raw, slot, entry)?;
    }
    let entry = dirent(&alias,0x20,clusters.first().copied().unwrap_or(0),data.len() as u32);
    write_directory_entry(p, v, &chain, &mut raw, short_slot, &entry)?;
    Ok(())
}


struct MutationEntry {
    lba: u64,
    offset: usize,
    sector: Vec<u8>,
    chain: Vec<u32>,
    index: usize,
    lfn_start: usize,
    is_dir: bool,
    name: String,
}

/// Locate a file by its validated long name or its short alias.
fn mutation_entry(p: &mut dyn Part, v: &Vol, parent: &str, name: &str) -> Result<MutationEntry, FatError> {
    if v.bits != 32 && !v.legacy_write { return Err(FatError::NotFat32); }
    if !v.clean(p)? { return Err(FatError::Dirty); }
    if parent.split(['/', '\\']).any(|x| x == "." || x == "..") { return Err(FatError::BadName); }
    let (dir, pc, _) = v.lookup(p,parent)?;
    if !dir { return Err(FatError::NotFound); }
    let (ch, raw) = v.dir_raw(p,pc)?;
    for (i,e) in raw.chunks_exact(32).enumerate() {
        if e[0] == 0 { break; }
        if e[0] == 0xE5 || e[11] == 0x0F || e[11] & 0x08 != 0 { continue; }
        let alias: [u8; 11] = e[..11].try_into().map_err(|_| FatError::Corrupt)?;
        let short_match = short_display(&alias).eq_ignore_ascii_case(name);
        let (lfn_start, lfn) = match lfn_before(&raw, i, &alias) {
            Ok(group) => group,
            Err(error) if short_match => return Err(error),
            Err(_) => continue,
        };
        let display_name = if lfn.is_empty() {
            short_display(&alias)
        } else {
            decode_lfn_entries(&lfn, &alias)?
        };
        let long_match = !lfn.is_empty() && display_name.eq_ignore_ascii_case(name);
        if !short_match && !long_match { continue; }
        if e[11] & 0x09 != 0 { return Err(FatError::BadName); }
        let is_dir = e[11] & 0x10 != 0;
        let first = (if v.bits == 32 { (u16::from_le_bytes([e[20],e[21]]) as u32)<<16 } else {0}) | u16::from_le_bytes([e[26],e[27]]) as u32;
        let size = u32::from_le_bytes(e[28..32].try_into().unwrap()) as usize;
        let chain = v.chain(p,first)?;
        if is_dir {
            if first < 2 || chain.is_empty() { return Err(FatError::Corrupt); }
        } else if chain.len() != size.div_ceil(v.cbytes()) {
            return Err(FatError::Corrupt);
        }
        let lba = v.slot_lba(&ch,i)?;
        let offset = i*32%512;
        let sector = rd(p,lba,1)?;
        if &sector[offset..offset+32] != e { return Err(FatError::Corrupt); }
        return Ok(MutationEntry { lba, offset, sector, chain, index: i, lfn_start, is_dir, name: display_name });
    }
    Err(FatError::NotFound)
}

// Validate that no other reachable directory entry owns any target cluster.
fn exclusive_chain(p: &mut dyn Part, v: &Vol, target: (u64,usize), old: &[u32]) -> Result<(),FatError> {
    use alloc::collections::BTreeSet;
    let wanted: BTreeSet<u32> = old.iter().copied().collect();
    let mut seen = BTreeSet::new();
    let mut dirs = vec![v.root];
    while let Some(c) = dirs.pop() {
        if !seen.insert(c) { return Err(FatError::Corrupt); }
        let (ch,raw) = v.dir_raw(p,c)?;
        if ch.iter().any(|x| wanted.contains(x)) { return Err(FatError::Corrupt); }
        for (i,e) in raw.chunks_exact(32).enumerate() {
            if e[0] == 0 { break; }
            if e[0] == 0xE5 || e[11] & 8 != 0 || &e[..11] == b".          " || &e[..11] == b"..         " { continue; }
            if (v.slot_lba(&ch,i)?,i*32%512) == target { continue; }
            let first = (if v.bits == 32 { (u16::from_le_bytes([e[20],e[21]]) as u32)<<16 } else {0}) | u16::from_le_bytes([e[26],e[27]]) as u32;
            if e[11]&16 != 0 { if first < 2 { return Err(FatError::Corrupt); } dirs.push(first); }
            else if v.chain(p,first)?.iter().any(|x| wanted.contains(x)) { return Err(FatError::Corrupt); }
        }
    }
    Ok(())
}

// Build sector images without writing; check all mirrors and expected links.
fn mutation_fat(p: &mut dyn Part,v: &Vol, changes: &[(u32,u32,u32)]) -> Result<Vec<(u64,Vec<u8>)>,FatError> {
    if v.bits != 32 {
        let n = ((v.clusters as u64 + 2)*v.bits as u64).div_ceil(4096) as usize;
        let original = rd(p,v.reserved,n)?;
        for f in 1..v.fats { if rd(p,v.reserved+f*v.fat_size,n)? != original { return Err(FatError::Corrupt); } }
        let mut table = original.clone();
        let mask = if v.bits == 12 {0xfff} else {0xffff};
        for &(c,expected,next) in changes {
            if c < 2 || c >= v.clusters+2 || v.get(p,c)? != expected { return Err(FatError::Corrupt); }
            let o = c as usize * v.bits as usize / 8;
            let raw = u16::from_le_bytes([table[o],table[o+1]]);
            if next != EOC && next > mask as u32 { return Err(FatError::Corrupt); }
            let value = if next == EOC {mask} else {next as u16};
            if value > mask { return Err(FatError::Corrupt); }
            let packed = if v.bits == 16 {value} else if c & 1 == 0 {(raw & 0xf000)|value} else {(raw & 0x000f)|(value<<4)};
            table[o..o+2].copy_from_slice(&packed.to_le_bytes());
        }
        return Ok(table.chunks_exact(512).zip(original.chunks_exact(512)).enumerate().filter(|(_, (a,b))| a != b).map(|(i,(a,_))|(i as u64,a.to_vec())).collect());
    }
    let mut changes = changes.to_vec(); changes.sort_by_key(|x| x.0);
    let mut out: Vec<(u64,Vec<u8>)> = Vec::new();
    for (c,expected,next) in changes {
        let sec = c as u64/128;
        if out.last().map(|x| x.0) != Some(sec) {
            let b = rd(p,v.reserved+sec,1)?;
            for f in 1..v.fats { if rd(p,v.reserved+f*v.fat_size+sec,1)? != b { return Err(FatError::Corrupt); } }
            out.push((sec,b));
        }
        let b = &mut out.last_mut().unwrap().1;
        let o = c as usize%128*4;
        let x = u32::from_le_bytes(b[o..o+4].try_into().unwrap());
        if x&0x0FFF_FFFF != expected { return Err(FatError::Corrupt); }
        b[o..o+4].copy_from_slice(&((x&0xF000_0000)|next).to_le_bytes());
    }
    Ok(out)
}
fn commit_fat(p: &mut dyn Part,v: &Vol,sectors: &[(u64,Vec<u8>)]) -> Result<(),FatError> {
    for (sec,b) in sectors { for f in 0..v.fats { if !p.write(v.reserved+f*v.fat_size+*sec,b) { return Err(FatError::Io); } } }
    if !p.flush() { return Err(FatError::Io); } Ok(())
}

fn rename_entry_name(p: &mut dyn Part, v: &Vol, parent: &str, new: &str, source: MutationEntry) -> Result<(), FatError> {
    let (dir, cluster, _) = v.lookup(p, parent)?;
    if !dir { return Err(FatError::NotFound); }
    let (chain, mut raw) = v.dir_raw(p, cluster)?;
    let old_name = source.name.clone();
    if old_name.eq_ignore_ascii_case(new) && old_name == new { return Ok(()); }
    if v.list(p, cluster)?.iter().any(|e| e.0.eq_ignore_ascii_case(new) && !e.0.eq_ignore_ascii_case(&old_name)) {
        return Err(FatError::Exists);
    }
    exclusive_chain(p, v, (source.lba, source.offset), &source.chain)?;
    let (alias, lfn) = make_name_entries(new, &raw, Some(source.index))?;
    if lfn.len() > source.index { return Err(FatError::NoDirSlot); }
    let new_start = source.index - lfn.len();
    if new_start < source.lfn_start
        && raw[new_start * 32..source.lfn_start * 32].chunks_exact(32).any(|entry| entry[0] != 0xE5)
    {
        return Err(FatError::NoDirSlot);
    }
    for (offset, entry) in lfn.iter().enumerate() {
        write_directory_entry(p, v, &chain, &mut raw, new_start + offset, entry)?;
    }
    let mut entry: [u8; 32] = raw[source.index * 32..source.index * 32 + 32]
        .try_into().map_err(|_| FatError::Corrupt)?;
    entry[..11].copy_from_slice(&alias);
    entry[12] &= !0x18;
    write_directory_entry(p, v, &chain, &mut raw, source.index, &entry)?;
    for index in source.lfn_start..source.index {
        if index < new_start {
            let mut deleted: [u8; 32] = raw[index * 32..index * 32 + 32]
                .try_into().map_err(|_| FatError::Corrupt)?;
            deleted[0] = 0xE5;
            write_directory_entry(p, v, &chain, &mut raw, index, &deleted)?;
        }
    }
    Ok(())
}

/// Rename a regular file in its existing directory. New VFAT name entries are
/// written before the short entry so a partial update falls back to its alias.
pub fn rename_file(p: &mut dyn Part, v: &Vol, parent: &str, old: &str, new: &str) -> Result<(), FatError> {
    let source = mutation_entry(p, v, parent, old)?;
    if source.is_dir { return Err(FatError::BadName); }
    rename_entry_name(p, v, parent, new, source)
}

fn rename_directory(
    p: &mut dyn Part,
    v: &Vol,
    parent: &str,
    old: &str,
    new: &str,
    require_empty: bool,
) -> Result<(), FatError> {
    let source = mutation_entry(p, v, parent, old)?;
    if !source.is_dir { return Err(FatError::BadName); }
    let (dir, parent_cluster, _) = v.lookup(p, parent)?;
    if !dir { return Err(FatError::NotFound); }
    let parent_cluster = if parent_cluster == v.root { 0 } else { parent_cluster };
    let raw_entry = &source.sector[source.offset..source.offset + 32];
    let first = (if v.bits == 32 {
        (u16::from_le_bytes([raw_entry[20], raw_entry[21]]) as u32) << 16
    } else { 0 }) | u16::from_le_bytes([raw_entry[26], raw_entry[27]]) as u32;
    let (_, contents) = v.dir_raw(p, first)?;
    if contents.len() < 64
        || &contents[..11] != b".          "
        || contents[11] != 0x10
        || (if v.bits == 32 {
            (u16::from_le_bytes([contents[20], contents[21]]) as u32) << 16
        } else { 0 }) | u16::from_le_bytes([contents[26], contents[27]]) as u32 != first
        || &contents[32..43] != b"..         "
        || contents[43] != 0x10
        || (if v.bits == 32 {
            (u16::from_le_bytes([contents[52], contents[53]]) as u32) << 16
        } else { 0 }) | u16::from_le_bytes([contents[58], contents[59]]) as u32 != parent_cluster
    {
        return Err(FatError::Corrupt);
    }
    if require_empty
        && contents[64..]
            .chunks_exact(32)
            .take_while(|entry| entry[0] != 0)
            .any(|entry| entry[0] != 0xE5)
    {
        return Err(FatError::Exists);
    }
    rename_entry_name(p, v, parent, new, source)
}

fn rename_empty_directory(p: &mut dyn Part, v: &Vol, parent: &str, old: &str, new: &str) -> Result<(), FatError> {
    rename_directory(p, v, parent, old, new, true)
}

/// Rename an empty FAT32 directory without moving or reallocating its cluster.
pub fn rename_dir(p: &mut dyn Part, v: &Vol, parent: &str, old: &str, new: &str) -> Result<(), FatError> {
    if v.bits != 32 || !v.clean(p)? { return Err(FatError::Dirty); }
    rename_empty_directory(p, v, parent, old, new)
}

/// Delete an empty FAT32 directory. Its cluster chain is released only after
/// the directory entry has been tombstoned and flushed.
pub fn delete_dir(p: &mut dyn Part, v: &Vol, parent: &str, name: &str) -> Result<(), FatError> {
    if v.bits != 32 || !v.clean(p)? { return Err(FatError::Dirty); }
    delete_empty_directory(p, v, parent, name)
}

fn delete_empty_directory(p: &mut dyn Part, v: &Vol, parent: &str, name: &str) -> Result<(), FatError> {
    let target = mutation_entry(p, v, parent, name)?;
    if !target.is_dir { return Err(FatError::BadName); }
    let (parent_is_dir, parent_cluster, _) = v.lookup(p, parent)?;
    if !parent_is_dir { return Err(FatError::NotFound); }
    let parent_cluster = if parent_cluster == v.root { 0 } else { parent_cluster };
    let raw_entry = &target.sector[target.offset..target.offset + 32];
    let first = (if v.bits == 32 {
        (u16::from_le_bytes([raw_entry[20], raw_entry[21]]) as u32) << 16
    } else { 0 }) | u16::from_le_bytes([raw_entry[26], raw_entry[27]]) as u32;
    if first < 2 || first == parent_cluster { return Err(FatError::Corrupt); }
    let (_, contents) = v.dir_raw(p, first)?;
    if contents.len() < 64
        || &contents[..11] != b".          "
        || contents[11] != 0x10
        || (if v.bits == 32 {
            (u16::from_le_bytes([contents[20], contents[21]]) as u32) << 16
        } else { 0 }) | u16::from_le_bytes([contents[26], contents[27]]) as u32 != first
        || &contents[32..43] != b"..         "
        || contents[43] != 0x10
        || (if v.bits == 32 {
            (u16::from_le_bytes([contents[52], contents[53]]) as u32) << 16
        } else { 0 }) | u16::from_le_bytes([contents[58], contents[59]]) as u32 != parent_cluster
    {
        return Err(FatError::Corrupt);
    }
    if contents[64..].chunks_exact(32).take_while(|entry| entry[0] != 0)
        .any(|entry| entry[0] != 0xE5) {
        return Err(FatError::Exists);
    }
    let release: Vec<(u32, u32, u32)> = target.chain.iter()
        .map(|&cluster| Ok((cluster, v.get(p, cluster)?, 0)))
        .collect::<Result<_, FatError>>()?;
    let sectors = mutation_fat(p, v, &release)?;
    let mut short = target.sector.clone();
    short[target.offset] = 0xE5;
    if !p.write(target.lba, &short) || !p.flush() { return Err(FatError::Io); }
    if rd(p, target.lba, 1)? != short { return Err(FatError::Corrupt); }

    let (is_dir, parent_cluster, _) = v.lookup(p, parent)?;
    if !is_dir { return Err(FatError::NotFound); }
    let (chain, mut raw) = v.dir_raw(p, parent_cluster)?;
    for index in target.lfn_start..target.index {
        let mut entry: [u8; 32] = raw[index * 32..index * 32 + 32]
            .try_into().map_err(|_| FatError::Corrupt)?;
        if entry[0] != 0xE5 {
            entry[0] = 0xE5;
            write_directory_entry(p, v, &chain, &mut raw, index, &entry)?;
        }
    }
    commit_fat(p, v, &sectors)
}

/// Replace or delete a short-name file on an exclusively held, checked volume.
/// Replacement uses fresh clusters; deletion commits the tombstone before freeing.
/// On any I/O failure stop using the volume and run offline repair before retrying.
fn mutate_file(p: &mut dyn Part,v: &Vol,parent: &str,name: &str,data: Option<&[u8]>) -> Result<(),FatError> {
    if data.is_some_and(|d| d.len()>u32::MAX as usize) { return Err(FatError::TooLarge); }
    let target = mutation_entry(p,v,parent,name)?;
    let (lba,o,mut entry,old) = (target.lba,target.offset,target.sector,target.chain);
    exclusive_chain(p,v,(lba,o),&old)?;
    let bytes = data.unwrap_or(&[]);
    let fresh = v.free_clusters(p,bytes.len().div_ceil(v.cbytes()))?;
    let alloc: Vec<_> = fresh.iter().enumerate().map(|(i,&c)|(c,0,fresh.get(i+1).copied().unwrap_or(EOC))).collect();
    let mut release = Vec::new();
    for &c in &old { release.push((c,v.get(p,c)?,0)); }
    let a = mutation_fat(p,v,&alloc)?;
    // Preflight release mirrors now; rebuild after allocation because sectors can overlap.
    mutation_fat(p,v,&release)?;
    if v.bits == 32 && v.fsinfo >= 1 && v.fsinfo < v.reserved {
        let mut f = rd(p,v.fsinfo,1)?;
        if &f[..4]==b"RRaA" && &f[484..488]==b"rrAa" {
            f[488..496].fill(0xFF);
            if !p.write(v.fsinfo,&f) || !p.flush() { return Err(FatError::Io); }
        }
    }
    for (&c,chunk) in fresh.iter().zip(bytes.chunks(v.cbytes())) {
        let mut b = vec![0;v.cbytes()]; b[..chunk.len()].copy_from_slice(chunk);
        if !p.write(v.clba(c),&b) { return Err(FatError::Io); }
    }
    if !p.flush() { return Err(FatError::Io); }
    commit_fat(p,v,&a)?;
    if data.is_some() {
        let first = fresh.first().copied().unwrap_or(0);
        entry[o+11] |= 0x20;
        entry[o+20..o+22].copy_from_slice(&((first>>16) as u16).to_le_bytes());
        entry[o+26..o+28].copy_from_slice(&(first as u16).to_le_bytes());
        entry[o+28..o+32].copy_from_slice(&(bytes.len() as u32).to_le_bytes());
    } else { entry[o]=0xE5; }
    if !p.write(lba,&entry) || !p.flush() { return Err(FatError::Io); }
    if rd(p,lba,1)? != entry { return Err(FatError::Corrupt); }
    if data.is_none() {
        let (is_dir, pc, _) = v.lookup(p, parent)?;
        if !is_dir { return Err(FatError::NotFound); }
        let (dir_chain, mut dir_raw) = v.dir_raw(p, pc)?;
        for index in target.lfn_start..target.index {
            let mut lfn_entry: [u8; 32] = dir_raw[index * 32..index * 32 + 32]
                .try_into().map_err(|_| FatError::Corrupt)?;
            if lfn_entry[0] != 0xE5 {
                lfn_entry[0] = 0xE5;
                write_directory_entry(p, v, &dir_chain, &mut dir_raw, index, &lfn_entry)?;
            }
        }
    }
    let r = mutation_fat(p,v,&release)?;
    commit_fat(p,v,&r)
}
pub fn replace_file(p: &mut dyn Part,v: &Vol,parent: &str,name: &str,data: &[u8]) -> Result<(),FatError> { mutate_file(p,v,parent,name,Some(data)) }
pub fn delete_file(p: &mut dyn Part,v: &Vol,parent: &str,name: &str) -> Result<(),FatError> { mutate_file(p,v,parent,name,None) }

/// Valid upper-case 8.3 name -> 11-byte directory name.
/// Append with an explicit caller-supplied memory budget. Exclusive access required.
pub fn append_file(p: &mut dyn Part, v: &Vol, parent: &str, name: &str, tail: &[u8], max: usize) -> Result<(), FatError> {
    let entry = mutation_entry(p, v, parent, name)?;
    let size = u32::from_le_bytes(entry.sector[entry.offset+28..entry.offset+32].try_into().unwrap()) as usize;
    let total = size.checked_add(tail.len()).ok_or(FatError::TooLarge)?;
    if total > max || total > u32::MAX as usize { return Err(FatError::TooLarge); }
    if tail.is_empty() { return Ok(()); }
    let path = alloc::format!("{}/{}", parent, name);
    let mut bytes = v.read_file(p, &path, max)?;
    bytes.try_reserve(tail.len()).map_err(|_| FatError::TooLarge)?;
    bytes.extend_from_slice(tail);
    replace_file(p, v, parent, name, &bytes)
}
/// Bounded random-access write using the existing copy-on-replace engine.
/// Exclusive volume access is required. Gaps are zero-filled; no sparse
/// allocation is implied. On commit failure the volume requires offline repair.
pub fn write_at(p: &mut dyn Part, v: &Vol, parent: &str, name: &str, offset: usize, data: &[u8], max: usize) -> Result<(), FatError> {
    let entry = mutation_entry(p, v, parent, name)?;
    let size = u32::from_le_bytes(entry.sector[entry.offset+28..entry.offset+32].try_into().unwrap()) as usize;
    if data.is_empty() { return Ok(()); }
    let end = offset.checked_add(data.len()).ok_or(FatError::TooLarge)?;
    let total = size.max(end);
    if total > max || total > u32::MAX as usize { return Err(FatError::TooLarge); }
    let path = alloc::format!("{}/{}", parent, name);
    let mut bytes = v.read_file(p, &path, max)?;
    bytes.try_reserve(total.saturating_sub(size)).map_err(|_| FatError::TooLarge)?;
    bytes.resize(total, 0);
    bytes[offset..end].copy_from_slice(data);
    replace_file(p, v, parent, name, &bytes)
}
/// Resize a regular file; newly exposed bytes are zero-filled.
pub fn truncate_file(p: &mut dyn Part, v: &Vol, parent: &str, name: &str, len: usize, max: usize) -> Result<(), FatError> {
    let entry = mutation_entry(p, v, parent, name)?;
    let size = u32::from_le_bytes(entry.sector[entry.offset+28..entry.offset+32].try_into().unwrap()) as usize;
    if len.max(size) > max || len > u32::MAX as usize { return Err(FatError::TooLarge); }
    if len == size { return Ok(()); }
    if len == 0 { return replace_file(p, v, parent, name, &[]); }
    let path = alloc::format!("{}/{}", parent, name);
    let mut bytes = v.read_file(p, &path, max)?;
    bytes.try_reserve(len.saturating_sub(size)).map_err(|_| FatError::TooLarge)?;
    bytes.resize(len, 0);
    replace_file(p, v, parent, name, &bytes)
}

pub fn short_name(n: &str) -> Result<[u8; 11], FatError> {
    let (b, x) = match n.split_once('.') { Some((b, x)) => (b, x), None => (n, "") };
    let ok = |s: &str, max: usize| !s.is_empty() && s.len() <= max && s.bytes().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'_' || c == b'-');
    if !ok(b, 8) || !(x.is_empty() || ok(x, 3)) { return Err(FatError::BadName); }
    let mut o = [b' '; 11]; o[..b.len()].copy_from_slice(b.as_bytes()); o[8..8 + x.len()].copy_from_slice(x.as_bytes()); Ok(o)
}
fn short_display(short: &[u8; 11]) -> String {
    let base = core::str::from_utf8(&short[..8]).unwrap_or("").trim_end();
    let ext = core::str::from_utf8(&short[8..]).unwrap_or("").trim_end();
    if ext.is_empty() { String::from(base) } else { alloc::format!("{}.{}", base, ext) }
}
fn validate_long_name(name: &str) -> Result<Vec<u16>, FatError> {
    let units: Vec<u16> = name.encode_utf16().collect();
    if name.is_empty() || name == "." || name == ".." || name.ends_with(['.', ' ']) || units.len() > 255
        || name.chars().any(|c| c < ' ' || matches!(c, '"' | '*' | '/' | ':' | '<' | '>' | '?' | '\\' | '|' | '\u{7f}'))
    {
        return Err(FatError::BadName);
    }
    Ok(units)
}
fn alias_exists(raw: &[u8], alias: &[u8; 11], except: Option<usize>) -> bool {
    raw.chunks_exact(32).enumerate().any(|(i, entry)| {
        Some(i) != except && entry[0] != 0 && entry[0] != 0xE5 && entry[11] != 0x0F
            && entry[11] & 0x08 == 0 && &entry[..11] == alias
    })
}
fn make_name_entries(name: &str, raw: &[u8], except: Option<usize>) -> Result<([u8; 11], Vec<[u8; 32]>), FatError> {
    validate_long_name(name)?;
    if let Ok(alias) = short_name(name) {
        if !alias_exists(raw, &alias, except) {
            return Ok((alias, Vec::new()));
        }
    }
    let (stem, extension) = match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => (stem, extension),
        _ => (name, ""),
    };
    let clean = |text: &str, max: usize| -> Vec<u8> {
        text.chars().filter_map(|c| {
            let c = c.to_ascii_uppercase();
            if c.is_ascii_alphanumeric() || c == '_' { Some(c as u8) } else { None }
        }).take(max).collect()
    };
    let mut base = clean(stem, 8);
    if base.is_empty() { base.push(b'_'); }
    let ext = clean(extension, 3);
    for number in 1..1_000_000u32 {
        let digits = alloc::format!("{}", number);
        let suffix_len = digits.len() + 1;
        if suffix_len >= 8 { return Err(FatError::NoDirSlot); }
        let prefix_len = 8 - suffix_len;
        let mut alias = [b' '; 11];
        let prefix = base.len().min(prefix_len);
        alias[..prefix].copy_from_slice(&base[..prefix]);
        alias[prefix] = b'~';
        alias[prefix + 1..prefix + 1 + digits.len()].copy_from_slice(digits.as_bytes());
        alias[8..8 + ext.len()].copy_from_slice(&ext);
        if !alias_exists(raw, &alias, except) {
            return Ok((alias, encode_lfn_entries(name, &alias)?));
        }
    }
    Err(FatError::NoDirSlot)
}
fn dirent(name: &[u8; 11], attr: u8, first: u32, size: u32) -> [u8; 32] {
    let mut e = [0u8; 32]; e[..11].copy_from_slice(name); e[11] = attr;
    let (time, date) = (0u16, ((2026 - 1980) << 9 | 12 << 5 | 6) as u16); // fixed: reproducible
    for o in [14, 22] { e[o..o + 2].copy_from_slice(&time.to_le_bytes()); } for o in [16, 18, 24] { e[o..o + 2].copy_from_slice(&date.to_le_bytes()); }
    e[20..22].copy_from_slice(&((first >> 16) as u16).to_le_bytes()); e[26..28].copy_from_slice(&(first as u16).to_le_bytes()); e[28..32].copy_from_slice(&size.to_le_bytes()); e
}

/// Create an empty directory on an exclusive legacy FAT image.
/// Non-root directories grow when necessary; the fixed root cannot grow.
pub fn create_legacy_dir(p: &mut dyn Part, v: &Vol, parent: &str, name: &str) -> Result<(), FatError> {
    if !v.legacy_write || v.bits == 32 { return Err(FatError::NotFat32); }
    if !v.clean(p)? { return Err(FatError::Dirty); }
    if parent.split(['/', '\\']).any(|x| x == "." || x == "..") { return Err(FatError::BadName); }
    let (dir, pc, _) = v.lookup(p,parent)?;
    if !dir { return Err(FatError::NotFound); }
    let (mut ch, mut raw) = v.dir_raw(p,pc)?;
    if v.list(p,pc)?.iter().any(|e| e.0.eq_ignore_ascii_case(name)) { return Err(FatError::Exists); }
    let (alias, lfn) = make_name_entries(name, &raw, None)?;
    let slots = writable_directory_slots(p, v, pc, &mut ch, &mut raw, lfn.len() + 1)?;
    let short_slot = *slots.last().ok_or(FatError::Corrupt)?;
    if raw.chunks_exact(32).position(|entry| entry[0] == 0) == Some(slots[0]) {
        let marker = short_slot + 1;
        if marker < raw.len() / 32 {
            write_directory_entry(p, v, &ch, &mut raw, marker, &[0; 32])?;
        }
    }
    let c = v.free_clusters(p,1)?[0];
    let fat = mutation_fat(p,v,&[(c,0,EOC)])?;
    let mut data = vec![0;v.cbytes()];
    data[..32].copy_from_slice(&dirent(b".          ",0x10,c,0));
    data[32..64].copy_from_slice(&dirent(b"..         ",0x10,pc,0));
    if !p.write(v.clba(c),&data) || !p.flush() { return Err(FatError::Io); }
    commit_fat(p,v,&fat)?;
    for (slot, entry) in slots.iter().copied().zip(lfn.iter()) {
        write_directory_entry(p, v, &ch, &mut raw, slot, entry)?;
    }
    let entry = dirent(&alias,0x10,c,0);
    write_directory_entry(p, v, &ch, &mut raw, short_slot, &entry)?;
    Ok(())
}

/// Rename a legacy directory in place without changing its cluster or children.
pub fn rename_legacy_dir(p: &mut dyn Part, v: &Vol, parent: &str, old: &str, new: &str) -> Result<(), FatError> {
    if !v.legacy_write || v.bits == 32 { return Err(FatError::NotFat32); }
    if !v.clean(p)? { return Err(FatError::Dirty); }
    rename_directory(p, v, parent, old, new, false)
}

/// Remove an empty legacy directory, publishing its tombstone before freeing clusters.
pub fn remove_legacy_dir(p: &mut dyn Part,v: &Vol,parent: &str,name: &str) -> Result<(),FatError> {
    if !v.legacy_write || v.bits==32 { return Err(FatError::NotFat32); }
    if !v.clean(p)? { return Err(FatError::Dirty); }
    delete_empty_directory(p, v, parent, name)
}

/// Count free data clusters without trusting cached hints.
pub fn free_bytes(p: &mut dyn Part, v: &Vol) -> Result<u64,FatError> {
    let mut count = 0u64;
    for c in 2..v.clusters+2 { if v.get(p,c)? == 0 { count += 1; } }
    Ok(count * v.cbytes() as u64)
}

/// Everything `add_dir` would do, computed without writing (also the preflight).
pub struct AddPlan {
    parent: u32,
    chain: Vec<u32>,
    raw: Vec<u8>,
    slots: Vec<usize>,
    dir_cluster: u32,
    files: Vec<(Vec<u32>, usize)>,
    name: [u8; 11],
    lfn: Vec<[u8; 32]>,
}
pub fn plan_add(p: &mut dyn Part, v: &Vol, parent: &str, name: &str, files: &[(&str, &[u8])]) -> Result<AddPlan, FatError> {
    if v.bits != 32 { return Err(FatError::NotFat32); }
    if v.bits != 32 && !v.legacy_write { return Err(FatError::NotFat32); }
    if !v.clean(p)? { return Err(FatError::Dirty); }
    for (i, f) in files.iter().enumerate() { short_name(f.0)?; if f.1.len() > u32::MAX as usize { return Err(FatError::TooLarge); } if files[..i].iter().any(|other| other.0 == f.0) { return Err(FatError::Exists); } }
    let (is_dir, pc, _) = v.lookup(p, parent)?; if !is_dir { return Err(FatError::NotFound); }
    let pc = if pc == 0 { v.root } else { pc };
    if v.list(p, pc)?.iter().any(|e| e.0.eq_ignore_ascii_case(name)) { return Err(FatError::Exists); }
    if (files.len() + 2) * 32 > v.cbytes() { return Err(FatError::TooLarge); }
    let (ch, raw) = v.dir_raw(p, pc)?;
    let (nm, lfn) = make_name_entries(name, &raw, None)?;
    let slots = find_directory_slots(&raw, lfn.len() + 1).ok_or(FatError::NoDirSlot)?;
    if raw[slots[0] * 32] == 0 {
        let after = slots[slots.len() - 1] + 1;
        if after < raw.len() / 32 && raw[after * 32] != 0 { return Err(FatError::Corrupt); }
    }
    let need: Vec<usize> = files.iter().map(|f| f.1.len().div_ceil(v.cbytes())).collect();
    let all = v.free_clusters(p, 1 + need.iter().sum::<usize>())?;
    let mut it = all.into_iter(); let dir_cluster = it.next().unwrap();
    let files = need.iter().zip(files).map(|(&n, f)| ((&mut it).take(n).collect(), f.1.len())).collect();
    Ok(AddPlan { parent: pc, chain: ch, raw, slots, dir_cluster, files, name: nm, lfn })
}
pub fn add_dir(p: &mut dyn Part, v: &Vol, parent: &str, name: &str, files: &[(&str, &[u8])]) -> Result<(), FatError> {
    let mut pl = plan_add(p, v, parent, name, files)?;
    let cb = v.cbytes();
    // 1. data into free clusters.
    let mut dir = vec![0u8; cb];
    dir[..32].copy_from_slice(&dirent(b".          ", 0x10, pl.dir_cluster, 0));
    dir[32..64].copy_from_slice(&dirent(b"..         ", 0x10, if pl.parent == v.root { 0 } else { pl.parent }, 0));
    for (k, ((cl, len), f)) in pl.files.iter().zip(files).enumerate() {
        dir[64 + k * 32..96 + k * 32].copy_from_slice(&dirent(&short_name(f.0)?, 0x20, if *len == 0 { 0 } else { cl[0] }, *len as u32));
        for (i, &c) in cl.iter().enumerate() { let mut b = vec![0u8; cb]; let s = &f.1[(i * cb).min(*len)..((i + 1) * cb).min(*len)]; b[..s.len()].copy_from_slice(s); if !p.write(v.clba(c), &b) { return Err(FatError::Io); } }
    }
    if !p.write(v.clba(pl.dir_cluster), &dir) || !p.flush() { return Err(FatError::Io); }
    // Empty files keep no cluster: release the one reserved for them.
    let mut links: Vec<(u32, u32)> = vec![(pl.dir_cluster, EOC)];
    for (cl, len) in &pl.files { if *len == 0 { continue; } for w in cl.windows(2) { links.push((w[0], w[1])); } links.push((*cl.last().unwrap(), EOC)); }
    // 2. FAT entries, sector by sector, in every copy.
    links.sort();
    let mut i = 0;
    while i < links.len() {
        let sec = links[i].0 as u64 * 4 / 512;
        let mut b = rd(p, v.reserved + sec, 1)?;
        for f in 1..v.fats { if rd(p, v.reserved + f * v.fat_size + sec, 1)? != b { return Err(FatError::Corrupt); } }
        while i < links.len() && links[i].0 as u64 * 4 / 512 == sec { let o = (links[i].0 as u64 * 4 % 512) as usize; let old = u32::from_le_bytes(b[o..o + 4].try_into().unwrap()); if old & 0x0FFF_FFFF != 0 { return Err(FatError::Corrupt); } b[o..o + 4].copy_from_slice(&((old & 0xF000_0000) | links[i].1).to_le_bytes()); i += 1; }
        for f in 0..v.fats { if !p.write(v.reserved + f * v.fat_size + sec, &b) { return Err(FatError::Io); } }
    }
    if !p.flush() { return Err(FatError::Io); }
    // 3. commit: publish the long-name entries before their short entry.
    for (slot, entry) in pl.slots.iter().copied().zip(pl.lfn.iter()) {
        write_directory_entry(p, v, &pl.chain, &mut pl.raw, slot, entry)?;
    }
    let short_slot = *pl.slots.last().ok_or(FatError::Corrupt)?;
    write_directory_entry(
        p,
        v,
        &pl.chain,
        &mut pl.raw,
        short_slot,
        &dirent(&pl.name, 0x10, pl.dir_cluster, 0),
    )?;
    // 4. FSInfo: advisory free count reduced by what we allocated (or "unknown" if it was not plausible).
    if v.bits == 32 && v.fsinfo >= 1 && v.fsinfo < v.reserved { if let Ok(mut f) = rd(p, v.fsinfo, 1) { if &f[0..4] == b"RRaA" && &f[484..488] == b"rrAa" { let used = links.len() as u32; let free = u32::from_le_bytes(f[488..492].try_into().unwrap());
                f[488..492].copy_from_slice(&(if free != u32::MAX && free >= used && free <= v.clusters { free - used } else { u32::MAX }).to_le_bytes()); let _ = p.write(v.fsinfo, &f) && p.flush(); } } }
    Ok(())
}

/// FAT32/FAT16/FAT12 maximum file size guard (`u32::MAX` bytes; never silently truncate).
pub fn check_fat_file_size(size: u64) -> Result<u32, FatError> {
    u32::try_from(size).map_err(|_| FatError::TooLarge)
}

struct FatFormatLayout {
    reserved: u64,
    fats: u64,
    root_entries: u64,
    fat_size: u64,
    root: u32,
    clusters: u64,
}

fn fat_format_layout(sectors: u64, bits: u8) -> Result<FatFormatLayout, FatError> {
    let (reserved, fats, root_entries, root_sectors, root) = if bits == 32 {
        (32u64, 2u64, 0u64, 0u64, 2u32)
    } else {
        let root_entries = if bits == 12 { 224u64 } else { 512u64 };
        (1u64, 2u64, root_entries, root_entries * 32 / 512, 0u32)
    };
    let mut fat_size = 1u64;
    let clusters = loop {
        let metadata = reserved.checked_add(fats.checked_mul(fat_size).ok_or(FatError::NoSpace)?)
            .and_then(|n| n.checked_add(root_sectors)).ok_or(FatError::NoSpace)?;
        if metadata >= sectors { return Err(FatError::NoSpace); }
        let clusters = sectors - metadata;
        let entries = clusters.checked_add(2).ok_or(FatError::NoSpace)?;
        let needed = match bits {
            12 => entries.checked_mul(3).ok_or(FatError::NoSpace)?.div_ceil(2).div_ceil(512),
            16 => entries.checked_mul(2).ok_or(FatError::NoSpace)?.div_ceil(512),
            32 => entries.div_ceil(128),
            _ => return Err(FatError::Corrupt),
        };
        if needed <= fat_size { break clusters; }
        fat_size = needed;
        if fat_size > sectors { return Err(FatError::NoSpace); }
    };
    if bits != 32 && fat_size > u16::MAX as u64 { return Err(FatError::NoSpace); }
    let valid_count = match bits {
        12 => (1..4085).contains(&clusters),
        16 => (4085..65525).contains(&clusters),
        32 => (65525..=0x0FFF_FFEE).contains(&clusters),
        _ => false,
    };
    if !valid_count { return Err(FatError::NoSpace); }
    Ok(FatFormatLayout { reserved, fats, root_entries, fat_size, root, clusters })
}

/// Format a blank FAT12/16/32 volume. 512-byte sectors are mandatory and only
/// wholly blank partitions should be passed to this routine by the caller.
pub fn format_fat(p: &mut dyn Part, sectors: u64, force_bits: Option<u8>) -> Result<Vol, FatError> {
    if p.sectors() < sectors || sectors < 32 {
        return Err(FatError::Corrupt);
    }
    if sectors > u32::MAX as u64 {
        return Err(FatError::TooLarge);
    }
    let sectors = sectors as u32;
    let (bits, layout) = if let Some(bits) = force_bits {
        if !matches!(bits, 12 | 16 | 32) { return Err(FatError::Corrupt); }
        (bits, fat_format_layout(sectors as u64, bits)?)
    } else {
        let mut selected = None;
        for bits in [12, 16, 32] {
            match fat_format_layout(sectors as u64, bits) {
                Ok(layout) => { selected = Some((bits, layout)); break; }
                Err(FatError::NoSpace) => {}
                Err(error) => return Err(error),
            }
        }
        selected.ok_or(FatError::NoSpace)?
    };

    let mut boot = vec![0u8; 512];
    boot[0..3].copy_from_slice(&[0xEB, 0x58, 0x90]);
    boot[3..11].copy_from_slice(b"HKOSFAT ");
    boot[11..13].copy_from_slice(&512u16.to_le_bytes());
    boot[13] = 1;

    let FatFormatLayout { reserved, fats, root_entries, fat_size, root, clusters } = layout;

    let mut scan = 0u64;
    while scan < sectors as u64 {
        let count = (sectors as u64 - scan).min(8) as usize;
        if rd(p, scan, count)?.iter().any(|&byte| byte != 0) { return Err(FatError::Corrupt); }
        scan += count as u64;
    }

    boot[14..16].copy_from_slice(&(reserved as u16).to_le_bytes());
    boot[16] = fats as u8;
    boot[17..19].copy_from_slice(&(root_entries as u16).to_le_bytes());
    let total16 = if bits == 32 || sectors > u16::MAX as u32 { 0u16 } else { sectors as u16 };
    boot[19..21].copy_from_slice(&total16.to_le_bytes());
    boot[21] = 0xF8;
    if bits == 32 {
        boot[22..24].copy_from_slice(&0u16.to_le_bytes());
        boot[24..26].copy_from_slice(&0u16.to_le_bytes());
    } else {
        boot[22..24].copy_from_slice(&(fat_size as u16).to_le_bytes());
        boot[24..26].copy_from_slice(&6u16.to_le_bytes());
    }
    boot[26..28].copy_from_slice(&1u16.to_le_bytes());
    boot[28..32].copy_from_slice(&0u32.to_le_bytes());
    boot[32..36].copy_from_slice(&sectors.to_le_bytes());
    if bits == 32 {
        boot[36..40].copy_from_slice(&(fat_size as u32).to_le_bytes());
        boot[40..42].copy_from_slice(&0u16.to_le_bytes());
        boot[42..44].copy_from_slice(&0u16.to_le_bytes());
        boot[44..48].copy_from_slice(&root.to_le_bytes());
        boot[48..50].copy_from_slice(&1u16.to_le_bytes());
        boot[50..52].copy_from_slice(&6u16.to_le_bytes());
    }
    boot[64] = 0;
    boot[66] = 0x29;
    boot[67..71].copy_from_slice(&0x484B4F53u32.to_le_bytes());
    boot[71..82].copy_from_slice(&b"NO NAME    "[..]);
    boot[82..90].copy_from_slice(if bits == 32 { b"FAT32   " } else if bits == 16 { b"FAT16   " } else { b"FAT12   " });
    boot[510..512].copy_from_slice(&[0x55, 0xAA]);
    if !p.write(0, &boot) || !p.flush() {
        return Err(FatError::Io);
    }

    let mut fat = vec![0u8; 512];
    if bits == 32 {
        for (i, value) in [0x0FFF_FFF8u32, 0x0FFF_FFFFu32].iter().enumerate() {
            let o = i * 4;
            fat[o..o + 4].copy_from_slice(&value.to_le_bytes());
        }
        fat[8..12].copy_from_slice(&0x0FFF_FFFFu32.to_le_bytes());
    } else if bits == 16 {
        fat[0..2].copy_from_slice(&0xFFF8u16.to_le_bytes());
        fat[2..4].copy_from_slice(&0xFFFFu16.to_le_bytes());
    } else {
        fat12_set(&mut fat, 0, 0xFF8)?;
        fat12_set(&mut fat, 1, 0xFFF)?;
    }
    for fat_no in 0..fats {
        if !p.write(reserved + fat_no * fat_size, &fat) {
            return Err(FatError::Io);
        }
    }
    if bits == 32 {
        let mut fsinfo = vec![0u8; 512];
        fsinfo[0..4].copy_from_slice(&0x4161_5252u32.to_le_bytes());
        fsinfo[484..488].copy_from_slice(&0x6141_7272u32.to_le_bytes());
        fsinfo[488..492].copy_from_slice(&(clusters as u32 - 1).to_le_bytes());
        fsinfo[492..496].copy_from_slice(&3u32.to_le_bytes());
        fsinfo[508..512].copy_from_slice(&0xAA55_0000u32.to_le_bytes());
        if !p.write(1, &fsinfo) || !p.write(6, &boot) || !p.write(7, &fsinfo) {
            return Err(FatError::Io);
        }
    }
    if !p.flush() {
        return Err(FatError::Io);
    }
    let volume = Vol::open_read(p)?;
    if volume.bits != bits { return Err(FatError::Corrupt); }
    Ok(volume)
}

/// Read a packed 12-bit FAT12 entry from an in-memory FAT buffer.
pub fn fat12_get(fat: &[u8], cluster: u32) -> Result<u16, FatError> {
    let off = (cluster as u64).checked_mul(3).ok_or(FatError::Corrupt)? / 2;
    let off = usize::try_from(off).map_err(|_| FatError::Corrupt)?;
    if off.checked_add(2).map_or(true, |end| end > fat.len()) { return Err(FatError::Corrupt); }
    let raw = u16::from_le_bytes([fat[off], fat[off + 1]]);
    Ok(if cluster & 1 == 0 { raw & 0x0FFF } else { raw >> 4 })
}

/// Write a packed 12-bit FAT12 entry into an in-memory FAT buffer.
pub fn fat12_set(fat: &mut [u8], cluster: u32, value: u16) -> Result<(), FatError> {
    if value > 0x0FFF { return Err(FatError::Corrupt); }
    let off = (cluster as u64).checked_mul(3).ok_or(FatError::Corrupt)? / 2;
    let off = usize::try_from(off).map_err(|_| FatError::Corrupt)?;
    if off.checked_add(2).map_or(true, |end| end > fat.len()) { return Err(FatError::Corrupt); }
    let raw = u16::from_le_bytes([fat[off], fat[off + 1]]);
    let packed = if cluster & 1 == 0 { (raw & 0xF000) | value } else { (raw & 0x000F) | (value << 4) };
    fat[off..off + 2].copy_from_slice(&packed.to_le_bytes());
    Ok(())
}

/// Allocate one free cluster in a FAT12 table, marking it EOC (`0x0FFF`).
pub fn fat12_alloc(fat: &mut [u8], clusters: u32) -> Result<u32, FatError> {
    let limit = clusters.checked_add(2).ok_or(FatError::Corrupt)?;
    for c in 2..limit {
        if fat12_get(fat, c)? == 0 {
            fat12_set(fat, c, 0x0FFF)?;
            return Ok(c);
        }
    }
    Err(FatError::NoSpace)
}

/// Free a cluster in a FAT12 table (sets entry to `0`).
pub fn fat12_free(fat: &mut [u8], cluster: u32) -> Result<(), FatError> {
    if cluster < 2 { return Err(FatError::Corrupt); }
    fat12_set(fat, cluster, 0)
}

/// Read a 16-bit FAT16 entry from an in-memory FAT buffer.
pub fn fat16_get(fat: &[u8], cluster: u32) -> Result<u16, FatError> {
    let off = (cluster as u64).checked_mul(2).ok_or(FatError::Corrupt)?;
    let off = usize::try_from(off).map_err(|_| FatError::Corrupt)?;
    if off.checked_add(2).map_or(true, |end| end > fat.len()) { return Err(FatError::Corrupt); }
    Ok(u16::from_le_bytes([fat[off], fat[off + 1]]))
}

/// Write a 16-bit FAT16 entry into an in-memory FAT buffer.
pub fn fat16_set(fat: &mut [u8], cluster: u32, value: u16) -> Result<(), FatError> {
    let off = (cluster as u64).checked_mul(2).ok_or(FatError::Corrupt)?;
    let off = usize::try_from(off).map_err(|_| FatError::Corrupt)?;
    if off.checked_add(2).map_or(true, |end| end > fat.len()) { return Err(FatError::Corrupt); }
    fat[off..off + 2].copy_from_slice(&value.to_le_bytes());
    Ok(())
}

/// Allocate one free cluster in a FAT16 table, marking it EOC (`0xFFFF`).
pub fn fat16_alloc(fat: &mut [u8], clusters: u32) -> Result<u32, FatError> {
    let limit = clusters.checked_add(2).ok_or(FatError::Corrupt)?;
    for c in 2..limit {
        if fat16_get(fat, c)? == 0 {
            fat16_set(fat, c, 0xFFFF)?;
            return Ok(c);
        }
    }
    Err(FatError::NoSpace)
}

/// Free a cluster in a FAT16 table (sets entry to `0`).
pub fn fat16_free(fat: &mut [u8], cluster: u32) -> Result<(), FatError> {
    if cluster < 2 { return Err(FatError::Corrupt); }
    fat16_set(fat, cluster, 0)
}

/// VFAT LFN short-name checksum over an 11-byte 8.3 directory name.
pub fn lfn_checksum(short: &[u8; 11]) -> u8 {
    let mut sum = 0u8;
    for &b in short {
        sum = ((sum & 1) << 7).wrapping_add(sum >> 1).wrapping_add(b);
    }
    sum
}

/// Encode a UTF-8 filename into VFAT LFN 32-byte directory entries (on-disk reverse order).
pub fn encode_lfn_entries(name: &str, short: &[u8; 11]) -> Result<Vec<[u8; 32]>, FatError> {
    if name.is_empty() || name.contains('/') || name.contains('\\') || name.contains('\0') {
        return Err(FatError::BadName);
    }
    let units: Vec<u16> = name.encode_utf16().collect();
    if units.len() > 255 { return Err(FatError::BadName); }
    let csum = lfn_checksum(short);
    let count = units.len().div_ceil(13);
    let mut out = Vec::with_capacity(count);
    for seq in (1..=count).rev() {
        let mut e = [0u8; 32];
        e[0] = (seq as u8) | if seq == count { 0x40 } else { 0 };
        e[11] = 0x0F;
        e[13] = csum;
        let base = (seq - 1) * 13;
        let mut chars = [0xFFFFu16; 13];
        for (i, slot) in chars.iter_mut().enumerate() {
            let idx = base + i;
            if idx < units.len() { *slot = units[idx]; }
            else if idx == units.len() { *slot = 0x0000; }
        }
        let mut ci = 0usize;
        for range in [1..11, 14..26, 28..32] {
            for chunk in e[range].chunks_exact_mut(2) {
                chunk.copy_from_slice(&chars[ci].to_le_bytes());
                ci += 1;
            }
        }
        out.push(e);
    }
    Ok(out)
}

/// Decode VFAT LFN 32-byte entries (in on-disk reverse order) and verify checksum & sequence.
pub fn decode_lfn_entries(entries: &[[u8; 32]], short: &[u8; 11]) -> Result<String, FatError> {
    if entries.is_empty() || entries.len() > 20 { return Err(FatError::Corrupt); }
    let expected_csum = lfn_checksum(short);
    let count = entries.len();
    let mut units = Vec::with_capacity(count * 13);
    let mut terminated = false;
    for (idx, e) in entries.iter().rev().enumerate() {
        let seq = idx + 1;
        let expected_ord = (seq as u8) | if seq == count { 0x40 } else { 0 };
        if e[0] != expected_ord || e[11] != 0x0F || e[12] != 0 || e[13] != expected_csum || e[26] != 0 || e[27] != 0 {
            return Err(FatError::Corrupt);
        }
        for range in [1..11, 14..26, 28..32] {
            for chunk in e[range].chunks_exact(2) {
                let u = u16::from_le_bytes([chunk[0], chunk[1]]);
                if terminated {
                    if u != 0xFFFF { return Err(FatError::Corrupt); }
                } else if u == 0 {
                    terminated = true;
                } else if u == 0xFFFF {
                    return Err(FatError::Corrupt);
                } else {
                    units.push(u);
                }
            }
        }
    }
    if units.is_empty() || units.len() > 255 || (!terminated && units.len() != count * 13) {
        return Err(FatError::Corrupt);
    }
    String::from_utf16(&units).map_err(|_| FatError::Corrupt)
}

/// Issue reported by `fsck_fat`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FsckIssue {
    Cycle(u32),
    CrossLinked(u32),
    OutOfRange(u32),
}

/// Summary of a read-only FAT filesystem consistency check.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FsckReport {
    pub entries: usize,
    pub clusters: usize,
    pub issues: Vec<FsckIssue>,
}

impl FsckReport {
    pub fn is_clean(&self) -> bool { self.issues.is_empty() }
}

fn fsck_check_chain(
    p: &mut dyn Part,
    v: &Vol,
    limit: u32,
    start: u32,
    owned: &mut alloc::collections::BTreeSet<u32>,
    issues: &mut Vec<FsckIssue>,
) -> Result<Vec<u32>, FatError> {
    let mut chain = Vec::new();
    if start == 0 { return Ok(chain); }
    let mut in_chain = alloc::collections::BTreeSet::new();
    let mut c = start;
    loop {
        if c < 2 || c >= limit {
            issues.push(FsckIssue::OutOfRange(c));
            break;
        }
        if !in_chain.insert(c) {
            issues.push(FsckIssue::Cycle(c));
            break;
        }
        if !owned.insert(c) {
            issues.push(FsckIssue::CrossLinked(c));
        }
        chain.push(c);
        let next = v.get(p, c)?;
        if next >= 0x0FFF_FFF8 { break; }
        if next == 0 || next == 0x0FFF_FFF7 {
            issues.push(FsckIssue::OutOfRange(next));
            break;
        }
        c = next;
    }
    Ok(chain)
}

/// Read-only FAT12/16/32 consistency checker: detects cyclic chains, cross-linked
/// clusters, and out-of-range cluster links across all reachable files and directories.
pub fn fsck_fat(p: &mut dyn Part, v: &Vol) -> Result<FsckReport, FatError> {
    use alloc::collections::BTreeSet;
    let limit = v.clusters.checked_add(2).ok_or(FatError::Corrupt)?;
    let mut owned = BTreeSet::new();
    let mut visited_dirs = BTreeSet::new();
    let mut issues = Vec::new();
    let mut entries = 0usize;

    let mut stack = vec![v.root];
    while let Some(dir_cluster) = stack.pop() {
        if !visited_dirs.insert(dir_cluster) { continue; }
        let raw = if dir_cluster == 0 && v.bits != 32 {
            let mut r = rd(p, v.reserved + v.fats * v.fat_size, v.root_sectors as usize)?;
            r.truncate(v.root_entries * 32);
            r
        } else {
            let ch = fsck_check_chain(p, v, limit, dir_cluster, &mut owned, &mut issues)?;
            let mut r = Vec::new();
            for c in ch { r.extend(rd(p, v.clba(c), v.spc as usize)?); }
            r
        };
        for e in raw.chunks_exact(32) {
            if e[0] == 0 { break; }
            if e[0] == 0xE5 || e[11] == 0x0F || e[11] & 0x08 != 0 { continue; }
            if &e[..11] == b".          " || &e[..11] == b"..         " { continue; }
            entries += 1;
            let first = (if v.bits == 32 { (u16::from_le_bytes([e[20], e[21]]) as u32) << 16 } else { 0 })
                | u16::from_le_bytes([e[26], e[27]]) as u32;
            if e[11] & 0x10 != 0 {
                if first < 2 || first >= limit { issues.push(FsckIssue::OutOfRange(first)); }
                else { stack.push(first); }
            } else {
                let _ = fsck_check_chain(p, v, limit, first, &mut owned, &mut issues)?;
            }
        }
    }
    Ok(FsckReport { entries, clusters: owned.len(), issues })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn short_names() { assert_eq!(&short_name("BOOTX64.EFI").unwrap(), b"BOOTX64 EFI"); assert_eq!(&short_name("HKOS").unwrap(), b"HKOS       "); for bad in ["hkos", "TOOLONGNAME", "A.EFIX", "", "A B"] { assert_eq!(short_name(bad), Err(FatError::BadName)); } }
}
#[cfg(test)]
mod overwrite_tests {
    use super::*;
    struct Img(Vec<u8>);
    impl Part for Img { fn sectors(&self) -> u64 { self.0.len() as u64 / 512 } fn read(&mut self, l: u64, b: &mut [u8]) -> bool { let s = l as usize * 512; match self.0.get(s..s + b.len()) { Some(x) => { b.copy_from_slice(x); true } None => false } } fn write(&mut self, l: u64, b: &[u8]) -> bool { let s = l as usize * 512; match self.0.get_mut(s..s + b.len()) { Some(x) => { x.copy_from_slice(b); true } None => false } } fn flush(&mut self) -> bool { true } }
    /// Minimal blank FAT32 volume (68 MiB, 1 sector/cluster) with clean flags.
    fn blank() -> Img {
        let sectors = 140_000u64; let mut d = vec![0u8; sectors as usize * 512];
        let (res, fats, spc) = (32u64, 2u64, 1u64); let clusters = sectors; let fat_size = ((clusters + 2) * 4).div_ceil(512);
        let b = &mut d[..512]; b[0..3].copy_from_slice(&[0xEB, 0x58, 0x90]); b[11..13].copy_from_slice(&512u16.to_le_bytes()); b[13] = spc as u8; b[14..16].copy_from_slice(&(res as u16).to_le_bytes()); b[16] = fats as u8;
        b[32..36].copy_from_slice(&(sectors as u32).to_le_bytes()); b[36..40].copy_from_slice(&(fat_size as u32).to_le_bytes()); b[44..48].copy_from_slice(&2u32.to_le_bytes()); b[48..50].copy_from_slice(&0u16.to_le_bytes()); b[510] = 0x55; b[511] = 0xAA;
        for f in 0..fats { let o = ((res + f * fat_size) * 512) as usize; d[o..o + 4].copy_from_slice(&0x0FFF_FFF8u32.to_le_bytes()); d[o + 4..o + 8].copy_from_slice(&0x0C00_0000u32.to_le_bytes()); d[o + 8..o + 12].copy_from_slice(&EOC.to_le_bytes()); }
        Img(d)
    }
    #[test]
    fn formatter_round_trips_fat12_16_and_32() {
        for (sectors, bits) in [(2880u64, 12u8), (20_000u64, 16u8), (140_000u64, 32u8)] {
            let mut p = Img(vec![0u8; sectors as usize * 512]);
            let v = format_fat(&mut p, sectors, Some(bits)).unwrap_or_else(|e| panic!("format FAT{bits}: {e:?}"));
            assert_eq!(v.bits, bits);
            assert!(v.clean(&mut p).unwrap());
            let entries = v.directory_entries(&mut p, "").unwrap();
            assert!(entries.is_empty());
        }
    }
    #[test]
    fn fat32_add_dir_supports_vfat_long_names() {
        let mut p = blank();
        let v = Vol::open(&mut p).unwrap();
        add_dir(&mut p, &v, "", "Explorer New Folder", &[("FILE.TXT", b"payload")]).unwrap();
        let (is_dir, _, size) = v.lookup(&mut p, "Explorer New Folder").unwrap();
        assert!(is_dir);
        assert_eq!(size, 0);
        assert_eq!(v.read_file(&mut p, "Explorer New Folder/FILE.TXT", 32).unwrap(), b"payload");
        assert!(fsck_fat(&mut p, &v).unwrap().is_clean());
    }
    #[test]
    fn formatter_selects_fat_type_from_cluster_geometry() {
        let mut p = Img(vec![0u8; 2880 * 512]);
        let v = format_fat(&mut p, 2880, None).unwrap();
        assert_eq!(v.bits, 12);
    }
    #[test]
    fn formatter_refuses_nonblank_and_unreadable_targets_without_writing() {
        let mut nonblank = Img(vec![0u8; 2880 * 512]);
        nonblank.0[2879 * 512 + 7] = 1;
        let before = nonblank.0.clone();
        assert!(matches!(format_fat(&mut nonblank, 2880, Some(12)), Err(FatError::Corrupt)));
        assert_eq!(nonblank.0, before);

        struct ReadFailImg { bytes: Vec<u8>, fail_lba: u64 }
        impl Part for ReadFailImg {
            fn sectors(&self) -> u64 { (self.bytes.len() / 512) as u64 }
            fn read(&mut self, lba: u64, buf: &mut [u8]) -> bool {
                if lba == self.fail_lba { return false; }
                let start = lba as usize * 512;
                self.bytes.get(start..start + buf.len()).map_or(false, |src| { buf.copy_from_slice(src); true })
            }
            fn write(&mut self, lba: u64, buf: &[u8]) -> bool {
                let start = lba as usize * 512;
                self.bytes.get_mut(start..start + buf.len()).map_or(false, |dst| { dst.copy_from_slice(buf); true })
            }
            fn flush(&mut self) -> bool { true }
        }
        let mut unreadable = ReadFailImg { bytes: vec![0u8; 2880 * 512], fail_lba: 8 };
        let before = unreadable.bytes.clone();
        assert!(matches!(format_fat(&mut unreadable, 2880, Some(12)), Err(FatError::Io)));
        assert_eq!(unreadable.bytes, before);
    }
    #[test] fn legacy_fat_live_read_and_mutation_refusal() {
        for (total, fat_size, bits) in [(2880usize,9usize,12u8),(10000,40,16)] {
            let mut p = Img(vec![0;total*512]);
            let b = &mut p.0[..512];
            b[11..13].copy_from_slice(&512u16.to_le_bytes()); b[13]=1;
            b[14..16].copy_from_slice(&1u16.to_le_bytes()); b[16]=1;
            b[17..19].copy_from_slice(&16u16.to_le_bytes());
            b[19..21].copy_from_slice(&(total as u16).to_le_bytes());
            b[22..24].copy_from_slice(&(fat_size as u16).to_le_bytes()); b[510]=0x55; b[511]=0xaa;
            if bits==12 { p.0[515]=0xff; p.0[516]=0x0f; }
            else { p.0[516..518].copy_from_slice(&0xffffu16.to_le_bytes()); }
            let root=(1+fat_size)*512;
            p.0[root..root+11].copy_from_slice(b"TEST    TXT");
            p.0[root+26..root+28].copy_from_slice(&2u16.to_le_bytes());
            p.0[root+28..root+32].copy_from_slice(&3u32.to_le_bytes());
            p.0[root+512..root+515].copy_from_slice(b"abc");
            let v=Vol::open_read(&mut p).unwrap(); assert_eq!(v.bits,bits);
            assert_eq!(v.directory_entries(&mut p,"").unwrap().len(),1);
            let mut stream=v.stream(&mut p,"TEST.TXT").unwrap();
            assert_eq!(v.stream_next(&mut p,&mut stream,2).unwrap(),b"ab");
            assert_eq!(v.stream_next(&mut p,&mut stream,2).unwrap(),b"c");
            assert_eq!(create_file(&mut p,&v,"","NEW.TXT",b"x"),Err(FatError::NotFat32));
            assert!(Vol::open(&mut p).is_err());
        }
    }
    #[test] fn legacy_write_roundtrip() {
        for (total, fat_size, bits) in [(2880usize,9usize,12u8),(10000,40,16)] {
            let mut p = Img(vec![0;total*512]);
            let b = &mut p.0[..512];
            b[11..13].copy_from_slice(&512u16.to_le_bytes()); b[13]=1;
            b[14..16].copy_from_slice(&1u16.to_le_bytes()); b[16]=2;
            b[17..19].copy_from_slice(&32u16.to_le_bytes());
            b[19..21].copy_from_slice(&(total as u16).to_le_bytes());
            b[22..24].copy_from_slice(&(fat_size as u16).to_le_bytes()); b[510]=0x55; b[511]=0xaa;
            for f in 0..2 { let o=(1+f*fat_size)*512; p.0[o..o+4].copy_from_slice(if bits==12 { &[0xf8,0xff,0xff,0] } else { &[0xf8,0xff,0xff,0xff] }); }
            let v=Vol::open_legacy_write(&mut p).unwrap();
            let before = free_bytes(&mut p,&v).unwrap();
            create_legacy_dir(&mut p,&v,"","SUB").unwrap();
            create_legacy_dir(&mut p,&v,"SUB","NEST").unwrap();
            create_file(&mut p,&v,"SUB/NEST","TEST.TXT",b"nested").unwrap();
            assert_eq!(v.read_file(&mut p,"SUB/NEST/TEST.TXT",32).unwrap(),b"nested");
            assert_eq!(free_bytes(&mut p,&v).unwrap(),before-3*512);
            rename_legacy_dir(&mut p,&v,"","SUB","RENAMED").unwrap();
            assert_eq!(v.read_file(&mut p,"RENAMED/NEST/TEST.TXT",32).unwrap(),b"nested");
            assert_eq!(v.lookup(&mut p,"SUB"),Err(FatError::NotFound));
            rename_legacy_dir(&mut p,&v,"","RENAMED","SUB").unwrap();
            assert_eq!(remove_legacy_dir(&mut p,&v,"","SUB"),Err(FatError::Exists));
            delete_file(&mut p,&v,"SUB/NEST","TEST.TXT").unwrap();
            remove_legacy_dir(&mut p,&v,"SUB","NEST").unwrap();
            remove_legacy_dir(&mut p,&v,"","SUB").unwrap();
            assert_eq!(free_bytes(&mut p,&v).unwrap(),before);
            create_legacy_dir(&mut p,&v,"","REUSED").unwrap();
            remove_legacy_dir(&mut p,&v,"","REUSED").unwrap();
            create_legacy_dir(&mut p,&v,"","GROW").unwrap();
            for i in 0..40 { create_file(&mut p,&v,"GROW",&alloc::format!("F{:02}.TXT",i),b"").unwrap(); }
            assert_eq!(v.read_file(&mut p,"GROW/F39.TXT",32).unwrap(),b"");
            for i in 0..40 { delete_file(&mut p,&v,"GROW",&alloc::format!("F{:02}.TXT",i)).unwrap(); }
            remove_legacy_dir(&mut p,&v,"","GROW").unwrap();
            assert_eq!(free_bytes(&mut p,&v).unwrap(),before);
            let data=vec![42; 350*512]; // FAT12 cluster 341 crosses a sector boundary.
            create_file(&mut p,&v,"","A.BIN",&data).unwrap();
            assert_eq!(v.read_file(&mut p,"A.BIN",data.len()).unwrap(),data);
            rename_file(&mut p,&v,"","A.BIN","B.BIN").unwrap();
            truncate_file(&mut p,&v,"","B.BIN",3,data.len()).unwrap();
            append_file(&mut p,&v,"","B.BIN",b"xy",1024).unwrap();
            assert_eq!(v.read_file(&mut p,"B.BIN",1024).unwrap(),b"***xy");
            delete_file(&mut p,&v,"","B.BIN").unwrap();
            assert_eq!(v.lookup(&mut p,"B.BIN"),Err(FatError::NotFound));
            let before_lfn=free_bytes(&mut p,&v).unwrap();
            create_file(&mut p,&v,"","Quarterly résumé report.txt",b"old").unwrap();
            assert_eq!(v.read_file(&mut p,"Quarterly résumé report.txt",32).unwrap(),b"old");
            replace_file(&mut p,&v,"","Quarterly résumé report.txt",b"new contents").unwrap();
            rename_file(&mut p,&v,"","Quarterly résumé report.txt","Résumé.txt").unwrap();
            assert_eq!(v.read_file(&mut p,"Résumé.txt",32).unwrap(),b"new contents");
            append_file(&mut p,&v,"","Résumé.txt",b"!",32).unwrap();
            truncate_file(&mut p,&v,"","Résumé.txt",4,32).unwrap();
            assert_eq!(v.read_file(&mut p,"Résumé.txt",32).unwrap(),b"new ");
            rename_file(&mut p,&v,"","Résumé.txt","ARCHIVE.TXT").unwrap();
            assert_eq!(v.read_file(&mut p,"ARCHIVE.TXT",32).unwrap(),b"new ");
            assert_eq!(v.lookup(&mut p,"Résumé.txt"),Err(FatError::NotFound));
            delete_file(&mut p,&v,"","ARCHIVE.TXT").unwrap();
            create_legacy_dir(&mut p,&v,"","Quarterly résumé archive").unwrap();
            create_file(&mut p,&v,"Quarterly résumé archive","notes.txt",b"inside").unwrap();
            assert_eq!(
                remove_legacy_dir(&mut p,&v,"","Quarterly résumé archive"),
                Err(FatError::Exists)
            );
            rename_legacy_dir(&mut p,&v,"","Quarterly résumé archive","Résumé archive").unwrap();
            assert_eq!(v.read_file(&mut p,"Résumé archive/notes.txt",32).unwrap(),b"inside");
            delete_file(&mut p,&v,"Résumé archive","notes.txt").unwrap();
            remove_legacy_dir(&mut p,&v,"","Résumé archive").unwrap();
            assert_eq!(free_bytes(&mut p,&v).unwrap(),before_lfn);
            assert!(fsck_fat(&mut p,&v).unwrap().is_clean());
            assert_eq!(&p.0[512..(1+fat_size)*512],&p.0[(1+fat_size)*512..(1+2*fat_size)*512]);
        }
    }
    #[test] fn rename_preserves_data_and_refuses_collision() {
        let mut p = blank(); let v = Vol::open(&mut p).unwrap();
        create_file(&mut p, &v, "", "OLD.TXT", b"payload").unwrap();
        create_file(&mut p, &v, "", "OTHER.TXT", b"other").unwrap();
        assert_eq!(rename_file(&mut p, &v, "", "OLD.TXT", "OTHER.TXT"), Err(FatError::Exists));
        rename_file(&mut p, &v, "", "OLD.TXT", "NEW.TXT").unwrap();
        assert_eq!(v.read_file(&mut p, "NEW.TXT", 32).unwrap(), b"payload");
        assert!(v.lookup(&mut p, "OLD.TXT").is_err());
        assert_eq!(v.read_file(&mut p, "OTHER.TXT", 32).unwrap(), b"other");
    }
    #[test] fn failed_stream_read_does_not_advance_cursor() {
        let mut p = blank(); let v = Vol::open(&mut p).unwrap();
        create_file(&mut p, &v, "", "RETRY.TXT", b"abc").unwrap();
        let mut stream = v.stream(&mut p, "RETRY.TXT").unwrap();
        let c = stream.cluster;
        let off = (v.reserved * 512 + c as u64 * 4) as usize;
        let saved = p.0[off..off+4].to_vec();
        p.0[off..off+4].fill(0);
        assert_eq!(v.stream_next(&mut p, &mut stream, 3), Err(FatError::Corrupt));
        assert_eq!(stream.remaining, 3);
        assert_eq!(stream.offset, 0);
        p.0[off..off+4].copy_from_slice(&saved);
        assert_eq!(v.stream_next(&mut p, &mut stream, 3).unwrap(), b"abc");
    }
    #[test] fn position_skips_payload_and_preserves_cursor_on_failure() {
        let mut p = blank();
        let v = Vol::open(&mut p).unwrap();
        let data: Vec<u8> = (0..4101).map(|i| (i % 251) as u8).collect();
        create_file(&mut p,&v,"","A.BIN",&data).unwrap();
        for pos in [0,511,512,1025,4096,4100] {
            let mut cursor = v.stream(&mut p,"A.BIN").unwrap();
            assert!(v.stream_position(&mut p,&mut cursor,data.len()).is_err());
            v.stream_position(&mut p,&mut cursor,pos).unwrap();
            assert_eq!(v.stream_next(&mut p,&mut cursor,65536).unwrap(),data[pos..]);
        }
    }
    #[test] fn stream_uneven_chunks_and_reject_cycle() {
        let mut p = blank(); let v = Vol::open(&mut p).unwrap();
        let data = vec![42; 1700];
        create_file(&mut p,&v,"","A.BIN",&data).unwrap();
        let mut stream = v.stream(&mut p,"A.BIN").unwrap();
        let mut out = Vec::new();
        loop { let b = v.stream_next(&mut p,&mut stream,333).unwrap(); if b.is_empty() { break; } out.extend(b); }
        assert_eq!(out,data);
        let (_,first,_) = v.lookup(&mut p,"A.BIN").unwrap();
        let o = (v.reserved*512 + first as u64*4) as usize;
        p.0[o..o+4].copy_from_slice(&first.to_le_bytes());
        let mut stream = v.stream(&mut p,"A.BIN").unwrap();
        assert_eq!(v.stream_next(&mut p,&mut stream,65536),Err(FatError::Corrupt));
    }
    #[test] fn random_write_preserves_unmodified_bytes_and_zero_fills_gap() {
        let mut p = blank(); let v = Vol::open(&mut p).unwrap();
        create_file(&mut p, &v, "", "A.BIN", b"abcdef").unwrap();
        write_at(&mut p, &v, "", "A.BIN", 2, b"XY", 32).unwrap();
        assert_eq!(v.read_file(&mut p, "A.BIN", 32).unwrap(), b"abXYef");
        assert_eq!(write_at(&mut p, &v, "", "A.BIN", usize::MAX, b"x", 32), Err(FatError::TooLarge));
        assert_eq!(write_at(&mut p, &v, "", "A.BIN", 32, b"x", 32), Err(FatError::TooLarge));
        write_at(&mut p, &v, "", "A.BIN", 8, b"z", 32).unwrap();
        let reopened = Vol::open(&mut p).unwrap();
        assert_eq!(reopened.read_file(&mut p, "A.BIN", 32).unwrap(), b"abXYef\0\0z");
    }
    #[test] fn append_and_resize_regular_file() {
        let mut p = blank(); let v = Vol::open(&mut p).unwrap();
        create_file(&mut p, &v, "", "A.BIN", b"abc").unwrap();
        assert_eq!(append_file(&mut p, &v, "", "A.BIN", b"de", 4), Err(FatError::TooLarge));
        append_file(&mut p, &v, "", "A.BIN", b"de", 1024).unwrap();
        truncate_file(&mut p, &v, "", "A.BIN", 700, 1024).unwrap();
        let b = v.read_file(&mut p, "A.BIN", 1024).unwrap();
        assert_eq!(&b[..5], b"abcde"); assert!(b[5..].iter().all(|&x| x == 0));
        truncate_file(&mut p, &v, "", "A.BIN", 2, 1024).unwrap();
        assert_eq!(v.read_file(&mut p, "A.BIN", 1024).unwrap(), b"ab");
    }
    #[test] fn replace_and_delete_regular_file() {
        let mut p = blank(); let v = Vol::open(&mut p).unwrap();
        create_file(&mut p,&v,"","A.BIN",&[1;700]).unwrap();
        let old = v.chain(&mut p,3).unwrap();
        replace_file(&mut p,&v,"","A.BIN",&[2;1500]).unwrap();
        assert_eq!(v.read_file(&mut p,"A.BIN",2000).unwrap(),vec![2;1500]);
        for c in old { assert_eq!(v.get(&mut p,c).unwrap(),0); }
        replace_file(&mut p,&v,"","A.BIN",b"").unwrap();
        assert_eq!(v.lookup(&mut p,"A.BIN").unwrap(),(false,0,0));
        delete_file(&mut p,&v,"","A.BIN").unwrap();
        assert_eq!(v.lookup(&mut p,"A.BIN"),Err(FatError::NotFound));
    }
    #[test] fn create_regular_files() {
        let mut p = blank(); let v = Vol::open(&mut p).unwrap();
        let data = vec![42u8; 1300];
        create_file(&mut p,&v,"","NEW.BIN",&data).unwrap();
        create_file(&mut p,&v,"","EMPTY",b"").unwrap();
        let v = Vol::open(&mut p).unwrap();
        assert_eq!(v.read_file(&mut p,"NEW.BIN",2000).unwrap(),data);
        assert_eq!(v.lookup(&mut p,"EMPTY").unwrap(),(false,0,0));
        assert_eq!(create_file(&mut p,&v,"","NEW.BIN",b"x"),Err(FatError::Exists));
    }
    #[test] fn empty_files_and_duplicate_names() {
        let mut p = blank(); let v = Vol::open(&mut p).unwrap();
        assert_eq!(add_dir(&mut p, &v, "", "BAD", &[("A", b""), ("A", b"x")]), Err(FatError::Exists));
        add_dir(&mut p, &v, "", "EMPTY", &[("A", b"")]).unwrap();
        assert_eq!(v.lookup(&mut p, "EMPTY/A").unwrap(), (false, 0, 0));
        assert_eq!(v.read_file(&mut p, "EMPTY/A", 0).unwrap(), Vec::<u8>::new());
    }
    #[test] fn invalid_chain_is_rejected() {
        let mut p = blank(); let v = Vol::open(&mut p).unwrap();
        assert_eq!(v.chain(&mut p, 3), Err(FatError::Corrupt));
        assert_eq!(v.chain(&mut p, 1), Err(FatError::Corrupt));
    }
    #[test] fn slot_state_is_rewritten_in_place_and_other_sizes_refused() {
        let mut p = blank(); let v = Vol::open(&mut p).unwrap();
        add_dir(&mut p, &v, "", "HKOS", &[("SLOTS", &[b'a'; 512])]).unwrap();
        add_dir(&mut p, &v, "HKOS", "SLOT0001", &[("KERNEL.ELF", &[7u8; 3000]), ("INITRD.TAR", &[8u8; 700])]).unwrap();
        v.overwrite_in_place(&mut p, "HKOS/SLOTS", &[b'b'; 512]).unwrap();
        assert_eq!(v.read_file(&mut p, "HKOS/SLOTS", 512).unwrap(), vec![b'b'; 512]);
        assert_eq!(v.read_file(&mut p, "HKOS/SLOT0001/KERNEL.ELF", 4096).unwrap(), vec![7u8; 3000], "neighbours untouched");
        assert!(v.overwrite_in_place(&mut p, "HKOS/SLOTS", &[b'c'; 511]).is_err());
        assert!(v.overwrite_in_place(&mut p, "HKOS/MISSING", &[b'c'; 512]).is_err());
        assert_eq!(add_dir(&mut p, &v, "HKOS", "SLOT0001", &[("KERNEL.ELF", &[1])]), Err(FatError::Exists), "slot directories are never replaced");
    }
    #[test] fn fat12_and_fat16_table_helpers() {
        let mut f12 = vec![0u8; 64];
        fat12_set(&mut f12, 2, 0x345).unwrap();
        fat12_set(&mut f12, 3, 0xABC).unwrap();
        assert_eq!(fat12_get(&f12, 2).unwrap(), 0x345);
        assert_eq!(fat12_get(&f12, 3).unwrap(), 0xABC);
        let c = fat12_alloc(&mut f12, 8).unwrap();
        assert_eq!(c, 4);
        assert_eq!(fat12_get(&f12, 4).unwrap(), 0x0FFF);
        fat12_free(&mut f12, 4).unwrap();
        assert_eq!(fat12_get(&f12, 4).unwrap(), 0);
        assert_eq!(fat12_set(&mut f12, 2, 0x1000), Err(FatError::Corrupt));

        let mut f16 = vec![0u8; 32];
        fat16_set(&mut f16, 2, 0x1234).unwrap();
        assert_eq!(fat16_get(&f16, 2).unwrap(), 0x1234);
        let c16 = fat16_alloc(&mut f16, 4).unwrap();
        assert_eq!(c16, 3);
        assert_eq!(fat16_get(&f16, 3).unwrap(), 0xFFFF);
        fat16_free(&mut f16, 3).unwrap();
        assert_eq!(fat16_get(&f16, 3).unwrap(), 0);
    }
    #[test] fn lfn_encode_decode_and_file_size_guard() {
        let short = *b"LONGFI~1TXT";
        let name = "My Long Unicode File Name — Report 2026.txt";
        let entries = encode_lfn_entries(name, &short).unwrap();
        assert!(entries.len() >= 3);
        assert_eq!(decode_lfn_entries(&entries, &short).unwrap(), name);
        let mut bad = entries.clone();
        bad[0][13] ^= 1;
        assert_eq!(decode_lfn_entries(&bad, &short), Err(FatError::Corrupt));
        assert_eq!(check_fat_file_size(u32::MAX as u64), Ok(u32::MAX));
        assert_eq!(check_fat_file_size(u32::MAX as u64 + 1), Err(FatError::TooLarge));
    }
    #[test] fn fsck_fat_detects_clean_cycle_crosslink_and_oor() {
        let mut p = blank(); let v = Vol::open(&mut p).unwrap();
        create_file(&mut p, &v, "", "A.BIN", &[1u8; 1024]).unwrap();
        create_file(&mut p, &v, "", "B.BIN", &[2u8; 512]).unwrap();
        let clean = fsck_fat(&mut p, &v).unwrap();
        assert!(clean.is_clean());
        assert_eq!(clean.entries, 2);

        // Inject cycle in A.BIN
        let (_, a_first, _) = v.lookup(&mut p, "A.BIN").unwrap();
        let a_next = v.get(&mut p, a_first).unwrap();
        let o_next = (v.reserved * 512 + a_next as u64 * 4) as usize;
        let saved_next = p.0[o_next..o_next + 4].to_vec();
        p.0[o_next..o_next + 4].copy_from_slice(&a_first.to_le_bytes());
        let cyc = fsck_fat(&mut p, &v).unwrap();
        assert!(cyc.issues.contains(&FsckIssue::Cycle(a_first)));
        p.0[o_next..o_next + 4].copy_from_slice(&saved_next);

        // Inject cross-link: point B.BIN's cluster to A.BIN's first cluster
        let (_, b_first, _) = v.lookup(&mut p, "B.BIN").unwrap();
        let o_b = (v.reserved * 512 + b_first as u64 * 4) as usize;
        let saved_b = p.0[o_b..o_b + 4].to_vec();
        p.0[o_b..o_b + 4].copy_from_slice(&a_first.to_le_bytes());
        let xl = fsck_fat(&mut p, &v).unwrap();
        assert!(xl.issues.contains(&FsckIssue::CrossLinked(a_first)));

        // Inject out-of-range cluster link
        let bad_c = v.clusters + 10;
        p.0[o_b..o_b + 4].copy_from_slice(&bad_c.to_le_bytes());
        let oor = fsck_fat(&mut p, &v).unwrap();
        assert!(oor.issues.contains(&FsckIssue::OutOfRange(bad_c)));
        p.0[o_b..o_b + 4].copy_from_slice(&saved_b);
    }

    #[test] fn fat32_sector_cuts_preserve_existing_files_and_fsck_cleanliness() {
        #[derive(Clone)]
        struct CutFat { bytes: Vec<u8>, budget: Option<usize> }
        impl Part for CutFat {
            fn sectors(&self) -> u64 { (self.bytes.len() / 512) as u64 }
            fn read(&mut self, l: u64, b: &mut [u8]) -> bool {
                let s = l as usize * 512;
                self.bytes.get(s..s + b.len()).map_or(false, |x| { b.copy_from_slice(x); true })
            }
            fn write(&mut self, l: u64, b: &[u8]) -> bool {
                if let Some(rem) = &mut self.budget {
                    if *rem == 0 { return false; }
                    *rem -= 1;
                }
                let s = l as usize * 512;
                self.bytes.get_mut(s..s + b.len()).map_or(false, |x| { x.copy_from_slice(b); true })
            }
            fn flush(&mut self) -> bool {
                if let Some(rem) = &mut self.budget {
                    if *rem == 0 { return false; }
                    *rem -= 1;
                }
                true
            }
        }

        let base_img = blank();
        let mut base = CutFat { bytes: base_img.0, budget: None };
        let v = Vol::open(&mut base).unwrap();
        create_file(&mut base, &v, "", "KEEP.BIN", &[0x11u8; 1024]).unwrap();
        create_file(&mut base, &v, "", "TARGET.BIN", &[0x22u8; 1024]).unwrap();
        let snap = base.clone();

        // 1. Cut replace_file at every write/flush step: KEEP.BIN untouched, TARGET.BIN old or new, fsck clean!
        let new_bytes = vec![0x77u8; 1500];
        let mut replace_done = false;
        for cut in 0..64 {
            let mut d = snap.clone();
            d.budget = Some(cut);
            let res = replace_file(&mut d, &v, "", "TARGET.BIN", &new_bytes);
            d.budget = None;
            let rv = Vol::open(&mut d).unwrap();
            assert_eq!(rv.read_file(&mut d, "KEEP.BIN", 2048).unwrap(), vec![0x11u8; 1024]);
            let got = rv.read_file(&mut d, "TARGET.BIN", 2048).unwrap();
            assert!(got == vec![0x22u8; 1024] || got == new_bytes, "torn replace at cut {}", cut);
            assert!(fsck_fat(&mut d, &rv).unwrap().is_clean(), "fsck_fat failed at cut {}", cut);
            if res.is_ok() {
                assert_eq!(got, new_bytes);
                replace_done = true;
                break;
            }
        }
        assert!(replace_done);

        // 2. Cut delete_file at every write/flush step: KEEP.BIN untouched, TARGET.BIN present or deleted, fsck clean!
        let mut delete_done = false;
        for cut in 0..64 {
            let mut d = snap.clone();
            d.budget = Some(cut);
            let res = delete_file(&mut d, &v, "", "TARGET.BIN");
            d.budget = None;
            let rv = Vol::open(&mut d).unwrap();
            assert_eq!(rv.read_file(&mut d, "KEEP.BIN", 2048).unwrap(), vec![0x11u8; 1024]);
            match rv.read_file(&mut d, "TARGET.BIN", 2048) {
                Ok(got) => assert_eq!(got, vec![0x22u8; 1024]),
                Err(FatError::NotFound) => {}
                Err(other) => panic!("unexpected error after cut {}: {:?}", cut, other),
            }
            assert!(fsck_fat(&mut d, &rv).unwrap().is_clean(), "fsck_fat failed on delete cut {}", cut);
            if res.is_ok() {
                assert_eq!(rv.lookup(&mut d, "TARGET.BIN"), Err(FatError::NotFound));
                delete_done = true;
                break;
            }
        }
        assert!(delete_done);

        // 3. Dirty volume bit refuses all mutations cleanly with zero writes.
        let mut dirty_d = snap.clone();
        let fat1_off = (v.reserved * 512 + 4) as usize;
        dirty_d.bytes[fat1_off..fat1_off + 4].copy_from_slice(&0x0000_0000u32.to_le_bytes()); // clear clean bit
        let dirty_before = dirty_d.bytes.clone();
        assert_eq!(create_file(&mut dirty_d, &v, "", "NO.TXT", b"x"), Err(FatError::Dirty));
        assert_eq!(replace_file(&mut dirty_d, &v, "", "KEEP.BIN", b"x"), Err(FatError::Dirty));
        assert_eq!(delete_file(&mut dirty_d, &v, "", "KEEP.BIN"), Err(FatError::Dirty));
        assert_eq!(dirty_d.bytes, dirty_before);
    }
}
