//! Extended HKFS2 revision 2 header and extent allocator. No formatting or mounting is enabled.
use super::{Block, BS};
/// Feature masks are separate compatibility classes. Unknown incompatible
/// features always fail closed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Features { pub compatible: u64, pub read_only: u64, pub incompatible: u64 }
/// Mirror metadata uses the pool UUID as its extent-tree namespace on both members.
pub const FEATURE_POOL_TREE_ID: u64 = 1;
/// Ownership audit root is present; general mutations require paired tree updates.
pub const FEATURE_OWNERSHIP_TREE: u64 = 2;
const KNOWN_INCOMPATIBLE_FEATURES: u64 = FEATURE_POOL_TREE_ID | FEATURE_OWNERSHIP_TREE;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access { ReadWrite, ReadOnly }
impl Features {
    pub fn negotiate(self) -> Result<Access, Error> {
        if self.incompatible & !KNOWN_INCOMPATIBLE_FEATURES != 0 { return Err(Error::Unsupported); }
        Ok(if self.read_only != 0 || self.incompatible & FEATURE_OWNERSHIP_TREE != 0 { Access::ReadOnly } else { Access::ReadWrite })
    }
}
pub const MAGIC: &[u8; 8] = b"HKFS2\0\0\x02";
/// Pool-logical block range; the same range is present on both mirror members.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Extent { pub pool: [u8;16], pub first: u64, pub count: u64 }
impl Extent {
    pub fn valid(&self, blocks: u64) -> bool {
        self.pool != [0;16] && self.first >= 2 && self.count != 0 && self.first.checked_add(self.count).is_some_and(|end| end <= blocks)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header { pub pool: [u8;16], pub member: [u8;16], pub blocks: u64, pub generation: u64, pub root: u64, pub ownership_root: u64, pub features: Features }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error { Magic, Checksum, Unsupported, Bounds, Io, Diverged }
/// Preserve previous experimental signatures and all non-legacy HKFS2 revisions.
pub fn recognized(b: &Block) -> bool {
    &b[..5] == b"HKFS3" || (&b[..5] == b"HKFS2" && &b[..8] != super::MAGIC)
}
impl Header {
    fn tree_id(&self) -> [u8; 16] {
        if self.features.incompatible & FEATURE_POOL_TREE_ID != 0 { self.pool } else { self.member }
    }
    fn validate(&self, capacity: u64) -> Result<(), Error> {
        if self.pool == [0;16] || self.member == [0;16] || self.blocks < 3 || self.blocks > capacity || self.generation == 0 || self.root < 2 || self.root >= self.blocks { return Err(Error::Bounds); }
        if self.features.incompatible & FEATURE_OWNERSHIP_TREE != 0 {
            if self.ownership_root < 2 || self.ownership_root >= self.blocks || self.ownership_root == self.root { return Err(Error::Bounds); }
        } else if self.ownership_root != 0 {
            return Err(Error::Unsupported);
        }
        Ok(())
    }
    pub fn encode(&self) -> Result<Block, Error> {
        self.validate(self.blocks)?;
        self.features.negotiate()?;
        let mut b = [0; BS]; b[..8].copy_from_slice(MAGIC);
        b[8..24].copy_from_slice(&self.pool); b[24..40].copy_from_slice(&self.member);
        for (i,v) in [self.blocks,self.generation,self.root].iter().enumerate() { b[40+i*8..48+i*8].copy_from_slice(&v.to_le_bytes()); }
        for (i,v) in [self.features.compatible,self.features.read_only,self.features.incompatible].iter().enumerate() { b[64+i*8..72+i*8].copy_from_slice(&v.to_le_bytes()); }
        b[88..96].copy_from_slice(&self.ownership_root.to_le_bytes());
        let crc = super::super::storage::crc32(&b[..BS-4]); b[BS-4..].copy_from_slice(&crc.to_le_bytes()); Ok(b)
    }
    pub fn decode(b: &Block, capacity: u64) -> Result<Self, Error> {
        if !recognized(b) { return Err(Error::Magic); }
        if &b[..8] != MAGIC { return Err(Error::Unsupported); }
        if super::super::storage::crc32(&b[..BS-4]) != u32::from_le_bytes(b[BS-4..].try_into().unwrap()) { return Err(Error::Checksum); }
        if b[96..BS-4].iter().any(|&v| v != 0) { return Err(Error::Unsupported); }
        let get = |o:usize| u64::from_le_bytes(b[o..o+8].try_into().unwrap());
        let h = Self { pool:b[8..24].try_into().unwrap(), member:b[24..40].try_into().unwrap(), blocks:get(40), generation:get(48), root:get(56), ownership_root:get(88), features:Features { compatible:get(64), read_only:get(72), incompatible:get(80) } };
        h.features.negotiate()?;
        h.validate(capacity)?; Ok(h)
    }
    pub fn bytes(&self) -> u128 { self.blocks as u128 * BS as u128 }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn huge_header() {
        let h=Header{pool:[1;16],member:[2;16],blocks:u64::MAX,generation:1,root:1u64<<40,ownership_root:0,features:Features::default()};
        let mut b=h.encode().unwrap(); assert_eq!(Header::decode(&b,u64::MAX),Ok(h));
        assert_eq!(Header::decode(&b,u64::MAX-1),Err(Error::Bounds));
        b[100]^=1; assert_eq!(Header::decode(&b,u64::MAX),Err(Error::Checksum));
    }
    #[test] fn extent_bounds() {
        assert!(!Extent{pool:[1;16],first:u64::MAX,count:2}.valid(u64::MAX));
        assert!(Extent{pool:[1;16],first:1u64<<40,count:2}.valid(u64::MAX));
    }
}

/// Experimental in-memory free extent index in the pool's logical block space.
/// All ranges are half-open; callers must supply verified free ranges, excluding
/// every metadata block. This is not yet a persistent allocation tree.
pub struct FreeExtents {
    pool: [u8;16],
    blocks: u64,
    ranges: alloc::collections::BTreeMap<u64,u64>,
    free: u64,
}
impl FreeExtents {
    pub fn new(pool: [u8;16], blocks: u64) -> Result<Self, Error> {
        if pool == [0;16] || blocks < 3 { return Err(Error::Bounds); }
        Ok(Self { pool, blocks, ranges: alloc::collections::BTreeMap::new(), free: 0 })
    }
    pub fn free_blocks(&self) -> u64 { self.free }
    /// Insert a verified free extent, rejecting overlap and coalescing neighbors.
    pub fn insert(&mut self, extent: Extent) -> Result<(), Error> {
        if extent.pool != self.pool || !extent.valid(self.blocks) { return Err(Error::Bounds); }
        let mut start = extent.first;
        let mut end = start + extent.count;
        let prev = self.ranges.range(..=start).next_back().map(|(&s,&e)|(s,e));
        let next = self.ranges.range(start..).next().map(|(&s,&e)|(s,e));
        if prev.is_some_and(|(_,e)| e > start) || next.is_some_and(|(s,_)| s < end) { return Err(Error::Bounds); }
        let free = self.free.checked_add(extent.count).ok_or(Error::Bounds)?;
        if let Some((s,e)) = prev { if e == start { self.ranges.remove(&s); start = s; } }
        if let Some((s,e)) = next { if s == end { self.ranges.remove(&s); end = e; } }
        self.ranges.insert(start,end);
        self.free = free;
        Ok(())
    }
    /// Allocate a contiguous aligned extent. None means no suitable range.
    pub fn allocate(&mut self, count: u64, align: u64) -> Result<Option<Extent>, Error> {
        if count == 0 || !align.is_power_of_two() { return Err(Error::Bounds); }
        let found = self.ranges.iter().find_map(|(&s,&e)| {
            let first = s.checked_add(align-1)? & !(align-1);
            let end = first.checked_add(count)?;
            if end <= e { Some((s,e,first,end)) } else { None }
        });
        let Some((s,e,first,end)) = found else { return Ok(None); };
        self.ranges.remove(&s);
        if s < first { self.ranges.insert(s,first); }
        if end < e { self.ranges.insert(end,e); }
        self.free -= count;
        Ok(Some(Extent { pool:self.pool, first, count }))
    }
}
#[cfg(test)]
mod free_extent_tests {
    use super::*;
    #[test] fn high_address_split_merge() {
        let mut f = FreeExtents::new([1;16],u64::MAX).unwrap();
        let base = 1u64<<50;
        f.insert(Extent{pool:[1;16],first:base+1,count:99}).unwrap();
        let e = f.allocate(16,16).unwrap().unwrap();
        assert_eq!(e.first,base+16); assert_eq!(f.free_blocks(),83);
        f.insert(e).unwrap(); assert_eq!(f.free_blocks(),99);
        assert_eq!(f.allocate(99,1).unwrap().unwrap().first,base+1);
        assert_eq!(f.free_blocks(),0);
    }
    #[test] fn rejects_overlap_and_overflow() {
        let mut f = FreeExtents::new([1;16],u64::MAX).unwrap();
        let e = Extent{pool:[1;16],first:u64::MAX-8,count:8};
        f.insert(e).unwrap(); assert_eq!(f.insert(e),Err(Error::Bounds));
        assert_eq!(f.allocate(1,16),Ok(None));
        assert_eq!(f.free_blocks(),8);
        assert_eq!(f.insert(Extent{pool:[2;16],first:2,count:1}),Err(Error::Bounds));
    }
}

#[cfg(test)]
#[test]
fn revision_dispatch() {
    let mut b = [0; BS];
    b[..8].copy_from_slice(super::MAGIC);
    assert!(!recognized(&b));
    b[..8].copy_from_slice(MAGIC);
    assert!(recognized(&b));
    b[7] = 99;
    assert_eq!(Header::decode(&b, 100), Err(Error::Unsupported));
    b[..8].copy_from_slice(b"HKFS3\0\0\x01");
    assert!(recognized(&b));
    assert_eq!(Header::decode(&b, 100), Err(Error::Unsupported));
}

#[cfg(test)]
#[test]
fn feature_negotiation() {
    let mut h = Header { pool:[1;16], member:[2;16], blocks:100, generation:1, root:2, ownership_root:0, features:Features::default() };
    let legacy = h.encode().unwrap();
    assert!(legacy[64..88].iter().all(|&x| x == 0));
    h.features.compatible = 1 << 63;
    assert_eq!(Header::decode(&h.encode().unwrap(),100),Ok(h));
    h.features.read_only = 1;
    assert_eq!(h.features.negotiate(),Ok(Access::ReadOnly));
    let mut b = h.encode().unwrap();
    assert_eq!(Header::decode(&b,100),Ok(h));
    b[80..88].copy_from_slice(&(1u64 << 63).to_le_bytes());
    let crc = super::super::storage::crc32(&b[..BS-4]);
    b[BS-4..].copy_from_slice(&crc.to_le_bytes());
    assert_eq!(Header::decode(&b,100),Err(Error::Unsupported));
    h.features.incompatible = 1 << 63;
    assert_eq!(h.encode(),Err(Error::Unsupported));
}

/// Experimental pool-logical extent metadata page. This codec does not perform I/O.
/// Layout: magic, member UUID, generation, count, reserved, then 16-byte ranges.
const EXTENT_MAGIC: &[u8;8] = b"HK2EXT\0\x01";
pub const EXTENTS_PER_PAGE: usize = (BS - 44) / 16;
#[derive(Debug, PartialEq, Eq)]
pub struct ExtentPage {
    pub pool: [u8;16],
    pub generation: u64,
    pub ranges: alloc::vec::Vec<Extent>,
}
impl ExtentPage {
    fn validate(&self, blocks: u64) -> Result<(), Error> {
        if self.pool == [0;16] || self.generation == 0 || blocks < 3 || self.ranges.len() > EXTENTS_PER_PAGE { return Err(Error::Bounds); }
        let mut previous_end = 0;
        for e in &self.ranges {
            if e.pool != self.pool || !e.valid(blocks) || e.first < previous_end { return Err(Error::Bounds); }
            previous_end = e.first + e.count;
        }
        Ok(())
    }
    pub fn encode(&self, blocks: u64) -> Result<Block, Error> {
        self.validate(blocks)?;
        let mut b = [0; BS];
        b[..8].copy_from_slice(EXTENT_MAGIC);
        b[8..24].copy_from_slice(&self.pool);
        b[24..32].copy_from_slice(&self.generation.to_le_bytes());
        b[32..36].copy_from_slice(&(self.ranges.len() as u32).to_le_bytes());
        for (i,e) in self.ranges.iter().enumerate() {
            let o = 40 + i*16;
            b[o..o+8].copy_from_slice(&e.first.to_le_bytes());
            b[o+8..o+16].copy_from_slice(&e.count.to_le_bytes());
        }
        let crc = super::super::storage::crc32(&b[..BS-4]);
        b[BS-4..].copy_from_slice(&crc.to_le_bytes());
        Ok(b)
    }
    pub fn decode(b: &Block, pool: [u8;16], generation: u64, blocks: u64) -> Result<Self, Error> {
        if &b[..8] != EXTENT_MAGIC { return Err(Error::Magic); }
        if super::super::storage::crc32(&b[..BS-4]) != u32::from_le_bytes(b[BS-4..].try_into().unwrap()) { return Err(Error::Checksum); }
        let n = u32::from_le_bytes(b[32..36].try_into().unwrap()) as usize;
        if n > EXTENTS_PER_PAGE || b[8..24] != pool || u64::from_le_bytes(b[24..32].try_into().unwrap()) != generation { return Err(Error::Bounds); }
        if b[36..40].iter().chain(b[40+n*16..BS-4].iter()).any(|&v| v != 0) { return Err(Error::Unsupported); }
        let mut ranges = alloc::vec::Vec::with_capacity(n);
        for i in 0..n {
            let o = 40+i*16;
            ranges.push(Extent { pool, first:u64::from_le_bytes(b[o..o+8].try_into().unwrap()), count:u64::from_le_bytes(b[o+8..o+16].try_into().unwrap()) });
        }
        let page = Self { pool, generation, ranges };
        page.validate(blocks)?;
        Ok(page)
    }
}
impl FreeExtents {
    /// Export bounded pages without materializing the entire index in a vector.
    pub fn extent_pages(&self, generation: u64) -> impl Iterator<Item=ExtentPage> + '_ {
        let mut iter = self.ranges.iter();
        core::iter::from_fn(move || {
            let ranges: alloc::vec::Vec<_> = iter.by_ref().take(EXTENTS_PER_PAGE).map(|(&first,&end)| Extent { pool:self.pool, first, count:end-first }).collect();
            if ranges.is_empty() { None } else { Some(ExtentPage { pool:self.pool, generation, ranges }) }
        })
    }
}
#[cfg(test)]
#[test]
fn extent_page_roundtrip() {
    let mut f = FreeExtents::new([7;16],u64::MAX).unwrap();
    for i in 0..EXTENTS_PER_PAGE+1 { f.insert(Extent { pool:[7;16], first:(1u64<<50)+i as u64*4, count:2 }).unwrap(); }
    let pages: alloc::vec::Vec<_> = f.extent_pages(9).collect();
    assert_eq!(pages.len(),2);
    for p in pages {
        let mut b = p.encode(u64::MAX).unwrap();
        assert_eq!(ExtentPage::decode(&b,[7;16],9,u64::MAX).unwrap(),p);
        assert_eq!(ExtentPage::decode(&b,[7;16],8,u64::MAX),Err(Error::Bounds));
        b[40] ^= 1;
        assert_eq!(ExtentPage::decode(&b,[7;16],9,u64::MAX),Err(Error::Checksum));
    }
    let e = Extent { pool:[7;16],first:10,count:5 };
    assert_eq!((ExtentPage { pool:[7;16],generation:9,ranges:alloc::vec![e,e] }).encode(100),Err(Error::Bounds));
}

/// Block ownership record kinds in the revision-2 ownership tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u64)]
pub enum OwnerKind { FileData = 1, DirectoryData = 2, Metadata = 3, Journal = 4 }
impl OwnerKind {
    fn decode(value: u64) -> Result<Self, Error> {
        match value {
            1 => Ok(Self::FileData),
            2 => Ok(Self::DirectoryData),
            3 => Ok(Self::Metadata),
            4 => Ok(Self::Journal),
            _ => Err(Error::Unsupported),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OwnershipExtent {
    pub first: u64,
    pub count: u64,
    pub object_id: u64,
    pub kind: OwnerKind,
}
impl OwnershipExtent {
    fn validate(&self, blocks: u64) -> Result<(), Error> {
        let object_valid = match self.kind {
            OwnerKind::FileData | OwnerKind::DirectoryData => self.object_id != 0,
            OwnerKind::Metadata | OwnerKind::Journal => self.object_id == 0,
        };
        if !object_valid || self.first < 2 || self.count == 0
            || self.first.checked_add(self.count).is_none_or(|end| end > blocks)
        {
            return Err(Error::Bounds);
        }
        Ok(())
    }
}

const OWNERSHIP_MAGIC: &[u8; 8] = b"HK2OWN\0\x01";
pub const OWNERSHIP_EXTENTS_PER_PAGE: usize = (BS - 44) / 32;
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnershipPage {
    pub pool: [u8; 16],
    pub generation: u64,
    pub extents: alloc::vec::Vec<OwnershipExtent>,
}
impl OwnershipPage {
    fn validate(&self, blocks: u64) -> Result<(), Error> {
        if self.pool == [0; 16] || self.generation == 0 || blocks < 3
            || self.extents.is_empty() || self.extents.len() > OWNERSHIP_EXTENTS_PER_PAGE
        {
            return Err(Error::Bounds);
        }
        let mut previous_end = 2;
        for extent in &self.extents {
            extent.validate(blocks)?;
            if extent.first < previous_end { return Err(Error::Bounds); }
            previous_end = extent.first + extent.count;
        }
        Ok(())
    }

    pub fn encode(&self, blocks: u64) -> Result<Block, Error> {
        self.validate(blocks)?;
        let mut b = [0; BS];
        b[..8].copy_from_slice(OWNERSHIP_MAGIC);
        b[8..24].copy_from_slice(&self.pool);
        b[24..32].copy_from_slice(&self.generation.to_le_bytes());
        b[32..36].copy_from_slice(&(self.extents.len() as u32).to_le_bytes());
        for (i, extent) in self.extents.iter().enumerate() {
            let offset = 40 + i * 32;
            b[offset..offset + 8].copy_from_slice(&extent.first.to_le_bytes());
            b[offset + 8..offset + 16].copy_from_slice(&extent.count.to_le_bytes());
            b[offset + 16..offset + 24].copy_from_slice(&extent.object_id.to_le_bytes());
            b[offset + 24..offset + 32].copy_from_slice(&(extent.kind as u64).to_le_bytes());
        }
        let crc = super::super::storage::crc32(&b[..BS - 4]);
        b[BS - 4..].copy_from_slice(&crc.to_le_bytes());
        Ok(b)
    }

    pub fn decode(b: &Block, pool: [u8; 16], generation: u64, blocks: u64) -> Result<Self, Error> {
        if &b[..8] != OWNERSHIP_MAGIC { return Err(Error::Magic); }
        if super::super::storage::crc32(&b[..BS - 4]) != u32::from_le_bytes(b[BS - 4..].try_into().unwrap()) {
            return Err(Error::Checksum);
        }
        let count = u32::from_le_bytes(b[32..36].try_into().unwrap()) as usize;
        if count > OWNERSHIP_EXTENTS_PER_PAGE || b[8..24] != pool
            || u64::from_le_bytes(b[24..32].try_into().unwrap()) != generation
        {
            return Err(Error::Bounds);
        }
        if b[36..40].iter().chain(b[40 + count * 32..BS - 4].iter()).any(|&byte| byte != 0) {
            return Err(Error::Unsupported);
        }
        let mut extents = alloc::vec::Vec::with_capacity(count);
        for i in 0..count {
            let offset = 40 + i * 32;
            extents.push(OwnershipExtent {
                first: u64::from_le_bytes(b[offset..offset + 8].try_into().unwrap()),
                count: u64::from_le_bytes(b[offset + 8..offset + 16].try_into().unwrap()),
                object_id: u64::from_le_bytes(b[offset + 16..offset + 24].try_into().unwrap()),
                kind: OwnerKind::decode(u64::from_le_bytes(b[offset + 24..offset + 32].try_into().unwrap()))?,
            });
        }
        let page = Self { pool, generation, extents };
        page.validate(blocks)?;
        Ok(page)
    }
}

pub struct OwnershipTreePlan {
    pub root: u64,
    pub pages: alloc::collections::BTreeMap<u64, Block>,
}
impl OwnershipTreePlan {
    /// Build a bounded COW ownership tree. Reserved pages must already be
    /// represented as metadata-owned extents; callers publish this with its
    /// matching allocation tree in one header generation.
    pub fn build(
        pool: [u8; 16],
        generation: u64,
        blocks: u64,
        max_pages: usize,
        extents: &[OwnershipExtent],
        reserved: &[u64],
    ) -> Result<Self, Error> {
        if pool == [0; 16] || generation == 0 || blocks < 3 || extents.is_empty() {
            return Err(Error::Bounds);
        }
        let mut previous_end = 0;
        for extent in extents {
            extent.validate(blocks)?;
            if extent.first < previous_end { return Err(Error::Bounds); }
            previous_end = extent.first.checked_add(extent.count).ok_or(Error::Bounds)?;
        }

        let leaf_count = extents.len().div_ceil(OWNERSHIP_EXTENTS_PER_PAGE);
        let mut page_count = leaf_count;
        let mut nodes_at_level = leaf_count;
        let mut node_level = 1u32;
        while nodes_at_level > 1 {
            nodes_at_level = nodes_at_level.div_ceil(CHILDREN_PER_NODE);
            page_count = page_count.checked_add(nodes_at_level).ok_or(Error::Bounds)?;
            node_level = node_level.checked_add(1).ok_or(Error::Bounds)?;
            if node_level > 64 { return Err(Error::Bounds); }
        }
        if page_count > max_pages || reserved.len() != page_count { return Err(Error::Bounds); }

        let mut unique = alloc::collections::BTreeSet::new();
        for &block in reserved {
            if block < 2 || block >= blocks || !unique.insert(block) { return Err(Error::Bounds); }
            let index = extents.partition_point(|extent| extent.first <= block)
                .checked_sub(1).ok_or(Error::Bounds)?;
            let owner = &extents[index];
            if owner.kind != OwnerKind::Metadata
                || block >= owner.first.checked_add(owner.count).ok_or(Error::Bounds)?
            {
                return Err(Error::Bounds);
            }
        }

        let mut pages = alloc::collections::BTreeMap::new();
        let mut slots = reserved.iter().copied();
        let mut children = alloc::vec::Vec::new();
        for chunk in extents.chunks(OWNERSHIP_EXTENTS_PER_PAGE) {
            let block = slots.next().ok_or(Error::Bounds)?;
            let page = OwnershipPage { pool, generation, extents: chunk.to_vec() };
            pages.insert(block, page.encode(blocks)?);
            let first = chunk.first().ok_or(Error::Bounds)?.first;
            let last = chunk.last().ok_or(Error::Bounds)?;
            let end = last.first.checked_add(last.count).ok_or(Error::Bounds)?;
            children.push(Child { first, end, block });
        }

        let mut level = 1u32;
        while children.len() > 1 {
            let mut next = alloc::vec::Vec::new();
            for group in children.chunks(CHILDREN_PER_NODE) {
                let block = slots.next().ok_or(Error::Bounds)?;
                let node = IndexNode { pool, generation, block, level, children: group.to_vec() };
                pages.insert(block, node.encode(blocks)?);
                next.push(Child {
                    first: group.first().ok_or(Error::Bounds)?.first,
                    end: group.last().ok_or(Error::Bounds)?.end,
                    block,
                });
            }
            children = next;
            level = level.checked_add(1).ok_or(Error::Bounds)?;
            if level > 65 { return Err(Error::Bounds); }
        }
        if slots.next().is_some() { return Err(Error::Bounds); }
        Ok(Self { root: children.first().ok_or(Error::Bounds)?.block, pages })
    }
}

/// Internal allocation-tree node codec. Children are on the same member.
/// Each child covers a half-open key interval; gaps are allowed.
const TREE_MAGIC: &[u8;8] = b"HK2IDX\0\x01";
pub const CHILDREN_PER_NODE: usize = (BS-52)/24;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Child { pub first: u64, pub end: u64, pub block: u64 }
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IndexNode { pub pool: [u8;16], pub generation: u64, pub block: u64, pub level: u32, pub children: alloc::vec::Vec<Child> }
impl IndexNode {
    fn validate(&self, blocks: u64) -> Result<(), Error> {
        if self.pool == [0;16] || self.generation == 0 || self.block < 2 || self.block >= blocks || !(1..=64).contains(&self.level) || self.children.is_empty() || self.children.len() > CHILDREN_PER_NODE { return Err(Error::Bounds); }
        let mut end = 2;
        let mut seen = alloc::collections::BTreeSet::new();
        for c in &self.children {
            if c.first < end || c.first >= c.end || c.end > blocks || c.block < 2 || c.block >= blocks || c.block == self.block || !seen.insert(c.block) { return Err(Error::Bounds); }
            end = c.end;
        }
        Ok(())
    }
    pub fn encode(&self, blocks: u64) -> Result<Block, Error> {
        self.validate(blocks)?;
        let mut b = [0;BS];
        b[..8].copy_from_slice(TREE_MAGIC); b[8..24].copy_from_slice(&self.pool);
        b[24..32].copy_from_slice(&self.generation.to_le_bytes()); b[32..40].copy_from_slice(&self.block.to_le_bytes());
        b[40..44].copy_from_slice(&self.level.to_le_bytes()); b[44..48].copy_from_slice(&(self.children.len() as u32).to_le_bytes());
        for (i,c) in self.children.iter().enumerate() { let o=48+i*24; for (j,v) in [c.first,c.end,c.block].iter().enumerate() { b[o+j*8..o+j*8+8].copy_from_slice(&v.to_le_bytes()); } }
        let crc=super::super::storage::crc32(&b[..BS-4]); b[BS-4..].copy_from_slice(&crc.to_le_bytes()); Ok(b)
    }
    pub fn decode(b: &Block, pool: [u8;16], generation: u64, block: u64, blocks: u64) -> Result<Self, Error> {
        if &b[..8]!=TREE_MAGIC { return Err(Error::Magic); }
        if super::super::storage::crc32(&b[..BS-4])!=u32::from_le_bytes(b[BS-4..].try_into().unwrap()) { return Err(Error::Checksum); }
        let get=|o:usize| u64::from_le_bytes(b[o..o+8].try_into().unwrap());
        let n=u32::from_le_bytes(b[44..48].try_into().unwrap()) as usize;
        if n>CHILDREN_PER_NODE || b[8..24]!=pool || get(24)!=generation || get(32)!=block { return Err(Error::Bounds); }
        if b[48+n*24..BS-4].iter().any(|&v|v!=0) { return Err(Error::Unsupported); }
        let children=(0..n).map(|i| { let o=48+i*24; Child{first:get(o),end:get(o+8),block:get(o+16)} }).collect();
        let node=Self{pool,generation,block,level:u32::from_le_bytes(b[40..44].try_into().unwrap()),children}; node.validate(blocks)?; Ok(node)
    }
}
#[cfg(test)]
#[test]
fn index_node_roundtrip() {
    let mut n=IndexNode{pool:[3;16],generation:7,block:2,level:1,children:alloc::vec![Child{first:1<<40,end:(1<<40)+100,block:3},Child{first:1<<41,end:(1<<41)+100,block:4}]};
    let mut b=n.encode(u64::MAX).unwrap();
    assert_eq!(IndexNode::decode(&b,[3;16],7,2,u64::MAX),Ok(n.clone()));
    n.children[1].block=3; assert_eq!(n.encode(u64::MAX),Err(Error::Bounds));
    b[48]^=1; assert_eq!(IndexNode::decode(&b,[3;16],7,2,u64::MAX),Err(Error::Checksum));
}

/// Read-only, bounded-memory lookup through caller-supplied persistent blocks.
/// The caller must provide a stable generation and partition-bounded reads.
/// Validates the selected path, not unvisited siblings or global ownership.
pub fn lookup_extent(h: &Header, key: u64, mut read: impl FnMut(u64) -> Result<Block, Error>) -> Result<Option<Extent>, Error> {
    h.validate(h.blocks)?;
    h.features.negotiate()?;
    if key < 2 || key >= h.blocks { return Err(Error::Bounds); }
    let mut block = h.root;
    let mut expected_level = None;
    let mut bounds = None;
    let mut path = alloc::vec::Vec::new();
    loop {
        if path.len() >= 65 || path.contains(&block) { return Err(Error::Bounds); }
        path.push(block);
        let b = read(block)?;
        if &b[..8] == EXTENT_MAGIC {
            if expected_level.is_some_and(|l| l != 0) { return Err(Error::Bounds); }
            let page = ExtentPage::decode(&b,h.tree_id(),h.generation,h.blocks)?;
            if let Some((first,end)) = bounds {
                if page.ranges.first().map(|e| e.first) != Some(first) || page.ranges.last().map(|e| e.first+e.count) != Some(end) { return Err(Error::Bounds); }
            }
            for e in &page.ranges {
                if path.iter().any(|&p| p >= e.first && p < e.first+e.count) { return Err(Error::Bounds); }
            }
            return Ok(page.ranges.into_iter().find(|e| key >= e.first && key < e.first+e.count));
        }
        let node = IndexNode::decode(&b,h.tree_id(),h.generation,block,h.blocks)?;
        if expected_level.is_some_and(|l| l != node.level) { return Err(Error::Bounds); }
        if let Some((first,end)) = bounds {
            if node.children.first().map(|c| c.first) != Some(first) || node.children.last().map(|c| c.end) != Some(end) { return Err(Error::Bounds); }
        }
        if node.children.iter().any(|c| path.contains(&c.block)) { return Err(Error::Bounds); }
        let Some(c) = node.children.iter().find(|c| key >= c.first && key < c.end) else { return Ok(None); };
        block = c.block;
        bounds = Some((c.first,c.end));
        expected_level = Some(node.level-1);
    }
}

#[cfg(test)]
#[test]
fn lookup_persistent_path() {
    let h = Header { pool:[1;16],member:[2;16],blocks:u64::MAX,generation:7,root:2,ownership_root:0,features:Features::default() };
    let first = 1u64<<50;
    let e = Extent { pool:h.member,first,count:20 };
    let mut n = IndexNode { pool:h.member,generation:7,block:2,level:1,children:alloc::vec![Child{first,end:first+20,block:3}] };
    let leaf = ExtentPage { pool:h.member,generation:7,ranges:alloc::vec![e] }.encode(h.blocks).unwrap();
    let root = n.encode(h.blocks).unwrap();
    assert_eq!(lookup_extent(&h,first+1,|b| match b {2=>Ok(root),3=>Ok(leaf),_=>Err(Error::Bounds)}),Ok(Some(e)));
    assert_eq!(lookup_extent(&h,first+20,|b| if b==2 {Ok(root)} else {Err(Error::Bounds)}),Ok(None));
    n.level=2;
    let wrong = n.encode(h.blocks).unwrap();
    assert_eq!(lookup_extent(&h,first,|b| if b==2 {Ok(wrong)} else {Ok(leaf)}),Err(Error::Bounds));
    n.level=1; n.children[0].end+=1;
    let wrong = n.encode(h.blocks).unwrap();
    assert_eq!(lookup_extent(&h,first,|b| if b==2 {Ok(wrong)} else {Ok(leaf)}),Err(Error::Bounds));
}

/// Summary of a complete allocation-tree audit, not a filesystem ownership audit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TreeAudit { pub pages: usize, pub extents: u64, pub free_blocks: u64 }

/// Audit all branches of a stable generation. The caller supplies a trusted
/// partition capacity and a page budget to bound memory and I/O. Two passes
/// detect metadata blocks advertised as free, including unrelated branches.
/// The reader must return identical data for both passes (locked snapshot).
pub fn audit_tree(h: &Header, capacity: u64, max_pages: usize, mut read: impl FnMut(u64) -> Result<Block, Error>) -> Result<TreeAudit, Error> {
    h.validate(capacity)?;
    h.features.negotiate()?;
    let mut seen = alloc::collections::BTreeSet::new();
    let mut pending = alloc::vec![(h.root, None::<u32>, None::<(u64,u64)>)];
    let mut leaves = alloc::vec::Vec::new();
    let mut result = TreeAudit { pages:0, extents:0, free_blocks:0 };
    let mut last_end = 2;
    while let Some((block, level, bounds)) = pending.pop() {
        if seen.len() >= max_pages || !seen.insert(block) { return Err(Error::Bounds); }
        let b = read(block)?;
        if &b[..8] == EXTENT_MAGIC {
            if level.is_some_and(|l| l != 0) { return Err(Error::Bounds); }
            let page = ExtentPage::decode(&b,h.tree_id(),h.generation,h.blocks)?;
            if let Some((first,end)) = bounds {
                if page.ranges.first().map(|e| e.first) != Some(first) || page.ranges.last().map(|e| e.first+e.count) != Some(end) { return Err(Error::Bounds); }
            }
            for e in &page.ranges {
                if e.first < last_end { return Err(Error::Bounds); }
                last_end = e.first+e.count;
                result.extents = result.extents.checked_add(1).ok_or(Error::Bounds)?;
                result.free_blocks = result.free_blocks.checked_add(e.count).ok_or(Error::Bounds)?;
            }
            leaves.push(block);
        } else {
            let node = IndexNode::decode(&b,h.tree_id(),h.generation,block,h.blocks)?;
            if level.is_some_and(|l| l != node.level) { return Err(Error::Bounds); }
            if let Some((first,end)) = bounds {
                if node.children.first().map(|c| c.first) != Some(first) || node.children.last().map(|c| c.end) != Some(end) { return Err(Error::Bounds); }
            }
            if node.children.len() > max_pages.saturating_sub(seen.len()).saturating_sub(pending.len()) { return Err(Error::Bounds); }
            for c in node.children.iter().rev() { pending.push((c.block,Some(node.level-1),Some((c.first,c.end)))); }
        }
    }
    for block in leaves {
        let page = ExtentPage::decode(&read(block)?,h.tree_id(),h.generation,h.blocks)?;
        for e in page.ranges {
            if seen.range(e.first..e.first+e.count).next().is_some() { return Err(Error::Bounds); }
        }
    }
    result.pages = seen.len();
    Ok(result)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OwnershipAudit {
    pub pages: usize,
    pub extents: usize,
    pub file_blocks: u64,
    pub directory_blocks: u64,
    pub metadata_blocks: u64,
    pub journal_blocks: u64,
    pub free_blocks: u64,
}

fn audit_generation(
    h: &Header,
    capacity: u64,
    max_pages: usize,
    mut read: impl FnMut(u64) -> Result<Block, Error>,
) -> Result<(), Error> {
    if h.features.incompatible & FEATURE_OWNERSHIP_TREE != 0 {
        let max_extents = max_pages.saturating_mul(OWNERSHIP_EXTENTS_PER_PAGE).max(1);
        audit_ownership_tree(h, capacity, max_pages, max_extents, &mut read)?;
    } else {
        audit_tree(h, capacity, max_pages, &mut read)?;
    }
    Ok(())
}

/// Audit the persistent ownership index and require a complete, non-overlapping
/// partition of usable blocks between owned ranges and the free-space tree.
pub fn audit_ownership_tree(
    h: &Header,
    capacity: u64,
    max_pages: usize,
    max_extents: usize,
    mut read: impl FnMut(u64) -> Result<Block, Error>,
) -> Result<OwnershipAudit, Error> {
    h.validate(capacity)?;
    if h.features.incompatible & FEATURE_OWNERSHIP_TREE == 0 || max_pages == 0 || max_extents == 0 {
        return Err(Error::Unsupported);
    }
    audit_tree(h, capacity, max_pages, &mut read)?;

    let mut free_extents = alloc::vec::Vec::new();
    let mut allocation_pages = alloc::collections::BTreeSet::new();
    let mut pending = alloc::vec![h.root];
    while let Some(block) = pending.pop() {
        if allocation_pages.len() >= max_pages || !allocation_pages.insert(block) {
            return Err(Error::Bounds);
        }
        let page = read(block)?;
        if &page[..8] == EXTENT_MAGIC {
            let decoded = ExtentPage::decode(&page, h.tree_id(), h.generation, h.blocks)?;
            if free_extents.len().checked_add(decoded.ranges.len()).is_none_or(|n| n > max_extents) {
                return Err(Error::Bounds);
            }
            free_extents.extend(decoded.ranges);
        } else {
            let node = IndexNode::decode(&page, h.tree_id(), h.generation, block, h.blocks)?;
            if node.children.len() > max_pages.saturating_sub(allocation_pages.len()).saturating_sub(pending.len()) {
                return Err(Error::Bounds);
            }
            for child in node.children { pending.push(child.block); }
        }
    }

    let mut owner_pages = alloc::collections::BTreeSet::new();
    let mut owner_extents = alloc::vec::Vec::new();
    let mut owner_pending = alloc::vec![(h.ownership_root, None::<u32>, None::<(u64, u64)>)];
    while let Some((block, expected_level, bounds)) = owner_pending.pop() {
        if owner_pages.len() >= max_pages || !owner_pages.insert(block) {
            return Err(Error::Bounds);
        }
        let page = read(block)?;
        if &page[..8] == OWNERSHIP_MAGIC {
            if expected_level.is_some_and(|level| level != 0) { return Err(Error::Bounds); }
            let decoded = OwnershipPage::decode(&page, h.tree_id(), h.generation, h.blocks)?;
            let first = decoded.extents.first().ok_or(Error::Bounds)?.first;
            let last = decoded.extents.last().ok_or(Error::Bounds)?;
            let end = last.first.checked_add(last.count).ok_or(Error::Bounds)?;
            if let Some((expected_first, expected_end)) = bounds {
                if first != expected_first || end != expected_end { return Err(Error::Bounds); }
            }
            if owner_extents.len().checked_add(decoded.extents.len()).is_none_or(|n| n > max_extents) {
                return Err(Error::Bounds);
            }
            owner_extents.extend(decoded.extents);
        } else {
            let node = IndexNode::decode(&page, h.tree_id(), h.generation, block, h.blocks)?;
            if expected_level.is_some_and(|level| level != node.level) { return Err(Error::Bounds); }
            if let Some((expected_first, expected_end)) = bounds {
                if node.children.first().map(|child| child.first) != Some(expected_first)
                    || node.children.last().map(|child| child.end) != Some(expected_end)
                {
                    return Err(Error::Bounds);
                }
            }
            if node.children.len() > max_pages.saturating_sub(owner_pages.len()).saturating_sub(owner_pending.len()) {
                return Err(Error::Bounds);
            }
            for child in node.children.iter().rev() {
                owner_pending.push((child.block, Some(node.level - 1), Some((child.first, child.end))));
            }
        }
    }

    let mut metadata_pages = allocation_pages;
    if owner_pages.iter().any(|page| !metadata_pages.insert(*page)) { return Err(Error::Bounds); }
    if metadata_pages.len() > max_pages { return Err(Error::Bounds); }
    let mut intervals = alloc::vec::Vec::new();
    for extent in &free_extents {
        intervals.push((extent.first, extent.first.checked_add(extent.count).ok_or(Error::Bounds)?, None));
    }
    let mut audit = OwnershipAudit {
        pages: owner_pages.len(),
        extents: owner_extents.len(),
        file_blocks: 0,
        directory_blocks: 0,
        metadata_blocks: 0,
        journal_blocks: 0,
        free_blocks: 0,
    };
    for extent in &owner_extents {
        extent.validate(h.blocks)?;
        intervals.push((extent.first, extent.first.checked_add(extent.count).ok_or(Error::Bounds)?, Some(extent.kind)));
        let count = match extent.kind {
            OwnerKind::FileData => &mut audit.file_blocks,
            OwnerKind::DirectoryData => &mut audit.directory_blocks,
            OwnerKind::Metadata => &mut audit.metadata_blocks,
            OwnerKind::Journal => &mut audit.journal_blocks,
        };
        *count = count.checked_add(extent.count).ok_or(Error::Bounds)?;
    }
    intervals.sort_unstable_by_key(|interval| interval.0);
    let mut cursor = 2;
    for (first, end, _) in &intervals {
        if *first != cursor || *end <= *first { return Err(Error::Bounds); }
        cursor = *end;
    }
    if cursor != h.blocks { return Err(Error::Bounds); }
    audit.free_blocks = free_extents.iter().try_fold(0u64, |sum, extent| sum.checked_add(extent.count).ok_or(Error::Bounds))?;

    for block in metadata_pages {
        let index = owner_extents.partition_point(|extent| extent.first <= block).checked_sub(1).ok_or(Error::Bounds)?;
        let extent = &owner_extents[index];
        if extent.kind != OwnerKind::Metadata || block >= extent.first.checked_add(extent.count).ok_or(Error::Bounds)? {
            return Err(Error::Bounds);
        }
    }
    Ok(audit)
}

/// Find the owner of a physical block in a stable, bounded revision-2 tree.
/// This validates the selected path; use `audit_ownership_tree` for global
/// coverage and metadata-ownership guarantees.
pub fn lookup_owner(
    h: &Header,
    block: u64,
    mut read: impl FnMut(u64) -> Result<Block, Error>,
) -> Result<Option<OwnershipExtent>, Error> {
    h.validate(h.blocks)?;
    h.features.negotiate()?;
    if h.features.incompatible & FEATURE_OWNERSHIP_TREE == 0 {
        return Err(Error::Unsupported);
    }
    if block < 2 || block >= h.blocks { return Err(Error::Bounds); }

    let mut page_block = h.ownership_root;
    let mut expected_level = None;
    let mut bounds = None;
    let mut path = alloc::collections::BTreeSet::new();
    loop {
        if path.len() >= 65 || !path.insert(page_block) { return Err(Error::Bounds); }
        let raw = read(page_block)?;
        if &raw[..8] == OWNERSHIP_MAGIC {
            if expected_level.is_some_and(|level| level != 0) { return Err(Error::Bounds); }
            let page = OwnershipPage::decode(&raw, h.tree_id(), h.generation, h.blocks)?;
            if let Some((first, end)) = bounds {
                if page.extents.first().map(|extent| extent.first) != Some(first)
                    || page.extents.last().and_then(|extent| extent.first.checked_add(extent.count)) != Some(end)
                {
                    return Err(Error::Bounds);
                }
            }
            return Ok(page.extents.into_iter().find(|extent| {
                block >= extent.first && block < extent.first + extent.count
            }));
        }

        let node = IndexNode::decode(&raw, h.tree_id(), h.generation, page_block, h.blocks)?;
        if expected_level.is_some_and(|level| level != node.level) { return Err(Error::Bounds); }
        if let Some((first, end)) = bounds {
            if node.children.first().map(|child| child.first) != Some(first)
                || node.children.last().map(|child| child.end) != Some(end)
            {
                return Err(Error::Bounds);
            }
        }
        if node.children.iter().any(|child| path.contains(&child.block)) {
            return Err(Error::Bounds);
        }
        let Some(child) = node.children.iter().find(|child| block >= child.first && block < child.end) else {
            return Ok(None);
        };
        page_block = child.block;
        expected_level = Some(node.level - 1);
        bounds = Some((child.first, child.end));
    }
}

fn collect_allocation_tree(
    h: &Header,
    max_pages: usize,
    max_extents: usize,
    mut read: impl FnMut(u64) -> Result<Block, Error>,
) -> Result<(alloc::collections::BTreeSet<u64>, alloc::vec::Vec<Extent>), Error> {
    let mut pages = alloc::collections::BTreeSet::new();
    let mut extents = alloc::vec::Vec::new();
    let mut pending = alloc::vec![h.root];
    while let Some(block) = pending.pop() {
        if pages.len() >= max_pages || !pages.insert(block) { return Err(Error::Bounds); }
        let raw = read(block)?;
        if &raw[..8] == EXTENT_MAGIC {
            let page = ExtentPage::decode(&raw, h.tree_id(), h.generation, h.blocks)?;
            if extents.len().checked_add(page.ranges.len()).is_none_or(|count| count > max_extents) {
                return Err(Error::Bounds);
            }
            extents.extend(page.ranges);
        } else {
            let node = IndexNode::decode(&raw, h.tree_id(), h.generation, block, h.blocks)?;
            if node.children.len() > max_pages.saturating_sub(pages.len()).saturating_sub(pending.len()) {
                return Err(Error::Bounds);
            }
            pending.extend(node.children.into_iter().map(|child| child.block));
        }
    }
    Ok((pages, extents))
}

fn collect_ownership_tree(
    h: &Header,
    max_pages: usize,
    max_extents: usize,
    mut read: impl FnMut(u64) -> Result<Block, Error>,
) -> Result<(alloc::collections::BTreeSet<u64>, alloc::vec::Vec<OwnershipExtent>), Error> {
    let mut pages = alloc::collections::BTreeSet::new();
    let mut extents = alloc::vec::Vec::new();
    let mut pending = alloc::vec![(h.ownership_root, None::<u32>)];
    while let Some((block, expected_level)) = pending.pop() {
        if pages.len() >= max_pages || !pages.insert(block) { return Err(Error::Bounds); }
        let raw = read(block)?;
        if &raw[..8] == OWNERSHIP_MAGIC {
            if expected_level.is_some_and(|level| level != 0) { return Err(Error::Bounds); }
            let page = OwnershipPage::decode(&raw, h.tree_id(), h.generation, h.blocks)?;
            if extents.len().checked_add(page.extents.len()).is_none_or(|count| count > max_extents) {
                return Err(Error::Bounds);
            }
            extents.extend(page.extents);
        } else {
            let node = IndexNode::decode(&raw, h.tree_id(), h.generation, block, h.blocks)?;
            if expected_level.is_some_and(|level| level != node.level) { return Err(Error::Bounds); }
            if node.children.len() > max_pages.saturating_sub(pages.len()).saturating_sub(pending.len()) {
                return Err(Error::Bounds);
            }
            pending.extend(node.children.into_iter().map(|child| (child.block, Some(node.level - 1))));
        }
    }
    Ok((pages, extents))
}

fn remove_free_block(free: &mut FreeExtents, block: u64) -> Result<(), Error> {
    let (start, end) = free.ranges.range(..=block).next_back()
        .map(|(&start, &end)| (start, end)).ok_or(Error::Bounds)?;
    if block >= end { return Err(Error::Bounds); }
    free.ranges.remove(&start);
    if start < block { free.ranges.insert(start, block); }
    let after = block.checked_add(1).ok_or(Error::Bounds)?;
    if after < end { free.ranges.insert(after, end); }
    free.free = free.free.checked_sub(1).ok_or(Error::Bounds)?;
    Ok(())
}

fn normalize_ownership_extents(
    mut extents: alloc::vec::Vec<OwnershipExtent>,
    blocks: u64,
) -> Result<alloc::vec::Vec<OwnershipExtent>, Error> {
    extents.sort_unstable_by_key(|extent| extent.first);
    let mut normalized: alloc::vec::Vec<OwnershipExtent> = alloc::vec::Vec::new();
    for extent in extents {
        extent.validate(blocks)?;
        if let Some(previous) = normalized.last_mut() {
            let previous_end = previous.first.checked_add(previous.count).ok_or(Error::Bounds)?;
            if extent.first < previous_end { return Err(Error::Bounds); }
            if extent.first == previous_end && extent.kind == previous.kind
                && extent.object_id == previous.object_id
            {
                previous.count = previous.count.checked_add(extent.count).ok_or(Error::Bounds)?;
                continue;
            }
        }
        normalized.push(extent);
    }
    Ok(normalized)
}

fn retire_tree_ownership(
    extents: &[OwnershipExtent],
    retired_pages: &alloc::collections::BTreeSet<u64>,
    blocks: u64,
) -> Result<alloc::vec::Vec<OwnershipExtent>, Error> {
    let mut retired = alloc::collections::BTreeSet::new();
    let mut result = alloc::vec::Vec::new();
    for extent in extents {
        extent.validate(blocks)?;
        let end = extent.first.checked_add(extent.count).ok_or(Error::Bounds)?;
        let mut cursor = extent.first;
        for &page in retired_pages.range(extent.first..end) {
            if extent.kind != OwnerKind::Metadata { return Err(Error::Bounds); }
            if cursor < page {
                result.push(OwnershipExtent { count: page - cursor, first: cursor, ..*extent });
            }
            cursor = page.checked_add(1).ok_or(Error::Bounds)?;
            retired.insert(page);
        }
        if cursor < end {
            result.push(OwnershipExtent { count: end - cursor, first: cursor, ..*extent });
        }
    }
    if &retired != retired_pages { return Err(Error::Bounds); }
    Ok(result)
}

fn tree_page_count(leaves: usize, fanout: usize, max_pages: usize) -> Result<usize, Error> {
    if leaves == 0 || fanout < 2 { return Err(Error::Bounds); }
    let mut total = leaves;
    let mut level_nodes = leaves;
    while level_nodes > 1 {
        level_nodes = level_nodes.div_ceil(fanout);
        total = total.checked_add(level_nodes).ok_or(Error::Bounds)?;
        if total > max_pages { return Err(Error::Bounds); }
    }
    if total > max_pages { return Err(Error::Bounds); }
    Ok(total)
}

fn build_extent_tree(
    pool: [u8; 16],
    generation: u64,
    blocks: u64,
    max_pages: usize,
    free: &FreeExtents,
    reserved: &[u64],
) -> Result<(u64, alloc::collections::BTreeMap<u64, Block>), Error> {
    if pool == [0; 16] || generation == 0 || free.pool != pool || free.blocks != blocks {
        return Err(Error::Bounds);
    }
    let leaf_count = free.ranges.len().div_ceil(EXTENTS_PER_PAGE).max(1);
    let required = tree_page_count(leaf_count, CHILDREN_PER_NODE, max_pages)?;
    if reserved.len() != required { return Err(Error::Bounds); }
    let mut unique = alloc::collections::BTreeSet::new();
    for &block in reserved {
        if block < 2 || block >= blocks || !unique.insert(block) { return Err(Error::Bounds); }
        if free.ranges.range(..=block).next_back().is_some_and(|(_, &end)| block < end) {
            return Err(Error::Bounds);
        }
    }

    let mut slots = reserved.iter().copied();
    let mut pages = alloc::collections::BTreeMap::new();
    let mut children = alloc::vec::Vec::new();
    for leaf in free.extent_pages(generation) {
        let block = slots.next().ok_or(Error::Bounds)?;
        let first = leaf.ranges.first().ok_or(Error::Bounds)?.first;
        let last = leaf.ranges.last().ok_or(Error::Bounds)?;
        let end = last.first.checked_add(last.count).ok_or(Error::Bounds)?;
        children.push(Child { first, end, block });
        pages.insert(block, leaf.encode(blocks)?);
    }
    if children.is_empty() {
        let block = slots.next().ok_or(Error::Bounds)?;
        pages.insert(block, ExtentPage { pool, generation, ranges: alloc::vec::Vec::new() }.encode(blocks)?);
        children.push(Child { first: 0, end: 0, block });
    }

    let mut level = 1u32;
    while children.len() > 1 {
        let mut next = alloc::vec::Vec::new();
        for group in children.chunks(CHILDREN_PER_NODE) {
            let block = slots.next().ok_or(Error::Bounds)?;
            let node = IndexNode { pool, generation, block, level, children: group.to_vec() };
            pages.insert(block, node.encode(blocks)?);
            next.push(Child {
                first: group.first().ok_or(Error::Bounds)?.first,
                end: group.last().ok_or(Error::Bounds)?.end,
                block,
            });
        }
        children = next;
        level = level.checked_add(1).ok_or(Error::Bounds)?;
        if level > 65 { return Err(Error::Bounds); }
    }
    if slots.next().is_some() { return Err(Error::Bounds); }
    Ok((children.first().ok_or(Error::Bounds)?.block, pages))
}

#[cfg(test)]
#[test]
fn ownership_page_roundtrip_and_validation() {
    let pool = [7; 16];
    let page = OwnershipPage {
        pool,
        generation: 9,
        extents: alloc::vec![
            OwnershipExtent { first: 2, count: 2, object_id: 4, kind: OwnerKind::FileData },
            OwnershipExtent { first: 4, count: 1, object_id: 0, kind: OwnerKind::Metadata },
        ],
    };
    let mut raw = page.encode(100).unwrap();
    assert_eq!(OwnershipPage::decode(&raw, pool, 9, 100), Ok(page.clone()));
    assert_eq!(OwnershipPage::decode(&raw, pool, 8, 100), Err(Error::Bounds));
    raw[100] ^= 1;
    assert_eq!(OwnershipPage::decode(&raw, pool, 9, 100), Err(Error::Checksum));

    let overlap = OwnershipPage {
        extents: alloc::vec![
            OwnershipExtent { first: 2, count: 4, object_id: 4, kind: OwnerKind::FileData },
            OwnershipExtent { first: 5, count: 1, object_id: 5, kind: OwnerKind::FileData },
        ],
        ..page.clone()
    };
    assert_eq!(overlap.encode(100), Err(Error::Bounds));

    let wrong_owner = OwnershipPage {
        extents: alloc::vec![OwnershipExtent { first: 2, count: 1, object_id: 7, kind: OwnerKind::Metadata }],
        ..page
    };
    assert_eq!(wrong_owner.encode(100), Err(Error::Bounds));
}

#[cfg(test)]
#[test]
fn ownership_audit_requires_full_block_coverage_and_owned_metadata() {
    let pool = [1; 16];
    let member = [2; 16];
    let features = Features { incompatible: FEATURE_POOL_TREE_ID | FEATURE_OWNERSHIP_TREE, ..Features::default() };
    let header = Header {
        pool, member, blocks: 20, generation: 1, root: 2, ownership_root: 3, features,
    };
    let free = ExtentPage {
        pool, generation: 1, ranges: alloc::vec![Extent { pool, first: 8, count: 12 }],
    }.encode(header.blocks).unwrap();
    let owners = OwnershipPage {
        pool,
        generation: 1,
        extents: alloc::vec![
            OwnershipExtent { first: 2, count: 1, object_id: 0, kind: OwnerKind::Metadata },
            OwnershipExtent { first: 3, count: 1, object_id: 0, kind: OwnerKind::Metadata },
            OwnershipExtent { first: 4, count: 4, object_id: 17, kind: OwnerKind::FileData },
        ],
    }.encode(header.blocks).unwrap();
    let read = |block| match block {
        2 => Ok(free),
        3 => Ok(owners),
        _ => Err(Error::Bounds),
    };
    assert_eq!(
        audit_ownership_tree(&header, 20, 8, 8, read),
        Ok(OwnershipAudit {
            pages: 1, extents: 3, file_blocks: 4, directory_blocks: 0,
            metadata_blocks: 2, journal_blocks: 0, free_blocks: 12,
        })
    );

    let incomplete = OwnershipPage {
        pool, generation: 1,
        extents: alloc::vec![OwnershipExtent { first: 2, count: 1, object_id: 0, kind: OwnerKind::Metadata }],
    }.encode(header.blocks).unwrap();
    assert_eq!(
        audit_ownership_tree(&header, 20, 8, 8, |block| match block { 2 => Ok(free), 3 => Ok(incomplete), _ => Err(Error::Bounds) }),
        Err(Error::Bounds)
    );

    let unowned_tree_node = OwnershipPage {
        pool, generation: 1,
        extents: alloc::vec![
            OwnershipExtent { first: 2, count: 1, object_id: 0, kind: OwnerKind::Metadata },
            OwnershipExtent { first: 3, count: 1, object_id: 19, kind: OwnerKind::FileData },
            OwnershipExtent { first: 4, count: 4, object_id: 17, kind: OwnerKind::FileData },
        ],
    }.encode(header.blocks).unwrap();
    assert_eq!(
        audit_ownership_tree(&header, 20, 8, 8, |block| match block { 2 => Ok(free), 3 => Ok(unowned_tree_node), _ => Err(Error::Bounds) }),
        Err(Error::Bounds)
    );
}

#[cfg(test)]
#[test]
fn ownership_tree_builder_constructs_and_audits_internal_nodes() {
    let pool = [1; 16];
    let member = [2; 16];
    let mut extents = alloc::vec![OwnershipExtent {
        first: 2,
        count: 4,
        object_id: 0,
        kind: OwnerKind::Metadata,
    }];
    for block in 6..136 {
        extents.push(OwnershipExtent {
            first: block,
            count: 1,
            object_id: block - 5,
            kind: OwnerKind::FileData,
        });
    }
    let plan = OwnershipTreePlan::build(pool, 1, 200, 8, &extents, &[3, 4, 5]).unwrap();
    assert_eq!(plan.root, 5);
    assert_eq!(plan.pages.len(), 3);
    assert_eq!(OwnershipTreePlan::build(pool, 1, 200, 8, &extents, &[3, 4]).err(), Some(Error::Bounds));
    assert_eq!(OwnershipTreePlan::build(pool, 1, 200, 8, &extents, &[3, 4, 4]).err(), Some(Error::Bounds));
    assert_eq!(OwnershipTreePlan::build(pool, 1, 200, 8, &extents, &[3, 4, 6]).err(), Some(Error::Bounds));
    assert_eq!(OwnershipTreePlan::build(pool, 1, 200, 2, &extents, &[3, 4, 5]).err(), Some(Error::Bounds));

    let header = Header {
        pool,
        member,
        blocks: 200,
        generation: 1,
        root: 2,
        ownership_root: plan.root,
        features: Features {
            incompatible: FEATURE_POOL_TREE_ID | FEATURE_OWNERSHIP_TREE,
            ..Features::default()
        },
    };
    let free = ExtentPage {
        pool,
        generation: 1,
        ranges: alloc::vec![Extent { pool, first: 136, count: 64 }],
    }
    .encode(header.blocks)
    .unwrap();
    let audit = audit_ownership_tree(&header, 200, 8, 200, |block| {
        if block == header.root { return Ok(free); }
        plan.pages.get(&block).copied().ok_or(Error::Bounds)
    })
    .unwrap();
    assert_eq!(
        audit,
        OwnershipAudit {
            pages: 3,
            extents: 131,
            file_blocks: 130,
            directory_blocks: 0,
            metadata_blocks: 4,
            journal_blocks: 0,
            free_blocks: 64,
        }
    );
}

pub struct OwnershipCowPlan {
    pub header: Header,
    pub pages: alloc::collections::BTreeMap<u64, Block>,
}
impl OwnershipCowPlan {
    /// Rebuild both revision-2 indexes while preserving every non-tree owner
    /// extent. Old tree pages become free only in the new generation.
    pub fn prepare_rebuild(
        old: &Header,
        capacity: u64,
        max_pages: usize,
        allocation_reserved: &[u64],
        ownership_reserved: &[u64],
        mut read: impl FnMut(u64) -> Result<Block, Error>,
    ) -> Result<Self, Error> {
        if old.features.incompatible & FEATURE_OWNERSHIP_TREE == 0 || old.features.read_only != 0 {
            return Err(Error::Unsupported);
        }
        old.features.negotiate()?;
        old.validate(capacity)?;
        if max_pages == 0
            || allocation_reserved.len().checked_add(ownership_reserved.len())
                .is_none_or(|count| count > max_pages)
        {
            return Err(Error::Bounds);
        }
        let max_allocation_extents = max_pages.saturating_mul(EXTENTS_PER_PAGE).max(1);
        let max_owner_extents = max_pages.saturating_mul(OWNERSHIP_EXTENTS_PER_PAGE).max(1);
        audit_ownership_tree(old, capacity, max_pages, max_owner_extents, &mut read)?;
        let (allocation_pages, old_free) =
            collect_allocation_tree(old, max_pages, max_allocation_extents, &mut read)?;
        let (ownership_pages, old_owners) =
            collect_ownership_tree(old, max_pages, max_owner_extents, &mut read)?;
        if allocation_pages.iter().any(|page| ownership_pages.contains(page)) {
            return Err(Error::Bounds);
        }

        let mut retired_pages = allocation_pages;
        retired_pages.extend(ownership_pages);
        let mut free = FreeExtents::new(old.tree_id(), old.blocks)?;
        for extent in old_free { free.insert(extent)?; }

        let mut reservations = alloc::collections::BTreeSet::new();
        for &block in allocation_reserved.iter().chain(ownership_reserved) {
            if !reservations.insert(block) { return Err(Error::Bounds); }
            remove_free_block(&mut free, block)?;
        }
        for &block in &retired_pages {
            free.insert(Extent { pool: old.tree_id(), first: block, count: 1 })?;
        }

        let mut new_owners = retire_tree_ownership(&old_owners, &retired_pages, old.blocks)?;
        for &block in &reservations {
            new_owners.push(OwnershipExtent {
                first: block,
                count: 1,
                object_id: 0,
                kind: OwnerKind::Metadata,
            });
        }
        let new_owners = normalize_ownership_extents(new_owners, old.blocks)?;
        let generation = old.generation.checked_add(1).ok_or(Error::Bounds)?;
        let (root, mut pages) = build_extent_tree(
            old.tree_id(),
            generation,
            old.blocks,
            max_pages,
            &free,
            allocation_reserved,
        )?;
        let ownership = OwnershipTreePlan::build(
            old.tree_id(),
            generation,
            old.blocks,
            max_pages,
            &new_owners,
            ownership_reserved,
        )?;
        pages.extend(ownership.pages);

        for &block in allocation_reserved {
            let index = new_owners.partition_point(|extent| extent.first <= block)
                .checked_sub(1).ok_or(Error::Bounds)?;
            let extent = &new_owners[index];
            if extent.kind != OwnerKind::Metadata
                || block >= extent.first.checked_add(extent.count).ok_or(Error::Bounds)?
            {
                return Err(Error::Bounds);
            }
        }
        let header = Header {
            generation,
            root,
            ownership_root: ownership.root,
            ..*old
        };
        audit_generation(&header, capacity, max_pages, |block| {
            pages.get(&block).copied().ok_or(Error::Bounds)
        })?;
        Ok(Self { header, pages })
    }
}

#[cfg(test)]
#[test]
fn ownership_rebuild_retires_both_indexes_atomically() {
    let pool = [1; 16];
    let member = [2; 16];
    let header = Header {
        pool,
        member,
        blocks: 20,
        generation: 1,
        root: 2,
        ownership_root: 3,
        features: Features {
            incompatible: FEATURE_POOL_TREE_ID | FEATURE_OWNERSHIP_TREE,
            ..Features::default()
        },
    };
    let allocation = ExtentPage {
        pool,
        generation: 1,
        ranges: alloc::vec![Extent { pool, first: 8, count: 12 }],
    }
    .encode(header.blocks)
    .unwrap();
    let owners = OwnershipPage {
        pool,
        generation: 1,
        extents: alloc::vec![
            OwnershipExtent { first: 2, count: 2, object_id: 0, kind: OwnerKind::Metadata },
            OwnershipExtent { first: 4, count: 4, object_id: 7, kind: OwnerKind::FileData },
        ],
    }
    .encode(header.blocks)
    .unwrap();

    struct Disk(alloc::collections::BTreeMap<u64, Block>, bool);
    impl CommitDevice for Disk {
        fn read(&mut self, block: u64) -> Result<Block, Error> {
            Ok(self.0.get(&block).copied().unwrap_or([0; BS]))
        }
        fn write(&mut self, block: u64, data: &Block) -> Result<(), Error> {
            if self.1 && block == 1 { return Err(Error::Io); }
            self.0.insert(block, *data);
            Ok(())
        }
        fn flush(&mut self) -> Result<(), Error> { Ok(()) }
    }
    let seed = alloc::collections::BTreeMap::from([
        (0, header.encode().unwrap()),
        (1, header.encode().unwrap()),
        (2, allocation),
        (3, owners),
    ]);
    let mut disk = Disk(seed.clone(), false);
    let next = publish_ownership_rebuild(&mut disk, &header, 0, 20, 8, &[8], &[9]).unwrap();
    assert_eq!(next.generation, 2);
    assert_eq!(next.root, 8);
    assert_eq!(next.ownership_root, 9);
    assert_eq!(disk.0.get(&0), seed.get(&0));
    assert_eq!(
        audit_ownership_tree(&next, 20, 8, 32, |block| {
            disk.0.get(&block).copied().ok_or(Error::Bounds)
        }).unwrap().free_blocks,
        12
    );
    assert_eq!(
        publish_ownership_rebuild(&mut disk, &next, 1, 20, 8, &[10], &[10]).err(),
        Some(Error::Bounds)
    );

    let mut failed = Disk(seed, true);
    assert_eq!(
        publish_ownership_rebuild(&mut failed, &header, 0, 20, 8, &[8], &[9]).err(),
        Some(Error::Io)
    );
    assert_eq!(recover_root(&mut failed, 20, 8, pool, member).unwrap().header, header);

    let member_scoped = Header {
        features: Features { incompatible: FEATURE_OWNERSHIP_TREE, ..Features::default() },
        ..header
    };
    let member_allocation = ExtentPage {
        pool: member,
        generation: 1,
        ranges: alloc::vec![Extent { pool: member, first: 8, count: 12 }],
    }
    .encode(member_scoped.blocks)
    .unwrap();
    let member_owners = OwnershipPage {
        pool: member,
        generation: 1,
        extents: alloc::vec![
            OwnershipExtent { first: 2, count: 2, object_id: 0, kind: OwnerKind::Metadata },
            OwnershipExtent { first: 4, count: 4, object_id: 7, kind: OwnerKind::FileData },
        ],
    }
    .encode(member_scoped.blocks)
    .unwrap();
    let member_pages = alloc::collections::BTreeMap::from([(2, member_allocation), (3, member_owners)]);
    let plan = OwnershipCowPlan::prepare_rebuild(
        &member_scoped, 20, 8, &[8], &[9], |block| {
            member_pages.get(&block).copied().ok_or(Error::Bounds)
        }
    )
    .unwrap();
    assert_eq!(plan.header.generation, 2);
    assert_eq!(plan.header.root, 8);
    assert_eq!(plan.header.ownership_root, 9);
}

#[cfg(test)]
#[test]
fn ownership_rebuild_recovers_at_every_durable_boundary() {
    struct Disk {
        durable: alloc::collections::BTreeMap<u64, Block>,
        volatile: alloc::collections::BTreeMap<u64, Block>,
        calls: usize,
        fail_at: Option<usize>,
        flush_failure_after_durable: bool,
    }
    impl CommitDevice for Disk {
        fn read(&mut self, block: u64) -> Result<Block, Error> {
            Ok(self.volatile.get(&block).copied().unwrap_or([0; BS]))
        }
        fn write(&mut self, block: u64, data: &Block) -> Result<(), Error> {
            self.calls += 1;
            if self.fail_at == Some(self.calls) { return Err(Error::Io); }
            self.volatile.insert(block, *data);
            Ok(())
        }
        fn flush(&mut self) -> Result<(), Error> {
            self.calls += 1;
            let fail = self.fail_at == Some(self.calls);
            if fail && !self.flush_failure_after_durable { return Err(Error::Io); }
            self.durable = self.volatile.clone();
            if fail { Err(Error::Io) } else { Ok(()) }
        }
    }

    let pool = [1; 16];
    let member = [2; 16];
    let old = Header {
        pool,
        member,
        blocks: 20,
        generation: 1,
        root: 2,
        ownership_root: 3,
        features: Features {
            incompatible: FEATURE_POOL_TREE_ID | FEATURE_OWNERSHIP_TREE,
            ..Features::default()
        },
    };
    let allocation = ExtentPage {
        pool,
        generation: 1,
        ranges: alloc::vec![Extent { pool, first: 8, count: 12 }],
    }
    .encode(old.blocks)
    .unwrap();
    let ownership = OwnershipPage {
        pool,
        generation: 1,
        extents: alloc::vec![
            OwnershipExtent { first: 2, count: 2, object_id: 0, kind: OwnerKind::Metadata },
            OwnershipExtent { first: 4, count: 4, object_id: 7, kind: OwnerKind::FileData },
        ],
    }
    .encode(old.blocks)
    .unwrap();
    let seed = || {
        let pages = alloc::collections::BTreeMap::from([
            (0, old.encode().unwrap()),
            (2, allocation),
            (3, ownership),
        ]);
        Disk {
            durable: pages.clone(),
            volatile: pages,
            calls: 0,
            fail_at: None,
            flush_failure_after_durable: false,
        }
    };
    let mut complete = seed();
    let next = publish_ownership_rebuild(&mut complete, &old, 0, 20, 8, &[8], &[9]).unwrap();
    assert_eq!(complete.calls, 5);
    for fail_at in 1..=complete.calls {
        let durability_modes: &[bool] = if matches!(fail_at, 3 | 5) { &[false, true] } else { &[false] };
        for &flush_failure_after_durable in durability_modes {
            let mut disk = seed();
            disk.fail_at = Some(fail_at);
            disk.flush_failure_after_durable = flush_failure_after_durable;
            assert!(
                publish_ownership_rebuild(&mut disk, &old, 0, 20, 8, &[8], &[9]).is_err(),
                "failure point {fail_at}, after_durable={flush_failure_after_durable}"
            );
            disk.volatile = disk.durable.clone();
            disk.fail_at = None;
            let operations = disk.calls;
            let recovered = recover_root(&mut disk, 20, 8, pool, member).unwrap();
            assert_eq!(disk.calls, operations, "recovery wrote at failure point {fail_at}");
            assert!(
                recovered.header == old || recovered.header == next,
                "failure point {fail_at}, after_durable={flush_failure_after_durable}"
            );
            assert!(audit_ownership_tree(&recovered.header, 20, 8, 32, |block| {
                CommitDevice::read(&mut disk, block)
            }).is_ok());
        }
    }
}

#[cfg(test)]
#[test]
fn ownership_rebuild_preserves_multilevel_owner_extents() {
    let pool = [1; 16];
    let member = [2; 16];
    let header = Header {
        pool,
        member,
        blocks: 1500,
        generation: 1,
        root: 2,
        ownership_root: 5,
        features: Features {
            incompatible: FEATURE_POOL_TREE_ID | FEATURE_OWNERSHIP_TREE,
            ..Features::default()
        },
    };
    let mut extents = alloc::vec![OwnershipExtent {
        first: 2,
        count: 4,
        object_id: 0,
        kind: OwnerKind::Metadata,
    }];
    for block in 6..136 {
        extents.push(OwnershipExtent {
            first: block,
            count: 1,
            object_id: block,
            kind: OwnerKind::FileData,
        });
    }
    let ownership = OwnershipTreePlan::build(pool, 1, header.blocks, 16, &extents, &[3, 4, 5]).unwrap();
    let allocation = ExtentPage {
        pool,
        generation: 1,
        ranges: alloc::vec![Extent { pool, first: 136, count: 1364 }],
    }
    .encode(header.blocks)
    .unwrap();
    let mut pages = alloc::collections::BTreeMap::from([(2, allocation)]);
    pages.extend(ownership.pages);
    let plan = OwnershipCowPlan::prepare_rebuild(
        &header,
        header.blocks,
        16,
        &[136],
        &[137, 138, 139],
        |block| pages.get(&block).copied().ok_or(Error::Bounds),
    )
    .unwrap();

    assert_eq!(plan.pages.len(), 4);
    assert_eq!(plan.header.generation, 2);
    assert_eq!(plan.header.root, 136);
    assert_eq!(plan.header.ownership_root, 139);
    let audit = audit_ownership_tree(&plan.header, header.blocks, 16, 2048, |block| {
        plan.pages.get(&block).copied().ok_or(Error::Bounds)
    })
    .unwrap();
    assert_eq!(audit.file_blocks, 130);
    assert_eq!(audit.metadata_blocks, 4);
    assert_eq!(audit.free_blocks, 1364);
    assert_eq!(
        lookup_owner(&plan.header, 6, |block| {
            plan.pages.get(&block).copied().ok_or(Error::Bounds)
        }),
        Ok(Some(OwnershipExtent {
            first: 6,
            count: 1,
            object_id: 6,
            kind: OwnerKind::FileData,
        }))
    );
    assert_eq!(
        lookup_owner(&plan.header, 137, |block| {
            plan.pages.get(&block).copied().ok_or(Error::Bounds)
        }),
        Ok(Some(OwnershipExtent {
            first: 136,
            count: 4,
            object_id: 0,
            kind: OwnerKind::Metadata,
        }))
    );
    assert_eq!(
        lookup_owner(&plan.header, 140, |block| {
            plan.pages.get(&block).copied().ok_or(Error::Bounds)
        }),
        Ok(None)
    );
    assert_eq!(
        lookup_owner(&plan.header, 1, |block| {
            plan.pages.get(&block).copied().ok_or(Error::Bounds)
        }),
        Err(Error::Bounds)
    );
}

#[cfg(test)]
#[test]
fn recovery_rejects_incomplete_ownership_generation() {
    struct Disk(alloc::collections::BTreeMap<u64, Block>);
    impl CommitDevice for Disk {
        fn read(&mut self, block: u64) -> Result<Block, Error> {
            Ok(self.0.get(&block).copied().unwrap_or([0; BS]))
        }
        fn write(&mut self, _: u64, _: &Block) -> Result<(), Error> {
            panic!("recovery must not write")
        }
        fn flush(&mut self) -> Result<(), Error> {
            panic!("recovery must not flush")
        }
    }

    let pool = [1; 16];
    let member = [2; 16];
    let header = Header {
        pool,
        member,
        blocks: 20,
        generation: 1,
        root: 2,
        ownership_root: 3,
        features: Features {
            incompatible: FEATURE_POOL_TREE_ID | FEATURE_OWNERSHIP_TREE,
            ..Features::default()
        },
    };
    let free = ExtentPage {
        pool,
        generation: 1,
        ranges: alloc::vec![Extent { pool, first: 8, count: 12 }],
    }
    .encode(header.blocks)
    .unwrap();
    let incomplete = OwnershipPage {
        pool,
        generation: 1,
        extents: alloc::vec![OwnershipExtent {
            first: 2,
            count: 1,
            object_id: 0,
            kind: OwnerKind::Metadata,
        }],
    }
    .encode(header.blocks)
    .unwrap();
    let mut disk = Disk(alloc::collections::BTreeMap::from([
        (0, header.encode().unwrap()),
        (1, header.encode().unwrap()),
        (2, free),
        (3, incomplete),
    ]));
    assert_eq!(recover_root(&mut disk, 20, 8, pool, member), Err(Error::Bounds));
}

#[cfg(test)]
#[test]
fn audit_cross_branch_metadata_and_budget() {
    let h = Header { pool:[1;16],member:[2;16],blocks:1000,generation:7,root:2,ownership_root:0,features:Features::default() };
    let root = IndexNode { pool:h.member,generation:7,block:2,level:1,children:alloc::vec![Child{first:10,end:20,block:3},Child{first:100,end:110,block:4}] }.encode(h.blocks).unwrap();
    let leaf = |first| ExtentPage { pool:h.member,generation:7,ranges:alloc::vec![Extent{pool:h.member,first,count:10}] }.encode(h.blocks).unwrap();
    let a=leaf(10); let b=leaf(100);
    let reader=|p| match p {2=>Ok(root),3=>Ok(a),4=>Ok(b),_=>Err(Error::Bounds)};
    assert_eq!(audit_tree(&h,1000,3,reader),Ok(TreeAudit{pages:3,extents:2,free_blocks:20}));
    assert_eq!(audit_tree(&h,1000,2,reader),Err(Error::Bounds));
    let bad = IndexNode { pool:h.member,generation:7,block:2,level:1,children:alloc::vec![Child{first:10,end:20,block:3},Child{first:100,end:110,block:15}] }.encode(h.blocks).unwrap();
    assert_eq!(audit_tree(&h,1000,3,|p| match p {2=>Ok(bad),3=>Ok(a),15=>Ok(b),_=>Err(Error::Bounds)}),Err(Error::Bounds));
}

/// Prepare an allocation-only replacement tree from caller-reserved free blocks.
/// No writes occur here. The old generation must remain locked until publication.
/// Old metadata is deliberately not reclaimed. No new free ranges are introduced.
pub struct CowPlan {
    pub header: Header,
    pub pages: alloc::collections::BTreeMap<u64, Block>,
}
impl CowPlan {
    pub fn prepare(old: &Header, capacity: u64, max_pages: usize,
        reserved: &[u64], mut read: impl FnMut(u64) -> Result<Block, Error>) -> Result<Self, Error> {
        if old.features.negotiate()? != Access::ReadWrite { return Err(Error::Unsupported); }
        if reserved.is_empty() || reserved.len() > max_pages { return Err(Error::Bounds); }
        Self::prepare_inner(old, capacity, max_pages, reserved, &[], &mut read)
    }
    fn prepare_inner(old: &Header, capacity: u64, max_pages: usize, reserved: &[u64], reclaim: &[u64], mut read: impl FnMut(u64) -> Result<Block, Error>) -> Result<Self, Error> {
        if old.features.negotiate()? != Access::ReadWrite { return Err(Error::Unsupported); }
        if reserved.is_empty() || reserved.len() > max_pages { return Err(Error::Bounds); }
        audit_tree(old, capacity, max_pages, &mut read)?;
        let generation = old.generation.checked_add(1).ok_or(Error::Bounds)?;
        let tree_id = old.tree_id();
        let mut free = FreeExtents::new(tree_id, old.blocks)?;
        let mut pending = alloc::vec![old.root];
        while let Some(p) = pending.pop() {
            let b = read(p)?;
            if &b[..8] == EXTENT_MAGIC {
                for e in ExtentPage::decode(&b,tree_id,old.generation,old.blocks)?.ranges { free.insert(e)?; }
            } else {
                for c in IndexNode::decode(&b,tree_id,old.generation,p,old.blocks)?.children { pending.push(c.block); }
            }
        }
        // Remove every reserved block from the verified old free-space index.
        for &p in reserved {
            let (s,e) = free.ranges.range(..=p).next_back().map(|(&s,&e)|(s,e)).ok_or(Error::Bounds)?;
            if p >= e { return Err(Error::Bounds); }
            free.ranges.remove(&s);
            if s < p { free.ranges.insert(s,p); }
            if p+1 < e { free.ranges.insert(p+1,e); }
            free.free -= 1;
        }
        // Retired blocks become free only in the replacement generation.
        for &p in reclaim { free.insert(Extent{pool:tree_id,first:p,count:1})?; }
        let mut slots = reserved.iter().copied();
        let mut pages = alloc::collections::BTreeMap::new();
        let mut children = alloc::vec::Vec::new();
        for leaf in free.extent_pages(generation) {
            let p = slots.next().ok_or(Error::Bounds)?;
            children.push(Child{first:leaf.ranges[0].first,end:leaf.ranges.last().unwrap().first+leaf.ranges.last().unwrap().count,block:p});
            pages.insert(p,leaf.encode(old.blocks)?);
        }
        if children.is_empty() {
            let p = slots.next().ok_or(Error::Bounds)?;
            pages.insert(p,ExtentPage{pool:tree_id,generation,ranges:alloc::vec![]}.encode(old.blocks)?);
            children.push(Child{first:0,end:0,block:p});
        }
        let mut level = 1;
        while children.len()>1 {
            let mut next = alloc::vec::Vec::new();
            for group in children.chunks(CHILDREN_PER_NODE) {
                let p = slots.next().ok_or(Error::Bounds)?;
                let node = IndexNode{pool:tree_id,generation,block:p,level,children:group.to_vec()};
                pages.insert(p,node.encode(old.blocks)?);
                next.push(Child{first:group[0].first,end:group.last().unwrap().end,block:p});
            }
            children=next; level+=1;
        }
        // Reject excess reservations rather than silently leaking free blocks.
        if slots.next().is_some() { return Err(Error::Bounds); }
        let header=Header{generation,root:children[0].block,..*old};
        audit_tree(&header,capacity,max_pages,|p| pages.get(&p).copied().ok_or(Error::Bounds))?;
        Ok(Self{header,pages})
    }
}
#[cfg(test)]
#[test]
fn cow_plan_preserves_old_tree() {
    let h=Header{pool:[1;16],member:[2;16],blocks:100,generation:1,root:2,ownership_root:0,features:Features::default()};
    let b=ExtentPage{pool:h.member,generation:1,ranges:alloc::vec![Extent{pool:h.member,first:10,count:20}]}.encode(100).unwrap();
    let read=|p| if p==2 {Ok(b)} else {Err(Error::Bounds)};
    let plan=CowPlan::prepare(&h,100,8,&[10],read).unwrap();
    assert_eq!(plan.header.generation,2);
    assert_eq!(plan.header.root,10);
    assert_eq!(audit_tree(&plan.header,100,8,|p|plan.pages.get(&p).copied().ok_or(Error::Bounds)).unwrap().free_blocks,19);
    assert!(CowPlan::prepare(&h,100,8,&[2],read).is_err());
    assert!(CowPlan::prepare(&h,100,8,&[10,10],read).is_err());
    assert!(CowPlan::prepare(&h,100,8,&[10,11],read).is_err());
    assert_eq!(audit_tree(&h,100,8,read).unwrap().free_blocks,20);
}

/// Experimental partition-relative block interface. Flush must guarantee durability
/// and ordering; callers must hold exclusive ownership throughout publication.
pub trait CommitDevice {
    fn read(&mut self, block: u64) -> Result<Block, Error>;
    fn write(&mut self, block: u64, data: &Block) -> Result<(), Error>;
    fn flush(&mut self) -> Result<(), Error>;
}

pub const INSPECTION_PAGE_BUDGET: usize = 4096;

/// Adapt a block device for extended-volume inspection without exposing writes.
pub struct ReadOnlyDevice<D>(D);
impl<D> ReadOnlyDevice<D> {
    pub const fn new(device: D) -> Self { Self(device) }
}
impl<D: super::BlockDev> CommitDevice for ReadOnlyDevice<D> {
    fn read(&mut self, block: u64) -> Result<Block, Error> {
        let mut data = [0; BS];
        if self.0.read(block, &mut data) { Ok(data) } else { Err(Error::Io) }
    }
    fn write(&mut self, _: u64, _: &Block) -> Result<(), Error> { Err(Error::Unsupported) }
    fn flush(&mut self) -> Result<(), Error> { Err(Error::Unsupported) }
}

/// Strict two-member commit transport. Both copies must agree on reads, and a
/// write or flush succeeds only when both devices report success.
pub struct MirroredCommitDevice<A, B> {
    a: A,
    b: B,
    pool: [u8; 16],
    members: [[u8; 16]; 2],
    capacity: u64,
}

impl<A: CommitDevice, B: CommitDevice> MirroredCommitDevice<A, B> {
    pub fn new(
        a: A,
        b: B,
        pool: [u8; 16],
        members: [[u8; 16]; 2],
        capacity: u64,
    ) -> Result<Self, Error> {
        if pool == [0; 16] || members[0] == [0; 16] || members[1] == [0; 16]
            || members[0] == members[1] || capacity < 3
        {
            return Err(Error::Bounds);
        }
        Ok(Self { a, b, pool, members, capacity })
    }
}

impl<A: CommitDevice, B: CommitDevice> CommitDevice for MirroredCommitDevice<A, B> {
    fn read(&mut self, block: u64) -> Result<Block, Error> {
        if block >= self.capacity { return Err(Error::Bounds); }
        let a = self.a.read(block).map_err(|_| Error::Io)?;
        let b = self.b.read(block).map_err(|_| Error::Io)?;
        if block < 2 {
            let blank_a = a.iter().all(|&v| v == 0);
            let blank_b = b.iter().all(|&v| v == 0);
            if blank_a && blank_b { return Ok(a); }
            let ha = Header::decode(&a, self.capacity);
            let hb = Header::decode(&b, self.capacity);
            let (ha, hb) = match (ha, hb) {
                (Ok(ha), Ok(hb)) => (ha, hb),
                (Ok(_), Err(Error::Magic)) if blank_b => return Err(Error::Diverged),
                (Err(Error::Magic), Ok(_)) if blank_a => return Err(Error::Diverged),
                (Err(Error::Unsupported), _) | (_, Err(Error::Unsupported)) => return Err(Error::Unsupported),
                (Err(Error::Magic), _) | (_, Err(Error::Magic)) => return Err(Error::Magic),
                _ => return Err(Error::Diverged),
            };
            if ha.pool != self.pool || hb.pool != self.pool
                || ha.member != self.members[0] || hb.member != self.members[1]
            {
                return Err(Error::Bounds);
            }
            if ha.features.incompatible & FEATURE_POOL_TREE_ID == 0
                || hb.features.incompatible & FEATURE_POOL_TREE_ID == 0
            {
                return Err(Error::Unsupported);
            }
            if ha.features != hb.features { return Err(Error::Unsupported); }
            if ha.blocks != hb.blocks || ha.ownership_root != hb.ownership_root { return Err(Error::Bounds); }
            if ha.root != hb.root && ha.generation == hb.generation { return Err(Error::Bounds); }
            if ha.generation != hb.generation { return Err(Error::Diverged); }
            if ha.root != hb.root { return Err(Error::Bounds); }
            return Ok(a);
        }
        if a != b { return Err(Error::Diverged); }
        Ok(a)
    }

    fn write(&mut self, block: u64, data: &Block) -> Result<(), Error> {
        if block >= self.capacity { return Err(Error::Bounds); }
        let mut b_data = *data;
        if block < 2 {
            let mut header = Header::decode(data, self.capacity).map_err(|_| Error::Bounds)?;
            if header.pool != self.pool || header.member != self.members[0] {
                return Err(Error::Bounds);
            }
            if header.features.incompatible & FEATURE_POOL_TREE_ID == 0 {
                return Err(Error::Unsupported);
            }
            header.member = self.members[1];
            b_data = header.encode()?;
        }
        let a_result = self.a.write(block, data);
        let b_result = self.b.write(block, &b_data);
        if a_result.is_err() || b_result.is_err() { return Err(Error::Io); }
        Ok(())
    }

    fn flush(&mut self) -> Result<(), Error> {
        let a_result = self.a.flush();
        let b_result = self.b.flush();
        if a_result.is_err() || b_result.is_err() { return Err(Error::Io); }
        Ok(())
    }
}

/// Prepare and publish a replacement using alternate header slots 0 and 1.
/// No old metadata is reclaimed. On any I/O failure, the caller must stop
/// writing and recover the committed generation before retrying.
/// Only for experimental volumes with both header slots reserved.
pub fn publish_cow(dev: &mut impl CommitDevice, old: &Header, active_slot: u64,
    capacity: u64, max_pages: usize, reserved: &[u64]) -> Result<Header, Error> {
    let target = inactive_header_slot(dev, old, active_slot, capacity)?;
    let plan = CowPlan::prepare(old, capacity, max_pages, reserved, |p| dev.read(p))?;
    publish_plan(dev, target, capacity, max_pages, plan.header, plan.pages)
}

/// Atomically publish rebuilt revision-2 allocation and ownership indexes.
/// This does not mutate file data or ownership assignments.
pub fn publish_ownership_rebuild(
    dev: &mut impl CommitDevice,
    old: &Header,
    active_slot: u64,
    capacity: u64,
    max_pages: usize,
    allocation_reserved: &[u64],
    ownership_reserved: &[u64],
) -> Result<Header, Error> {
    let target = inactive_header_slot(dev, old, active_slot, capacity)?;
    let plan = OwnershipCowPlan::prepare_rebuild(
        old,
        capacity,
        max_pages,
        allocation_reserved,
        ownership_reserved,
        |block| dev.read(block),
    )?;
    publish_plan(dev, target, capacity, max_pages, plan.header, plan.pages)
}

fn inactive_header_slot(
    dev: &mut impl CommitDevice,
    old: &Header,
    active_slot: u64,
    capacity: u64,
) -> Result<u64, Error> {
    if active_slot > 1 || Header::decode(&dev.read(active_slot)?, capacity)? != *old {
        return Err(Error::Bounds);
    }
    let target = 1 - active_slot;
    // Refuse to overwrite an equally new or newer conflicting header.
    match dev.read(target) {
        Ok(alternate) => {
            if let Ok(h) = Header::decode(&alternate, capacity) {
                if h.pool != old.pool || h.member != old.member || h.blocks != old.blocks ||
                    h.generation > old.generation || (h.generation == old.generation && h != *old) {
                    return Err(Error::Bounds);
                }
            } else if alternate.iter().any(|&b| b != 0) {
                // Recovery of damaged alternate headers is a separate operation.
                return Err(Error::Unsupported);
            }
        }
        Err(Error::Diverged) => {}
        Err(error) => return Err(error),
    }
    Ok(target)
}

// Private: only validated plans from the transaction planners may reach here.
fn publish_plan(dev: &mut impl CommitDevice, target: u64, capacity: u64,
    max_pages: usize, header: Header,
    pages: alloc::collections::BTreeMap<u64, Block>) -> Result<Header, Error> {
    let encoded = header.encode()?;
    for (&p, data) in &pages { dev.write(p, data)?; }
    dev.flush()?;
    for (&p, data) in &pages {
        if dev.read(p)? != *data { return Err(Error::Checksum); }
    }
    audit_generation(&header, capacity, max_pages, |p| dev.read(p))?;
    dev.write(target, &encoded)?;
    dev.flush()?;
    if dev.read(target)? != encoded { return Err(Error::Checksum); }
    Ok(header)
}

#[cfg(test)]
#[test]
fn publication_orders_flushes_and_preserves_old_header() {
    struct Disk { pages: alloc::collections::BTreeMap<u64,Block>, events: alloc::vec::Vec<u64> }
    impl CommitDevice for Disk {
        fn read(&mut self,p:u64)->Result<Block,Error>{ Ok(self.pages.get(&p).copied().unwrap_or([0;BS])) }
        fn write(&mut self,p:u64,b:&Block)->Result<(),Error>{ self.events.push(p); self.pages.insert(p,*b); Ok(()) }
        fn flush(&mut self)->Result<(),Error>{ self.events.push(u64::MAX); Ok(()) }
    }
    let h=Header{pool:[1;16],member:[2;16],blocks:100,generation:1,root:2,ownership_root:0,features:Features::default()};
    let leaf=ExtentPage{pool:h.member,generation:1,ranges:alloc::vec![Extent{pool:h.member,first:10,count:20}]}.encode(100).unwrap();
    let mut d=Disk{pages:alloc::collections::BTreeMap::new(),events:alloc::vec![]};
    d.pages.insert(0,h.encode().unwrap()); d.pages.insert(2,leaf);
    let next=publish_cow(&mut d,&h,0,100,8,&[10]).unwrap();
    assert_eq!(d.events,alloc::vec![10,u64::MAX,1,u64::MAX]);
    assert_eq!(Header::decode(&d.pages[&0],100),Ok(h));
    assert_eq!(Header::decode(&d.pages[&1],100),Ok(next));
    assert_eq!(d.pages[&2],leaf);
    assert!(publish_cow(&mut d,&h,0,100,8,&[11]).is_err());
}

#[cfg(test)]
#[test]
fn cow_publication_failures_recover_a_committed_generation() {
    struct Disk {
        durable: alloc::collections::BTreeMap<u64,Block>,
        volatile: alloc::collections::BTreeMap<u64,Block>,
        calls: usize,
        fail_at: Option<usize>,
        recovering: bool,
    }
    impl CommitDevice for Disk {
        fn read(&mut self,p:u64)->Result<Block,Error>{
            Ok(self.volatile.get(&p).copied().unwrap_or([0;BS]))
        }
        fn write(&mut self,p:u64,b:&Block)->Result<(),Error>{
            if self.recovering { panic!("recovery must not write"); }
            self.calls+=1;
            if self.fail_at==Some(self.calls) { return Err(Error::Unsupported); }
            self.volatile.insert(p,*b);
            Ok(())
        }
        fn flush(&mut self)->Result<(),Error>{
            if self.recovering { panic!("recovery must not flush"); }
            self.calls+=1;
            if self.fail_at==Some(self.calls) {
                self.durable=self.volatile.clone();
                return Err(Error::Unsupported);
            }
            self.durable=self.volatile.clone();
            Ok(())
        }
    }
    let old=Header{pool:[1;16],member:[2;16],blocks:100,generation:1,root:2,ownership_root:0,features:Features::default()};
    let leaf=ExtentPage{pool:old.member,generation:1,ranges:alloc::vec![Extent{pool:old.member,first:10,count:20}]}.encode(100).unwrap();
    let seed=||{
        let mut pages=alloc::collections::BTreeMap::new();
        pages.insert(0,old.encode().unwrap());
        pages.insert(2,leaf);
        Disk{durable:pages.clone(),volatile:pages,calls:0,fail_at:None,recovering:false}
    };
    let mut complete=seed();
    let next=publish_cow(&mut complete,&old,0,100,8,&[10]).unwrap();
    let operations=complete.calls;
    for fail_at in 1..=operations {
        let mut disk=seed();
        disk.fail_at=Some(fail_at);
        assert!(publish_cow(&mut disk,&old,0,100,8,&[10]).is_err(),"failure point {fail_at}");
        disk.volatile=disk.durable.clone();
        disk.fail_at=None;
        disk.recovering=true;
        let recovered=recover_root(&mut disk,100,8,old.pool,old.member).unwrap();
        assert!(recovered.header==old || recovered.header==next,"failure point {fail_at}");
        assert!(!audit_tree(&recovered.header,100,8,|p|disk.read(p)).is_err(),"failure point {fail_at}");
    }
}

#[cfg(test)]
#[test]
fn mirrored_cow_requires_both_members_and_recovers_after_each_commit_cut() {
    #[derive(Clone)]
    struct Disk {
        durable: alloc::collections::BTreeMap<u64, Block>,
        volatile: alloc::collections::BTreeMap<u64, Block>,
        calls: usize,
        fail_at: Option<usize>,
        fail_flush_before_durable: bool,
    }
    impl CommitDevice for Disk {
        fn read(&mut self, p: u64) -> Result<Block, Error> {
            Ok(self.volatile.get(&p).copied().unwrap_or([0; BS]))
        }
        fn write(&mut self, p: u64, b: &Block) -> Result<(), Error> {
            self.calls += 1;
            if self.fail_at == Some(self.calls) { return Err(Error::Io); }
            self.volatile.insert(p, *b);
            Ok(())
        }
        fn flush(&mut self) -> Result<(), Error> {
            self.calls += 1;
            if self.fail_at == Some(self.calls) && self.fail_flush_before_durable {
                return Err(Error::Io);
            }
            self.durable = self.volatile.clone();
            if self.fail_at == Some(self.calls) { return Err(Error::Io); }
            Ok(())
        }
    }

    let pool = [1; 16];
    let members = [[2; 16], [3; 16]];
    let old = Header { pool, member: members[0], blocks: 100, generation: 1, root: 2, ownership_root: 0, features: Features { incompatible: FEATURE_POOL_TREE_ID, ..Features::default() } };
    let old_leaf = ExtentPage { pool, generation: 1, ranges: alloc::vec![Extent { pool, first: 20, count: 20 }] }.encode(100).unwrap();
    let seed_disk = |member| {
        let header = Header { member, ..old };
        let mut durable = alloc::collections::BTreeMap::new();
        durable.insert(0, header.encode().unwrap());
        durable.insert(2, old_leaf);
        Disk { volatile: durable.clone(), durable, calls: 0, fail_at: None, fail_flush_before_durable: false }
    };
    let make_mirror = |a, b| MirroredCommitDevice::new(a, b, pool, members, 100).unwrap();

    let next = {
        let mut mirror = make_mirror(seed_disk(members[0]), seed_disk(members[1]));
        publish_cow(&mut mirror, &old, 0, 100, 8, &[20]).unwrap()
    };
    assert_eq!(next.generation, 2);

    for failed_member in 0..2 {
        for fail_at in 1..=4 {
            let before_modes: &[bool] = if fail_at % 2 == 0 { &[false, true] } else { &[false] };
            for &fail_flush_before_durable in before_modes {
                let mut a = seed_disk(members[0]);
                let mut b = seed_disk(members[1]);
                let failed = if failed_member == 0 { &mut a } else { &mut b };
                failed.fail_at = Some(fail_at);
                failed.fail_flush_before_durable = fail_flush_before_durable;
                let mut mirror = make_mirror(a, b);
                assert!(publish_cow(&mut mirror, &old, 0, 100, 8, &[20]).is_err());
                mirror.a.volatile = mirror.a.durable.clone();
                mirror.b.volatile = mirror.b.durable.clone();
                mirror.a.fail_at = None;
                mirror.b.fail_at = None;
                let recovered = recover_root(&mut mirror, 100, 8, pool, members[0]).unwrap();
                assert!(recovered.header == old || recovered.header == next);
                assert!(!audit_tree(&recovered.header, 100, 8, |p| mirror.read(p)).is_err());
            }
        }
    }

    let mut a = seed_disk(members[0]);
    let b = seed_disk(members[1]);
    a.volatile.insert(2, [0xA5; BS]);
    let mut mirror = make_mirror(a, b);
    assert_eq!(mirror.read(2), Err(Error::Diverged));
}

#[cfg(test)]
#[test]
fn mirrored_recovery_never_downgrades_unknown_features() {
    struct Disk(alloc::collections::BTreeMap<u64, Block>);
    impl CommitDevice for Disk {
        fn read(&mut self, p: u64) -> Result<Block, Error> { Ok(self.0.get(&p).copied().unwrap_or([0; BS])) }
        fn write(&mut self, p: u64, b: &Block) -> Result<(), Error> { self.0.insert(p, *b); Ok(()) }
        fn flush(&mut self) -> Result<(), Error> { Ok(()) }
    }
    let pool = [1; 16];
    let members = [[2; 16], [3; 16]];
    let old = Header { pool, member: members[0], blocks: 100, generation: 1, root: 2, ownership_root: 0, features: Features { incompatible: FEATURE_POOL_TREE_ID, ..Features::default() } };
    let leaf = ExtentPage { pool, generation: 1, ranges: alloc::vec![Extent { pool, first: 20, count: 20 }] }.encode(100).unwrap();
    let mut a = Disk(alloc::collections::BTreeMap::new());
    let mut b = Disk(alloc::collections::BTreeMap::new());
    for (disk, member) in [(&mut a, members[0]), (&mut b, members[1])] {
        disk.0.insert(0, Header { member, ..old }.encode().unwrap());
        disk.0.insert(2, leaf);
    }
    for (disk, member) in [(&mut a, members[0]), (&mut b, members[1])] {
        let mut raw = Header { member, ..old }.encode().unwrap();
        raw[80..88].copy_from_slice(&(1u64 << 63).to_le_bytes());
        let crc = super::super::storage::crc32(&raw[..BS - 4]);
        raw[BS - 4..].copy_from_slice(&crc.to_le_bytes());
        disk.0.insert(1, raw);
    }
    let mut mirror = MirroredCommitDevice::new(a, b, pool, members, 100).unwrap();
    assert_eq!(recover_root(&mut mirror, 100, 8, pool, members[0]), Err(Error::Unsupported));
}

/// Read-only recovery decision. A fallback is not permission to resume writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Recovery { pub slot: u64, pub header: Header, pub degraded: bool }

/// Inspect both reserved slots on an exclusively held, stable device. Reject
/// foreign identities, unsupported features and ambiguous equal generations.
/// A failed audit can also mean I/O or budget exhaustion; never repair here.
pub fn recover_root(dev: &mut impl CommitDevice, capacity: u64, max_pages: usize,
    pool: [u8;16], member: [u8;16]) -> Result<Recovery, Error> {
    let mut candidates = [None;2];
    for slot in 0..2 {
        let raw = match dev.read(slot as u64) {
            Ok(raw) => raw,
            Err(Error::Diverged) => continue,
            Err(error) => return Err(error),
        };
        match Header::decode(&raw, capacity) {
            Ok(h) => {
                if h.pool != pool || h.member != member { return Err(Error::Bounds); }
                candidates[slot] = Some(h);
            }
            Err(Error::Unsupported) => return Err(Error::Unsupported),
            Err(_) => {
                // Do not mistake a different filesystem for a torn header.
                if raw.iter().any(|&v| v != 0) && &raw[..8] != MAGIC { return Err(Error::Magic); }
            }
        }
    }
    if let (Some(a),Some(b)) = (candidates[0],candidates[1]) {
        if a.blocks != b.blocks || (a.generation == b.generation && a != b) { return Err(Error::Bounds); }
        // Never silently downgrade a newer read-only feature policy.
        if a.features != b.features { return Err(Error::Unsupported); }
    }
    let first = if candidates[1].map(|h|h.generation).unwrap_or(0) > candidates[0].map(|h|h.generation).unwrap_or(0) {1} else {0};
    let mut valid = [false;2];
    for slot in [first,1-first] {
        if let Some(h) = candidates[slot] {
            match audit_generation(&h,capacity,max_pages,|p|dev.read(p)) {
                Ok(()) => valid[slot] = true,
                Err(error @ (Error::Io | Error::Diverged | Error::Unsupported)) => return Err(error),
                Err(_) => {}
            }
        }
    }
    for slot in [first,1-first] {
        if valid[slot] {
            return Ok(Recovery {slot:slot as u64,header:candidates[slot].ok_or(Error::Bounds)?,degraded:!valid[1-slot]});
        }
    }
    Err(Error::Bounds)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Inspection {
    pub recovery: Recovery,
    pub free_blocks: u64,
}

/// Inspect both generations and their allocation/ownership trees without writes.
/// A read failure is reported rather than mistaken for a corrupt generation.
pub fn inspect_readonly(
    dev: &mut impl CommitDevice,
    capacity: u64,
    max_pages: usize,
) -> Result<Inspection, Error> {
    let mut identity = None;
    for slot in 0..2 {
        let raw = match dev.read(slot) {
            Ok(raw) => raw,
            Err(Error::Diverged) => continue,
            Err(error) => return Err(error),
        };
        match Header::decode(&raw, capacity) {
            Ok(header) => {
                if identity.is_some_and(|(pool, member)| {
                    pool != header.pool || member != header.member
                }) {
                    return Err(Error::Bounds);
                }
                identity = Some((header.pool, header.member));
            }
            Err(Error::Unsupported) => return Err(Error::Unsupported),
            Err(Error::Magic) if raw.iter().any(|&byte| byte != 0) && &raw[..8] != MAGIC => {
                return Err(Error::Magic);
            }
            Err(_) => {}
        }
    }
    let (pool, member) = identity.ok_or(Error::Bounds)?;
    let recovery = recover_root(dev, capacity, max_pages, pool, member)?;
    let free_blocks = if recovery.header.features.incompatible & FEATURE_OWNERSHIP_TREE != 0 {
        let max_extents = max_pages.saturating_mul(OWNERSHIP_EXTENTS_PER_PAGE).max(1);
        audit_ownership_tree(&recovery.header, capacity, max_pages, max_extents, |block| {
            dev.read(block)
        })?.free_blocks
    } else {
        audit_tree(&recovery.header, capacity, max_pages, |block| dev.read(block))?.free_blocks
    };
    Ok(Inspection { recovery, free_blocks })
}

#[cfg(test)]
#[test]
fn recovery_selects_newest_and_falls_back_without_writes() {
    struct Disk(alloc::collections::BTreeMap<u64,Block>);
    impl CommitDevice for Disk {
        fn read(&mut self,p:u64)->Result<Block,Error>{Ok(self.0.get(&p).copied().unwrap_or([0;BS]))}
        fn write(&mut self,_:u64,_:&Block)->Result<(),Error>{panic!("recovery must not write")}
        fn flush(&mut self)->Result<(),Error>{panic!("recovery must not flush")}
    }
    let a=Header{pool:[1;16],member:[2;16],blocks:100,generation:1,root:2,ownership_root:0,features:Features::default()};
    let b=Header{generation:2,root:3,..a};
    let mut d=Disk(alloc::collections::BTreeMap::new());
    for (slot,h) in [(0,a),(1,b)] {
        d.0.insert(slot,h.encode().unwrap());
        d.0.insert(h.root,ExtentPage{pool:h.member,generation:h.generation,ranges:alloc::vec![Extent{pool:h.member,first:10,count:20}]}.encode(100).unwrap());
    }
    assert_eq!(recover_root(&mut d,100,8,a.pool,a.member),Ok(Recovery{slot:1,header:b,degraded:false}));
    d.0.get_mut(&3).unwrap()[100]^=1;
    assert_eq!(recover_root(&mut d,100,8,a.pool,a.member),Ok(Recovery{slot:0,header:a,degraded:true}));
    d.0.get_mut(&1).unwrap()[100]^=1;
    assert_eq!(recover_root(&mut d,100,8,a.pool,a.member),Ok(Recovery{slot:0,header:a,degraded:true}));
    assert!(recover_root(&mut d,100,8,[9;16],a.member).is_err());
    assert!(recover_root(&mut d,100,0,a.pool,a.member).is_err());
}

#[cfg(test)]
#[test]
fn readonly_inspection_reports_fallback_usage_and_io_errors() {
    struct Disk {
        pages: alloc::collections::BTreeMap<u64, Block>,
        fail_block: Option<u64>,
        writes: usize,
    }
    impl CommitDevice for Disk {
        fn read(&mut self, block: u64) -> Result<Block, Error> {
            if self.fail_block == Some(block) { return Err(Error::Io); }
            Ok(self.pages.get(&block).copied().unwrap_or([0; BS]))
        }
        fn write(&mut self, _: u64, _: &Block) -> Result<(), Error> {
            self.writes += 1;
            Err(Error::Unsupported)
        }
        fn flush(&mut self) -> Result<(), Error> {
            self.writes += 1;
            Err(Error::Unsupported)
        }
    }
    let pool = [1; 16];
    let member = [2; 16];
    let old = Header {
        pool,
        member,
        blocks: 20,
        generation: 1,
        root: 2,
        ownership_root: 3,
        features: Features {
            incompatible: FEATURE_POOL_TREE_ID | FEATURE_OWNERSHIP_TREE,
            ..Features::default()
        },
    };
    let newer = Header { generation: 2, root: 4, ownership_root: 5, ..old };
    let allocation = ExtentPage {
        pool,
        generation: 1,
        ranges: alloc::vec![Extent { pool, first: 8, count: 12 }],
    }
    .encode(old.blocks)
    .unwrap();
    let ownership = OwnershipPage {
        pool,
        generation: 1,
        extents: alloc::vec![
            OwnershipExtent { first: 2, count: 2, object_id: 0, kind: OwnerKind::Metadata },
            OwnershipExtent { first: 4, count: 4, object_id: 7, kind: OwnerKind::FileData },
        ],
    }
    .encode(old.blocks)
    .unwrap();
    let pages = alloc::collections::BTreeMap::from([
        (0, old.encode().unwrap()),
        (1, newer.encode().unwrap()),
        (2, allocation),
        (3, ownership),
    ]);
    let mut disk = Disk { pages: pages.clone(), fail_block: None, writes: 0 };
    let report = inspect_readonly(&mut disk, 20, 8).unwrap();
    assert_eq!(report.recovery, Recovery { slot: 0, header: old, degraded: true });
    assert_eq!(report.free_blocks, 12);
    assert_eq!(disk.writes, 0);

    disk.fail_block = Some(newer.root);
    assert_eq!(inspect_readonly(&mut disk, 20, 8), Err(Error::Io));
    assert_eq!(disk.writes, 0);
    assert_eq!(disk.pages, pages);
}

/// Plan reclamation of the older slot's allocation metadata. No disk writes.
/// Both slots must be valid, distinct consecutive generations, with identical
/// identities and features. Caller must hold exclusive access. Only suitable
/// for allocation-only experimental volumes, with no external metadata owners.
/// Retired pages are never used as replacement write destinations in this plan.
/// Publication must replace the older slot before any reclaimed page is reused.
pub fn plan_reclaim(dev: &mut impl CommitDevice, capacity: u64, max_pages: usize,
    pool: [u8;16], member: [u8;16], reserved: &[u64]) -> Result<CowPlan, Error> {
    let recovery = recover_root(dev,capacity,max_pages,pool,member)?;
    if recovery.degraded { return Err(Error::Bounds); }
    let active = recovery.header;
    let older = Header::decode(&dev.read(1-recovery.slot)?,capacity)?;
    if older.generation.checked_add(1) != Some(active.generation) { return Err(Error::Bounds); }
    fn pages(h: &Header, max: usize, dev: &mut impl CommitDevice) -> Result<alloc::collections::BTreeSet<u64>,Error> {
        let mut seen = alloc::collections::BTreeSet::new();
        let mut pending = alloc::vec![h.root];
        while let Some(p) = pending.pop() {
            if seen.len() >= max || !seen.insert(p) { return Err(Error::Bounds); }
            let b = dev.read(p)?;
            if &b[..8] == EXTENT_MAGIC { ExtentPage::decode(&b,h.tree_id(),h.generation,h.blocks)?; }
            else {
                let node = IndexNode::decode(&b,h.tree_id(),h.generation,p,h.blocks)?;
                if node.children.len() > max.saturating_sub(seen.len()).saturating_sub(pending.len()) { return Err(Error::Bounds); }
                for c in node.children { pending.push(c.block); }
            }
        }
        Ok(seen)
    }
    let live = pages(&active,max_pages,dev)?;
    let retired = pages(&older,max_pages,dev)?;
    if !live.is_disjoint(&retired) { return Err(Error::Bounds); }
    // Neither generation may advertise the other's metadata as free in the
    // active tree. In particular, reservations must not overwrite fallback.
    for &p in &retired {
        if lookup_extent(&active,p,|b|dev.read(b))?.is_some() { return Err(Error::Bounds); }
    }
    let reclaim: alloc::vec::Vec<u64> = retired.into_iter().collect();
    CowPlan::prepare_inner(&active,capacity,max_pages,reserved,&reclaim,|p|dev.read(p))
}

#[cfg(test)]
#[test]
fn reclaim_plans_only_retired_metadata() {
    struct Disk(alloc::collections::BTreeMap<u64,Block>);
    impl CommitDevice for Disk {
        fn read(&mut self,p:u64)->Result<Block,Error>{Ok(self.0.get(&p).copied().unwrap_or([0;BS]))}
        fn write(&mut self,_:u64,_:&Block)->Result<(),Error>{panic!("planning must not write")}
        fn flush(&mut self)->Result<(),Error>{panic!("planning must not flush")}
    }
    let a=Header{pool:[1;16],member:[2;16],blocks:100,generation:1,root:2,ownership_root:0,features:Features::default()};
    let b=Header{generation:2,root:3,..a};
    let mut d=Disk(alloc::collections::BTreeMap::new());
    for (slot,h) in [(0,a),(1,b)] {
        d.0.insert(slot,h.encode().unwrap());
        d.0.insert(h.root,ExtentPage{pool:h.member,generation:h.generation,ranges:alloc::vec![Extent{pool:h.member,first:10,count:20}]}.encode(100).unwrap());
    }
    let plan=plan_reclaim(&mut d,100,8,a.pool,a.member,&[10]).unwrap();
    let read=|p|plan.pages.get(&p).copied().ok_or(Error::Bounds);
    assert_eq!(plan.header.generation,3);
    assert!(lookup_extent(&plan.header,2,read).unwrap().is_some());
    assert!(lookup_extent(&plan.header,3,read).unwrap().is_none());
    assert!(plan_reclaim(&mut d,100,8,a.pool,a.member,&[2]).is_err());
    d.0.get_mut(&2).unwrap()[100]^=1;
    assert!(plan_reclaim(&mut d,100,8,a.pool,a.member,&[10]).is_err());
}

/// Publish reclamation only on an exclusively held allocation-only volume.
/// Never reuse retired pages as write destinations before the final flush.
/// On any error, stop writes and recover before retrying.
pub fn publish_reclaim(dev: &mut impl CommitDevice, capacity: u64, max_pages: usize,
    pool: [u8;16], member: [u8;16], reserved: &[u64]) -> Result<Header, Error> {
    let recovery = recover_root(dev,capacity,max_pages,pool,member)?;
    if recovery.degraded { return Err(Error::Bounds); }
    let target = 1-recovery.slot;
    let plan = plan_reclaim(dev,capacity,max_pages,pool,member,reserved)?;
    if recovery.header.generation.checked_add(1) != Some(plan.header.generation) {
        return Err(Error::Bounds);
    }
    publish_plan(dev,target,capacity,max_pages,plan.header,plan.pages)
}

#[cfg(test)]
#[test]
fn reclamation_publication_preserves_fallback() {
    struct Disk { pages: alloc::collections::BTreeMap<u64,Block>, events: alloc::vec::Vec<u64> }
    impl CommitDevice for Disk {
        fn read(&mut self,p:u64)->Result<Block,Error>{Ok(self.pages.get(&p).copied().unwrap_or([0;BS]))}
        fn write(&mut self,p:u64,b:&Block)->Result<(),Error>{self.events.push(p);self.pages.insert(p,*b);Ok(())}
        fn flush(&mut self)->Result<(),Error>{self.events.push(u64::MAX);Ok(())}
    }
    let a=Header{pool:[1;16],member:[2;16],blocks:100,generation:1,root:2,ownership_root:0,features:Features::default()};
    let b=Header{generation:2,root:3,..a};
    let mut d=Disk{pages:alloc::collections::BTreeMap::new(),events:alloc::vec![]};
    for (slot,h) in [(0,a),(1,b)] {
        d.pages.insert(slot,h.encode().unwrap());
        d.pages.insert(h.root,ExtentPage{pool:h.member,generation:h.generation,ranges:alloc::vec![Extent{pool:h.member,first:10,count:20}]}.encode(100).unwrap());
    }
    let fallback=d.pages[&3];
    let retired=d.pages[&2];
    let next=publish_reclaim(&mut d,100,8,a.pool,a.member,&[10]).unwrap();
    assert_eq!(d.events,alloc::vec![10,u64::MAX,0,u64::MAX]);
    assert_eq!(d.pages[&3],fallback);
    assert_eq!(d.pages[&2],retired);
    assert_eq!(Header::decode(&d.pages[&1],100),Ok(b));
    assert_eq!(recover_root(&mut d,100,8,a.pool,a.member).unwrap().header,next);
    assert!(lookup_extent(&next,2,|p|d.read(p)).unwrap().is_some());
    assert!(lookup_extent(&next,3,|p|d.read(p)).unwrap().is_none());
}

#[cfg(test)]
#[test]
fn sparse_4_8_12_16_tb_high_offset_cow_corruption_and_reclaim() {
    struct SparseDisk(alloc::collections::BTreeMap<u64, Block>);
    impl CommitDevice for SparseDisk {
        fn read(&mut self, p: u64) -> Result<Block, Error> { Ok(self.0.get(&p).copied().unwrap_or([0; BS])) }
        fn write(&mut self, p: u64, b: &Block) -> Result<(), Error> { self.0.insert(p, *b); Ok(()) }
        fn flush(&mut self) -> Result<(), Error> { Ok(()) }
    }
    // 4 KiB blocks: 1 TiB = 1 << 28 blocks; 128 GiB = 1 << 25 blocks.
    const BLOCKS_PER_TIB: u64 = 1u64 << 28;
    const OFFSET_128_GIB: u64 = 1u64 << 25;
    for tib in [4u64, 8, 12, 16] {
        let capacity = tib * BLOCKS_PER_TIB;
        let high_base = capacity - (1u64 << 24); // well above 128 GiB and near end of multi-TB volume
        assert!(high_base > OFFSET_128_GIB);
        let pool = [tib as u8; 16];
        let member = [(tib as u8) | 0x80; 16];
        let root0 = high_base;
        let h1 = Header { pool, member, blocks: capacity, generation: 1, root: root0, ownership_root:0, features: Features::default() };
        assert_eq!(h1.bytes(), (tib as u128) * (1u128 << 40));
        let mut disk = SparseDisk(alloc::collections::BTreeMap::new());
        disk.write(0, &h1.encode().unwrap()).unwrap();
        let initial_ext = Extent { pool:member, first: high_base + 16, count: 1024 };
        disk.write(root0, &ExtentPage { pool:member, generation: 1, ranges: alloc::vec![initial_ext] }.encode(capacity).unwrap()).unwrap();

        // COW publication at >128 GiB high offset into alternate header slot 1.
        let h2 = publish_cow(&mut disk, &h1, 0, capacity, 16, &[high_base + 528]).unwrap();
        assert_eq!(h2.generation, 2);
        assert_eq!(h2.root, high_base + 528);
        assert_eq!(recover_root(&mut disk, capacity, 16, pool, member).unwrap().header, h2);

        // Simulate power-cut/corruption of newest header slot 1 -> recover_root falls back to slot 0 without writes.
        let saved_slot1 = disk.read(1).unwrap();
        let mut corrupt = saved_slot1;
        corrupt[40] ^= 0xff;
        disk.write(1, &corrupt).unwrap();
        let rec = recover_root(&mut disk, capacity, 16, pool, member).unwrap();
        assert!(rec.degraded);
        assert_eq!(rec.slot, 0);
        assert_eq!(rec.header, h1);

        // Restore slot 1 and publish reclamation of retired root0 at multi-TB offset.
        disk.write(1, &saved_slot1).unwrap();
        let h3 = publish_reclaim(&mut disk, capacity, 16, pool, member, &[high_base + 529]).unwrap();
        assert_eq!(h3.generation, 3);
        assert!(lookup_extent(&h3, root0, |p| disk.read(p)).unwrap().is_some());
        assert!(lookup_extent(&h3, h2.root, |p| disk.read(p)).unwrap().is_none());
    }
}
