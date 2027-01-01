//! Pure `no_std` exFAT volume verifier, formatter, and R/W engine.
//! Checked 64-bit arithmetic, zero `unsafe`, no floating-point.
extern crate alloc;

use alloc::{string::String, vec, vec::Vec};

pub trait ExfatPart {
    fn sectors(&self) -> u64;
    fn read(&mut self, lba: u64, buf: &mut [u8]) -> bool;
    fn write(&mut self, lba: u64, buf: &[u8]) -> bool;
    fn flush(&mut self) -> bool;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExfatError { Io, NotExfat, BadChecksum, Dirty, NotFound, Exists, NoSpace, BadName, TooLarge, Corrupt }

#[derive(Clone, Debug)]
pub struct ExfatVol {
    pub sector_size: u64,
    pub spc: u64,
    pub fat_offset: u64,
    pub fat_len: u64,
    pub heap_offset: u64,
    pub cluster_count: u32,
    pub root_cluster: u32,
    pub volume_flags: u16,
    pub bitmap_cluster: u32,
}

const EOC: u32 = 0xFFFF_FFFF;

fn rd(p: &mut dyn ExfatPart, lba: u64, n: usize) -> Result<Vec<u8>, ExfatError> {
    let end = lba.checked_add(n as u64).ok_or(ExfatError::Corrupt)?;
    if end > p.sectors() { return Err(ExfatError::Io); }
    let mut v = vec![0u8; n.checked_mul(512).ok_or(ExfatError::Corrupt)?];
    if !p.read(lba, &mut v) { return Err(ExfatError::Io); }
    Ok(v)
}

fn wr(p: &mut dyn ExfatPart, lba: u64, buf: &[u8]) -> Result<(), ExfatError> {
    let n = (buf.len() / 512) as u64;
    if buf.len() % 512 != 0 || lba.checked_add(n).map_or(true, |e| e > p.sectors()) { return Err(ExfatError::Io); }
    if !p.write(lba, buf) || !p.flush() { return Err(ExfatError::Io); }
    Ok(())
}

/// Compute exFAT 11-sector boot region checksum (skipping VolumeFlags 106..108 and PercentInUse 112).
pub fn boot_checksum(region11: &[u8]) -> u32 {
    let mut sum = 0u32;
    for (i, &b) in region11.iter().enumerate() {
        if i == 106 || i == 107 || i == 112 { continue; }
        sum = sum.rotate_right(1).wrapping_add(b as u32);
    }
    sum
}

/// Compute exFAT directory entry-set checksum (skipping bytes 2..4 of primary 0x85 entry).
pub fn entry_set_checksum(entries: &[[u8; 32]]) -> u16 {
    let mut sum = 0u16;
    for (ei, e) in entries.iter().enumerate() {
        for (bi, &b) in e.iter().enumerate() {
            if ei == 0 && (bi == 2 || bi == 3) { continue; }
            sum = sum.rotate_right(1).wrapping_add(b as u16);
        }
    }
    sum
}

/// Format a blank 512-byte-sector partition as a clean exFAT volume.
pub fn format_exfat(p: &mut dyn ExfatPart, sectors: u64, spc_shift: u8) -> Result<ExfatVol, ExfatError> {
    if sectors < 64 || sectors > p.sectors() || sectors > u32::MAX as u64 || spc_shift > 12 { return Err(ExfatError::Corrupt); }
    let spc = 1u64.checked_shl(spc_shift as u32).ok_or(ExfatError::Corrupt)?;
    let fat_offset = 24u64;
    let approx_clusters = sectors.saturating_sub(fat_offset) / spc;
    let fat_len = ((approx_clusters.checked_add(2).ok_or(ExfatError::Corrupt)?).checked_mul(4).ok_or(ExfatError::Corrupt)?).div_ceil(512).max(1);
    let heap_offset = fat_offset.checked_add(fat_len).ok_or(ExfatError::Corrupt)?;
    if heap_offset >= sectors { return Err(ExfatError::NoSpace); }
    let cluster_count = u32::try_from((sectors - heap_offset) / spc).map_err(|_| ExfatError::Corrupt)?;
    if cluster_count < 4 { return Err(ExfatError::NoSpace); }
    let fat_len_field = u32::try_from(fat_len).map_err(|_| ExfatError::Corrupt)?;
    let heap_offset_field = u32::try_from(heap_offset).map_err(|_| ExfatError::Corrupt)?;
    let bitmap_bytes = (cluster_count as u64).div_ceil(8);
    if bitmap_bytes > spc.checked_mul(512).ok_or(ExfatError::Corrupt)? { return Err(ExfatError::NoSpace); }

    let mut scan = 0u64;
    while scan < sectors {
        let count = (sectors - scan).min(8) as usize;
        if rd(p, scan, count)?.iter().any(|&byte| byte != 0) { return Err(ExfatError::Corrupt); }
        scan += count as u64;
    }

    let mut boot = vec![0u8; 11 * 512];
    boot[0..3].copy_from_slice(&[0xEB, 0x76, 0x90]);
    boot[3..11].copy_from_slice(b"EXFAT   ");
    boot[72..80].copy_from_slice(&sectors.to_le_bytes());
    boot[80..84].copy_from_slice(&(fat_offset as u32).to_le_bytes());
    boot[84..88].copy_from_slice(&fat_len_field.to_le_bytes());
    boot[88..92].copy_from_slice(&heap_offset_field.to_le_bytes());
    boot[92..96].copy_from_slice(&cluster_count.to_le_bytes());
    boot[96..100].copy_from_slice(&3u32.to_le_bytes()); // root cluster = 3 (bitmap = 2)
    boot[104..106].copy_from_slice(&0x0100u16.to_le_bytes());
    boot[108] = 9; // 512 bytes/sector
    boot[109] = spc_shift;
    boot[110] = 1; // 1 FAT
    boot[111] = 0x80;
    boot[510] = 0x55; boot[511] = 0xAA;
    let csum = boot_checksum(&boot);
    let mut csec = vec![0u8; 512];
    for ch in csec.chunks_exact_mut(4) { ch.copy_from_slice(&csum.to_le_bytes()); }
    wr(p, 0, &boot)?; wr(p, 11, &csec)?;
    wr(p, 12, &boot)?; wr(p, 23, &csec)?;

    let mut fat = vec![0u8; 512];
    fat[0..4].copy_from_slice(&0xFFFF_FFF8u32.to_le_bytes());
    fat[4..8].copy_from_slice(&EOC.to_le_bytes());
    fat[8..12].copy_from_slice(&EOC.to_le_bytes()); // cluster 2: bitmap
    fat[12..16].copy_from_slice(&EOC.to_le_bytes()); // cluster 3: root dir
    wr(p, fat_offset, &fat)?;

    let cbytes = (spc as usize) * 512;
    let mut bm = vec![0u8; cbytes];
    bm[0] = 0b0000_0011; // clusters 2 & 3 allocated
    wr(p, heap_offset, &bm)?;

    let mut root = vec![0u8; cbytes];
    root[0] = 0x81; // Allocation Bitmap directory entry
    root[20..24].copy_from_slice(&2u32.to_le_bytes());
    root[24..32].copy_from_slice(&bitmap_bytes.to_le_bytes());
    wr(p, heap_offset.checked_add(spc).ok_or(ExfatError::Corrupt)?, &root)?;

    ExfatVol::open(p)
}

impl ExfatVol {
    pub fn open(p: &mut dyn ExfatPart) -> Result<Self, ExfatError> {
        let region = rd(p, 0, 11)?;
        if &region[3..11] != b"EXFAT   " || region[510..512] != [0x55, 0xAA] { return Err(ExfatError::NotExfat); }
        let csec = rd(p, 11, 1)?;
        let expected = boot_checksum(&region);
        for ch in csec.chunks_exact(4) {
            if u32::from_le_bytes([ch[0], ch[1], ch[2], ch[3]]) != expected { return Err(ExfatError::BadChecksum); }
        }
        if region[108] != 9 || region[109] > 12 { return Err(ExfatError::Corrupt); }
        let spc = 1u64 << (region[109] as u32);
        let u32l = |o: usize| u32::from_le_bytes([region[o], region[o+1], region[o+2], region[o+3]]);
        let fat_offset = u32l(80) as u64;
        let fat_len = u32l(84) as u64;
        let heap_offset = u32l(88) as u64;
        let cluster_count = u32l(92);
        let root_cluster = u32l(96);
        let volume_flags = u16::from_le_bytes([region[106], region[107]]);
        if fat_offset < 24 || fat_len == 0 || heap_offset < fat_offset.checked_add(fat_len).ok_or(ExfatError::Corrupt)? || cluster_count < 2 || root_cluster < 2 || root_cluster >= cluster_count.checked_add(2).ok_or(ExfatError::Corrupt)? {
            return Err(ExfatError::Corrupt);
        }
        Ok(Self { sector_size: 512, spc, fat_offset, fat_len, heap_offset, cluster_count, root_cluster, volume_flags, bitmap_cluster: 2 })
    }

    pub fn is_dirty(&self) -> bool { self.volume_flags & 0x0002 != 0 }
    fn require_clean(&self) -> Result<(), ExfatError> { if self.is_dirty() { Err(ExfatError::Dirty) } else { Ok(()) } }
    fn cbytes(&self) -> usize { (self.spc * self.sector_size) as usize }
    fn clba(&self, c: u32) -> Result<u64, ExfatError> {
        if c < 2 || c >= self.cluster_count.checked_add(2).ok_or(ExfatError::Corrupt)? { return Err(ExfatError::Corrupt); }
        self.heap_offset.checked_add((c as u64 - 2).checked_mul(self.spc).ok_or(ExfatError::Corrupt)?).ok_or(ExfatError::Corrupt)
    }

    fn fat_get(&self, p: &mut dyn ExfatPart, c: u32) -> Result<u32, ExfatError> {
        let sec = (c as u64) / 128;
        if sec >= self.fat_len { return Err(ExfatError::Corrupt); }
        let b = rd(p, self.fat_offset.checked_add(sec).ok_or(ExfatError::Corrupt)?, 1)?;
        let o = ((c as usize) % 128) * 4;
        Ok(u32::from_le_bytes([b[o], b[o+1], b[o+2], b[o+3]]))
    }

    fn fat_set(&self, p: &mut dyn ExfatPart, c: u32, val: u32) -> Result<(), ExfatError> {
        let sec = (c as u64) / 128;
        if sec >= self.fat_len { return Err(ExfatError::Corrupt); }
        let lba = self.fat_offset.checked_add(sec).ok_or(ExfatError::Corrupt)?;
        let mut b = rd(p, lba, 1)?;
        let o = ((c as usize) % 128) * 4;
        b[o..o+4].copy_from_slice(&val.to_le_bytes());
        wr(p, lba, &b)
    }

    fn alloc_clusters(&self, p: &mut dyn ExfatPart, count: usize) -> Result<Vec<u32>, ExfatError> {
        if count == 0 { return Ok(Vec::new()); }
        let bm_lba = self.clba(self.bitmap_cluster)?;
        let mut bm = rd(p, bm_lba, self.spc as usize)?;
        let mut out = Vec::with_capacity(count);
        for idx in 0..self.cluster_count {
            let byte = (idx / 8) as usize;
            let bit = 1u8 << (idx % 8);
            if byte >= bm.len() { break; }
            if bm[byte] & bit == 0 {
                bm[byte] |= bit;
                out.push(idx + 2);
                if out.len() == count { break; }
            }
        }
        if out.len() < count { return Err(ExfatError::NoSpace); }
        wr(p, bm_lba, &bm)?;
        for (i, &c) in out.iter().enumerate() {
            self.fat_set(p, c, out.get(i + 1).copied().unwrap_or(EOC))?;
        }
        Ok(out)
    }

    fn free_chain(&self, p: &mut dyn ExfatPart, first: u32) -> Result<(), ExfatError> {
        if first == 0 { return Ok(()); }
        let chain = self.chain(p, first)?;
        let bm_lba = self.clba(self.bitmap_cluster)?;
        let mut bm = rd(p, bm_lba, self.spc as usize)?;
        for &c in &chain {
            let idx = (c - 2) as usize;
            if idx / 8 < bm.len() { bm[idx / 8] &= !(1u8 << (idx % 8)); }
            self.fat_set(p, c, 0)?;
        }
        wr(p, bm_lba, &bm)
    }

    fn chain(&self, p: &mut dyn ExfatPart, start: u32) -> Result<Vec<u32>, ExfatError> {
        let mut out = Vec::new();
        let mut c = start;
        while c >= 2 && c < 0xFFFF_FFF8 {
            if out.len() >= self.cluster_count as usize || out.contains(&c) { return Err(ExfatError::Corrupt); }
            out.push(c);
            c = self.fat_get(p, c)?;
        }
        if start != 0 && out.is_empty() { return Err(ExfatError::Corrupt); }
        Ok(out)
    }

    fn parse_dir(&self, raw: &[u8]) -> Vec<(String, bool, u32, u64, usize, usize)> {
        let slots: Vec<&[u8]> = raw.chunks_exact(32).collect();
        let mut out = Vec::new();
        let mut i = 0usize;
        while i < slots.len() {
            let e = slots[i];
            if e[0] == 0 { break; }
            if e[0] == 0x85 {
                let sec = e[1] as usize;
                if sec >= 2 && i + sec < slots.len() && slots[i + 1][0] == 0xC0 {
                    let mut set = Vec::with_capacity(sec + 1);
                    let mut valid_c1 = true;
                    for k in 0..=sec {
                        if k >= 2 && slots[i + k][0] != 0xC1 { valid_c1 = false; break; }
                        let mut arr = [0u8; 32];
                        arr.copy_from_slice(slots[i + k]);
                        set.push(arr);
                    }
                    let stored_csum = u16::from_le_bytes([e[2], e[3]]);
                    if !valid_c1 || (stored_csum != 0 && entry_set_checksum(&set) != stored_csum) {
                        i += 1;
                        continue;
                    }
                    let attr = u16::from_le_bytes([e[4], e[5]]);
                    let st = slots[i + 1];
                    let nlen = st[3] as usize;
                    let first = u32::from_le_bytes([st[20], st[21], st[22], st[23]]);
                    let size = u64::from_le_bytes([st[24], st[25], st[26], st[27], st[28], st[29], st[30], st[31]]);
                    let mut units = Vec::with_capacity(nlen);
                    for k in 2..=sec {
                        for ch in slots[i + k][2..32].chunks_exact(2) {
                            if units.len() < nlen { units.push(u16::from_le_bytes([ch[0], ch[1]])); }
                        }
                    }
                    out.push((String::from_utf16_lossy(&units), attr & 0x10 != 0, first, size, i, sec + 1));
                    i += sec + 1;
                    continue;
                }
            }
            i += 1;
        }
        out
    }

    fn lookup(&self, p: &mut dyn ExfatPart, path: &str) -> Result<(bool, u32, u64), ExfatError> {
        let mut cur = (true, self.root_cluster, 0u64);
        for comp in path.split(['/', '\\']).filter(|s| !s.is_empty()) {
            if !cur.0 { return Err(ExfatError::NotFound); }
            let raw = rd(p, self.clba(cur.1)?, self.spc as usize)?;
            let hit = self.parse_dir(&raw).into_iter().find(|x| x.0.eq_ignore_ascii_case(comp)).ok_or(ExfatError::NotFound)?;
            cur = (hit.1, hit.2, hit.3);
        }
        Ok(cur)
    }

    fn build_entry_set(name: &str, is_dir: bool, first: u32, size: u64) -> Result<Vec<[u8; 32]>, ExfatError> {
        if name.is_empty() || name.contains('/') || name.contains('\\') || name.contains('\0') { return Err(ExfatError::BadName); }
        let units: Vec<u16> = name.encode_utf16().collect();
        if units.len() > 255 { return Err(ExfatError::BadName); }
        let name_ents = units.len().div_ceil(15);
        let mut set = vec![[0u8; 32]; 2 + name_ents];
        set[0][0] = 0x85;
        set[0][1] = (1 + name_ents) as u8;
        set[0][4..6].copy_from_slice(&(if is_dir { 0x0010u16 } else { 0x0020u16 }).to_le_bytes());
        set[1][0] = 0xC0;
        set[1][1] = 0x01; // AllocationPossible
        set[1][3] = units.len() as u8;
        set[1][8..16].copy_from_slice(&size.to_le_bytes());
        set[1][20..24].copy_from_slice(&first.to_le_bytes());
        set[1][24..32].copy_from_slice(&size.to_le_bytes());
        for (ni, chunk) in units.chunks(15).enumerate() {
            set[2 + ni][0] = 0xC1;
            for (ci, &u) in chunk.iter().enumerate() {
                set[2 + ni][2 + ci * 2..4 + ci * 2].copy_from_slice(&u.to_le_bytes());
            }
        }
        let csum = entry_set_checksum(&set);
        set[0][2..4].copy_from_slice(&csum.to_le_bytes());
        Ok(set)
    }

    pub fn mkdir(&self, p: &mut dyn ExfatPart, parent: &str, name: &str) -> Result<(), ExfatError> {
        self.require_clean()?;
        let preflight_set = Self::build_entry_set(name, true, 0, 0)?;
        let (is_dir, pc, _) = self.lookup(p, parent)?;
        if !is_dir { return Err(ExfatError::NotFound); }
        let mut raw = rd(p, self.clba(pc)?, self.spc as usize)?;
        if self.parse_dir(&raw).iter().any(|x| x.0.eq_ignore_ascii_case(name)) { return Err(ExfatError::Exists); }
        let pos = Self::find_free_slots(&raw, preflight_set.len()).ok_or(ExfatError::NoSpace)?;
        let cl = self.alloc_clusters(p, 1)?[0];
        wr(p, self.clba(cl)?, &vec![0u8; self.cbytes()])?;
        let set = Self::build_entry_set(name, true, cl, 0)?;
        for (k, e) in set.iter().enumerate() { raw[(pos + k) * 32..(pos + k + 1) * 32].copy_from_slice(e); }
        wr(p, self.clba(pc)?, &raw)
    }

    fn find_free_slots(raw: &[u8], needed: usize) -> Option<usize> {
        let slots: Vec<&[u8]> = raw.chunks_exact(32).collect();
        if needed == 0 || needed > slots.len() { return None; }
        let mut run_start = 0usize;
        let mut run_len = 0usize;
        for (idx, s) in slots.iter().enumerate() {
            if s[0] == 0 || (s[0] & 0x80) == 0 {
                if run_len == 0 { run_start = idx; }
                run_len += 1;
                if run_len >= needed { return Some(run_start); }
                if s[0] == 0 {
                    // All remaining slots after end-of-directory marker are free.
                    return (run_start + needed <= slots.len()).then_some(run_start);
                }
            } else {
                run_len = 0;
            }
        }
        None
    }

    pub fn create_file(&self, p: &mut dyn ExfatPart, parent: &str, name: &str, data: &[u8]) -> Result<(), ExfatError> {
        self.require_clean()?;
        let preflight_set = Self::build_entry_set(name, false, 0, data.len() as u64)?;
        let (is_dir, pc, _) = self.lookup(p, parent)?;
        if !is_dir { return Err(ExfatError::NotFound); }
        let mut raw = rd(p, self.clba(pc)?, self.spc as usize)?;
        if self.parse_dir(&raw).iter().any(|x| x.0.eq_ignore_ascii_case(name)) { return Err(ExfatError::Exists); }
        let pos = Self::find_free_slots(&raw, preflight_set.len()).ok_or(ExfatError::NoSpace)?;
        let cb = self.cbytes();
        let clusters = self.alloc_clusters(p, data.len().div_ceil(cb))?;
        for (&c, chunk) in clusters.iter().zip(data.chunks(cb)) {
            let mut b = vec![0u8; cb];
            b[..chunk.len()].copy_from_slice(chunk);
            wr(p, self.clba(c)?, &b)?;
        }
        let set = Self::build_entry_set(name, false, clusters.first().copied().unwrap_or(0), data.len() as u64)?;
        for (k, e) in set.iter().enumerate() { raw[(pos + k) * 32..(pos + k + 1) * 32].copy_from_slice(e); }
        wr(p, self.clba(pc)?, &raw)
    }

    pub fn read_file(&self, p: &mut dyn ExfatPart, path: &str, max: usize) -> Result<Vec<u8>, ExfatError> {
        let (is_dir, first, size) = self.lookup(p, path)?;
        if is_dir { return Err(ExfatError::NotFound); }
        let size_u = usize::try_from(size).map_err(|_| ExfatError::TooLarge)?;
        if size_u > max { return Err(ExfatError::TooLarge); }
        let mut out = Vec::with_capacity(size_u);
        for c in self.chain(p, first)? {
            if out.len() >= size_u { break; }
            out.extend_from_slice(&rd(p, self.clba(c)?, self.spc as usize)?);
        }
        if out.len() < size_u { return Err(ExfatError::Corrupt); }
        out.truncate(size_u);
        Ok(out)
    }

    pub fn delete_file(&self, p: &mut dyn ExfatPart, parent: &str, name: &str) -> Result<(), ExfatError> {
        self.require_clean()?;
        let (is_dir, pc, _) = self.lookup(p, parent)?;
        if !is_dir { return Err(ExfatError::NotFound); }
        let mut raw = rd(p, self.clba(pc)?, self.spc as usize)?;
        let hit = self.parse_dir(&raw).into_iter().find(|x| !x.1 && x.0.eq_ignore_ascii_case(name)).ok_or(ExfatError::NotFound)?;
        for k in 0..hit.5 { raw[(hit.4 + k) * 32] &= 0x7F; } // clear InUse bit
        wr(p, self.clba(pc)?, &raw)?;
        self.free_chain(p, hit.2)
    }

    /// Copy-on-write file creation or replacement: writes new data into fresh clusters
    /// and commits the directory entry-set BEFORE releasing the prior cluster chain,
    /// so an allocation or I/O failure never destroys the previous file contents.
    pub fn write_file(&self, p: &mut dyn ExfatPart, parent: &str, name: &str, data: &[u8]) -> Result<(), ExfatError> {
        self.require_clean()?;
        let preflight_set = Self::build_entry_set(name, false, 0, data.len() as u64)?;
        let (is_dir, pc, _) = self.lookup(p, parent)?;
        if !is_dir { return Err(ExfatError::NotFound); }
        let mut raw = rd(p, self.clba(pc)?, self.spc as usize)?;
        let existing = self.parse_dir(&raw).into_iter().find(|x| x.0.eq_ignore_ascii_case(name));
        if let Some(ref hit) = existing {
            if hit.1 { return Err(ExfatError::Exists); }
        }
        let slot_pos = match &existing {
            Some(hit) if hit.5 == preflight_set.len() => hit.4,
            _ => Self::find_free_slots(&raw, preflight_set.len()).ok_or(ExfatError::NoSpace)?,
        };
        let cb = self.cbytes();
        let clusters = self.alloc_clusters(p, data.len().div_ceil(cb))?;
        for (&c, chunk) in clusters.iter().zip(data.chunks(cb)) {
            let mut b = vec![0u8; cb];
            b[..chunk.len()].copy_from_slice(chunk);
            wr(p, self.clba(c)?, &b)?;
        }
        let set = Self::build_entry_set(name, false, clusters.first().copied().unwrap_or(0), data.len() as u64)?;
        if let Some(ref hit) = existing {
            if hit.4 != slot_pos {
                for k in 0..hit.5 { raw[(hit.4 + k) * 32] &= 0x7F; }
            }
        }
        for (k, e) in set.iter().enumerate() { raw[(slot_pos + k) * 32..(slot_pos + k + 1) * 32].copy_from_slice(e); }
        wr(p, self.clba(pc)?, &raw)?;
        if let Some(hit) = existing {
            self.free_chain(p, hit.2)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    struct MemPart(Vec<u8>);
    impl ExfatPart for MemPart {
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

    #[test]
    fn format_rw_unicode_and_dirty_refusal() {
        let mut p = MemPart(vec![0u8; 256 * 512]);
        let v = format_exfat(&mut p, 256, 2).unwrap(); // 2 KiB clusters
        assert!(!v.is_dirty());
        v.mkdir(&mut p, "", "Docs").unwrap();
        let long = "Unicode Report — 2026 (exFAT).txt";
        v.create_file(&mut p, "Docs", long, b"hello exfat").unwrap();
        assert_eq!(v.read_file(&mut p, &alloc::format!("Docs/{}", long), 64).unwrap(), b"hello exfat");
        v.write_file(&mut p, "Docs", long, b"updated payload!").unwrap();
        assert_eq!(v.read_file(&mut p, &alloc::format!("Docs/{}", long), 64).unwrap(), b"updated payload!");
        v.delete_file(&mut p, "Docs", long).unwrap();
        assert_eq!(v.read_file(&mut p, &alloc::format!("Docs/{}", long), 64), Err(ExfatError::NotFound));

        // Corrupt boot checksum -> refused
        p.0[11 * 512] ^= 0xFF;
        assert_eq!(ExfatVol::open(&mut p).unwrap_err(), ExfatError::BadChecksum);
        p.0[11 * 512] ^= 0xFF;

        // Mark VolumeDirty bit (0x0002 at offset 106) -> opens R/O, refuses writes
        p.0[106] |= 0x02;
        let dirty = ExfatVol::open(&mut p).unwrap();
        assert!(dirty.is_dirty());
        assert_eq!(dirty.create_file(&mut p, "", "X.TXT", b"no"), Err(ExfatError::Dirty));
        assert_eq!(dirty.mkdir(&mut p, "", "NOPE"), Err(ExfatError::Dirty));
    }

    #[test]
    fn formatter_refuses_nonblank_and_unreadable_targets_without_writing() {
        let mut nonblank = MemPart(vec![0u8; 128 * 512]);
        nonblank.0[127 * 512 + 19] = 1;
        let before = nonblank.0.clone();
        assert!(matches!(format_exfat(&mut nonblank, 128, 1), Err(ExfatError::Corrupt)));
        assert_eq!(nonblank.0, before);

        struct ReadFailPart(MemPart);
        impl ExfatPart for ReadFailPart {
            fn sectors(&self) -> u64 { self.0.sectors() }
            fn read(&mut self, lba: u64, buf: &mut [u8]) -> bool {
                if lba == 8 { return false; }
                self.0.read(lba, buf)
            }
            fn write(&mut self, lba: u64, buf: &[u8]) -> bool { self.0.write(lba, buf) }
            fn flush(&mut self) -> bool { self.0.flush() }
        }
        let mut unreadable = ReadFailPart(MemPart(vec![0u8; 128 * 512]));
        let before = unreadable.0.0.clone();
        assert!(matches!(format_exfat(&mut unreadable, 128, 1), Err(ExfatError::Io)));
        assert_eq!(unreadable.0.0, before);
    }

    #[test]
    fn cow_write_preserves_old_file_on_nospace_and_sector_cuts() {
        #[derive(Clone)]
        struct CutExfat { bytes: Vec<u8>, budget: Option<usize> }
        impl ExfatPart for CutExfat {
            fn sectors(&self) -> u64 { (self.bytes.len() / 512) as u64 }
            fn read(&mut self, lba: u64, buf: &mut [u8]) -> bool {
                let s = (lba as usize) * 512;
                self.bytes.get(s..s + buf.len()).map_or(false, |x| { buf.copy_from_slice(x); true })
            }
            fn write(&mut self, lba: u64, buf: &[u8]) -> bool {
                if let Some(rem) = &mut self.budget {
                    if *rem == 0 { return false; }
                    *rem -= 1;
                }
                let s = (lba as usize) * 512;
                self.bytes.get_mut(s..s + buf.len()).map_or(false, |x| { x.copy_from_slice(buf); true })
            }
            fn flush(&mut self) -> bool {
                if let Some(rem) = &mut self.budget {
                    if *rem == 0 { return false; }
                    *rem -= 1;
                }
                true
            }
        }

        let mut base = CutExfat { bytes: vec![0u8; 128 * 512], budget: None };
        let v = format_exfat(&mut base, 128, 1).unwrap(); // 1 KiB clusters
        v.create_file(&mut base, "", "KEEP.TXT", b"original-payload-intact").unwrap();

        // 1. Oversized overwrite fails with NoSpace WITHOUT destroying KEEP.TXT!
        let err = v.write_file(&mut base, "", "KEEP.TXT", &vec![0xAB; 200 * 1024]).unwrap_err();
        assert_eq!(err, ExfatError::NoSpace);
        assert_eq!(v.read_file(&mut base, "KEEP.TXT", 1024).unwrap(), b"original-payload-intact");

        // 2. Power-cut at every write/flush boundary leaves either complete old or complete new payload!
        let snap = base.clone();
        let new_payload = vec![0x5Au8; 2500];
        let mut finished = false;
        for cut in 0..64 {
            let mut d = snap.clone();
            d.budget = Some(cut);
            let res = v.write_file(&mut d, "", "KEEP.TXT", &new_payload);
            d.budget = None;
            let reopen = ExfatVol::open(&mut d).unwrap();
            let got = reopen.read_file(&mut d, "KEEP.TXT", 8192).unwrap();
            assert!(
                got == b"original-payload-intact" || got == new_payload,
                "torn exFAT payload at cut {}",
                cut
            );
            if res.is_ok() {
                assert_eq!(got, new_payload);
                finished = true;
                break;
            }
        }
        assert!(finished);

        // 3. Corrupted directory entry-set checksum is rejected rather than exposing torn metadata.
        let root_lba = v.clba(v.root_cluster).unwrap() as usize;
        // First 32B slot in root is 0x81 bitmap, second slot (offset 32) is 0x85 file entry.
        base.bytes[root_lba * 512 + 32 + 2] ^= 0xFF;
        assert_eq!(v.read_file(&mut base, "KEEP.TXT", 8192), Err(ExfatError::NotFound));
    }
}
