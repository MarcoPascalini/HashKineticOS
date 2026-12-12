// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Read-only Linux filesystem drivers. No mount path can modify the source volume.
use alloc::{collections::BTreeSet, string::String, vec, vec::Vec};
use super::foreignfs::{Entry, Source};
fn u16le(b: &[u8], o: usize) -> Option<u16> { Some(u16::from_le_bytes(b.get(o..o + 2)?.try_into().ok()?)) }
fn u32le(b: &[u8], o: usize) -> Option<u32> { Some(u32::from_le_bytes(b.get(o..o + 4)?.try_into().ok()?)) }
fn u64le(b: &[u8], o: usize) -> Option<u64> { Some(u64::from_le_bytes(b.get(o..o + 8)?.try_into().ok()?)) }
fn be16(b: &[u8], o: usize) -> Option<u16> { Some(u16::from_be_bytes(b.get(o..o + 2)?.try_into().ok()?)) }
fn be32(b: &[u8], o: usize) -> Option<u32> { Some(u32::from_be_bytes(b.get(o..o + 4)?.try_into().ok()?)) }
fn be64(b: &[u8], o: usize) -> Option<u64> { Some(u64::from_be_bytes(b.get(o..o + 8)?.try_into().ok()?)) }
fn get<S: Source>(s: &mut S, off: u64, len: usize) -> Option<Vec<u8>> {
    if len > 16 * 1024 * 1024 || off.checked_add(len as u64)? > s.len() { return None; }
    let mut b = vec![0; len]; if s.read_at(off, &mut b) { Some(b) } else { None }
}
fn text(b: &[u8]) -> Option<String> { core::str::from_utf8(b).ok().map(String::from) }

/// Superblock allocation counters, in bytes. Reject dirty or recovery-needed
/// volumes and unsupported bigalloc accounting rather than guessing.
pub fn ext4_usage<S: Source>(s: &mut S) -> Option<(u64, u64)> {
    let sb = get(s, 1024, 1024)?;
    if u16le(&sb, 56)? != 0xef53 || u16le(&sb, 58)? != 1 { return None; }
    let incompat = u32le(&sb, 96)?;
    if incompat & 4 != 0 || u32le(&sb, 100)? & 0x200 != 0 { return None; }
    let block = 1024u64.checked_shl(u32le(&sb, 24)?)?;
    if !matches!(block, 1024 | 2048 | 4096) { return None; }
    let mut total = u32le(&sb, 4)? as u64;
    let mut free = u32le(&sb, 12)? as u64;
    if incompat & 0x80 != 0 {
        total |= (u32le(&sb, 336)? as u64) << 32;
        free |= (u32le(&sb, 344)? as u64) << 32;
    }
    let bytes = total.checked_mul(block)?;
    if total == 0 || bytes > s.len() || free > total { return None; }
    Some((total.checked_sub(free)?.checked_mul(block)?, bytes))
}

/// Single-device Btrfs logical allocation counters. These are not physical
/// free space estimates (DUP metadata and chunk reservations affect that).
pub fn btrfs_usage<S: Source>(s: &mut S) -> Option<(u64,u64)> {
    let sb = get(s, 65536, 4096)?;
    if sb.get(64..72)? != b"_BHRfS_M" || u64le(&sb,48)? != 65536 || u64le(&sb,136)? != 1 { return None; }
    if u64le(&sb,96)? != 0 { return None; } // pending tree log
    let total = u64le(&sb,112)?;
    let used = u64le(&sb,120)?;
    let sector = u32le(&sb,144)? as u64;
    if !matches!(sector,4096|8192|16384|32768|65536) || total == 0 || total > s.len() || used > total || total % sector != 0 || used % sector != 0 { return None; }
    // Only CRC32C superblocks are currently qualified for accounting.
    if u16le(&sb,196)? != 0 { return None; }
    let mut crc = !0u32;
    for &byte in &sb[32..] { crc ^= byte as u32; for _ in 0..8 { crc = (crc >> 1) ^ (0x82f63b78 & 0u32.wrapping_sub(crc & 1)); } }
    if !crc != u32le(&sb,0)? { return None; }
    Some((used,total))
}

struct Ext4<'a, S: Source> {
    s: &'a mut S, block: u64, inodes_per_group: u32, inode_size: usize,
    desc_size: usize, gdt: u64, groups: u32, is64: bool,
}
pub fn ext4<S: Source>(s: &mut S) -> Option<Vec<Entry>> {
    let sb = get(s, 1024, 1024)?; if u16le(&sb, 56)? != 0xef53 { return None; }
    let block = 1024u64.checked_shl(u32le(&sb, 24)?)?;
    let first = u32le(&sb, 20)? as u64; let blocks_lo = u32le(&sb, 4)? as u64;
    let blocks = blocks_lo | ((u32le(&sb, 336)? as u64) << 32); if blocks == 0 { return None; }
    let bpg = u32le(&sb, 32)?; let ipg = u32le(&sb, 40)?;
    if !matches!(block, 1024 | 2048 | 4096) || bpg == 0 || ipg == 0 { return None; }
    let groups = blocks.div_ceil(bpg as u64).min(u32::MAX as u64) as u32;
    let incompat = u32le(&sb, 96)?; let is64 = incompat & 0x80 != 0;
    let desc_size = if is64 { u16le(&sb, 254)?.max(32) as usize } else { 32 };
    let inode_size = u16le(&sb, 88)? as usize;
    if inode_size < 128 || inode_size > block as usize || desc_size > 4096 { return None; }
    let gdt = (first + 1) * block;
    let mut fs = Ext4 { s, block, inodes_per_group: ipg, inode_size, desc_size, gdt, groups, is64 };
    let mut active = BTreeSet::new(); fs.entry(2, String::new(), 0, &mut active)?.map(|e| e.children)
}
impl<'a, S: Source> Ext4<'a, S> {
    fn inode(&mut self, number: u32) -> Option<Vec<u8>> {
        if number == 0 { return None; }
        let n = number - 1; let group = n / self.inodes_per_group; let index = n % self.inodes_per_group;
        if group >= self.groups { return None; }
        let d = get(self.s, self.gdt + group as u64 * self.desc_size as u64, self.desc_size)?;
        let mut table = u32le(&d, 8)? as u64; if self.is64 && self.desc_size >= 64 { table |= (u32le(&d, 40)? as u64) << 32; }
        get(self.s, table * self.block + index as u64 * self.inode_size as u64, self.inode_size)
    }
    fn extent_blocks(&mut self, data: &[u8], depth: usize, out: &mut Vec<(u32, u64, u16)>) -> Option<()> {
        if depth > 5 || data.len() < 12 || u16le(data, 0)? != 0xf30a { return None; }
        let n = u16le(data, 2)? as usize; let max = u16le(data, 4)? as usize; let level = u16le(data, 6)?;
        if n > max || (level == 0 && 12 + n * 12 > data.len()) || (level > 0 && 12 + n * 12 > data.len()) { return None; }
        for i in 0..n {
            let p = 12 + i * 12;
            if level == 0 {
                let logical = u32le(data, p)?; let len = u16le(data, p + 4)? & 0x7fff;
                if len == 0 { return None; }
                let physical = (u16le(data, p + 6)? as u64) << 32 | u32le(data, p + 8)? as u64;
                out.push((logical, physical, len));
            } else {
                let physical = u32le(data, p + 4)? as u64 | ((u16le(data, p + 8)? as u64) << 32);
                let child = get(self.s, physical * self.block, self.block as usize)?;
                self.extent_blocks(&child, depth + 1, out)?;
            }
        }
        Some(())
    }
    fn indirect(&mut self, block: u32, level: usize, out: &mut Vec<u64>) -> Option<()> {
        if level == 0 || level > 3 { return None; }
        let b = get(self.s, block as u64 * self.block, self.block as usize)?;
        for p in b.chunks_exact(4).map(|x| u32::from_le_bytes(x.try_into().unwrap())) {
            if p == 0 { continue; }
            if level == 1 { out.push(p as u64); } else { self.indirect(p, level - 1, out)?; }
        }
        Some(())
    }
    fn data(&mut self, inode: &[u8]) -> Option<Vec<u8>> {
        let size = u32le(inode, 4)? as u64 | ((u32le(inode, 108)? as u64) << 32);
        if size > 8 * 1024 * 1024 { return None; }
        let size = size as usize; if size == 0 { return Some(Vec::new()); }
        let flags = u32le(inode, 32)?; if flags & 0x1000_0000 != 0 { return None; } // Inline-data layout is rejected, never zero-filled.
        let ib = inode.get(40..100)?;
        let mut out = vec![0; size];
        if flags & 0x80000 != 0 {
            let mut extents = Vec::new(); self.extent_blocks(ib, 0, &mut extents)?;
            for (logical, physical, len) in extents {
                for i in 0..len as u32 {
                    let l = logical.checked_add(i)? as u64; let dst = l * self.block;
                    if dst >= size as u64 { continue; }
                    let b = get(self.s, (physical + i as u64) * self.block, self.block as usize)?;
                    let n = (size as u64 - dst).min(self.block) as usize; out[dst as usize..dst as usize + n].copy_from_slice(&b[..n]);
                }
            }
        } else {
            let mut blocks = Vec::new();
            for i in 0..12 { let b = u32le(ib, i * 4)?; if b != 0 { blocks.push(b as u64); } }
            for level in 1..=3 { let b = u32le(ib, 48 + (level - 1) * 4)?; if b != 0 { self.indirect(b, level, &mut blocks)?; } }
            for (i, p) in blocks.into_iter().enumerate() {
                let dst = i * self.block as usize; if dst >= size { break; }
                let b = get(self.s, p * self.block, self.block as usize)?; let n = (size - dst).min(self.block as usize);
                out[dst..dst + n].copy_from_slice(&b[..n]);
            }
        }
        Some(out)
    }
    fn entry(&mut self, number: u32, name: String, depth: usize, active: &mut BTreeSet<u32>) -> Option<Option<Entry>> {
        if depth > 32 { return None; }
        let inode = self.inode(number)?; let mode = u16le(&inode, 0)?; let dir = mode & 0xf000 == 0x4000;
        if dir && !active.insert(number) { return None; }
        let data = self.data(&inode)?;
        let mut children = Vec::new();
        if dir {
            for block in data.chunks(self.block as usize) {
                let mut p = 0;
                while p + 8 <= block.len() {
                    let child = u32le(block, p)?; let rec = u16le(block, p + 4)? as usize;
                    if rec < 8 || rec % 4 != 0 || p + rec > block.len() { active.remove(&number); return None; }
                    let nl = block[p + 6] as usize; if nl <= rec - 8 {
                        let child_name = &block[p + 8..p + 8 + nl];
                        if child != 0 && child_name != b"." && child_name != b".." {
                            let name = text(child_name).unwrap_or_else(|| String::from_utf8_lossy(child_name).into_owned());
                            if let Some(e) = self.entry(child, name, depth + 1, active)? { children.push(e); }
                        }
                    }
                    p += rec;
                }
            }
            active.remove(&number);
        }
        Some(Some(Entry { name, dir, data: if dir { Vec::new() } else { data }, children }))
    }
}

#[derive(Clone)] struct BChunk { logical: u64, length: u64, stripe_len: u64, kind: u64, stripes: Vec<(u64, u64)> }
struct Btrfs<'a, S: Source> { s: &'a mut S, node_size: usize, chunks: Vec<BChunk> }
pub fn btrfs<S: Source>(s: &mut S) -> Option<Vec<Entry>> {
    let sb = get(s, 65536, 4096)?; if sb.get(64..72)? != b"_BHRfS_M" { return None; }
    let node_size = u32le(&sb, 148)? as usize; let sys_len = u32le(&sb, 160)? as usize;
    if !matches!(node_size, 4096 | 8192 | 16384 | 32768 | 65536) || sys_len > 2048 { return None; }
    let mut fs = Btrfs { s, node_size, chunks: Vec::new() };
    fs.parse_chunks(&sb[0x32b..0x32b + sys_len])?;
    let chunk_root = u64le(&sb, 88)?; fs.scan_chunk_tree(chunk_root, 0)?;
    let root_tree = u64le(&sb, 80)?; let items = fs.tree_items(root_tree, 0)?;
    let (_, root_item) = items.into_iter().find(|(k, _)| k.0 == 5 && k.1 == 132)?;
    if root_item.len() < 184 { return None; } let fs_root = u64le(&root_item, 176)?; let root_dir = u64le(&root_item, 168)?;
    let mut active = BTreeSet::new(); fs.directory(root_dir, fs_root, 0, &mut active)
}
impl<'a, S: Source> Btrfs<'a, S> {
    fn parse_chunks(&mut self, mut data: &[u8]) -> Option<()> {
        while data.len() >= 65 {
            let logical = u64le(data, 9)?; let kind = data[8]; data = &data[17..];
            if kind == 228 {
                let length = u64le(data, 0)?; let stripe_len = u64le(data, 16)?; let chunk_kind = u64le(data, 24)?;
                let count = u16le(data, 44)? as usize; if count == 0 || count > 64 || data.len() < 48 + count * 32 { return None; }
                let mut stripes = Vec::new(); for i in 0..count { stripes.push((u64le(data, 48 + i * 32)?, u64le(data, 56 + i * 32)?)); }
                if stripes.iter().any(|s| s.0 != stripes[0].0) || (chunk_kind & 0x20 == 0 && count > 1) { return None; }
                if !self.chunks.iter().any(|c| c.logical == logical) { self.chunks.push(BChunk { logical, length, stripe_len, kind: chunk_kind, stripes }); }
                let used = 48 + count * 32; data = &data[used..];
            } else { return None; }
        } Some(())
    }
    fn physical_candidates(&self, logical: u64) -> Option<Vec<u64>> {
        let c = self.chunks.iter().find(|c| logical >= c.logical && logical < c.logical + c.length)?;
        let rel = logical - c.logical;
        if c.kind & 0x20 != 0 { return Some(c.stripes.iter().map(|s| s.1 + rel).collect()); }
        let stripe = (rel / c.stripe_len) as usize % c.stripes.len();
        let p = c.stripes[stripe].1 + (rel / c.stripe_len / c.stripes.len() as u64) * c.stripe_len + rel % c.stripe_len;
        Some(vec![p])
    }
    fn node(&mut self, logical: u64) -> Option<Vec<u8>> {
        for p in self.physical_candidates(logical)? {
            if let Some(n) = get(self.s, p, self.node_size) {
                if u64le(&n, 48) == Some(logical) && u32le(&n, 96).unwrap_or(u32::MAX) as usize <= 65536 { return Some(n); }
            }
        } None
    }
    fn scan_chunk_tree(&mut self, root: u64, depth: usize) -> Option<()> {
        if depth > 8 { return None; } let n = self.node(root)?; let count = u32le(&n, 96)? as usize;
        if 101 + count * if n[100] == 0 { 25 } else { 33 } > n.len() { return None; }
        for i in 0..count {
            let p = 101 + i * if n[100] == 0 { 25 } else { 33 };
            if n[100] != 0 { self.scan_chunk_tree(u64le(&n, p + 17)?, depth + 1)?; }
            else if u64le(&n, p)? == 256 && n[p + 8] == 228 {
                let off = u32le(&n, p + 17)? as usize; let size = u32le(&n, p + 21)? as usize;
                let mut item = Vec::new(); item.extend_from_slice(&n[p..p + 17]); item.extend_from_slice(&n.get(101 + off..101 + off + size)?); self.parse_chunks(&item)?;
            }
        } Some(())
    }
    fn tree_items(&mut self, root: u64, depth: usize) -> Option<Vec<((u64, u8, u64), Vec<u8>)>> {
        if depth > 8 { return None; } let n = self.node(root)?; let count = u32le(&n, 96)? as usize; let level = n[100];
        let width = if level == 0 { 25 } else { 33 }; if 101 + count * width > n.len() { return None; }
        let mut out = Vec::new();
        for i in 0..count {
            let p = 101 + i * width;
            if level != 0 { out.extend(self.tree_items(u64le(&n, p + 17)?, depth + 1)?); continue; }
            let key = (u64le(&n, p)?, n[p + 8], u64le(&n, p + 9)?); let off = u32le(&n, p + 17)? as usize; let size = u32le(&n, p + 21)? as usize;
            if size > self.node_size { return None; } out.push((key, n.get(101 + off..101 + off + size)?.to_vec()));
        } Some(out)
    }
    fn file_data(&mut self, items: &[((u64, u8, u64), Vec<u8>)], inode: u64, size: usize) -> Option<Vec<u8>> {
        if size > 8 * 1024 * 1024 { return None; } let mut out = vec![0; size];
        for (key, d) in items {
            if key.0 != inode || key.1 != 108 { continue; }
            if d.len() < 21 || d[16] != 0 { return None; } // Compression requires a validated codec, not zero-filled output.
            let file_offset = key.2 as usize; if d[20] == 0 {
                let n = (d.len() - 21).min(size.saturating_sub(file_offset)); out[file_offset..file_offset + n].copy_from_slice(&d[21..21 + n]);
            } else if d[20] == 1 && d.len() >= 53 {
                let physical = u64le(d, 21)?; let disk_len = u64le(d, 29)? as usize; let skip = u64le(d, 37)? as usize; let bytes = u64le(d, 45)? as usize;
                if physical == 0 { continue; }
                let n = bytes.min(size.saturating_sub(file_offset)); if skip > disk_len || n > disk_len - skip { return None; }
                for physical in self.physical_candidates(physical + skip as u64)? {
                    if let Some(b) = get(self.s, physical, n) { out[file_offset..file_offset + n].copy_from_slice(&b); break; }
                }
            }
        } Some(out)
    }
    fn directory(&mut self, inode: u64, root: u64, depth: usize, active: &mut BTreeSet<u64>) -> Option<Vec<Entry>> {
        if depth > 32 || !active.insert(inode) { return None; } let items = self.tree_items(root, 0)?;
        let mut out = Vec::new(); let mut names = BTreeSet::new();
        for (key, d) in &items {
            if key.0 != inode || !matches!(key.1, 84 | 96) || d.len() < 30 { continue; }
            let child = u64le(d, 0)?; let nl = u16le(d, 27)? as usize; if nl > 255 || 30 + nl > d.len() { continue; }
            let name = text(&d[30..30 + nl]).unwrap_or_else(|| String::from_utf8_lossy(&d[30..30 + nl]).into_owned());
            if !names.insert(name.clone()) { continue; }
            let inode_item = items.iter().find(|(k, _)| k.0 == child && k.1 == 1).map(|x| x.1.clone());
            let Some(ii) = inode_item else { continue; }; if ii.len() < 56 { continue; }
            let mode = u32le(&ii, 52)?; let dir = mode & 0o170000 == 0o040000; let size = u64le(&ii, 16)? as usize;
            let data = if dir { Vec::new() } else { self.file_data(&items, child, size)? };
            let children = if dir { self.directory(child, root, depth + 1, active)? } else { Vec::new() };
            out.push(Entry { name, dir, data, children }); if out.len() > 65536 { active.remove(&inode); return None; }
        }
        active.remove(&inode); Some(out)
    }
}

/// XFS v4/v5 on-disk data-block counters. Lazy counters can be stale;
/// report only an estimate, never a writable-space guarantee.
/// External logs and realtime devices are outside this accounting scope.
pub fn xfs_usage<S: Source>(s: &mut S) -> Option<(u64,u64)> {
    let sb = get(s, 0, 512)?;
    if sb.get(..4)? != b"XFSB" { return None; }
    let version = be16(&sb,100)? & 0xf;
    if !matches!(version,4|5) || sb[126] != 0 { return None; }
    let block = be32(&sb,4)? as u64;
    let sector = be16(&sb,102)? as usize;
    if !block.is_power_of_two() || !(512..=65536).contains(&block)
        || !sector.is_power_of_two() || !(512..=32768).contains(&sector)
        || sector as u64 > block || sb[120] as u32 != block.trailing_zeros()
        || sb[121] as u32 != sector.trailing_zeros() { return None; }
    if version == 5 {
        let full = get(s,0,sector)?;
        let expected = u32le(&full,224)?;
        let mut crc = !0u32;
        for (i,&byte) in full.iter().enumerate() {
            crc ^= if (224..228).contains(&i) { 0 } else { byte as u32 };
            for _ in 0..8 { crc = (crc >> 1) ^ (0x82f63b78 & 0u32.wrapping_sub(crc & 1)); }
        }
        if !crc != expected { return None; }
    }
    let total = be64(&sb,8)?;
    let free = be64(&sb,144)?;
    let agblocks = be32(&sb,84)? as u64;
    let agcount = be32(&sb,88)? as u64;
    if total == 0 || free > total || agblocks == 0 || agcount == 0
        || total.div_ceil(agblocks) != agcount || be64(&sb,16)? != 0
        || be64(&sb,48)? == 0 { return None; }
    let bytes = total.checked_mul(block)?;
    if bytes > s.len() { return None; }
    Some((total.checked_sub(free)?.checked_mul(block)?,bytes))
}

struct Xfs<'a, S: Source> { s: &'a mut S, block: u32, agblocks: u32, agcount: u32, inode_size: usize, inopb: u32, inode_shift: u8, version: u16 }
pub fn xfs<S: Source>(s: &mut S) -> Option<Vec<Entry>> {
    let sb = get(s, 0, 512)?; if sb.get(0..4)? != b"XFSB" { return None; }
    let block = be32(&sb, 4)?; let agblocks = be32(&sb, 84)?; let agcount = be32(&sb, 88)?;
    let inode_size = be16(&sb, 104)? as usize; let inopb = be16(&sb, 106)? as u32; let version = be16(&sb, 100)?;
    if !matches!(block, 512 | 1024 | 2048 | 4096 | 8192 | 16384) || agblocks == 0 || agcount == 0 || inode_size < 256 || inopb == 0 { return None; }
    let inopblog = sb[123]; let agblklog = sb[124];
    if inopblog > 8 || agblklog > 32 { return None; }
    let mut fs = Xfs { s, block, agblocks, agcount, inode_size, inopb: block / inode_size as u32, inode_shift: inopblog + agblklog, version };
    let root = be64(&sb, 56)?; let mut active = BTreeSet::new(); fs.entry(root, String::new(), 0, &mut active)?.map(|e| e.children)
}
impl<'a, S: Source> Xfs<'a, S> {
    fn inode(&mut self, number: u64) -> Option<Vec<u8>> {
        if self.inode_shift >= 63 { return None; } let ag = number >> self.inode_shift;
        let agino = number & ((1u64 << self.inode_shift) - 1); if ag >= self.agcount as u64 { return None; }
        let block = ag * self.agblocks as u64 + agino / self.inopb as u64;
        let off = block * self.block as u64 + (agino % self.inopb as u64) * self.inode_size as u64;
        let b = get(self.s, off, self.inode_size)?; if b.get(0..2)? != b"IN" { None } else { Some(b) }
    }
    fn fork_offset(inode: &[u8]) -> usize { if inode[4] >= 3 { 176 } else { 100 } }
    fn extents(&mut self, inode: &[u8]) -> Option<Vec<(u64, u64, u32)>> {
        let format = inode[5]; let fork = Self::fork_offset(inode); if format == 1 { return Some(Vec::new()); }
        if format != 2 { return None; } let mut count = be32(inode, 28)? as usize;
        if count == 0 { count = be32(inode, 76)? as usize; }
        if count == 0 && inode[82] != 0 { count = (inode[82] as usize * 8).checked_sub(fork)? / 16; }
        if count > 4096 { return None; }
        let data = inode.get(fork..)?.get(..count.checked_mul(16)?)?; let mut out = Vec::new();
        for r in data.chunks_exact(16) {
            let l0 = be64(r, 0)?; let l1 = be64(r, 8)?; let logical = (l0 & 0x7fff_ffff_ffff_ffff) >> 9;
            let physical = ((l0 & 0x1ff) << 43) | (l1 >> 21); let blocks = (l1 & 0x1f_ffff) as u32;
            if blocks == 0 { return None; } out.push((logical, physical, blocks));
        } Some(out)
    }
    fn file_data(&mut self, inode: &[u8]) -> Option<Vec<u8>> {
        let size = be64(inode, 56)? as usize; if size > 8 * 1024 * 1024 { return None; }
        if inode[5] == 1 { let fork = Self::fork_offset(inode); return Some(inode.get(fork..fork + size)?.to_vec()); }
        let mut out = vec![0; size];
        for (logical, physical, count) in self.extents(inode)? {
            for i in 0..count as u64 {
                let dst = (logical + i) * self.block as u64; if dst >= size as u64 { continue; }
                let b = get(self.s, (physical + i) * self.block as u64, self.block as usize)?;
                let n = (size as u64 - dst).min(self.block as u64) as usize; out[dst as usize..dst as usize + n].copy_from_slice(&b[..n]);
            }
        } Some(out)
    }
    fn local_dir(&self, inode: &[u8]) -> Option<Vec<(u64, String)>> {
        let size = be64(inode, 56)? as usize; let fork = Self::fork_offset(inode); let end = (fork + size + 16).min(inode.len()); let d = inode.get(fork..end)?;
        if size < 8 { return Some(Vec::new()); } let count = d[0] as usize; let large = d[1] != 0; let mut p = if large { 10 } else { 6 };
        let mut out = Vec::new();
        for _ in 0..count {
            if p + 3 > d.len() { return None; } let nl = d[p] as usize; let tag = be16(d, p + 1)? as usize;
            if p + 3 + nl > d.len() { return None; } let name = text(&d[p + 3..p + 3 + nl]).unwrap_or_else(|| String::from_utf8_lossy(&d[p + 3..p + 3 + nl]).into_owned());
            let at = p + 3 + nl + 1; let child = if large { be64(d, at)? } else { be32(d, at)? as u64 };
            out.push((child, name)); let _tag = tag; let next = at + if large { 8 } else { 4 }; if next > d.len() { return None; } p = next;
        } Some(out)
    }
    fn block_dir(&mut self, inode: &[u8]) -> Option<Vec<(u64, String)>> {
        let mut out = Vec::new(); let v3 = self.version & 0x10 != 0;
        for (_, physical, count) in self.extents(inode)? {
            for i in 0..count as u64 {
                let b = get(self.s, (physical + i) * self.block as u64, self.block as usize)?;
                if !matches!(b.get(0..4), Some(b"XDB3") | Some(b"XDD3") | Some(b"XDB2") | Some(b"XDD2")) { continue; }
                let mut p = if v3 { 64 } else { 16 };
                while p + 10 <= b.len() {
                    if be16(&b, p)? == 0xffff { let skip = be16(&b, p + 2)? as usize; if skip < 4 { break; } p += skip; continue; }
                    let child = be64(&b, p)?; let nl = b[p + 8] as usize;
                    if child < 128 || nl == 0 || p + 9 + nl > b.len() { break; }
                    let name = text(&b[p + 9..p + 9 + nl]).unwrap_or_else(|| String::from_utf8_lossy(&b[p +        9..p + 9 + nl]).into_owned());
                    if name != "." && name != ".." { out.push((child, name)); }
                    let entry = (9 + nl + if v3 { 1 } else { 0 } + 2 + 7) & !7; p += entry;
                    if out.len() > 65536 { return None; }
                }
            }
        } Some(out)
    }
    fn entry(&mut self, number: u64, name: String, depth: usize, active: &mut BTreeSet<u64>) -> Option<Option<Entry>> {
        if depth > 32 { return None; } let inode = self.inode(number)?; let mode = be16(&inode, 2)?; let dir = mode & 0o170000 == 0o040000;
        if dir && !active.insert(number) { return None; }
        let refs = if dir { if inode[5] == 1 { self.local_dir(&inode)? } else { self.block_dir(&inode)? } } else { Vec::new() };
        let data = if dir { Vec::new() } else { self.file_data(&inode)? }; let mut children = Vec::new();
        for (child, name) in refs { if let Some(e) = self.entry(child, name, depth + 1, active)? { children.push(e); } }
        if dir { active.remove(&number); } Some(Some(Entry { name, dir, data, children }))
    }
}

#[cfg(test)]
mod linux_image_tests {
    use super::*; use alloc::format; use std::{fs::File, io::{Read, Seek, SeekFrom}};
    struct Disk(File);
    impl Source for Disk {
        fn len(&self) -> u64 { self.0.metadata().unwrap().len() }
        fn read_at(&mut self, off: u64, out: &mut [u8]) -> bool { self.0.seek(SeekFrom::Start(off)).is_ok() && self.0.read_exact(out).is_ok() }
    }
    fn child<'a>(entries: &'a [Entry], name: &str) -> &'a Entry { entries.iter().find(|e| e.name == name).unwrap() }
    fn check(tree: Vec<Entry>, name: &str) {
        let home = child(&tree, "home");
        assert_eq!(child(&home.children, "test.txt").data, format!("hello from {name}\n").as_bytes());
        let actual = &child(&home.children, "large.bin").data; let expected = (0u8..=255).collect::<Vec<_>>().repeat(1024); assert!(actual == &expected, "{name} large first16={:?}", &actual[..16]);
        let many = child(&home.children, "many"); assert_eq!(many.children.len(), 400);
        assert_eq!(child(&many.children, "file399.txt").data, format!("{name} file 399\n").as_bytes());
    }
    #[test] #[ignore = "set HKOS_LINUX_IMAGE_DIR to Linux-generated ext4/btrfs/xfs images"]
    fn linux_generated_images() {
        let dir = std::env::var("HKOS_LINUX_IMAGE_DIR").unwrap();
        check(ext4(&mut Disk(File::open(format!("{dir}/ext4.img")).unwrap())).unwrap(), "ext4");
        check(btrfs(&mut Disk(File::open(format!("{dir}/btrfs.img")).unwrap())).unwrap(), "btrfs");
        check(xfs(&mut Disk(File::open(format!("{dir}/xfs.img")).unwrap())).unwrap(), "xfs");
    }
}

#[cfg(test)]
mod usage_unit_tests {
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
    fn crc32c_raw(bytes: &[u8]) -> u32 {
        let mut crc = !0u32;
        for &byte in bytes {
            crc ^= byte as u32;
            for _ in 0..8 { crc = (crc >> 1) ^ (0x82f63b78 & 0u32.wrapping_sub(crc & 1)); }
        }
        !crc
    }
    #[test]
    fn ext4_usage_accepts_clean_and_rejects_dirty_or_bigalloc() {
        let mut img = vec![0u8; 64 * 4096];
        let sb = &mut img[1024..2048];
        sb[56..58].copy_from_slice(&0xef53u16.to_le_bytes()); // magic
        sb[58..60].copy_from_slice(&1u16.to_le_bytes());      // clean state
        sb[24..28].copy_from_slice(&2u32.to_le_bytes());      // 4096-byte blocks
        sb[4..8].copy_from_slice(&64u32.to_le_bytes());       // total blocks
        sb[12..16].copy_from_slice(&24u32.to_le_bytes());     // free blocks
        assert_eq!(ext4_usage(&mut Mem(img.clone())), Some((40 * 4096, 64 * 4096)));

        // Dirty state refused
        let mut dirty = img.clone();
        dirty[1024 + 58..1024 + 60].copy_from_slice(&2u16.to_le_bytes());
        assert_eq!(ext4_usage(&mut Mem(dirty)), None);

        // INCOMPAT_RECOVER refused
        let mut recover = img.clone();
        recover[1024 + 96..1024 + 100].copy_from_slice(&4u32.to_le_bytes());
        assert_eq!(ext4_usage(&mut Mem(recover)), None);

        // RO_COMPAT_BIGALLOC refused
        let mut bigalloc = img.clone();
        bigalloc[1024 + 100..1024 + 104].copy_from_slice(&0x200u32.to_le_bytes());
        assert_eq!(ext4_usage(&mut Mem(bigalloc)), None);

        // free > total refused
        let mut bad_free = img.clone();
        bad_free[1024 + 12..1024 + 16].copy_from_slice(&65u32.to_le_bytes());
        assert_eq!(ext4_usage(&mut Mem(bad_free)), None);
    }

    #[test]
    fn btrfs_usage_validates_crc32c_single_device_and_log() {
        let mut img = vec![0u8; 128 * 1024];
        let sb = &mut img[65536..65536 + 4096];
        sb[64..72].copy_from_slice(b"_BHRfS_M");
        sb[48..56].copy_from_slice(&65536u64.to_le_bytes());      // bytenr
        sb[136..144].copy_from_slice(&1u64.to_le_bytes());        // num_devices = 1
        sb[96..104].copy_from_slice(&0u64.to_le_bytes());         // log_root = 0
        sb[112..120].copy_from_slice(&(128 * 1024u64).to_le_bytes()); // total_bytes
        sb[120..128].copy_from_slice(&(32 * 1024u64).to_le_bytes());  // bytes_used
        sb[144..148].copy_from_slice(&4096u32.to_le_bytes());     // sectorsize
        sb[196..198].copy_from_slice(&0u16.to_le_bytes());        // csum_type = CRC32C
        let crc = crc32c_raw(&sb[32..]);
        sb[0..4].copy_from_slice(&crc.to_le_bytes());
        assert_eq!(btrfs_usage(&mut Mem(img.clone())), Some((32 * 1024, 128 * 1024)));

        // Corrupted CRC refused
        let mut bad_crc = img.clone();
        bad_crc[65536 + 0] ^= 1;
        assert_eq!(btrfs_usage(&mut Mem(bad_crc)), None);

        // Pending tree log refused
        let mut pending_log = img.clone();
        pending_log[65536 + 96..65536 + 104].copy_from_slice(&4096u64.to_le_bytes());
        let crc2 = crc32c_raw(&pending_log[65536 + 32..65536 + 4096]);
        pending_log[65536..65536 + 4].copy_from_slice(&crc2.to_le_bytes());
        assert_eq!(btrfs_usage(&mut Mem(pending_log)), None);

        // Multi-device refused
        let mut multi = img.clone();
        multi[65536 + 136..65536 + 144].copy_from_slice(&2u64.to_le_bytes());
        let crc3 = crc32c_raw(&multi[65536 + 32..65536 + 4096]);
        multi[65536..65536 + 4].copy_from_slice(&crc3.to_le_bytes());
        assert_eq!(btrfs_usage(&mut Mem(multi)), None);
    }

    #[test]
    fn xfs_usage_validates_v4_and_v5_crc_and_geometry() {
        let mut img = vec![0u8; 64 * 4096];
        let sb = &mut img[0..512];
        sb[0..4].copy_from_slice(b"XFSB");
        sb[4..8].copy_from_slice(&4096u32.to_be_bytes());   // blocksize
        sb[8..16].copy_from_slice(&64u64.to_be_bytes());    // dblocks
        sb[16..24].copy_from_slice(&0u64.to_be_bytes());    // rblocks = 0
        sb[48..56].copy_from_slice(&16u64.to_be_bytes());   // logblocks != 0
        sb[84..88].copy_from_slice(&32u32.to_be_bytes());   // agblocks
        sb[88..92].copy_from_slice(&2u32.to_be_bytes());    // agcount
        sb[100..102].copy_from_slice(&4u16.to_be_bytes());  // version 4
        sb[102..104].copy_from_slice(&512u16.to_be_bytes());// sectsize
        sb[120] = 12; // blocklog
        sb[121] = 9;  // sectlog
        sb[144..152].copy_from_slice(&20u64.to_be_bytes()); // fdblocks
        assert_eq!(xfs_usage(&mut Mem(img.clone())), Some((44 * 4096, 64 * 4096)));

        // Version 5 with valid CRC32C
        let mut v5 = img.clone();
        v5[100..102].copy_from_slice(&5u16.to_be_bytes());
        let mut crc = !0u32;
        for (i, &byte) in v5[0..512].iter().enumerate() {
            crc ^= if (224..228).contains(&i) { 0 } else { byte as u32 };
            for _ in 0..8 { crc = (crc >> 1) ^ (0x82f63b78 & 0u32.wrapping_sub(crc & 1)); }
        }
        v5[224..228].copy_from_slice(&(!crc).to_le_bytes());
        assert_eq!(xfs_usage(&mut Mem(v5.clone())), Some((44 * 4096, 64 * 4096)));

        // Version 5 with bad CRC refused
        v5[224] ^= 0xff;
        assert_eq!(xfs_usage(&mut Mem(v5)), None);

        // Mismatched agcount refused
        let mut bad_ag = img.clone();
        bad_ag[88..92].copy_from_slice(&3u32.to_be_bytes());
        assert_eq!(xfs_usage(&mut Mem(bad_ag)), None);
    }
}
