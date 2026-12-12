// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Experimental filesystem-operation boundary; alloc/core, no physical-device adapter.
//! Only a trusted engine adapter implements parsing, replay and authorization.
//! External reservation preserves standard NTFS layout, regardless of its creator.
use crate::ntfs_journal::{self, Io, Transaction};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum OptIn { #[default] Disabled, Experimental }

/// Physical ranges from the exclusive-ownership block layer, not user input.
/// Device IDs must identify the underlying medium, including aliases.
#[derive(Debug, Clone, Copy)]
pub struct Reservation { pub device: u64, pub start: u64, pub bytes: u64 }

#[derive(Debug, PartialEq, Eq)]
pub enum Error<E> { Disabled, Reservation, Closed, Journal(ntfs_journal::Error), Engine(E) }

pub enum Operation<'a> {
    ReplayWindowsLog,
    Create { parent: &'a str, name: &'a str },
    /// Creation and initial data allocation are ONE journal transaction.
    CreateWithData { parent: &'a str, name: &'a str, bytes: &'a [u8] },
    /// Compare authoritative contents under exclusive ownership before appending.
    /// Adapters must preserve the prefix and zero any allocation slack.
    Extend { path: &'a str, expected: &'a [u8], suffix: &'a [u8] },
    Write { path: &'a str, bytes: &'a [u8] },
    Rename { path: &'a str, name: &'a str },
    Unlink { path: &'a str },
}

/// Deliberately exposes staged I/O only: adapters cannot get the home device.
pub trait StagedIo {
    fn size(&self) -> u64;
    fn read(&mut self, offset: u64, bytes: &mut [u8]) -> ntfs_journal::Result<()>;
    fn write(&mut self, offset: u64, bytes: &[u8]) -> ntfs_journal::Result<()>;
    fn flush(&mut self) -> ntfs_journal::Result<()>;
}
struct Stage<'a, D: Io> { tx: Transaction<'a, D>, failed: Option<ntfs_journal::Error> }
impl<D: Io> StagedIo for Stage<'_, D> {
    fn size(&self) -> u64 { self.tx.size() }
    fn read(&mut self, offset: u64, bytes: &mut [u8]) -> ntfs_journal::Result<()> {
        let result = self.tx.read(offset, bytes);
        if let Err(e) = result { self.failed = Some(e); } result
    }
    fn write(&mut self, offset: u64, bytes: &[u8]) -> ntfs_journal::Result<()> {
        let result = self.tx.write(offset, bytes);
        if let Err(e) = result { self.failed = Some(e); } result
    }
    fn flush(&mut self) -> ntfs_journal::Result<()> {
        let result = self.tx.flush();
        if let Err(e) = result { self.failed = Some(e); } result
    }
}

/// Trusted adapter contract: inspect is read-only; enforce volume-feature,
/// hibernation, dirty-state and permission policy before applying each operation.
/// A native adapter MUST use HKOS preflight and SID/DACL/account authorization.
/// An offline qualification adapter is not a native authorization implementation.
pub trait Engine {
    type Error;
    fn inspect(&mut self, io: &mut dyn StagedIo, operation: &Operation<'_>) -> Result<(), Self::Error>;
    fn apply(&mut self, io: &mut dyn StagedIo, operation: &Operation<'_>) -> Result<(), Self::Error>;
    fn verify(&mut self, io: &mut dyn StagedIo) -> Result<(), Self::Error>;
}

fn reservations<D: Io, J: Io>(volume: &D, journal: &J, v: Reservation, j: Reservation) -> bool {
    let Some(ve) = v.start.checked_add(v.bytes) else { return false; };
    let Some(je) = j.start.checked_add(j.bytes) else { return false; };
    v.bytes == volume.size() && j.bytes == journal.size()
        && j.bytes == ntfs_journal::JOURNAL_BYTES as u64
        && v.start % 512 == 0 && j.start % 512 == 0
        && v.bytes % 512 == 0 && j.bytes % 512 == 0
        && (v.device != j.device || ve <= j.start || je <= v.start)
}

/// Explicit provisioning never modifies the NTFS volume or guesses free space.
pub fn provision<D: Io, J: Io>(opt: OptIn, volume: &mut D, journal: &mut J,
    v: Reservation, j: Reservation) -> Result<(), Error<core::convert::Infallible>> {
    if opt != OptIn::Experimental { return Err(Error::Disabled); }
    if !reservations(volume, journal, v, j) { return Err(Error::Reservation); }
    ntfs_journal::provision(volume, journal).map_err(Error::Journal)
}

/// References must retain exclusive media ownership for the entire session.
/// On any error, reopen/recovery is required. A panic must discard the session;
/// kernel adapters must run only in task context with abort-on-panic semantics.
pub struct Session<'a, D: Io, J: Io, E: Engine> {
    volume: &'a mut D, journal: &'a mut J, engine: E, ready: bool, closed: bool,
}
impl<'a, D: Io, J: Io, E: Engine> Session<'a, D, J, E> {
    pub fn open(opt: OptIn, volume: &'a mut D, journal: &'a mut J, v: Reservation,
        j: Reservation, engine: E) -> Result<Self, Error<E::Error>> {
        if opt != OptIn::Experimental { return Err(Error::Disabled); }
        if !reservations(volume, journal, v, j) { return Err(Error::Reservation); }
        // Always resolve HKOS intent BEFORE letting Windows replay inspect metadata.
        ntfs_journal::recover(volume, journal).map_err(Error::Journal)?;
        Ok(Self { volume, journal, engine, ready: false, closed: false })
    }
    pub fn execute(&mut self, operation: Operation<'_>) -> Result<(), Error<E::Error>> {
        if self.closed { return Err(Error::Closed); }
        if !self.ready && !matches!(operation, Operation::ReplayWindowsLog) { return Err(Error::Closed); }
        // Pessimistically latch: even swallowed I/O errors cannot later commit.
        self.closed = true;
        let tx = Transaction::new(self.volume, self.journal).map_err(Error::Journal)?;
        let mut stage = Stage { tx, failed: None };
        self.engine.inspect(&mut stage, &operation).map_err(Error::Engine)?;
        self.engine.apply(&mut stage, &operation).map_err(Error::Engine)?;
        self.engine.verify(&mut stage).map_err(Error::Engine)?;
        stage.flush().map_err(Error::Journal)?;
        if let Some(error) = stage.failed { return Err(Error::Journal(error)); }
        stage.tx.commit(self.journal).map_err(Error::Journal)?;
        self.ready = true; self.closed = false; Ok(())
    }
}

#[cfg(test)]
#[path = "ntfs_api_tests.rs"]
mod tests;