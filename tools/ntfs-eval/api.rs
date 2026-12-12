// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Offline-only upstream adapter exercising the same opt-in alloc/core API.
//! Not native SID/DACL authorization: never connect this adapter to real media.
use super::*;
use ntfs_api::{Engine, Operation, OptIn, Reservation, Session, StagedIo};

struct Transport<'a> { stage: &'a mut dyn StagedIo, oracle: &'a mut Image }
impl BlockIo for Transport<'_> {
    fn size(&self) -> u64 { self.stage.size() }
    fn can_sync(&self) -> bool { true }
    fn read_exact_at(&mut self, off: u64, out: &mut [u8]) -> Result<(), String> { self.stage.read(off, out).map_err(|e| format!("{e:?}")) }
    fn write_all_at(&mut self, off: u64, bytes: &[u8]) -> Result<(), String> {
        self.stage.write(off, bytes).map_err(|e| format!("{e:?}"))?; self.oracle.write_all_at(off, bytes)
    }
    fn sync(&mut self) -> Result<(), String> { self.stage.flush().map_err(|e| format!("{e:?}")) }
}
struct OfflineEngine<'a> { oracle: Image, baseline: Vec<fsck::CheckFinding>, expected: &'a mut Option<[u8; 32]> }
impl Engine for OfflineEngine<'_> {
    type Error = fs_ntfs::error::Error;
    fn inspect(&mut self, io: &mut dyn StagedIo, _: &Operation<'_>) -> Result<(), Self::Error> {
        let mut t = Transport { stage: io, oracle: &mut self.oracle };
        if fsck::is_dirty_io(&mut t)? || fsck::hibernation_io(&mut t)?.is_some() {
            return Err(Self::Error::invalid("dirty or hibernated offline NTFS refused"));
        }
        self.baseline = fsck::check_io(&mut t)?.findings; Ok(())
    }
    fn apply(&mut self, io: &mut dyn StagedIo, operation: &Operation<'_>) -> Result<(), Self::Error> {
        let mut t = Transport { stage: io, oracle: &mut self.oracle };
        match operation {
            Operation::ReplayWindowsLog => { fsck::prepare_rw_mount_replaying_io(&mut t)?; }
            Operation::Create { parent, name } => { write::create_file_io(&mut t, parent, name)?; }
            Operation::CreateWithData { parent, name, bytes } => {
                write::create_file_io(&mut t, parent, name)?;
                let path = format!("{}/{}", parent.trim_end_matches('/'), name);
                write::write_file_contents_io(&mut t, &path, bytes)?;
                if data(&mut t, &path)? != *bytes { return Err(Self::Error::invalid("created data mismatch")); }
            }
            Operation::Extend { path, expected, suffix } => {
                let mut contents = data(&mut t, path)?;
                if contents != *expected { return Err(Self::Error::invalid("stale contents; extension refused")); }
                let size = contents.len().checked_add(suffix.len()).ok_or_else(|| Self::Error::invalid("extension overflow"))?;
                // Bound memory before allocation, in addition to the journal's sector budget.
                if size > ntfs_journal::JOURNAL_BYTES { return Err(Self::Error::invalid("extension exceeds experimental budget")); }
                contents.extend_from_slice(suffix);
                write::write_file_contents_io(&mut t, path, &contents)?;
                if data(&mut t, path)? != contents { return Err(Self::Error::invalid("extended data mismatch")); }
            }
            Operation::Write { path, bytes } => { write::write_file_contents_io(&mut t, path, bytes)?; }
            Operation::Rename { path, name } => { write::rename_io(&mut t, path, name)?; }
            Operation::Unlink { path } => { write::unlink_io(&mut t, path)?; }
        } Ok(())
    }
    fn verify(&mut self, io: &mut dyn StagedIo) -> Result<(), Self::Error> {
        let mut t = Transport { stage: io, oracle: &mut self.oracle };
        if fsck::check_io(&mut t)?.findings.iter().any(|f| !self.baseline.contains(f)) {
            return Err(Self::Error::invalid("new staged filesystem-check finding"));
        }
        *self.expected = Some(Sha256::digest(&self.oracle.bytes).into()); Ok(())
    }
}
pub(super) fn run(image: &mut Image, journal: &mut Image, op: Operation<'_>, expected: &mut Option<[u8;32]>) -> Result<(), fs_ntfs::error::Error> {
    // Image values own disjoint Vec allocations; these IDs describe test transports.
    let v = Reservation { device: 1, start: 0, bytes: BlockIo::size(image) };
    let j = Reservation { device: 2, start: 0, bytes: BlockIo::size(journal) };
    // Recover before cloning the independent upstream write-through oracle.
    ntfs_journal::recover(image, journal).map_err(journal_error)?;
    let engine = OfflineEngine { oracle: Image::new(image.bytes.clone()), baseline: Vec::new(), expected };
    let map = |e| fs_ntfs::error::Error::invalid(format!("experimental NTFS API: {e:?}"));
    let mut session = Session::open(OptIn::Experimental, image, journal, v, j, engine).map_err(map)?;
    session.execute(Operation::ReplayWindowsLog).map_err(map)?;
    if !matches!(op, Operation::ReplayWindowsLog) { session.execute(op).map_err(map)?; }
    Ok(())
}