extern crate alloc;

use alloc::{vec, vec::Vec};

pub const EXT_MAGIC: u16 = 0xEF53;
pub const EXT4_EXTENT_MAGIC: u16 = 0xF30A;
pub const EXT4_EXTENTS_FL: u32 = 0x0008_0000;
pub const INCOMPAT_FILETYPE: u32 = 0x0002;
pub const INCOMPAT_EXTENTS: u32 = 0x0040;
pub const INCOMPAT_64BIT: u32 = 0x0080;
pub const INCOMPAT_SUPPORTED_RW: u32 = INCOMPAT_FILETYPE | INCOMPAT_EXTENTS | INCOMPAT_64BIT;
pub const S_IFDIR: u16 = 0x4000;
pub const S_IFREG: u16 = 0x8000;
pub const ROOT_INO: u32 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExtErr {
    Io,
    NotBlank,
    BadMagic,
    UnsupportedIncompat(u32),
    NoSpace,
    NoInodes,
    NotFound,
    Exists,
    NotDir,
    IsDir,
    NotEmpty,
    Overflow,
    BadExtent,
    BadName,
}

pub trait BlockDev {
    fn read_block(&self, lba: u64, out: &mut [u8]) -> Result<(), ExtErr>;
    fn write_block(&mut self, lba: u64, data: &[u8]) -> Result<(), ExtErr>;
    fn block_size(&self) -> usize;
    fn block_count(&self) -> u64;
}

impl<D: BlockDev> BlockDev for &mut D {
    fn read_block(&self, lba: u64, out: &mut [u8]) -> Result<(), ExtErr> { (**self).read_block(lba, out) }
    fn write_block(&mut self, lba: u64, data: &[u8]) -> Result<(), ExtErr> { (**self).write_block(lba, data) }
    fn block_size(&self) -> usize { (**self).block_size() }
    fn block_count(&self) -> u64 { (**self).block_count() }
}

pub fn crc32c(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = if (crc & 1) != 0 { (crc >> 1) ^ 0x82F6_3B78 } else { crc >> 1 };
        }
    }
    !crc
}

fn r16(b: &[u8], o: usize) -> u16 { u16::from_le_bytes([b[o], b[o + 1]]) }
fn r32(b: &[u8], o: usize) -> u32 { u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]) }
fn w16(b: &mut [u8], o: usize, v: u16) { b[o..o + 2].copy_from_slice(&v.to_le_bytes()); }
fn w32(b: &mut [u8], o: usize, v: u32) { b[o..o + 4].copy_from_slice(&v.to_le_bytes()); }

#[derive(Debug, Clone, Copy)]
pub struct Superblock {
    pub inodes_count: u32,
    pub blocks_count: u64,
    pub free_blocks: u64,
    pub free_inodes: u32,
    pub block_size: u32,
    pub inode_size: u16,
    pub incompat: u32,
    pub block_bitmap: u64,
    pub inode_bitmap: u64,
    pub inode_table: u64,
}

#[derive(Debug, Clone, Copy)]
pub struct Inode {
    pub mode: u16,
    pub size: u64,
    pub links: u16,
    pub flags: u32,
    pub i_block: [u8; 60],
}

impl Inode {
    pub fn is_dir(&self) -> bool { (self.mode & 0xF000) == S_IFDIR }
    pub fn is_reg(&self) -> bool { (self.mode & 0xF000) == S_IFREG }
    fn from_bytes(b: &[u8]) -> Self {
        let mut i_block = [0u8; 60];
        i_block.copy_from_slice(&b[40..100]);
        let size = (r32(b, 4) as u64) | ((r32(b, 108) as u64) << 32);
        Self { mode: r16(b, 0), size, links: r16(b, 26), flags: r32(b, 32), i_block }
    }
    fn to_bytes(&self, out: &mut [u8]) {
        out.fill(0);
        w16(out, 0, self.mode);
        w32(out, 4, self.size as u32);
        w16(out, 26, self.links);
        w32(out, 32, self.flags);
        out[40..100].copy_from_slice(&self.i_block);
        w32(out, 108, (self.size >> 32) as u32);
    }
    fn set_single_extent(&mut self, start_blk: u64, len: u16) {
        self.flags |= EXT4_EXTENTS_FL;
        self.i_block.fill(0);
        w16(&mut self.i_block, 0, EXT4_EXTENT_MAGIC);
        w16(&mut self.i_block, 2, if len == 0 { 0 } else { 1 });
        w16(&mut self.i_block, 4, 4);
        if len > 0 {
            w32(&mut self.i_block, 12, 0);
            w16(&mut self.i_block, 16, len);
            w16(&mut self.i_block, 18, (start_blk >> 32) as u16);
            w32(&mut self.i_block, 20, start_blk as u32);
        }
    }
    fn data_blocks(&self) -> Result<Vec<u64>, ExtErr> {
        let mut out = Vec::new();
        if (self.flags & EXT4_EXTENTS_FL) != 0 {
            if r16(&self.i_block, 0) != EXT4_EXTENT_MAGIC { return Err(ExtErr::BadExtent); }
            let entries = r16(&self.i_block, 2) as usize;
            if entries > 4 || r16(&self.i_block, 6) != 0 { return Err(ExtErr::BadExtent); }
            for i in 0..entries {
                let off = 12 + i * 12;
                let len = r16(&self.i_block, off + 4) as u64;
                let hi = r16(&self.i_block, off + 6) as u64;
                let lo = r32(&self.i_block, off + 8) as u64;
                let start = (hi << 32) | lo;
                for k in 0..len {
                    out.push(start.checked_add(k).ok_or(ExtErr::Overflow)?);
                }
            }
        } else {
            for i in 0..12 {
                let blk = r32(&self.i_block, i * 4) as u64;
                if blk != 0 { out.push(blk); }
            }
        }
        Ok(out)
    }
}

pub fn format_ext4<D: BlockDev>(dev: &mut D) -> Result<Superblock, ExtErr> {
    let bs = dev.block_size();
    let total = dev.block_count();
    if !(2048..=65536).contains(&bs) || !bs.is_power_of_two() || total < 16
        || total > u32::MAX as u64 || total > (bs as u64).checked_mul(8).ok_or(ExtErr::NoSpace)? {
        return Err(ExtErr::NoSpace);
    }
    let mut scan = vec![0u8; bs];
    for block in 0..total {
        dev.read_block(block, &mut scan)?;
        if scan.iter().any(|&byte| byte != 0) { return Err(ExtErr::NotBlank); }
    }
    let inode_size: u16 = 128;
    let inodes_count: u32 = ((4 * bs) / inode_size as usize) as u32;
    let used_blocks: u64 = 9;
    let sb = Superblock {
        inodes_count,
        blocks_count: total,
        free_blocks: total.checked_sub(used_blocks).ok_or(ExtErr::NoSpace)?,
        free_inodes: inodes_count.checked_sub(11).ok_or(ExtErr::NoInodes)?,
        block_size: bs as u32,
        inode_size,
        incompat: INCOMPAT_FILETYPE | INCOMPAT_EXTENTS,
        block_bitmap: 2,
        inode_bitmap: 3,
        inode_table: 4,
    };
    let zero = vec![0u8; bs];
    for b in 0..used_blocks { dev.write_block(b, &zero)?; }
    let mut gdt = vec![0u8; bs];
    w32(&mut gdt, 0, sb.block_bitmap as u32);
    w32(&mut gdt, 4, sb.inode_bitmap as u32);
    w32(&mut gdt, 8, sb.inode_table as u32);
    dev.write_block(1, &gdt)?;

    let mut bbm = vec![0u8; bs];
    for i in 0..used_blocks as usize { bbm[i / 8] |= 1 << (i % 8); }
    dev.write_block(sb.block_bitmap, &bbm)?;

    let mut ibm = vec![0u8; bs];
    for i in 0..11usize { ibm[i / 8] |= 1 << (i % 8); }
    dev.write_block(sb.inode_bitmap, &ibm)?;

    let mut fs = ExtFs { dev, sb };
    fs.flush_sb()?;
    let mut root = Inode { mode: S_IFDIR | 0o755, size: bs as u64, links: 2, flags: 0, i_block: [0; 60] };
    root.set_single_extent(8, 1);
    fs.write_inode(ROOT_INO, &root)?;
    let mut dir_blk = vec![0u8; bs];
    write_dir_entry(&mut dir_blk, 0, ROOT_INO, 12, 2, b".");
    write_dir_entry(&mut dir_blk, 12, ROOT_INO, (bs - 12) as u16, 2, b"..");
    fs.dev.write_block(8, &dir_blk)?;
    Ok(fs.sb)
}

fn write_dir_entry(buf: &mut [u8], off: usize, ino: u32, rec_len: u16, ftype: u8, name: &[u8]) {
    w32(buf, off, ino);
    w16(buf, off + 4, rec_len);
    buf[off + 6] = name.len() as u8;
    buf[off + 7] = ftype;
    buf[off + 8..off + 8 + name.len()].copy_from_slice(name);
}

pub struct ExtFs<D: BlockDev> {
    pub dev: D,
    pub sb: Superblock,
}

impl<D: BlockDev> ExtFs<D> {
    pub fn open(dev: D) -> Result<Self, ExtErr> {
        let bs = dev.block_size();
        if bs < 2048 { return Err(ExtErr::BadMagic); }
        let mut b0 = vec![0u8; bs];
        dev.read_block(0, &mut b0)?;
        let s = &b0[1024..2048];
        if r16(s, 56) != EXT_MAGIC { return Err(ExtErr::BadMagic); }
        let incompat = r32(s, 96);
        let unsupported = incompat & !INCOMPAT_SUPPORTED_RW;
        if unsupported != 0 { return Err(ExtErr::UnsupportedIncompat(unsupported)); }
        let mut gdt = vec![0u8; bs];
        dev.read_block(1, &mut gdt)?;
        let sb = Superblock {
            inodes_count: r32(s, 0),
            blocks_count: (r32(s, 4) as u64) | ((r32(s, 336) as u64) << 32),
            free_blocks: (r32(s, 12) as u64) | ((r32(s, 344) as u64) << 32),
            free_inodes: r32(s, 16),
            block_size: 1024u32.checked_shl(r32(s, 24)).ok_or(ExtErr::Overflow)?,
            inode_size: r16(s, 88).max(128),
            incompat,
            block_bitmap: r32(&gdt, 0) as u64,
            inode_bitmap: r32(&gdt, 4) as u64,
            inode_table: r32(&gdt, 8) as u64,
        };
        Ok(Self { dev, sb })
    }

    fn flush_sb(&mut self) -> Result<(), ExtErr> {
        let bs = self.dev.block_size();
        let mut b0 = vec![0u8; bs];
        self.dev.read_block(0, &mut b0)?;
        let s = &mut b0[1024..2048];
        w32(s, 0, self.sb.inodes_count);
        w32(s, 4, self.sb.blocks_count as u32);
        w32(s, 12, self.sb.free_blocks as u32);
        w32(s, 16, self.sb.free_inodes);
        w32(s, 24, (self.sb.block_size / 1024).trailing_zeros());
        w16(s, 56, EXT_MAGIC);
        w16(s, 88, self.sb.inode_size);
        w32(s, 96, self.sb.incompat);
        w32(s, 336, (self.sb.blocks_count >> 32) as u32);
        w32(s, 344, (self.sb.free_blocks >> 32) as u32);
        let csum = crc32c(&s[..1020]);
        w32(s, 1020, csum);
        self.dev.write_block(0, &b0)
    }

    fn alloc_bit(&mut self, bmp_blk: u64, limit: u64, err: ExtErr) -> Result<u64, ExtErr> {
        let bs = self.dev.block_size();
        let mut bmp = vec![0u8; bs];
        self.dev.read_block(bmp_blk, &mut bmp)?;
        for idx in 0..limit.min((bs * 8) as u64) {
            let i = idx as usize;
            if (bmp[i / 8] & (1 << (i % 8))) == 0 {
                bmp[i / 8] |= 1 << (i % 8);
                self.dev.write_block(bmp_blk, &bmp)?;
                return Ok(idx);
            }
        }
        Err(err)
    }

    fn free_bit(&mut self, bmp_blk: u64, idx: u64) -> Result<(), ExtErr> {
        let bs = self.dev.block_size();
        let mut bmp = vec![0u8; bs];
        self.dev.read_block(bmp_blk, &mut bmp)?;
        let i = idx as usize;
        if i / 8 < bs { bmp[i / 8] &= !(1 << (i % 8)); }
        self.dev.write_block(bmp_blk, &bmp)
    }

    pub fn read_inode(&self, ino: u32) -> Result<Inode, ExtErr> {
        if ino == 0 || ino > self.sb.inodes_count { return Err(ExtErr::NotFound); }
        let bs = self.dev.block_size();
        let isz = self.sb.inode_size as u64;
        let byte_off = (ino as u64 - 1).checked_mul(isz).ok_or(ExtErr::Overflow)?;
        let blk = self.sb.inode_table.checked_add(byte_off / bs as u64).ok_or(ExtErr::Overflow)?;
        let off = (byte_off % bs as u64) as usize;
        let mut buf = vec![0u8; bs];
        self.dev.read_block(blk, &mut buf)?;
        Ok(Inode::from_bytes(&buf[off..off + 128]))
    }

    pub fn write_inode(&mut self, ino: u32, node: &Inode) -> Result<(), ExtErr> {
        if ino == 0 || ino > self.sb.inodes_count { return Err(ExtErr::NotFound); }
        let bs = self.dev.block_size();
        let isz = self.sb.inode_size as u64;
        let byte_off = (ino as u64 - 1).checked_mul(isz).ok_or(ExtErr::Overflow)?;
        let blk = self.sb.inode_table.checked_add(byte_off / bs as u64).ok_or(ExtErr::Overflow)?;
        let off = (byte_off % bs as u64) as usize;
        let mut buf = vec![0u8; bs];
        self.dev.read_block(blk, &mut buf)?;
        node.to_bytes(&mut buf[off..off + 128]);
        self.dev.write_block(blk, &buf)
    }

    pub fn lookup(&self, dir_ino: u32, name: &str) -> Result<u32, ExtErr> {
        let dir = self.read_inode(dir_ino)?;
        if !dir.is_dir() { return Err(ExtErr::NotDir); }
        let bs = self.dev.block_size();
        let mut buf = vec![0u8; bs];
        for blk in dir.data_blocks()? {
            self.dev.read_block(blk, &mut buf)?;
            let mut off = 0usize;
            while off + 8 <= bs {
                let ino = r32(&buf, off);
                let rec_len = r16(&buf, off + 4) as usize;
                let nlen = buf[off + 6] as usize;
                if rec_len < 8 || off + rec_len > bs { break; }
                if ino != 0 && off + 8 + nlen <= bs && &buf[off + 8..off + 8 + nlen] == name.as_bytes() {
                    return Ok(ino);
                }
                off += rec_len;
            }
        }
        Err(ExtErr::NotFound)
    }

    fn dir_add(&mut self, dir_ino: u32, name: &str, child_ino: u32, ftype: u8) -> Result<(), ExtErr> {
        if name.is_empty() || name.len() > 255 || name.contains('/') { return Err(ExtErr::BadName); }
        if self.lookup(dir_ino, name).is_ok() { return Err(ExtErr::Exists); }
        let dir = self.read_inode(dir_ino)?;
        let blk = *dir.data_blocks()?.first().ok_or(ExtErr::NoSpace)?;
        let bs = self.dev.block_size();
        let mut buf = vec![0u8; bs];
        self.dev.read_block(blk, &mut buf)?;
        let need = ((8 + name.len()) + 3) & !3;
        let mut off = 0usize;
        while off + 8 <= bs {
            let ino = r32(&buf, off);
            let rec_len = r16(&buf, off + 4) as usize;
            let cur_need = if ino == 0 { 0 } else { ((8 + buf[off + 6] as usize) + 3) & !3 };
            if rec_len >= cur_need + need {
                if ino == 0 {
                    write_dir_entry(&mut buf, off, child_ino, rec_len as u16, ftype, name.as_bytes());
                } else {
                    w16(&mut buf, off + 4, cur_need as u16);
                    write_dir_entry(&mut buf, off + cur_need, child_ino, (rec_len - cur_need) as u16, ftype, name.as_bytes());
                }
                return self.dev.write_block(blk, &buf);
            }
            if rec_len < 8 { break; }
            off += rec_len;
        }
        Err(ExtErr::NoSpace)
    }

    fn preflight_dir_add(&self, dir_ino: u32, name: &str) -> Result<u64, ExtErr> {
        if name.is_empty() || name.len() > 255 || name.contains('/') || name.contains('\0') || name == "." || name == ".." {
            return Err(ExtErr::BadName);
        }
        if self.lookup(dir_ino, name).is_ok() { return Err(ExtErr::Exists); }
        let dir = self.read_inode(dir_ino)?;
        if !dir.is_dir() { return Err(ExtErr::NotDir); }
        let blk = *dir.data_blocks()?.first().ok_or(ExtErr::NoSpace)?;
        let bs = self.dev.block_size();
        let mut buf = vec![0u8; bs];
        self.dev.read_block(blk, &mut buf)?;
        let need = ((8 + name.len()) + 3) & !3;
        let mut off = 0usize;
        while off + 8 <= bs {
            let ino = r32(&buf, off);
            let rec_len = r16(&buf, off + 4) as usize;
            let cur_need = if ino == 0 { 0 } else { ((8 + buf[off + 6] as usize) + 3) & !3 };
            if rec_len >= cur_need + need { return Ok(blk); }
            if rec_len < 8 { break; }
            off += rec_len;
        }
        Err(ExtErr::NoSpace)
    }

    pub fn create_file(&mut self, dir_ino: u32, name: &str) -> Result<u32, ExtErr> {
        let _ = self.preflight_dir_add(dir_ino, name)?;
        let ino = (self.alloc_bit(self.sb.inode_bitmap, self.sb.inodes_count as u64, ExtErr::NoInodes)? + 1) as u32;
        self.sb.free_inodes = self.sb.free_inodes.saturating_sub(1);
        let mut node = Inode { mode: S_IFREG | 0o644, size: 0, links: 1, flags: 0, i_block: [0; 60] };
        node.set_single_extent(0, 0);
        if let Err(e) = self.write_inode(ino, &node).and_then(|_| self.dir_add(dir_ino, name, ino, 1)) {
            let _ = self.free_bit(self.sb.inode_bitmap, (ino - 1) as u64);
            self.sb.free_inodes = self.sb.free_inodes.saturating_add(1);
            return Err(e);
        }
        self.flush_sb()?;
        Ok(ino)
    }

    pub fn mkdir(&mut self, dir_ino: u32, name: &str) -> Result<u32, ExtErr> {
        let _ = self.preflight_dir_add(dir_ino, name)?;
        let ino = (self.alloc_bit(self.sb.inode_bitmap, self.sb.inodes_count as u64, ExtErr::NoInodes)? + 1) as u32;
        let blk = match self.alloc_bit(self.sb.block_bitmap, self.sb.blocks_count, ExtErr::NoSpace) {
            Ok(b) => b,
            Err(e) => {
                let _ = self.free_bit(self.sb.inode_bitmap, (ino - 1) as u64);
                return Err(e);
            }
        };
        self.sb.free_inodes = self.sb.free_inodes.saturating_sub(1);
        self.sb.free_blocks = self.sb.free_blocks.saturating_sub(1);
        let bs = self.dev.block_size();
        let mut dir_blk = vec![0u8; bs];
        write_dir_entry(&mut dir_blk, 0, ino, 12, 2, b".");
        write_dir_entry(&mut dir_blk, 12, dir_ino, (bs - 12) as u16, 2, b"..");
        let mut node = Inode { mode: S_IFDIR | 0o755, size: bs as u64, links: 2, flags: 0, i_block: [0; 60] };
        node.set_single_extent(blk, 1);
        if let Err(e) = self.dev.write_block(blk, &dir_blk)
            .and_then(|_| self.write_inode(ino, &node))
            .and_then(|_| self.dir_add(dir_ino, name, ino, 2))
        {
            let _ = self.free_bit(self.sb.block_bitmap, blk);
            let _ = self.free_bit(self.sb.inode_bitmap, (ino - 1) as u64);
            self.sb.free_inodes = self.sb.free_inodes.saturating_add(1);
            self.sb.free_blocks = self.sb.free_blocks.saturating_add(1);
            return Err(e);
        }
        self.flush_sb()?;
        Ok(ino)
    }

    pub fn write_file(&mut self, ino: u32, data: &[u8]) -> Result<(), ExtErr> {
        let mut node = self.read_inode(ino)?;
        if !node.is_reg() { return Err(ExtErr::IsDir); }
        let old_blocks = node.data_blocks()?;
        let bs = self.dev.block_size();
        let nblks = data.len().div_ceil(bs);
        if nblks > 4 { return Err(ExtErr::NoSpace); }

        // Allocate and write all new data blocks BEFORE touching the live inode or freeing old blocks.
        let mut new_blocks = Vec::with_capacity(nblks);
        for i in 0..nblks {
            let blk = match self.alloc_bit(self.sb.block_bitmap, self.sb.blocks_count, ExtErr::NoSpace) {
                Ok(b) => b,
                Err(e) => {
                    for &allocated in &new_blocks {
                        let _ = self.free_bit(self.sb.block_bitmap, allocated);
                    }
                    return Err(e);
                }
            };
            let mut buf = vec![0u8; bs];
            let start = i * bs;
            let end = (start + bs).min(data.len());
            buf[..end - start].copy_from_slice(&data[start..end]);
            if let Err(e) = self.dev.write_block(blk, &buf) {
                let _ = self.free_bit(self.sb.block_bitmap, blk);
                for &allocated in &new_blocks {
                    let _ = self.free_bit(self.sb.block_bitmap, allocated);
                }
                return Err(e);
            }
            new_blocks.push(blk);
        }

        node.flags |= EXT4_EXTENTS_FL;
        node.i_block.fill(0);
        w16(&mut node.i_block, 0, EXT4_EXTENT_MAGIC);
        w16(&mut node.i_block, 2, nblks as u16);
        w16(&mut node.i_block, 4, 4);
        for (i, &blk) in new_blocks.iter().enumerate() {
            let off = 12 + i * 12;
            w32(&mut node.i_block, off, i as u32);
            w16(&mut node.i_block, off + 4, 1);
            w16(&mut node.i_block, off + 6, (blk >> 32) as u16);
            w32(&mut node.i_block, off + 8, blk as u32);
        }
        node.size = data.len() as u64;
        if let Err(e) = self.write_inode(ino, &node) {
            for &allocated in &new_blocks {
                let _ = self.free_bit(self.sb.block_bitmap, allocated);
            }
            return Err(e);
        }

        // Only after the new extents are published in the inode, release the old blocks.
        self.sb.free_blocks = self.sb.free_blocks.saturating_sub(new_blocks.len() as u64);
        for b in old_blocks {
            self.free_bit(self.sb.block_bitmap, b)?;
            self.sb.free_blocks = self.sb.free_blocks.saturating_add(1);
        }
        self.flush_sb()
    }

    pub fn read_file(&self, ino: u32) -> Result<Vec<u8>, ExtErr> {
        let node = self.read_inode(ino)?;
        if !node.is_reg() { return Err(ExtErr::IsDir); }
        let bs = self.dev.block_size();
        let mut out = Vec::with_capacity(node.size as usize);
        let mut buf = vec![0u8; bs];
        for blk in node.data_blocks()? {
            self.dev.read_block(blk, &mut buf)?;
            let rem = (node.size as usize).saturating_sub(out.len());
            let take = rem.min(bs);
            out.extend_from_slice(&buf[..take]);
        }
        Ok(out)
    }

    pub fn unlink(&mut self, dir_ino: u32, name: &str) -> Result<(), ExtErr> {
        let target = self.lookup(dir_ino, name)?;
        let node = self.read_inode(target)?;
        if node.is_dir() { return Err(ExtErr::IsDir); }
        let dir = self.read_inode(dir_ino)?;
        let blk = *dir.data_blocks()?.first().ok_or(ExtErr::NotFound)?;
        let bs = self.dev.block_size();
        let mut buf = vec![0u8; bs];
        self.dev.read_block(blk, &mut buf)?;
        let mut off = 0usize;
        while off + 8 <= bs {
            let ino = r32(&buf, off);
            let rec_len = r16(&buf, off + 4) as usize;
            let nlen = buf[off + 6] as usize;
            if rec_len < 8 { break; }
            if ino == target && &buf[off + 8..off + 8 + nlen] == name.as_bytes() {
                w32(&mut buf, off, 0);
                self.dev.write_block(blk, &buf)?;
                break;
            }
            off += rec_len;
        }
        for b in node.data_blocks()? {
            self.free_bit(self.sb.block_bitmap, b)?;
            self.sb.free_blocks = self.sb.free_blocks.saturating_add(1);
        }
        self.free_bit(self.sb.inode_bitmap, (target - 1) as u64)?;
        self.sb.free_inodes = self.sb.free_inodes.saturating_add(1);
        self.flush_sb()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    struct MemDev { bs: usize, data: Vec<u8> }
    impl MemDev { fn new(bs: usize, blks: u64) -> Self { Self { bs, data: vec![0; bs * blks as usize] } } }
    impl BlockDev for MemDev {
        fn read_block(&self, lba: u64, out: &mut [u8]) -> Result<(), ExtErr> {
            let o = (lba as usize).checked_mul(self.bs).ok_or(ExtErr::Overflow)?;
            out.copy_from_slice(self.data.get(o..o + self.bs).ok_or(ExtErr::Io)?);
            Ok(())
        }
        fn write_block(&mut self, lba: u64, data: &[u8]) -> Result<(), ExtErr> {
            let o = (lba as usize).checked_mul(self.bs).ok_or(ExtErr::Overflow)?;
            self.data.get_mut(o..o + self.bs).ok_or(ExtErr::Io)?.copy_from_slice(data);
            Ok(())
        }
        fn block_size(&self) -> usize { self.bs }
        fn block_count(&self) -> u64 { (self.data.len() / self.bs) as u64 }
    }

    #[test]
    fn formatter_refuses_nonblank_and_unreadable_targets_without_writing() {
        let mut nonblank = MemDev::new(4096, 32);
        nonblank.data[31 * 4096 + 5] = 1;
        let before = nonblank.data.clone();
        assert!(matches!(format_ext4(&mut nonblank), Err(ExtErr::NotBlank)));
        assert_eq!(nonblank.data, before);

        struct ReadFailDev { inner: MemDev, fail_block: u64 }
        impl BlockDev for ReadFailDev {
            fn read_block(&self, lba: u64, out: &mut [u8]) -> Result<(), ExtErr> {
                if lba == self.fail_block { return Err(ExtErr::Io); }
                self.inner.read_block(lba, out)
            }
            fn write_block(&mut self, lba: u64, data: &[u8]) -> Result<(), ExtErr> {
                self.inner.write_block(lba, data)
            }
            fn block_size(&self) -> usize { self.inner.block_size() }
            fn block_count(&self) -> u64 { self.inner.block_count() }
        }
        let mut unreadable = ReadFailDev { inner: MemDev::new(4096, 32), fail_block: 8 };
        let before = unreadable.inner.data.clone();
        assert!(matches!(format_ext4(&mut unreadable), Err(ExtErr::Io)));
        assert_eq!(unreadable.inner.data, before);
    }

    #[test]
    fn formatter_rejects_geometry_outside_its_single_group_layout() {
        struct OversizedDev { reads: core::cell::Cell<usize>, writes: core::cell::Cell<usize> }
        impl BlockDev for OversizedDev {
            fn read_block(&self, _: u64, _: &mut [u8]) -> Result<(), ExtErr> {
                self.reads.set(self.reads.get() + 1);
                Ok(())
            }
            fn write_block(&mut self, _: u64, _: &[u8]) -> Result<(), ExtErr> {
                self.writes.set(self.writes.get() + 1);
                Ok(())
            }
            fn block_size(&self) -> usize { 2048 }
            fn block_count(&self) -> u64 { 16_385 }
        }
        let mut dev = OversizedDev { reads: core::cell::Cell::new(0), writes: core::cell::Cell::new(0) };
        assert!(matches!(format_ext4(&mut dev), Err(ExtErr::NoSpace)));
        assert_eq!(dev.reads.get(), 0);
        assert_eq!(dev.writes.get(), 0);
    }

    #[test]
    fn crc32c_kat_and_rw_roundtrip() {
        assert_eq!(crc32c(b"123456789"), 0xE306_9283);
        let mut dev = MemDev::new(4096, 64);
        format_ext4(&mut dev).unwrap();
        let mut fs = ExtFs::open(dev).unwrap();
        let dir = fs.mkdir(ROOT_INO, "docs").unwrap();
        let f = fs.create_file(dir, "hello.txt").unwrap();
        let payload = b"HashKineticOS ext4 native R/W";
        fs.write_file(f, payload).unwrap();
        assert_eq!(fs.read_file(f).unwrap(), payload);
        fs.unlink(dir, "hello.txt").unwrap();
        assert_eq!(fs.lookup(dir, "hello.txt"), Err(ExtErr::NotFound));
    }

    #[test]
    fn incompat_flag_refuses_rw_open() {
        let mut dev = MemDev::new(4096, 32);
        format_ext4(&mut dev).unwrap();
        w32(&mut dev.data, 1024 + 96, INCOMPAT_EXTENTS | 0x10000); // ENCRYPT
        assert_eq!(ExtFs::open(dev).err(), Some(ExtErr::UnsupportedIncompat(0x10000)));
    }

    #[test]
    fn cow_overwrite_and_preflight_preserve_prior_data_and_inodes() {
        #[derive(Clone)]
        struct CutExtDev { bs: usize, data: Vec<u8>, budget: Option<usize> }
        impl BlockDev for CutExtDev {
            fn read_block(&self, lba: u64, out: &mut [u8]) -> Result<(), ExtErr> {
                let o = (lba as usize).checked_mul(self.bs).ok_or(ExtErr::Overflow)?;
                out.copy_from_slice(self.data.get(o..o + self.bs).ok_or(ExtErr::Io)?);
                Ok(())
            }
            fn write_block(&mut self, lba: u64, data: &[u8]) -> Result<(), ExtErr> {
                if let Some(rem) = &mut self.budget {
                    if *rem == 0 { return Err(ExtErr::Io); }
                    *rem -= 1;
                }
                let o = (lba as usize).checked_mul(self.bs).ok_or(ExtErr::Overflow)?;
                self.data.get_mut(o..o + self.bs).ok_or(ExtErr::Io)?.copy_from_slice(data);
                Ok(())
            }
            fn block_size(&self) -> usize { self.bs }
            fn block_count(&self) -> u64 { (self.data.len() / self.bs) as u64 }
        }

        let mut dev = CutExtDev { bs: 4096, data: vec![0; 4096 * 32], budget: None };
        format_ext4(&mut dev).unwrap();
        let mut fs = ExtFs::open(dev).unwrap();
        let inodes_before = fs.sb.free_inodes;
        let f = fs.create_file(ROOT_INO, "keep.bin").unwrap();
        assert_eq!(fs.sb.free_inodes, inodes_before - 1);

        // Duplicate create_file or bad name must NOT leak free_inodes!
        assert_eq!(fs.create_file(ROOT_INO, "keep.bin"), Err(ExtErr::Exists));
        assert_eq!(fs.create_file(ROOT_INO, "bad/name"), Err(ExtErr::BadName));
        assert_eq!(fs.sb.free_inodes, inodes_before - 1);

        let orig = vec![0x42u8; 6000];
        fs.write_file(f, &orig).unwrap();
        let free_after_orig = fs.sb.free_blocks;

        // Oversized write (>4 inline extents) fails BEFORE freeing old data blocks!
        assert_eq!(fs.write_file(f, &vec![0x99u8; 4096 * 5]), Err(ExtErr::NoSpace));
        assert_eq!(fs.read_file(f).unwrap(), orig);
        assert_eq!(fs.sb.free_blocks, free_after_orig);

        // Fault-inject block writes at every step: file always reads back either `orig` or `updated`!
        let snap = fs.dev.clone();
        let updated = vec![0x7Eu8; 9000];
        let mut finished = false;
        for cut in 0..32 {
            let mut d = snap.clone();
            d.budget = Some(cut);
            let mut m = ExtFs::open(d).unwrap();
            let res = m.write_file(f, &updated);
            m.dev.budget = None;
            let reopened = ExtFs::open(m.dev).unwrap();
            let got = reopened.read_file(f).unwrap();
            assert!(got == orig || got == updated, "torn ext4 file at cut {}", cut);
            if res.is_ok() {
                assert_eq!(got, updated);
                finished = true;
                break;
            }
        }
        assert!(finished);
    }
}
