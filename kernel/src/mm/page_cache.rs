// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Shared file page cache with eight-page sequential readahead and writeback.
use crate::{fs::{Kind, Node}, sync::SpinLock};
use alloc::{collections::BTreeMap, sync::Arc, vec, vec::Vec};
use hkos_kernel::memory::{PageCache, PAGE_SIZE};

static FILES: SpinLock<BTreeMap<u64, Arc<Node>>> = SpinLock::new(BTreeMap::new());
static CACHE: SpinLock<Option<PageCache>> = SpinLock::new(None);

pub fn init(total_pages: u64) { *CACHE.lock() = Some(PageCache::new((total_pages / 4).clamp(64, 131072) as usize)); }
pub fn register(node: &Arc<Node>) -> u64 {
    let id = Arc::as_ptr(node) as u64; FILES.lock().insert(id, node.clone()); id
}
fn read_node(id: u64, page: u64) -> Option<Vec<u8>> {
    let node = FILES.lock().get(&id)?.clone();
    let Kind::File(data) = &node.kind else { return None; };
    let (loaded, backing, iso) = { let d = data.lock(); (d.loaded, d.backing, d.iso_extent.clone()) };
    if let Some(mapping) = iso {
        let start = page.checked_mul(PAGE_SIZE as u64)? as usize;
        if start >= mapping.size { return None; }
        let n = (mapping.size - start).min(PAGE_SIZE);
        let mut out = vec![0u8; PAGE_SIZE];
        crate::fs::read_iso_mapping(&mapping, start, &mut out[..n]).ok()?;
        return Some(out);
    }
    if !loaded {
        let bytes = crate::fs::persist::read_backing_page(backing?, page)?;
        let mut out = vec![0u8; PAGE_SIZE]; out[..bytes.len().min(PAGE_SIZE)].copy_from_slice(&bytes[..bytes.len().min(PAGE_SIZE)]); return Some(out);
    }
    let data = data.lock(); let start = page.checked_mul(PAGE_SIZE as u64)? as usize;
    if start >= data.bytes.len() { return None; }
    let mut out = vec![0u8; PAGE_SIZE]; let n = (data.bytes.len() - start).min(PAGE_SIZE);
    let _ = data.bytes.read_into(start, &mut out[..n]);
    Some(out)
}
pub fn read(id: u64, page: u64) -> Option<Vec<u8>> {
    CACHE.lock().as_mut()?.get(id, page, &mut |p| read_node(id, p)).map(|d| d.to_vec())
}
pub fn write(id: u64, page: u64, data: &[u8]) -> Result<(), crate::fs::FsError> {
    use crate::fs::FsError;
    if data.len() != PAGE_SIZE { return Err(FsError::Invalid); }
    let node = { FILES.lock().get(&id).cloned() };
    let Some(node) = node else { return Err(FsError::Io); };
    let Kind::File(file) = &node.kind else { return Err(FsError::IsDir); };
    if node.readonly { return Err(FsError::ReadOnly); }
    node.ensure_loaded()?;
    let start = usize::try_from(page).ok().and_then(|p| p.checked_mul(PAGE_SIZE)).ok_or(FsError::Invalid)?;
    let end = start.checked_add(PAGE_SIZE).ok_or(FsError::Invalid)?;
    {
        let mut f = file.lock();
        crate::fs::charge(node.uid, f.bytes.len(), f.bytes.len().max(end))?;
        f.bytes.write_at(start, data); f.size_hint = f.bytes.len();
    }
    crate::fs::DIRTY.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
    let mut cache = CACHE.lock();
    if let Some(c) = cache.as_mut() {
        if !c.mark_dirty(id, page, data) { let _ = c.get(id, page, &mut |p| read_node(id, p)); let _ = c.mark_dirty(id, page, data); }
        c.writeback(|f, p, d| write_node(f, p, d));
    }
    Ok(())
}
fn write_node(id: u64, page: u64, data: &[u8]) -> bool {
    let Some(node) = FILES.lock().get(&id).cloned() else { return false; };
    let Kind::File(file) = &node.kind else { return false; };
    if node.readonly || node.ensure_loaded().is_err() { return false; }
    let Some(start) = usize::try_from(page).ok().and_then(|p| p.checked_mul(PAGE_SIZE)) else { return false; };
    let Some(end) = start.checked_add(data.len()) else { return false; };
    let mut f = file.lock();
    if crate::fs::charge(node.uid, f.bytes.len(), f.bytes.len().max(end)).is_err() { return false; }
    f.bytes.write_at(start, data); f.size_hint = f.bytes.len(); true
}
pub fn invalidate(node: &Arc<Node>) {
    let id = Arc::as_ptr(node) as u64;
    if let Some(c) = CACHE.lock().as_mut() { c.remove_file(id); }
}
pub fn sync() -> Result<usize, crate::fs::FsError> {
    let mut cache = CACHE.lock();
    let Some(c) = cache.as_mut() else { return Ok(0); };
    let n = c.writeback(|f, p, d| write_node(f, p, d));
    if c.dirty() != 0 { Err(crate::fs::FsError::Io) } else { Ok(n) }
}
pub fn stats() -> (usize, usize, u64, u64, u64, u64, u64) {
    let c = CACHE.lock(); c.as_ref().map(|c| (c.len(), c.dirty(), c.hits, c.misses, c.readahead, c.evictions, c.writebacks)).unwrap_or((0, 0, 0, 0, 0, 0, 0))
}
