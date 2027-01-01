//! Extended HKFS2 revision 2 header and extent allocator. No formatting or mounting is enabled.
use super::{Block, BS};
/// Feature masks are separate compatibility classes. No optional feature is
/// operational yet; these masks only negotiate header inspection.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Features { pub compatible: u64, pub read_only: u64, pub incompatible: u64 }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access { ReadWrite, ReadOnly }
impl Features {
    pub fn negotiate(self) -> Result<Access, Error> {
        if self.incompatible != 0 { return Err(Error::Unsupported); }
        Ok(if self.read_only != 0 { Access::ReadOnly } else { Access::ReadWrite })
    }
}
pub const MAGIC: &[u8; 8] = b"HKFS2\0\0\x02";
/// Stable physical member identifier and block range; never a transient disk index.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Extent { pub member: [u8;16], pub first: u64, pub count: u64 }
impl Extent {
    pub fn valid(&self, blocks: u64) -> bool {
        self.member != [0;16] && self.first >= 2 && self.count != 0 && self.first.checked_add(self.count).is_some_and(|end| end <= blocks)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header { pub pool: [u8;16], pub member: [u8;16], pub blocks: u64, pub generation: u64, pub root: u64, pub features: Features }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error { Magic, Checksum, Unsupported, Bounds }
/// Preserve previous experimental signatures and all non-legacy HKFS2 revisions.
pub fn recognized(b: &Block) -> bool {
    &b[..5] == b"HKFS3" || (&b[..5] == b"HKFS2" && &b[..8] != super::MAGIC)
}
impl Header {
    fn validate(&self, capacity: u64) -> Result<(), Error> {
        if self.pool == [0;16] || self.member == [0;16] || self.blocks < 3 || self.blocks > capacity || self.generation == 0 || self.root < 2 || self.root >= self.blocks { return Err(Error::Bounds); }
        Ok(())
    }
    pub fn encode(&self) -> Result<Block, Error> {
        self.validate(self.blocks)?;
        self.features.negotiate()?;
        let mut b = [0; BS]; b[..8].copy_from_slice(MAGIC);
        b[8..24].copy_from_slice(&self.pool); b[24..40].copy_from_slice(&self.member);
        for (i,v) in [self.blocks,self.generation,self.root].iter().enumerate() { b[40+i*8..48+i*8].copy_from_slice(&v.to_le_bytes()); }
        for (i,v) in [self.features.compatible,self.features.read_only,self.features.incompatible].iter().enumerate() { b[64+i*8..72+i*8].copy_from_slice(&v.to_le_bytes()); }
        let crc = super::super::storage::crc32(&b[..BS-4]); b[BS-4..].copy_from_slice(&crc.to_le_bytes()); Ok(b)
    }
    pub fn decode(b: &Block, capacity: u64) -> Result<Self, Error> {
        if !recognized(b) { return Err(Error::Magic); }
        if &b[..8] != MAGIC { return Err(Error::Unsupported); }
        if super::super::storage::crc32(&b[..BS-4]) != u32::from_le_bytes(b[BS-4..].try_into().unwrap()) { return Err(Error::Checksum); }
        if b[88..BS-4].iter().any(|&v| v != 0) { return Err(Error::Unsupported); }
        let get = |o:usize| u64::from_le_bytes(b[o..o+8].try_into().unwrap());
        let h = Self { pool:b[8..24].try_into().unwrap(), member:b[24..40].try_into().unwrap(), blocks:get(40), generation:get(48), root:get(56), features:Features { compatible:get(64), read_only:get(72), incompatible:get(80) } };
        h.features.negotiate()?;
        h.validate(capacity)?; Ok(h)
    }
    pub fn bytes(&self) -> u128 { self.blocks as u128 * BS as u128 }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn huge_header() {
        let h=Header{pool:[1;16],member:[2;16],blocks:u64::MAX,generation:1,root:1u64<<40,features:Features::default()};
        let mut b=h.encode().unwrap(); assert_eq!(Header::decode(&b,u64::MAX),Ok(h));
        assert_eq!(Header::decode(&b,u64::MAX-1),Err(Error::Bounds));
        b[100]^=1; assert_eq!(Header::decode(&b,u64::MAX),Err(Error::Checksum));
    }
    #[test] fn extent_bounds() {
        assert!(!Extent{member:[1;16],first:u64::MAX,count:2}.valid(u64::MAX));
        assert!(Extent{member:[1;16],first:1u64<<40,count:2}.valid(u64::MAX));
    }
}

/// Experimental in-memory free extent index for one member. No disk writes.
/// All ranges are half-open; callers must supply verified free ranges, excluding
/// every metadata block. This is not yet a persistent allocation tree.
pub struct FreeExtents {
    member: [u8;16],
    blocks: u64,
    ranges: alloc::collections::BTreeMap<u64,u64>,
    free: u64,
}
impl FreeExtents {
    pub fn new(member: [u8;16], blocks: u64) -> Result<Self, Error> {
        if member == [0;16] || blocks < 3 { return Err(Error::Bounds); }
        Ok(Self { member, blocks, ranges: alloc::collections::BTreeMap::new(), free: 0 })
    }
    pub fn free_blocks(&self) -> u64 { self.free }
    /// Insert a verified free extent, rejecting overlap and coalescing neighbors.
    pub fn insert(&mut self, extent: Extent) -> Result<(), Error> {
        if extent.member != self.member || !extent.valid(self.blocks) { return Err(Error::Bounds); }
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
        Ok(Some(Extent { member:self.member, first, count }))
    }
}
#[cfg(test)]
mod free_extent_tests {
    use super::*;
    #[test] fn high_address_split_merge() {
        let mut f = FreeExtents::new([1;16],u64::MAX).unwrap();
        let base = 1u64<<50;
        f.insert(Extent{member:[1;16],first:base+1,count:99}).unwrap();
        let e = f.allocate(16,16).unwrap().unwrap();
        assert_eq!(e.first,base+16); assert_eq!(f.free_blocks(),83);
        f.insert(e).unwrap(); assert_eq!(f.free_blocks(),99);
        assert_eq!(f.allocate(99,1).unwrap().unwrap().first,base+1);
        assert_eq!(f.free_blocks(),0);
    }
    #[test] fn rejects_overlap_and_overflow() {
        let mut f = FreeExtents::new([1;16],u64::MAX).unwrap();
        let e = Extent{member:[1;16],first:u64::MAX-8,count:8};
        f.insert(e).unwrap(); assert_eq!(f.insert(e),Err(Error::Bounds));
        assert_eq!(f.allocate(1,16),Ok(None));
        assert_eq!(f.free_blocks(),8);
        assert_eq!(f.insert(Extent{member:[2;16],first:2,count:1}),Err(Error::Bounds));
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
    let mut h = Header { pool:[1;16], member:[2;16], blocks:100, generation:1, root:2, features:Features::default() };
    let legacy = h.encode().unwrap();
    assert!(legacy[64..88].iter().all(|&x| x == 0));
    h.features.compatible = 1 << 63;
    assert_eq!(Header::decode(&h.encode().unwrap(),100),Ok(h));
    h.features.read_only = 1;
    assert_eq!(h.features.negotiate(),Ok(Access::ReadOnly));
    let mut b = h.encode().unwrap();
    assert_eq!(Header::decode(&b,100),Ok(h));
    b[80] = 1;
    let crc = super::super::storage::crc32(&b[..BS-4]);
    b[BS-4..].copy_from_slice(&crc.to_le_bytes());
    assert_eq!(Header::decode(&b,100),Err(Error::Unsupported));
    h.features.incompatible = 1;
    assert_eq!(h.encode(),Err(Error::Unsupported));
}

/// Experimental single-member extent metadata page. This codec does not perform I/O.
/// Layout: magic, member UUID, generation, count, reserved, then 16-byte ranges.
const EXTENT_MAGIC: &[u8;8] = b"HK2EXT\0\x01";
pub const EXTENTS_PER_PAGE: usize = (BS - 44) / 16;
#[derive(Debug, PartialEq, Eq)]
pub struct ExtentPage {
    pub member: [u8;16],
    pub generation: u64,
    pub ranges: alloc::vec::Vec<Extent>,
}
impl ExtentPage {
    fn validate(&self, blocks: u64) -> Result<(), Error> {
        if self.member == [0;16] || self.generation == 0 || blocks < 3 || self.ranges.len() > EXTENTS_PER_PAGE { return Err(Error::Bounds); }
        let mut previous_end = 0;
        for e in &self.ranges {
            if e.member != self.member || !e.valid(blocks) || e.first < previous_end { return Err(Error::Bounds); }
            previous_end = e.first + e.count;
        }
        Ok(())
    }
    pub fn encode(&self, blocks: u64) -> Result<Block, Error> {
        self.validate(blocks)?;
        let mut b = [0; BS];
        b[..8].copy_from_slice(EXTENT_MAGIC);
        b[8..24].copy_from_slice(&self.member);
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
    pub fn decode(b: &Block, member: [u8;16], generation: u64, blocks: u64) -> Result<Self, Error> {
        if &b[..8] != EXTENT_MAGIC { return Err(Error::Magic); }
        if super::super::storage::crc32(&b[..BS-4]) != u32::from_le_bytes(b[BS-4..].try_into().unwrap()) { return Err(Error::Checksum); }
        let n = u32::from_le_bytes(b[32..36].try_into().unwrap()) as usize;
        if n > EXTENTS_PER_PAGE || b[8..24] != member || u64::from_le_bytes(b[24..32].try_into().unwrap()) != generation { return Err(Error::Bounds); }
        if b[36..40].iter().chain(b[40+n*16..BS-4].iter()).any(|&v| v != 0) { return Err(Error::Unsupported); }
        let mut ranges = alloc::vec::Vec::with_capacity(n);
        for i in 0..n {
            let o = 40+i*16;
            ranges.push(Extent { member, first:u64::from_le_bytes(b[o..o+8].try_into().unwrap()), count:u64::from_le_bytes(b[o+8..o+16].try_into().unwrap()) });
        }
        let page = Self { member, generation, ranges };
        page.validate(blocks)?;
        Ok(page)
    }
}
impl FreeExtents {
    /// Export bounded pages without materializing the entire index in a vector.
    pub fn extent_pages(&self, generation: u64) -> impl Iterator<Item=ExtentPage> + '_ {
        let mut iter = self.ranges.iter();
        core::iter::from_fn(move || {
            let ranges: alloc::vec::Vec<_> = iter.by_ref().take(EXTENTS_PER_PAGE).map(|(&first,&end)| Extent { member:self.member, first, count:end-first }).collect();
            if ranges.is_empty() { None } else { Some(ExtentPage { member:self.member, generation, ranges }) }
        })
    }
}
#[cfg(test)]
#[test]
fn extent_page_roundtrip() {
    let mut f = FreeExtents::new([7;16],u64::MAX).unwrap();
    for i in 0..EXTENTS_PER_PAGE+1 { f.insert(Extent { member:[7;16], first:(1u64<<50)+i as u64*4, count:2 }).unwrap(); }
    let pages: alloc::vec::Vec<_> = f.extent_pages(9).collect();
    assert_eq!(pages.len(),2);
    for p in pages {
        let mut b = p.encode(u64::MAX).unwrap();
        assert_eq!(ExtentPage::decode(&b,[7;16],9,u64::MAX).unwrap(),p);
        assert_eq!(ExtentPage::decode(&b,[7;16],8,u64::MAX),Err(Error::Bounds));
        b[40] ^= 1;
        assert_eq!(ExtentPage::decode(&b,[7;16],9,u64::MAX),Err(Error::Checksum));
    }
    let e = Extent { member:[7;16],first:10,count:5 };
    assert_eq!((ExtentPage { member:[7;16],generation:9,ranges:alloc::vec![e,e] }).encode(100),Err(Error::Bounds));
}

/// Internal allocation-tree node codec. Children are on the same member.
/// Each child covers a half-open key interval; gaps are allowed.
const TREE_MAGIC: &[u8;8] = b"HK2IDX\0\x01";
pub const CHILDREN_PER_NODE: usize = (BS-52)/24;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Child { pub first: u64, pub end: u64, pub block: u64 }
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IndexNode { pub member: [u8;16], pub generation: u64, pub block: u64, pub level: u32, pub children: alloc::vec::Vec<Child> }
impl IndexNode {
    fn validate(&self, blocks: u64) -> Result<(), Error> {
        if self.member == [0;16] || self.generation == 0 || self.block < 2 || self.block >= blocks || !(1..=64).contains(&self.level) || self.children.is_empty() || self.children.len() > CHILDREN_PER_NODE { return Err(Error::Bounds); }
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
        b[..8].copy_from_slice(TREE_MAGIC); b[8..24].copy_from_slice(&self.member);
        b[24..32].copy_from_slice(&self.generation.to_le_bytes()); b[32..40].copy_from_slice(&self.block.to_le_bytes());
        b[40..44].copy_from_slice(&self.level.to_le_bytes()); b[44..48].copy_from_slice(&(self.children.len() as u32).to_le_bytes());
        for (i,c) in self.children.iter().enumerate() { let o=48+i*24; for (j,v) in [c.first,c.end,c.block].iter().enumerate() { b[o+j*8..o+j*8+8].copy_from_slice(&v.to_le_bytes()); } }
        let crc=super::super::storage::crc32(&b[..BS-4]); b[BS-4..].copy_from_slice(&crc.to_le_bytes()); Ok(b)
    }
    pub fn decode(b: &Block, member: [u8;16], generation: u64, block: u64, blocks: u64) -> Result<Self, Error> {
        if &b[..8]!=TREE_MAGIC { return Err(Error::Magic); }
        if super::super::storage::crc32(&b[..BS-4])!=u32::from_le_bytes(b[BS-4..].try_into().unwrap()) { return Err(Error::Checksum); }
        let get=|o:usize| u64::from_le_bytes(b[o..o+8].try_into().unwrap());
        let n=u32::from_le_bytes(b[44..48].try_into().unwrap()) as usize;
        if n>CHILDREN_PER_NODE || b[8..24]!=member || get(24)!=generation || get(32)!=block { return Err(Error::Bounds); }
        if b[48+n*24..BS-4].iter().any(|&v|v!=0) { return Err(Error::Unsupported); }
        let children=(0..n).map(|i| { let o=48+i*24; Child{first:get(o),end:get(o+8),block:get(o+16)} }).collect();
        let node=Self{member,generation,block,level:u32::from_le_bytes(b[40..44].try_into().unwrap()),children}; node.validate(blocks)?; Ok(node)
    }
}
#[cfg(test)]
#[test]
fn index_node_roundtrip() {
    let mut n=IndexNode{member:[3;16],generation:7,block:2,level:1,children:alloc::vec![Child{first:1<<40,end:(1<<40)+100,block:3},Child{first:1<<41,end:(1<<41)+100,block:4}]};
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
            let page = ExtentPage::decode(&b,h.member,h.generation,h.blocks)?;
            if let Some((first,end)) = bounds {
                if page.ranges.first().map(|e| e.first) != Some(first) || page.ranges.last().map(|e| e.first+e.count) != Some(end) { return Err(Error::Bounds); }
            }
            for e in &page.ranges {
                if path.iter().any(|&p| p >= e.first && p < e.first+e.count) { return Err(Error::Bounds); }
            }
            return Ok(page.ranges.into_iter().find(|e| key >= e.first && key < e.first+e.count));
        }
        let node = IndexNode::decode(&b,h.member,h.generation,block,h.blocks)?;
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
    let h = Header { pool:[1;16],member:[2;16],blocks:u64::MAX,generation:7,root:2,features:Features::default() };
    let first = 1u64<<50;
    let e = Extent { member:h.member,first,count:20 };
    let mut n = IndexNode { member:h.member,generation:7,block:2,level:1,children:alloc::vec![Child{first,end:first+20,block:3}] };
    let leaf = ExtentPage { member:h.member,generation:7,ranges:alloc::vec![e] }.encode(h.blocks).unwrap();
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
            let page = ExtentPage::decode(&b,h.member,h.generation,h.blocks)?;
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
            let node = IndexNode::decode(&b,h.member,h.generation,block,h.blocks)?;
            if level.is_some_and(|l| l != node.level) { return Err(Error::Bounds); }
            if let Some((first,end)) = bounds {
                if node.children.first().map(|c| c.first) != Some(first) || node.children.last().map(|c| c.end) != Some(end) { return Err(Error::Bounds); }
            }
            if node.children.len() > max_pages.saturating_sub(seen.len()).saturating_sub(pending.len()) { return Err(Error::Bounds); }
            for c in node.children.iter().rev() { pending.push((c.block,Some(node.level-1),Some((c.first,c.end)))); }
        }
    }
    for block in leaves {
        let page = ExtentPage::decode(&read(block)?,h.member,h.generation,h.blocks)?;
        for e in page.ranges {
            if seen.range(e.first..e.first+e.count).next().is_some() { return Err(Error::Bounds); }
        }
    }
    result.pages = seen.len();
    Ok(result)
}

#[cfg(test)]
#[test]
fn audit_cross_branch_metadata_and_budget() {
    let h = Header { pool:[1;16],member:[2;16],blocks:1000,generation:7,root:2,features:Features::default() };
    let root = IndexNode { member:h.member,generation:7,block:2,level:1,children:alloc::vec![Child{first:10,end:20,block:3},Child{first:100,end:110,block:4}] }.encode(h.blocks).unwrap();
    let leaf = |first| ExtentPage { member:h.member,generation:7,ranges:alloc::vec![Extent{member:h.member,first,count:10}] }.encode(h.blocks).unwrap();
    let a=leaf(10); let b=leaf(100);
    let reader=|p| match p {2=>Ok(root),3=>Ok(a),4=>Ok(b),_=>Err(Error::Bounds)};
    assert_eq!(audit_tree(&h,1000,3,reader),Ok(TreeAudit{pages:3,extents:2,free_blocks:20}));
    assert_eq!(audit_tree(&h,1000,2,reader),Err(Error::Bounds));
    let bad = IndexNode { member:h.member,generation:7,block:2,level:1,children:alloc::vec![Child{first:10,end:20,block:3},Child{first:100,end:110,block:15}] }.encode(h.blocks).unwrap();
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
        if old.features.negotiate()? != Access::ReadWrite || reserved.is_empty() || reserved.len() > max_pages { return Err(Error::Bounds); }
        Self::prepare_inner(old, capacity, max_pages, reserved, &[], &mut read)
    }
    fn prepare_inner(old: &Header, capacity: u64, max_pages: usize, reserved: &[u64], reclaim: &[u64], mut read: impl FnMut(u64) -> Result<Block, Error>) -> Result<Self, Error> {
        if old.features.negotiate()? != Access::ReadWrite || reserved.is_empty() || reserved.len() > max_pages { return Err(Error::Bounds); }
        audit_tree(old, capacity, max_pages, &mut read)?;
        let generation = old.generation.checked_add(1).ok_or(Error::Bounds)?;
        let mut free = FreeExtents::new(old.member, old.blocks)?;
        let mut pending = alloc::vec![old.root];
        while let Some(p) = pending.pop() {
            let b = read(p)?;
            if &b[..8] == EXTENT_MAGIC {
                for e in ExtentPage::decode(&b,old.member,old.generation,old.blocks)?.ranges { free.insert(e)?; }
            } else {
                for c in IndexNode::decode(&b,old.member,old.generation,p,old.blocks)?.children { pending.push(c.block); }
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
        for &p in reclaim { free.insert(Extent{member:old.member,first:p,count:1})?; }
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
            pages.insert(p,ExtentPage{member:old.member,generation,ranges:alloc::vec![]}.encode(old.blocks)?);
            children.push(Child{first:0,end:0,block:p});
        }
        let mut level = 1;
        while children.len()>1 {
            let mut next = alloc::vec::Vec::new();
            for group in children.chunks(CHILDREN_PER_NODE) {
                let p = slots.next().ok_or(Error::Bounds)?;
                let node = IndexNode{member:old.member,generation,block:p,level,children:group.to_vec()};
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
    let h=Header{pool:[1;16],member:[2;16],blocks:100,generation:1,root:2,features:Features::default()};
    let b=ExtentPage{member:h.member,generation:1,ranges:alloc::vec![Extent{member:h.member,first:10,count:20}]}.encode(100).unwrap();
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

/// Prepare and publish a replacement using alternate header slots 0 and 1.
/// No old metadata is reclaimed. On any I/O failure, the caller must stop
/// writing and recover the committed generation before retrying.
/// Only for experimental volumes with both header slots reserved.
pub fn publish_cow(dev: &mut impl CommitDevice, old: &Header, active_slot: u64,
    capacity: u64, max_pages: usize, reserved: &[u64]) -> Result<Header, Error> {
    if active_slot > 1 || Header::decode(&dev.read(active_slot)?, capacity)? != *old {
        return Err(Error::Bounds);
    }
    let target = 1 - active_slot;
    // Refuse to overwrite an equally new or newer conflicting header.
    let alternate = dev.read(target)?;
    if let Ok(h) = Header::decode(&alternate, capacity) {
        if h.pool != old.pool || h.member != old.member || h.blocks != old.blocks ||
            h.generation > old.generation || (h.generation == old.generation && h != *old) {
            return Err(Error::Bounds);
        }
    } else if alternate.iter().any(|&b| b != 0) {
        // Recovery of damaged alternate headers is a separate operation.
        return Err(Error::Unsupported);
    }
    let plan = CowPlan::prepare(old, capacity, max_pages, reserved, |p| dev.read(p))?;
    publish_plan(dev, target, capacity, max_pages, plan)
}

// Private: only validated plans from the transaction planners may reach here.
fn publish_plan(dev: &mut impl CommitDevice, target: u64, capacity: u64,
    max_pages: usize, plan: CowPlan) -> Result<Header, Error> {
    let encoded = plan.header.encode()?;
    for (&p, data) in &plan.pages { dev.write(p, data)?; }
    dev.flush()?;
    for (&p, data) in &plan.pages {
        if dev.read(p)? != *data { return Err(Error::Checksum); }
    }
    audit_tree(&plan.header, capacity, max_pages, |p| dev.read(p))?;
    dev.write(target, &encoded)?;
    dev.flush()?;
    if dev.read(target)? != encoded { return Err(Error::Checksum); }
    Ok(plan.header)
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
    let h=Header{pool:[1;16],member:[2;16],blocks:100,generation:1,root:2,features:Features::default()};
    let leaf=ExtentPage{member:h.member,generation:1,ranges:alloc::vec![Extent{member:h.member,first:10,count:20}]}.encode(100).unwrap();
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
    let old=Header{pool:[1;16],member:[2;16],blocks:100,generation:1,root:2,features:Features::default()};
    let leaf=ExtentPage{member:old.member,generation:1,ranges:alloc::vec![Extent{member:old.member,first:10,count:20}]}.encode(100).unwrap();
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
        let raw = dev.read(slot as u64)?;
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
            valid[slot] = audit_tree(&h,capacity,max_pages,|p|dev.read(p)).is_ok();
        }
    }
    for slot in [first,1-first] {
        if valid[slot] {
            return Ok(Recovery {slot:slot as u64,header:candidates[slot].ok_or(Error::Bounds)?,degraded:!valid[1-slot]});
        }
    }
    Err(Error::Bounds)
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
    let a=Header{pool:[1;16],member:[2;16],blocks:100,generation:1,root:2,features:Features::default()};
    let b=Header{generation:2,root:3,..a};
    let mut d=Disk(alloc::collections::BTreeMap::new());
    for (slot,h) in [(0,a),(1,b)] {
        d.0.insert(slot,h.encode().unwrap());
        d.0.insert(h.root,ExtentPage{member:h.member,generation:h.generation,ranges:alloc::vec![Extent{member:h.member,first:10,count:20}]}.encode(100).unwrap());
    }
    assert_eq!(recover_root(&mut d,100,8,a.pool,a.member),Ok(Recovery{slot:1,header:b,degraded:false}));
    d.0.get_mut(&3).unwrap()[100]^=1;
    assert_eq!(recover_root(&mut d,100,8,a.pool,a.member),Ok(Recovery{slot:0,header:a,degraded:true}));
    d.0.get_mut(&1).unwrap()[100]^=1;
    assert_eq!(recover_root(&mut d,100,8,a.pool,a.member),Ok(Recovery{slot:0,header:a,degraded:true}));
    assert!(recover_root(&mut d,100,8,[9;16],a.member).is_err());
    assert!(recover_root(&mut d,100,0,a.pool,a.member).is_err());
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
            if &b[..8] == EXTENT_MAGIC { ExtentPage::decode(&b,h.member,h.generation,h.blocks)?; }
            else {
                let node = IndexNode::decode(&b,h.member,h.generation,p,h.blocks)?;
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
    let a=Header{pool:[1;16],member:[2;16],blocks:100,generation:1,root:2,features:Features::default()};
    let b=Header{generation:2,root:3,..a};
    let mut d=Disk(alloc::collections::BTreeMap::new());
    for (slot,h) in [(0,a),(1,b)] {
        d.0.insert(slot,h.encode().unwrap());
        d.0.insert(h.root,ExtentPage{member:h.member,generation:h.generation,ranges:alloc::vec![Extent{member:h.member,first:10,count:20}]}.encode(100).unwrap());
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
    publish_plan(dev,target,capacity,max_pages,plan)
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
    let a=Header{pool:[1;16],member:[2;16],blocks:100,generation:1,root:2,features:Features::default()};
    let b=Header{generation:2,root:3,..a};
    let mut d=Disk{pages:alloc::collections::BTreeMap::new(),events:alloc::vec![]};
    for (slot,h) in [(0,a),(1,b)] {
        d.pages.insert(slot,h.encode().unwrap());
        d.pages.insert(h.root,ExtentPage{member:h.member,generation:h.generation,ranges:alloc::vec![Extent{member:h.member,first:10,count:20}]}.encode(100).unwrap());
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
        let h1 = Header { pool, member, blocks: capacity, generation: 1, root: root0, features: Features::default() };
        assert_eq!(h1.bytes(), (tib as u128) * (1u128 << 40));
        let mut disk = SparseDisk(alloc::collections::BTreeMap::new());
        disk.write(0, &h1.encode().unwrap()).unwrap();
        let initial_ext = Extent { member, first: high_base + 16, count: 1024 };
        disk.write(root0, &ExtentPage { member, generation: 1, ranges: alloc::vec![initial_ext] }.encode(capacity).unwrap()).unwrap();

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
