// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! HKOS bounded operation-level redo journal, independent of NTFS parsing.
//! The caller exclusively owns a volume and a separately reserved journal device.
//! No space is stolen from an existing NTFS filesystem. Experimental host use
//! only until native authorization, flush contracts and Windows interoperability
//! are qualified. SHA-256 detects damage; it is NOT a MAC or write authorization.
use alloc::{collections::BTreeMap, vec, vec::Vec};
use sha2::{Digest, Sha256};

pub const JOURNAL_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_SECTORS: usize = 512;
const MAX_EVENTS: usize = 4096;
const MAX_TRACE: usize = 512 * 1024;
const HEADER: u64 = 1024;
const COMMIT: u64 = 1536;
const PAYLOAD: u64 = 2048;
const ANCHOR_MAGIC: &[u8; 8] = b"HKNJANC1";
const HEADER_MAGIC: &[u8; 8] = b"HKNJHDR1";
const COMMIT_MAGIC: &[u8; 8] = b"HKNJCMT1";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error { Io, Bounds, NoFlush, ForeignJournal, Integrity, Budget, Pending }
pub type Result<T> = core::result::Result<T, Error>;
pub trait Io {
    fn size(&self) -> u64;
    fn can_sync(&self) -> bool;
    fn read(&mut self, offset: u64, bytes: &mut [u8]) -> Result<()>;
    fn write(&mut self, offset: u64, bytes: &[u8]) -> Result<()>;
    fn flush(&mut self) -> Result<()>;
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Recovery { Idle, DiscardedUncommitted, Replayed, RetiredComplete }
#[derive(Clone)]
struct Sector { before: [u8; 512], after: [u8; 512] }
#[derive(Clone)]
enum Event { Write(u64, Vec<u8>), Flush }
fn hash(bytes: &[u8]) -> [u8; 32] { Sha256::digest(bytes).into() }
fn seal(bytes: &mut [u8; 512]) { let sum = hash(&bytes[..480]); bytes[480..].copy_from_slice(&sum); }
fn valid(bytes: &[u8; 512], magic: &[u8; 8]) -> bool { &bytes[..8] == magic && hash(&bytes[..480]) == bytes[480..] }
fn u64at(b: &[u8], at: usize) -> u64 { u64::from_le_bytes(b[at..at+8].try_into().unwrap()) }
fn u32at(b: &[u8], at: usize) -> usize { u32::from_le_bytes(b[at..at+4].try_into().unwrap()) as usize }
fn range(size: u64, off: u64, len: usize) -> Result<()> {
    if off.checked_add(len as u64).is_none_or(|n| n > size) { Err(Error::Bounds) } else { Ok(()) }
}
fn block(io: &mut impl Io, at: u64) -> Result<[u8; 512]> { let mut b = [0; 512]; io.read(at, &mut b)?; Ok(b) }
fn identity(io: &mut impl Io) -> Result<[u8; 32]> {
    if io.size() < 1024 || io.size() % 512 != 0 { return Err(Error::Bounds); }
    let b = block(io, 0)?;
    if &b[3..11] != b"NTFS    " || b[510..] != [0x55, 0xaa] { return Err(Error::ForeignJournal); }
    Ok(hash(&b))
}
fn anchor(volume: &mut impl Io, journal: &mut impl Io) -> Result<[u8; 512]> {
    if !volume.can_sync() || !journal.can_sync() { return Err(Error::NoFlush); }
    if journal.size() != JOURNAL_BYTES as u64 { return Err(Error::Bounds); }
    let a = block(journal, 0)?; let b = block(journal, 512)?;
    let av = valid(&a, ANCHOR_MAGIC); let bv = valid(&b, ANCHOR_MAGIC);
    if (!av && !bv) || (av && bv && a != b) { return Err(Error::ForeignJournal); }
    let a = if av { a } else { b };
    if u64at(&a, 8) != volume.size() || u64at(&a, 16) != journal.size() || a[24..56] != identity(volume)? { return Err(Error::ForeignJournal); }
    Ok(a)
}
/// Explicit reservation, never automatic formatting. Every byte must be read
/// successfully and zero before either redundant ownership anchor is written.
pub fn provision(volume: &mut impl Io, journal: &mut impl Io) -> Result<()> {
    if !volume.can_sync() || !journal.can_sync() { return Err(Error::NoFlush); }
    if journal.size() != JOURNAL_BYTES as u64 { return Err(Error::Bounds); }
    let id = identity(volume)?;
    for off in (0..JOURNAL_BYTES).step_by(512) {
        if block(journal, off as u64)?.iter().any(|b| *b != 0) { return Err(Error::ForeignJournal); }
    }
    let mut a = [0; 512]; a[..8].copy_from_slice(ANCHOR_MAGIC);
    a[8..16].copy_from_slice(&volume.size().to_le_bytes()); a[16..24].copy_from_slice(&journal.size().to_le_bytes()); a[24..56].copy_from_slice(&id); seal(&mut a);
    for off in [0, 512] { journal.write(off, &a)?; journal.flush()?; if block(journal, off)? != a { return Err(Error::Integrity); } }
    Ok(())
}
fn image_hash(volume: &mut impl Io, sectors: &BTreeMap<u64, Sector>, after: bool) -> Result<[u8; 32]> {
    let mut sum = Sha256::new(); let mut buf = vec![0; 65536]; let size = volume.size(); let mut off = 0;
    while off < size {
        let len = (size - off).min(buf.len() as u64) as usize;
        volume.read(off, &mut buf[..len])?;
        for (&at, sector) in sectors.range(off..off + len as u64) {
            let n = (at - off) as usize;
            buf[n..n+512].copy_from_slice(if after { &sector.after } else { &sector.before });
        }
        sum.update(&buf[..len]); off += len as u64;
    }
    Ok(sum.finalize().into())
}
fn clear(journal: &mut impl Io) -> Result<()> {
    journal.write(COMMIT, &[0; 512])?; journal.flush()?;
    if block(journal, COMMIT)? != [0; 512] { return Err(Error::Integrity); } Ok(())
}

/// No home writes during staging. Reads see staged bytes. Whole operations are
/// bounded; a caller must drop the transaction on ANY engine error/panic.
pub struct Transaction<'a, D: Io> {
    volume: &'a mut D, sectors: BTreeMap<u64, Sector>, events: Vec<Event>, trace_bytes: usize,
}
impl<'a, D: Io> Transaction<'a, D> {
    pub fn new(volume: &'a mut D, journal: &mut impl Io) -> Result<Self> {
        anchor(volume, journal)?;
        if block(journal, COMMIT)? != [0; 512] { return Err(Error::Pending); }
        Ok(Self { volume, sectors: BTreeMap::new(), events: Vec::new(), trace_bytes: 0 })
    }
    pub fn size(&self) -> u64 { self.volume.size() }
    pub fn read(&mut self, off: u64, out: &mut [u8]) -> Result<()> {
        range(self.size(), off, out.len())?; self.volume.read(off, out)?;
        for (n, byte) in out.iter_mut().enumerate() {
            let at = off + n as u64;
            if let Some(s) = self.sectors.get(&(at / 512 * 512)) { *byte = s.after[at as usize % 512]; }
        } Ok(())
    }
    pub fn write(&mut self, off: u64, bytes: &[u8]) -> Result<()> {
        range(self.size(), off, bytes.len())?;
        if bytes.is_empty() { return Ok(()); }
        // The identity/geometry boot sector is immutable in this profile.
        if off < 512 { return Err(Error::Bounds); }
        if self.events.len() >= MAX_EVENTS || self.trace_bytes.checked_add(bytes.len()).is_none_or(|n| n > MAX_TRACE) { return Err(Error::Budget); }
        let first = off / 512 * 512; let last = (off + bytes.len() as u64 - 1) / 512 * 512;
        let new = (first..=last).step_by(512).filter(|n| !self.sectors.contains_key(n)).count();
        if self.sectors.len() + new > MAX_SECTORS { return Err(Error::Budget); }
        // Read all new preimages before modifying staged state (I/O errors do
        // not create partially staged events that could accidentally commit).
        let mut added = Vec::new();
        for at in (first..=last).step_by(512) { if !self.sectors.contains_key(&at) { let b = block(self.volume, at)?; added.push((at, Sector { before: b, after: b })); } }
        self.sectors.extend(added);
        for (n, byte) in bytes.iter().enumerate() {
            let at = off + n as u64;
            let s = self.sectors.get_mut(&(at / 512 * 512)).ok_or(Error::Integrity)?; s.after[at as usize % 512] = *byte;
        }
        self.events.push(Event::Write(off, bytes.to_vec())); self.trace_bytes += bytes.len(); Ok(())
    }
    pub fn flush(&mut self) -> Result<()> {
        if self.events.len() >= MAX_EVENTS { return Err(Error::Budget); }
        self.events.push(Event::Flush); Ok(())
    }
    /// Acknowledges success only after durable home state, whole-image readback
    /// and durable retirement. Errors after commit require reopen/recovery.
    pub fn commit(self, journal: &mut impl Io) -> Result<()> {
        let a = anchor(self.volume, journal)?;
        if block(journal, COMMIT)? != [0; 512] { return Err(Error::Pending); }
        if self.sectors.is_empty() { return Ok(()); }
        let base = image_hash(self.volume, &BTreeMap::new(), false)?;
        // Refuse concurrent changes to staged preimages before persisting intent.
        for (&off, s) in &self.sectors { if block(self.volume, off)? != s.before { return Err(Error::Integrity); } }
        let final_hash = image_hash(self.volume, &self.sectors, true)?;
        let mut payload = Vec::new();
        for (&off, s) in &self.sectors { payload.extend_from_slice(&off.to_le_bytes()); payload.extend_from_slice(&s.before); payload.extend_from_slice(&s.after); }
        for e in &self.events { match e {
            Event::Flush => { payload.extend_from_slice(&u64::MAX.to_le_bytes()); payload.extend_from_slice(&0u32.to_le_bytes()); }
            Event::Write(off, bytes) => { payload.extend_from_slice(&off.to_le_bytes()); payload.extend_from_slice(&(bytes.len() as u32).to_le_bytes()); payload.extend_from_slice(bytes); }
        } }
        let logical = payload.len(); payload.resize(logical.div_ceil(512) * 512, 0);
        if payload.len() as u64 > journal.size() - PAYLOAD { return Err(Error::Budget); }
        let mut h = [0; 512]; h[..8].copy_from_slice(HEADER_MAGIC);
        h[8..12].copy_from_slice(&(self.sectors.len() as u32).to_le_bytes()); h[12..16].copy_from_slice(&(self.events.len() as u32).to_le_bytes()); h[16..20].copy_from_slice(&(logical as u32).to_le_bytes());
        h[24..56].copy_from_slice(&base); h[56..88].copy_from_slice(&final_hash); h[88..120].copy_from_slice(&hash(&payload)); h[120..152].copy_from_slice(&hash(&a)); seal(&mut h);
        journal.write(HEADER, &h)?; journal.write(PAYLOAD, &payload)?; journal.flush()?;
        let mut check = vec![0; payload.len()]; journal.read(PAYLOAD, &mut check)?;
        if check != payload || block(journal, HEADER)? != h { return Err(Error::Integrity); }
        let mut c = [0; 512]; c[..8].copy_from_slice(COMMIT_MAGIC); c[8..40].copy_from_slice(&hash(&h)); seal(&mut c);
        journal.write(COMMIT, &c)?; journal.flush()?;
        if block(journal, COMMIT)? != c { return Err(Error::Integrity); }
        // Preserve the upstream sector/flush sequence for exact reproduction
        // of the original 204 failure points. Recovery installs final sectors.
        for e in self.events { match e { Event::Write(off, b) => self.volume.write(off, &b)?, Event::Flush => self.volume.flush()? } }
        self.volume.flush()?;
        if image_hash(self.volume, &BTreeMap::new(), false)? != final_hash { return Err(Error::Integrity); }
        clear(journal)
    }
}

pub fn recover(volume: &mut impl Io, journal: &mut impl Io) -> Result<Recovery> {
    let a = anchor(volume, journal)?; let c = block(journal, COMMIT)?;
    if c == [0; 512] { return Ok(Recovery::Idle); }
    let h = block(journal, HEADER)?;
    if !valid(&h, HEADER_MAGIC) || h[120..152] != hash(&a) { return Err(Error::Integrity); }
    let count = u32at(&h, 8); let events = u32at(&h, 12); let logical = u32at(&h, 16);
    let length = logical.checked_add(511).ok_or(Error::Bounds)? / 512 * 512;
    if count == 0 || count > MAX_SECTORS || events > MAX_EVENTS || logical < count * 1032 || length as u64 > journal.size() - PAYLOAD { return Err(Error::Bounds); }
    let mut payload = vec![0; length]; journal.read(PAYLOAD, &mut payload)?;
    if hash(&payload) != h[88..120] || payload[logical..].iter().any(|b| *b != 0) { return Err(Error::Integrity); }
    let mut sectors = BTreeMap::new(); let mut at = 0; let mut previous = 0;
    for _ in 0..count {
        let off = u64at(&payload, at); range(volume.size(), off, 512)?;
        if off < 512 || off % 512 != 0 || off <= previous { return Err(Error::Bounds); } previous = off;
        let before = payload[at+8..at+520].try_into().unwrap(); let after = payload[at+520..at+1032].try_into().unwrap();
        sectors.insert(off, Sector { before, after }); at += 1032;
    }
    // Validate the serialized trace matches the logged final sector images;
    // never trust offsets/lengths even in a checksummed log.
    let mut traced: BTreeMap<_, _> = sectors.iter().map(|(&off, s)| (off, s.before)).collect(); let mut trace_bytes = 0;
    for _ in 0..events {
        if at + 12 > logical { return Err(Error::Bounds); }
        let off = u64at(&payload, at); let len = u32at(&payload, at+8); at += 12;
        if off == u64::MAX && len == 0 { continue; }
        if len == 0 || off < 512 || at.checked_add(len).is_none_or(|n| n > logical) { return Err(Error::Bounds); }
        range(volume.size(), off, len)?; trace_bytes += len;
        if trace_bytes > MAX_TRACE { return Err(Error::Budget); }
        for (n, b) in payload[at..at+len].iter().enumerate() { let pos = off + n as u64; let s = traced.get_mut(&(pos / 512 * 512)).ok_or(Error::Integrity)?; s[pos as usize % 512] = *b; } at += len;
    }
    if at != logical || sectors.iter().any(|(off, s)| traced.get(off) != Some(&s.after)) { return Err(Error::Integrity); }
    // Check every untouched byte against the pre-operation digest. Replacing
    // the affected sectors with their logged preimages reconstructs the base
    // even when home sectors contain intermediate writes or tears.
    if image_hash(volume, &sectors, false)? != h[24..56] { return Err(Error::Integrity); }
    if !valid(&c, COMMIT_MAGIC) {
        // A torn commit precedes all home writes; a torn retirement follows a
        // fully flushed/verified final image. Anything between refuses writes.
        let actual = image_hash(volume, &BTreeMap::new(), false)?;
        let result = if actual == h[24..56] { Recovery::DiscardedUncommitted } else if actual == h[56..88] { Recovery::RetiredComplete } else { return Err(Error::Integrity); };
        clear(journal)?; return Ok(result);
    }
    if c[8..40] != hash(&h) { return Err(Error::Integrity); }
    // Validate expected final digest before the first recovery write too.
    if image_hash(volume, &sectors, true)? != h[56..88] { return Err(Error::Integrity); }
    for (&off, s) in &sectors { volume.write(off, &s.after)?; }
    volume.flush()?;
    if image_hash(volume, &BTreeMap::new(), false)? != h[56..88] { return Err(Error::Integrity); }
    clear(journal)?; Ok(Recovery::Replayed)
}
