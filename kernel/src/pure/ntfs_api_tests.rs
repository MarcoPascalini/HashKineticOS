// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
use super::*;
use alloc::{vec, vec::Vec};

struct Memory { bytes: Vec<u8>, writes: usize, sync: bool, fail_write: bool }
impl Io for Memory {
    fn size(&self) -> u64 { self.bytes.len() as u64 }
    fn can_sync(&self) -> bool { self.sync }
    fn read(&mut self, off: u64, out: &mut [u8]) -> ntfs_journal::Result<()> {
        let at = usize::try_from(off).map_err(|_| ntfs_journal::Error::Bounds)?;
        let end = at.checked_add(out.len()).ok_or(ntfs_journal::Error::Bounds)?;
        out.copy_from_slice(self.bytes.get(at..end).ok_or(ntfs_journal::Error::Bounds)?); Ok(())
    }
    fn write(&mut self, off: u64, bytes: &[u8]) -> ntfs_journal::Result<()> {
        if self.fail_write { return Err(ntfs_journal::Error::Io); }
        let at = usize::try_from(off).map_err(|_| ntfs_journal::Error::Bounds)?;
        let end = at.checked_add(bytes.len()).ok_or(ntfs_journal::Error::Bounds)?;
        self.bytes.get_mut(at..end).ok_or(ntfs_journal::Error::Bounds)?.copy_from_slice(bytes);
        self.writes += 1; Ok(())
    }
    fn flush(&mut self) -> ntfs_journal::Result<()> { if self.sync { Ok(()) } else { Err(ntfs_journal::Error::NoFlush) } }
}
#[derive(Default)]
struct TestEngine { deny: bool, swallow: bool, fail_after: bool }
impl Engine for TestEngine {
    type Error = &'static str;
    fn inspect(&mut self, _: &mut dyn StagedIo, _: &Operation<'_>) -> Result<(), Self::Error> {
        if self.deny { Err("permission denied") } else { Ok(()) }
    }
    fn apply(&mut self, io: &mut dyn StagedIo, op: &Operation<'_>) -> Result<(), Self::Error> {
        if matches!(op, Operation::ReplayWindowsLog) { return Ok(()); }
        if self.swallow { let _ = io.write(0, b"bad"); }
        io.write(600, b"new").map_err(|_| "write")?;
        if self.fail_after { Err("engine failed") } else { Ok(()) }
    }
    fn verify(&mut self, _: &mut dyn StagedIo) -> Result<(), Self::Error> { Ok(()) }
}
fn pair() -> (Memory, Memory, Reservation, Reservation) {
    let mut v = Memory { bytes: vec![0; 8192], writes: 0, sync: true, fail_write: false };
    // Standard creator-neutral NTFS signature; deliberately no HKOS UUID or marker.
    v.bytes[3..11].copy_from_slice(b"NTFS    "); v.bytes[510..].get_mut(..2).unwrap().copy_from_slice(&[0x55, 0xaa]);
    let j = Memory { bytes: vec![0; ntfs_journal::JOURNAL_BYTES], writes: 0, sync: true, fail_write: false };
    let vr = Reservation { device: 1, start: 4096, bytes: v.size() };
    let jr = Reservation { device: 2, start: 0, bytes: j.size() }; (v, j, vr, jr)
}
#[test] fn default_runtime_opt_in_is_disabled_without_writes() {
    let (mut v, mut j, vr, jr) = pair(); let before = v.bytes.clone();
    assert!(matches!(Session::open(OptIn::default(), &mut v, &mut j, vr, jr, TestEngine::default()), Err(Error::Disabled)));
    assert_eq!(provision(OptIn::Disabled, &mut v, &mut j, vr, jr), Err(Error::Disabled));
    assert_eq!(v.bytes, before); assert_eq!((v.writes, j.writes), (0, 0));
}
#[test] fn overlapping_same_medium_reservation_is_refused() {
    let (mut v, mut j, vr, mut jr) = pair(); jr.device = vr.device; jr.start = vr.start;
    assert_eq!(provision(OptIn::Experimental, &mut v, &mut j, vr, jr), Err(Error::Reservation));
    assert_eq!((v.writes, j.writes), (0, 0));
}
#[test] fn adjacent_external_same_medium_journal_preserves_foreign_boot_and_capacity() {
    let (mut v, mut j, vr, mut jr) = pair(); jr.device = vr.device; jr.start = vr.start + vr.bytes;
    let boot = v.bytes[..512].to_vec(); let size = v.size();
    provision(OptIn::Experimental, &mut v, &mut j, vr, jr).unwrap(); assert_eq!(v.writes, 0);
    let mut s = Session::open(OptIn::Experimental, &mut v, &mut j, vr, jr, TestEngine::default()).unwrap();
    s.execute(Operation::ReplayWindowsLog).unwrap(); s.execute(Operation::Write { path: "/file", bytes: b"new" }).unwrap(); drop(s);
    assert_eq!(&v.bytes[600..603], b"new"); assert_eq!(&v.bytes[..512], boot); assert_eq!(v.size(), size);
}
#[test] fn missing_journal_is_not_automatically_provisioned() {
    let (mut v, mut j, vr, jr) = pair();
    assert!(matches!(Session::open(OptIn::Experimental, &mut v, &mut j, vr, jr, TestEngine::default()), Err(Error::Journal(ntfs_journal::Error::ForeignJournal))));
    assert_eq!((v.writes, j.writes), (0, 0));
}
#[test] fn permission_denial_never_reaches_home_writes() {
    let (mut v, mut j, vr, jr) = pair(); provision(OptIn::Experimental, &mut v, &mut j, vr, jr).unwrap();
    let mut s = Session::open(OptIn::Experimental, &mut v, &mut j, vr, jr, TestEngine { deny: true, ..Default::default() }).unwrap();
    assert_eq!(s.execute(Operation::ReplayWindowsLog), Err(Error::Engine("permission denied")));
    assert_eq!(s.execute(Operation::ReplayWindowsLog), Err(Error::Closed)); drop(s); assert_eq!(v.writes, 0);
}
#[test] fn windows_replay_is_required_before_mutation() {
    let (mut v, mut j, vr, jr) = pair(); provision(OptIn::Experimental, &mut v, &mut j, vr, jr).unwrap();
    let mut s = Session::open(OptIn::Experimental, &mut v, &mut j, vr, jr, TestEngine::default()).unwrap();
    assert_eq!(s.execute(Operation::Unlink { path: "/file" }), Err(Error::Closed)); drop(s); assert_eq!(v.writes, 0);
}
#[test] fn swallowed_staging_error_prevents_commit() {
    let (mut v, mut j, vr, jr) = pair(); provision(OptIn::Experimental, &mut v, &mut j, vr, jr).unwrap();
    let before = v.bytes.clone();
    let mut s = Session::open(OptIn::Experimental, &mut v, &mut j, vr, jr, TestEngine { swallow: true, ..Default::default() }).unwrap();
    s.execute(Operation::ReplayWindowsLog).unwrap();
    assert_eq!(s.execute(Operation::Unlink { path: "/file" }), Err(Error::Journal(ntfs_journal::Error::Bounds)));
    assert_eq!(s.execute(Operation::ReplayWindowsLog), Err(Error::Closed)); drop(s); assert_eq!(v.bytes, before);
}
#[test] fn engine_error_discards_staging() {
    let (mut v, mut j, vr, jr) = pair(); provision(OptIn::Experimental, &mut v, &mut j, vr, jr).unwrap(); let before = v.bytes.clone();
    let mut s = Session::open(OptIn::Experimental, &mut v, &mut j, vr, jr, TestEngine { fail_after: true, ..Default::default() }).unwrap();
    s.execute(Operation::ReplayWindowsLog).unwrap(); assert_eq!(s.execute(Operation::Unlink { path: "/file" }), Err(Error::Engine("engine failed")));
    drop(s); assert_eq!(v.bytes, before);
}
#[test] fn commit_io_error_requires_reopen_and_hkos_recovery_before_windows_replay() {
    let (mut v, mut j, vr, jr) = pair(); provision(OptIn::Experimental, &mut v, &mut j, vr, jr).unwrap(); v.fail_write = true;
    let mut s = Session::open(OptIn::Experimental, &mut v, &mut j, vr, jr, TestEngine::default()).unwrap();
    s.execute(Operation::ReplayWindowsLog).unwrap(); assert_eq!(s.execute(Operation::Unlink { path: "/file" }), Err(Error::Journal(ntfs_journal::Error::Io)));
    assert_eq!(s.execute(Operation::ReplayWindowsLog), Err(Error::Closed)); drop(s); v.fail_write = false;
    let s = Session::open(OptIn::Experimental, &mut v, &mut j, vr, jr, TestEngine::default()).unwrap(); drop(s);
    assert_eq!(&v.bytes[600..603], b"new");
}