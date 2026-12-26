// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Clean-room CoreCLR PAL (memory, thread/sync primitives, console/file I/O)
//! and ECMA-335 CIL bytecode interpreter for HKOS (`no_std` + `alloc`).

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering};

// ============================================================================
// CoreCLR PAL: Memory, Threads/Sync, Console & File I/O
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PalError {
    OutOfMemory,
    InvalidHandle,
    NotFound,
    AlreadyExists,
    PermissionDenied,
    WouldBlock,
    InvalidArgument,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PalMemStats {
    pub active_allocations: usize,
    pub active_bytes: usize,
    pub total_allocations: u64,
    pub total_frees: u64,
}

#[derive(Debug, Clone)]
struct PalAllocBlock {
    data: Vec<u8>,
}

/// Sync primitive: spin-safe `no_std` mutex for PAL critical sections.
#[derive(Debug)]
pub struct PalMutex {
    locked: AtomicBool,
    owner_tid: AtomicU64,
}

impl PalMutex {
    pub const fn new() -> Self {
        Self {
            locked: AtomicBool::new(false),
            owner_tid: AtomicU64::new(0),
        }
    }

    pub fn try_lock(&self, tid: u64) -> bool {
        if self
            .locked
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_ok()
        {
            self.owner_tid.store(tid, Ordering::Release);
            true
        } else {
            false
        }
    }

    pub fn unlock(&self, tid: u64) -> Result<(), PalError> {
        if !self.locked.load(Ordering::Acquire) || self.owner_tid.load(Ordering::Acquire) != tid {
            return Err(PalError::PermissionDenied);
        }
        self.owner_tid.store(0, Ordering::Release);
        self.locked.store(false, Ordering::Release);
        Ok(())
    }

    pub fn is_locked(&self) -> bool {
        self.locked.load(Ordering::Acquire)
    }
}

impl Default for PalMutex {
    fn default() -> Self {
        Self::new()
    }
}

/// PAL synchronization event (manual-reset or auto-reset).
#[derive(Debug)]
pub struct PalEvent {
    manual_reset: bool,
    signaled: AtomicBool,
}

impl PalEvent {
    pub const fn new(manual_reset: bool, initial_state: bool) -> Self {
        Self {
            manual_reset,
            signaled: AtomicBool::new(initial_state),
        }
    }

    pub fn set(&self) {
        self.signaled.store(true, Ordering::Release);
    }

    pub fn reset(&self) {
        self.signaled.store(false, Ordering::Release);
    }

    pub fn wait_poll(&self) -> bool {
        if self.manual_reset {
            self.signaled.load(Ordering::Acquire)
        } else {
            self.signaled
                .compare_exchange(true, false, Ordering::AcqRel, Ordering::Relaxed)
                .is_ok()
        }
    }
}

/// PAL counting semaphore.
#[derive(Debug)]
pub struct PalSemaphore {
    count: AtomicI32,
    max_count: i32,
}

impl PalSemaphore {
    pub const fn new(initial: i32, max_count: i32) -> Self {
        Self {
            count: AtomicI32::new(initial),
            max_count,
        }
    }

    pub fn try_wait(&self) -> bool {
        loop {
            let cur = self.count.load(Ordering::Acquire);
            if cur <= 0 {
                return false;
            }
            if self
                .count
                .compare_exchange(cur, cur - 1, Ordering::AcqRel, Ordering::Relaxed)
                .is_ok()
            {
                return true;
            }
        }
    }

    pub fn release(&self, delta: i32) -> Result<i32, PalError> {
        if delta <= 0 {
            return Err(PalError::InvalidArgument);
        }
        loop {
            let cur = self.count.load(Ordering::Acquire);
            let next = cur.checked_add(delta).ok_or(PalError::InvalidArgument)?;
            if next > self.max_count {
                return Err(PalError::InvalidArgument);
            }
            if self
                .count
                .compare_exchange(cur, next, Ordering::AcqRel, Ordering::Relaxed)
                .is_ok()
            {
                return Ok(cur);
            }
        }
    }

    pub fn current_count(&self) -> i32 {
        self.count.load(Ordering::Acquire)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PalThreadState {
    Ready,
    Running,
    Exited(i32),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PalThreadInfo {
    pub tid: u64,
    pub name: String,
    pub state: PalThreadState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PalOpenFlags {
    pub read: bool,
    pub write: bool,
    pub create: bool,
    pub truncate: bool,
}

impl PalOpenFlags {
    pub const READ_ONLY: Self = Self {
        read: true,
        write: false,
        create: false,
        truncate: false,
    };
    pub const CREATE_RW: Self = Self {
        read: true,
        write: true,
        create: true,
        truncate: true,
    };
}

#[derive(Debug, Clone)]
struct PalOpenFile {
    path: String,
    cursor: usize,
    flags: PalOpenFlags,
}

/// Self-contained CoreCLR Platform Adaptation Layer (PAL) instance.
pub struct CoreClrPal {
    next_id: u64,
    allocations: BTreeMap<u64, PalAllocBlock>,
    total_allocs: u64,
    total_frees: u64,
    threads: BTreeMap<u64, PalThreadInfo>,
    current_tid: u64,
    console_stdout: Vec<String>,
    console_stdin: Vec<String>,
    vfs_files: BTreeMap<String, Vec<u8>>,
    open_fds: BTreeMap<u64, PalOpenFile>,
}

impl Default for CoreClrPal {
    fn default() -> Self {
        Self::new()
    }
}

impl CoreClrPal {
    pub fn new() -> Self {
        let mut threads = BTreeMap::new();
        threads.insert(
            1,
            PalThreadInfo {
                tid: 1,
                name: String::from("clr-main"),
                state: PalThreadState::Running,
            },
        );
        Self {
            next_id: 2,
            allocations: BTreeMap::new(),
            total_allocs: 0,
            total_frees: 0,
            threads,
            current_tid: 1,
            console_stdout: Vec::new(),
            console_stdin: Vec::new(),
            vfs_files: BTreeMap::new(),
            open_fds: BTreeMap::new(),
        }
    }

    #[inline]
    fn alloc_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1).max(1);
        id
    }

    // --- Memory ---

    pub fn pal_alloc(&mut self, size: usize) -> Result<u64, PalError> {
        if size == 0 || size > 64 * 1024 * 1024 {
            return Err(PalError::OutOfMemory);
        }
        let id = self.alloc_id();
        self.allocations.insert(
            id,
            PalAllocBlock {
                data: vec![0u8; size],
            },
        );
        self.total_allocs += 1;
        Ok(id)
    }

    pub fn pal_free(&mut self, handle: u64) -> Result<(), PalError> {
        if self.allocations.remove(&handle).is_some() {
            self.total_frees += 1;
            Ok(())
        } else {
            Err(PalError::InvalidHandle)
        }
    }

    pub fn pal_mem_mut(&mut self, handle: u64) -> Option<&mut [u8]> {
        self.allocations.get_mut(&handle).map(|b| b.data.as_mut_slice())
    }

    pub fn pal_mem(&self, handle: u64) -> Option<&[u8]> {
        self.allocations.get(&handle).map(|b| b.data.as_slice())
    }

    pub fn mem_stats(&self) -> PalMemStats {
        let active_bytes = self.allocations.values().map(|b| b.data.len()).sum();
        PalMemStats {
            active_allocations: self.allocations.len(),
            active_bytes,
            total_allocations: self.total_allocs,
            total_frees: self.total_frees,
        }
    }

    // --- Threads ---

    pub fn pal_create_thread(&mut self, name: &str) -> u64 {
        let tid = self.alloc_id();
        self.threads.insert(
            tid,
            PalThreadInfo {
                tid,
                name: String::from(name),
                state: PalThreadState::Ready,
            },
        );
        tid
    }

    pub fn pal_complete_thread(&mut self, tid: u64, exit_code: i32) -> Result<(), PalError> {
        let th = self.threads.get_mut(&tid).ok_or(PalError::InvalidHandle)?;
        th.state = PalThreadState::Exited(exit_code);
        Ok(())
    }

    pub fn pal_join_thread(&self, tid: u64) -> Result<i32, PalError> {
        let th = self.threads.get(&tid).ok_or(PalError::InvalidHandle)?;
        match th.state {
            PalThreadState::Exited(code) => Ok(code),
            _ => Err(PalError::WouldBlock),
        }
    }

    pub fn pal_current_thread_id(&self) -> u64 {
        self.current_tid
    }

    // --- Console I/O ---

    pub fn pal_console_write_line(&mut self, line: &str) {
        self.console_stdout.push(String::from(line));
    }

    pub fn push_console_stdin(&mut self, line: &str) {
        self.console_stdin.push(String::from(line));
    }

    pub fn pal_console_read_line(&mut self) -> Option<String> {
        if self.console_stdin.is_empty() {
            None
        } else {
            Some(self.console_stdin.remove(0))
        }
    }

    pub fn stdout_lines(&self) -> &[String] {
        &self.console_stdout
    }

    // --- File I/O ---

    pub fn pal_open_file(&mut self, path: &str, flags: PalOpenFlags) -> Result<u64, PalError> {
        let exists = self.vfs_files.contains_key(path);
        if !exists {
            if !flags.create {
                return Err(PalError::NotFound);
            }
            self.vfs_files.insert(String::from(path), Vec::new());
        } else if flags.truncate && flags.write {
            if let Some(buf) = self.vfs_files.get_mut(path) {
                buf.clear();
            }
        }
        let fd = self.alloc_id();
        self.open_fds.insert(
            fd,
            PalOpenFile {
                path: String::from(path),
                cursor: 0,
                flags,
            },
        );
        Ok(fd)
    }

    pub fn pal_write_file(&mut self, fd: u64, data: &[u8]) -> Result<usize, PalError> {
        let open = self.open_fds.get_mut(&fd).ok_or(PalError::InvalidHandle)?;
        if !open.flags.write {
            return Err(PalError::PermissionDenied);
        }
        let file = self
            .vfs_files
            .get_mut(&open.path)
            .ok_or(PalError::NotFound)?;
        let end = open.cursor.checked_add(data.len()).ok_or(PalError::OutOfMemory)?;
        if end > file.len() {
            file.resize(end, 0);
        }
        file[open.cursor..end].copy_from_slice(data);
        open.cursor = end;
        Ok(data.len())
    }

    pub fn pal_read_file(&mut self, fd: u64, out: &mut [u8]) -> Result<usize, PalError> {
        let open = self.open_fds.get_mut(&fd).ok_or(PalError::InvalidHandle)?;
        if !open.flags.read {
            return Err(PalError::PermissionDenied);
        }
        let file = self.vfs_files.get(&open.path).ok_or(PalError::NotFound)?;
        if open.cursor >= file.len() {
            return Ok(0);
        }
        let avail = file.len() - open.cursor;
        let n = avail.min(out.len());
        out[..n].copy_from_slice(&file[open.cursor..open.cursor + n]);
        open.cursor += n;
        Ok(n)
    }

    pub fn pal_close_file(&mut self, fd: u64) -> Result<(), PalError> {
        self.open_fds
            .remove(&fd)
            .map(|_| ())
            .ok_or(PalError::InvalidHandle)
    }
}

// ============================================================================
// ECMA-335 CIL Bytecode Interpreter
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManagedObject {
    pub type_token: u32,
    pub fields: BTreeMap<u32, CilValue>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CilValue {
    Runtime(RuntimeValue),
    Desktop(usize),
    Bytes(alloc::rc::Rc<core::cell::RefCell<Vec<u8>>>),
    Integers(alloc::rc::Rc<core::cell::RefCell<Vec<i32>>>),
    Array(alloc::rc::Rc<core::cell::RefCell<Vec<CilValue>>>),
    Object(alloc::rc::Rc<core::cell::RefCell<ManagedObject>>),
    Int32(i32),
    Int64(i64),
    String(String),
    Arguments(alloc::sync::Arc<[String]>),
    Null,
}

impl CilValue {
    pub fn as_i32(&self) -> Result<i32, CilError> {
        match self {
            Self::Int32(v) => Ok(*v),
            Self::Int64(v) => Ok(*v as i32),
            _ => Err(CilError::TypeMismatch),
        }
    }

    pub fn is_truthy(&self) -> bool {
        match self {
            Self::Int32(v) => *v != 0,
            Self::Int64(v) => *v != 0,
            Self::Runtime(_)
            | Self::Desktop(_)
            | Self::String(_)
            | Self::Arguments(_)
            | Self::Bytes(_)
            | Self::Integers(_)
            | Self::Array(_)
            | Self::Object(_) => true,
            Self::Null => false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CilError {
    DialogUnavailable,
    FileReadFailed, FileWriteFailed,
    TruncatedMethodHeader,
    InvalidOpcode(u16),
    StackUnderflow,
    InvalidLocalIndex(u16),
    InvalidArgIndex(u16),
    IndexOutOfRange,
    ResourceLimit,
    InvalidBranchTarget,
    DivisionByZero,
    ArithmeticOverflow,
    TypeMismatch,
    UnknownStringToken(u32),
    UnknownMethodToken(u32),
    StepLimitExceeded,
    RecursionLimitExceeded,
    UnhandledException,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExceptionClause {
    pub flags: u32,
    pub try_offset: u32,
    pub try_length: u32,
    pub handler_offset: u32,
    pub handler_length: u32,
    pub class_token_or_filter: u32,
}

/// Parsed ECMA-335 method body header + IL slice (II.25.4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedMethodHeader<'a> {
    pub max_stack: u16,
    pub init_locals: bool,
    pub local_var_sig_tok: Option<u32>,
    pub code: &'a [u8],
    pub eh_clauses: Vec<ExceptionClause>,
}

impl<'a> ParsedMethodHeader<'a> {
    pub fn parse(bytes: &'a [u8]) -> Result<Self, CilError> {
        let &first = bytes.first().ok_or(CilError::TruncatedMethodHeader)?;
        match first & 0x03 {
            0x02 => {
                // Tiny format: 1-byte header, upper 6 bits = code size, max_stack = 8
                let size = (first >> 2) as usize;
                let code = bytes.get(1..1 + size).ok_or(CilError::TruncatedMethodHeader)?;
                Ok(Self {
                    max_stack: 8,
                    init_locals: false,
                    local_var_sig_tok: None,
                    code,
                    eh_clauses: Vec::new(),
                })
            }
            0x03 => {
                // Fat format: 12-byte header
                if bytes.len() < 12 {
                    return Err(CilError::TruncatedMethodHeader);
                }
                let flags = u16::from_le_bytes([bytes[0], bytes[1]]);
                let header_dwords = ((flags >> 12) & 0x0F) as usize;
                let header_bytes = header_dwords * 4;
                if header_bytes < 12 || bytes.len() < header_bytes {
                    return Err(CilError::TruncatedMethodHeader);
                }
                let max_stack = u16::from_le_bytes([bytes[2], bytes[3]]);
                let code_size =
                    u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize;
                let tok = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
                let local_var_sig_tok = if tok != 0 { Some(tok) } else { None };
                let code = bytes
                    .get(header_bytes..header_bytes + code_size)
                    .ok_or(CilError::TruncatedMethodHeader)?;
                let mut eh_clauses = Vec::new();
                if (flags & 0x0008) != 0 {
                    // CorILMethod_MoreSects: 4-byte aligned after code
                    let mut sect_off = (header_bytes + code_size + 3) & !3;
                    while sect_off + 4 <= bytes.len() {
                        let kind = bytes[sect_off];
                        if (kind & 0x3F) == 0x01 {
                            let is_fat = (kind & 0x40) != 0;
                            let data_size = if is_fat {
                                u32::from_le_bytes([
                                    kind,
                                    bytes[sect_off + 1],
                                    bytes[sect_off + 2],
                                    bytes[sect_off + 3],
                                ]) >> 8
                            } else {
                                bytes[sect_off + 1] as u32
                            } as usize;
                            let clause_start = sect_off + 4;
                            let clause_end = (sect_off + data_size).min(bytes.len());
                            if is_fat {
                                let mut c = clause_start;
                                while c + 24 <= clause_end {
                                    eh_clauses.push(ExceptionClause {
                                        flags: u32::from_le_bytes([bytes[c], bytes[c + 1], bytes[c + 2], bytes[c + 3]]),
                                        try_offset: u32::from_le_bytes([bytes[c + 4], bytes[c + 5], bytes[c + 6], bytes[c + 7]]),
                                        try_length: u32::from_le_bytes([bytes[c + 8], bytes[c + 9], bytes[c + 10], bytes[c + 11]]),
                                        handler_offset: u32::from_le_bytes([bytes[c + 12], bytes[c + 13], bytes[c + 14], bytes[c + 15]]),
                                        handler_length: u32::from_le_bytes([bytes[c + 16], bytes[c + 17], bytes[c + 18], bytes[c + 19]]),
                                        class_token_or_filter: u32::from_le_bytes([bytes[c + 20], bytes[c + 21], bytes[c + 22], bytes[c + 23]]),
                                    });
                                    c += 24;
                                }
                            } else {
                                let mut c = clause_start;
                                while c + 12 <= clause_end {
                                    eh_clauses.push(ExceptionClause {
                                        flags: u16::from_le_bytes([bytes[c], bytes[c + 1]]) as u32,
                                        try_offset: u16::from_le_bytes([bytes[c + 2], bytes[c + 3]]) as u32,
                                        try_length: bytes[c + 4] as u32,
                                        handler_offset: u16::from_le_bytes([bytes[c + 5], bytes[c + 6]]) as u32,
                                        handler_length: bytes[c + 7] as u32,
                                        class_token_or_filter: u32::from_le_bytes([bytes[c + 8], bytes[c + 9], bytes[c + 10], bytes[c + 11]]),
                                    });
                                    c += 12;
                                }
                            }
                        }
                        if (kind & 0x80) == 0 {
                            break;
                        }
                        let data_size = if (kind & 0x40) != 0 {
                            (u32::from_le_bytes([kind, bytes[sect_off + 1], bytes[sect_off + 2], bytes[sect_off + 3]]) >> 8) as usize
                        } else {
                            bytes[sect_off + 1] as usize
                        };
                        if data_size < 4 {
                            break;
                        }
                        sect_off = (sect_off + data_size + 3) & !3;
                    }
                }
                Ok(Self {
                    max_stack,
                    init_locals: (flags & 0x0010) != 0,
                    local_var_sig_tok,
                    code,
                    eh_clauses,
                })
            }
            _ => Err(CilError::TruncatedMethodHeader),
        }
    }
}

/// Well-known BCL method tokens recognized by the clean-room interpreter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntrinsicMethod {
    ConsoleWriteLineString,
    ConsoleWriteLineInt32,
    ConsoleWriteLineInt64,
    StringLength,
    StringChar,
    MessageBox(u8),
    Desktop(DesktopOp),
    Runtime(RuntimeOp),
    FileReadBytes, FileWriteBytes,
    FileExists, FileReadText, FileWriteText, FileAppendText,
    PathCombine, PathFile, PathExtension, PathStem,
    StringConcat,
    StringEqual,
    StringNotEqual,
    StringIsNullOrEmpty,
    StringStartsWith,
    StringRemove(u8),
    StringIndexOf(u8),
    Noop(u8),
    NoopRetNull(u8),
    NoopRetZero(u8),
}

#[derive(Debug, Clone)]
pub struct CilMethod {
    pub name: String,
    pub arg_count: u16,
    pub local_count: u16,
    pub code: Vec<u8>,
    pub eh_clauses: Vec<ExceptionClause>,
}

/// P/Invoke mapping flags ported from Mono `mono/metadata/tabledefs.h`
/// (`PINVOKE_ATTRIBUTE_*`, MIT License, Copyright (c) Microsoft / Novell / Xamarin).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PInvokeFlags(pub u16);

impl PInvokeFlags {
    pub const NO_MANGLE: u16 = 0x0001;
    pub const CHAR_SET_MASK: u16 = 0x0006;
    pub const CHAR_SET_NOT_SPEC: u16 = 0x0000;
    pub const CHAR_SET_ANSI: u16 = 0x0002;
    pub const CHAR_SET_UNICODE: u16 = 0x0004;
    pub const CHAR_SET_AUTO: u16 = 0x0006;
    pub const SUPPORTS_LAST_ERROR: u16 = 0x0040;
    pub const CALL_CONV_MASK: u16 = 0x0700;
    pub const CALL_CONV_WINAPI: u16 = 0x0100;
    pub const CALL_CONV_CDECL: u16 = 0x0200;
    pub const CALL_CONV_STDCALL: u16 = 0x0300;
    pub const CALL_CONV_THISCALL: u16 = 0x0400;
    pub const CALL_CONV_FASTCALL: u16 = 0x0500;

    #[inline]
    pub fn no_mangle(self) -> bool {
        (self.0 & Self::NO_MANGLE) != 0
    }

    #[inline]
    pub fn supports_last_error(self) -> bool {
        (self.0 & Self::SUPPORTS_LAST_ERROR) != 0
    }

    #[inline]
    pub fn char_set(self) -> u16 {
        self.0 & Self::CHAR_SET_MASK
    }

    #[inline]
    pub fn call_conv(self) -> u16 {
        self.0 & Self::CALL_CONV_MASK
    }
}

/// P/Invoke (`ImplMap` 0x1C + `ModuleRef` 0x1A) target descriptor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PInvokeInfo {
    pub flags: PInvokeFlags,
    pub import_name: String,
    pub module_name: String,
}

/// `AssemblyRef` (0x23) descriptor ported from Mono `mono/metadata/assembly.c`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssemblyRefInfo {
    pub major_version: u16,
    pub minor_version: u16,
    pub build_number: u16,
    pub revision_number: u16,
    pub flags: u32,
    pub name: String,
    pub culture: String,
}

/// `File` (0x26) descriptor ported from Mono `mono/metadata/metadata.c`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssemblyFileInfo {
    pub flags: u32,
    pub name: String,
    pub hash_value: Vec<u8>,
}

/// `ExportedType` (0x27) descriptor ported from Mono `mono/metadata/metadata.c`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportedTypeInfo {
    pub flags: u32,
    pub type_def_id: u32,
    pub name: String,
    pub namespace: String,
    pub implementation_token: u32,
}

/// `DeclSecurity` (0x0E) descriptor ported from Mono `mono/metadata/metadata.c`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeclSecurityInfo {
    pub action: u16,
    pub permission_set: Vec<u8>,
}

/// `ManifestResource` (0x28) descriptor ported from Mono `mono/metadata/metadata.c`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManifestResourceInfo {
    pub offset: u32,
    pub flags: u32,
    pub name: String,
    pub implementation_token: u32,
}

/// `MethodSpec` (0x2B) descriptor ported from Mono `mono/metadata/metadata.c`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MethodSpecInfo {
    pub method_token: u32,
    pub instantiation: Vec<u8>,
}

/// `CustomAttribute` (0x0C) descriptor ported from Mono `mono/metadata/reflection.c`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomAttributeInfo {
    pub ctor_token: u32,
    pub value: Vec<u8>,
}

/// `GenericParam` (0x2A) descriptor ported from Mono `mono/metadata/metadata.c`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GenericParamInfo {
    pub number: u16,
    pub flags: u16,
    pub name: String,
}

/// Metadata + IL container for executing ECMA-335 CIL methods on `CoreClrPal`.
#[derive(Debug, Default)]
pub struct CilAssembly {
    pub type_names:BTreeMap<u32,(String,String)>,
    pub static_ints:BTreeMap<u32,i32>,
    pub static_fields: BTreeMap<u32, CilValue>,
    pub callbacks:BTreeMap<u32,()>,
    pub public_methods:BTreeMap<(u32,String),Option<u32>>,
    pub array_types:BTreeMap<u32,u8>,
    pub user_strings: BTreeMap<u32, String>,
    pub intrinsics: BTreeMap<u32, IntrinsicMethod>,
    pub methods: BTreeMap<u32, CilMethod>,
    pub module_refs: BTreeMap<u32, String>,
    pub pinvoke_map: BTreeMap<u32, PInvokeInfo>,
    /// `InterfaceImpl` (0x09): TypeDef token -> implemented interface tokens (TypeDef/TypeRef/TypeSpec).
    pub interface_impls: BTreeMap<u32, Vec<u32>>,
    /// `MethodImpl` (0x19): (TypeDef token, MethodDeclaration token) -> MethodBody token.
    pub method_impls: BTreeMap<(u32, u32), u32>,
    /// `Constant` (0x0B): Parent token (Field/Param/Property) -> raw `#Blob` constant bytes.
    pub constants: BTreeMap<u32, Vec<u8>>,
    /// `FieldRVA` (0x1D): Field token (`0x0400_0000 | row`) -> initial data RVA.
    pub field_rvas: BTreeMap<u32, u32>,
    /// `GenericParam` (0x2A): Owner token (TypeDef/MethodDef) -> generic parameters.
    pub generic_params: BTreeMap<u32, Vec<GenericParamInfo>>,
    /// `GenericParamConstraint` (0x2C): GenericParam token (`0x2A00_0000 | row`) -> constraint tokens.
    pub generic_param_constraints: BTreeMap<u32, Vec<u32>>,
    /// `TypeSpec` (0x1B): TypeSpec token (`0x1B00_0000 | row`) -> raw `#Blob` signature bytes.
    pub type_specs: BTreeMap<u32, Vec<u8>>,
    /// `CustomAttribute` (0x0C): Parent token -> attached custom attributes.
    pub custom_attributes: BTreeMap<u32, Vec<CustomAttributeInfo>>,
    /// `StandAloneSig` (0x11): StandAloneSig token (`0x1100_0000 | row`) -> raw `#Blob` signature bytes.
    pub standalone_sigs: BTreeMap<u32, Vec<u8>>,
    /// `MethodSpec` (0x2B): MethodSpec token (`0x2B00_0000 | row`) -> generic method instantiation.
    pub method_specs: BTreeMap<u32, MethodSpecInfo>,
    /// `DeclSecurity` (0x0E): Parent token (TypeDef/MethodDef/Assembly) -> security declarations.
    pub decl_security: BTreeMap<u32, Vec<DeclSecurityInfo>>,
    /// `ManifestResource` (0x28): ManifestResource token (`0x2800_0000 | row`) -> embedded/linked resource.
    pub manifest_resources: BTreeMap<u32, ManifestResourceInfo>,
    /// `ExportedType` (0x27): ExportedType token (`0x2700_0000 | row`) -> forwarded/exported type.
    pub exported_types: BTreeMap<u32, ExportedTypeInfo>,
    /// `NestedClass` (0x29): Nested TypeDef token -> Enclosing TypeDef token.
    pub nested_classes: BTreeMap<u32, u32>,
    /// `AssemblyRef` (0x23): AssemblyRef token (`0x2300_0000 | row`) -> referenced assembly.
    pub assembly_refs: BTreeMap<u32, AssemblyRefInfo>,
    /// `File` (0x26): File token (`0x2600_0000 | row`) -> module/resource file.
    pub files: BTreeMap<u32, AssemblyFileInfo>,
}

impl CilAssembly {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_user_string(&mut self, token: u32, s: &str) {
        self.user_strings.insert(token, String::from(s));
    }

    pub fn register_intrinsic(&mut self, token: u32, intrinsic: IntrinsicMethod) {
        self.intrinsics.insert(token, intrinsic);
    }

    pub fn add_method(&mut self, token: u32, method: CilMethod) {
        self.methods.insert(token, method);
    }
}

/// Clean-room ECMA-335 CIL bytecode interpreter.
#[derive(Debug,Clone,Copy,PartialEq,Eq)]
pub enum DesktopOp { Form, Window, Application, TextBox, SetText, GetText, Controls, Attach, RunForms, RunWpf }
struct DesktopObject { kind:DesktopOp, text:String, child:Option<usize> }

#[path="clr_work.rs"]
mod work;
pub use work::{RuntimeOp,RuntimeValue};

pub struct CilInterpreter<'a> {
    pub clock:Option<fn()->u64>,
    pub sleep:Option<fn(u64)>,
    fields:BTreeMap<u32,i32>,
    static_values: BTreeMap<u32, CilValue>,
    pub last_fault: Option<(u32, usize, u8)>,
    jobs:Vec<work::Job>,
    machines:Vec<BTreeMap<u32,CilValue>>,
    objects:Vec<DesktopObject>,
    pub editor:Option<&'a dyn Fn(&str,&str)->Option<String>>,
    pub dialog:Option<&'a dyn Fn(&str,&str,u32)->Option<i32>>,
    pub write_file:Option<&'a dyn Fn(&str,&[u8],bool)->bool>,
    pub read_file:Option<&'a dyn Fn(&str,bool)->Option<Vec<u8>>>,
    pub pal: &'a mut CoreClrPal,
    pub assembly: &'a CilAssembly,
    array_budget:usize,
    pub max_steps: usize,
    pub max_depth: usize,
}

impl<'a> CilInterpreter<'a> {
    pub fn new(pal: &'a mut CoreClrPal, assembly: &'a CilAssembly) -> Self {
        Self {
            pal,
            assembly,
            clock:None,sleep:None,fields:assembly.static_ints.clone(),static_values:assembly.static_fields.clone(),last_fault:None,jobs:Vec::new(),machines:Vec::new(),
            dialog:None,editor:None,objects:Vec::new(),
            write_file:None,
            read_file:None,
            array_budget:32*1024*1024,
            max_steps: 2_000_000,
            max_depth: 64,
        }
    }

    fn check_awaiter(&self,token:u32)->Result<(),CilError>{
        if self.assembly.type_names.get(&token).is_some_and(|(ns,t)|ns=="System.Runtime.CompilerServices" && t=="TaskAwaiter"){Ok(())}
        else{Err(CilError::TypeMismatch)}
    }
    pub fn execute_method(
        &mut self,
        method_token: u32,
        args: &[CilValue],
    ) -> Result<Option<CilValue>, CilError> {
        let mut steps = 0usize;
        let result=self.exec_frame(method_token, args, 0, &mut steps)?;
        self.finish_threads(&mut steps)?;
        Ok(result)
    }

    fn exec_frame(
        &mut self,
        method_token: u32,
        args: &[CilValue],
        depth: usize,
        steps: &mut usize,
    ) -> Result<Option<CilValue>, CilError> {
        if depth >= self.max_depth {
            return Err(CilError::RecursionLimitExceeded);
        }
        let method = self
            .assembly
            .methods
            .get(&method_token)
            .ok_or(CilError::UnknownMethodToken(method_token))?;
        let code = &method.code;
        let mut locals = vec![CilValue::Int32(0); method.local_count as usize];
        let mut stack: Vec<CilValue> = Vec::new();
        let mut pc: usize = 0;

        while pc < code.len() {
            *steps += 1;
            if stack.len()>1024 || self.pal.stdout_lines().len()>1024 {return Err(CilError::ResourceLimit)}
            if *steps > self.max_steps {
                return Err(CilError::StepLimitExceeded);
            }

            if depth==0 && *steps%32==0 && !self.jobs.is_empty(){self.poll_worker(depth,steps)?}
            let op = code[pc];
            self.last_fault = Some((method_token, pc, op));
            pc += 1;

            match op {
                0x21=>{
                    let lo=read_u32(code,&mut pc)? as u64;
                    let hi=read_u32(code,&mut pc)? as u64;
                    stack.push(CilValue::Int64(((hi<<32)|lo) as i64));
                }
                0x22 => {
                    let bits = read_u32(code, &mut pc)?;
                    stack.push(CilValue::Int32(bits as i32));
                }
                0x23 => {
                    let lo = read_u32(code, &mut pc)? as u64;
                    let hi = read_u32(code, &mut pc)? as u64;
                    stack.push(CilValue::Int64(((hi << 32) | lo) as i64));
                }
                0x6a | 0x6e=>{
                    let n=match stack.pop(){
                        Some(CilValue::Int32(v)) if op==0x6e=>v as u32 as i64,
                        Some(CilValue::Int32(v))=>v as i64,
                        Some(CilValue::Int64(v))=>v,
                        _=>return Err(CilError::TypeMismatch)
                    };
                    stack.push(CilValue::Int64(n));
                }
                0x65 | 0x66 if matches!(stack.last(),Some(CilValue::Int64(_)))=>{
                    let Some(CilValue::Int64(n))=stack.pop() else{return Err(CilError::TypeMismatch)};
                    stack.push(CilValue::Int64(if op==0x65{n.wrapping_neg()}else{!n}));
                }
                0x58..=0x64 if stack.len()>=2 && matches!(stack[stack.len()-2],CilValue::Int64(_))=>{
                    let b=match stack.pop(){
                        Some(CilValue::Int64(v))=>v,
                        Some(CilValue::Int32(v)) if op>=0x62=>v as i64,
                        _=>return Err(CilError::TypeMismatch)
                    };
                    let Some(CilValue::Int64(a))=stack.pop() else{return Err(CilError::TypeMismatch)};
                    if (0x5b..=0x5e).contains(&op) && b==0{return Err(CilError::DivisionByZero)}
                    let value=match op{
                        0x58=>a.wrapping_add(b),0x59=>a.wrapping_sub(b),0x5a=>a.wrapping_mul(b),
                        0x5b=>a.checked_div(b).ok_or(CilError::ArithmeticOverflow)?,
                        0x5c=>((a as u64)/(b as u64)) as i64,0x5d=>a.wrapping_rem(b),
                        0x5e=>((a as u64)%(b as u64)) as i64,
                        0x5f=>a&b,0x60=>a|b,0x61=>a^b,
                        0x62=>a.wrapping_shl(b as u32),0x63=>a.wrapping_shr(b as u32),
                        _=>(a as u64).wrapping_shr(b as u32) as i64
                    };
                    stack.push(CilValue::Int64(value));
                }
                0x00 => {} // nop
                // ldarg.0 .. ldarg.3
                0x02..=0x05 => {
                    let idx = (op - 0x02) as usize;
                    let val = args.get(idx).ok_or(CilError::InvalidArgIndex(idx as u16))?;
                    stack.push(val.clone());
                }
                // ldloc.0 .. ldloc.3
                0x06..=0x09 => {
                    let idx = (op - 0x06) as usize;
                    let val = locals
                        .get(idx)
                        .ok_or(CilError::InvalidLocalIndex(idx as u16))?;
                    stack.push(val.clone());
                }
                // stloc.0 .. stloc.3
                0x0A..=0x0D => {
                    let idx = (op - 0x0A) as usize;
                    let val = stack.pop().ok_or(CilError::StackUnderflow)?;
                    let slot = locals
                        .get_mut(idx)
                        .ok_or(CilError::InvalidLocalIndex(idx as u16))?;
                    *slot = val;
                }
                // ldarg.s
                0x0E => {
                    let idx = read_u8(code, &mut pc)? as usize;
                    let val = args.get(idx).ok_or(CilError::InvalidArgIndex(idx as u16))?;
                    stack.push(val.clone());
                }
                // ldloc.s
                0x11 => {
                    let idx = read_u8(code, &mut pc)? as usize;
                    let val = locals
                        .get(idx)
                        .ok_or(CilError::InvalidLocalIndex(idx as u16))?;
                    stack.push(val.clone());
                }
                // stloc.s
                0x12 => {
                    let i=read_u8(code,&mut pc)? as usize;
                    let v=locals.get_mut(i).ok_or(CilError::InvalidLocalIndex(i as u16))?;
                    if code.get(pc..pc+2)==Some(&[0xfe,0x15][..]){
                        pc+=2;
                        let token=read_u32(code,&mut pc)?;
                        self.check_awaiter(token)?;
                        *v=CilValue::Null;
                        continue
                    }
                    if matches!(v,CilValue::Int32(0)|CilValue::Null){
                        if self.machines.len()>=1024{return Err(CilError::ResourceLimit)}
                        *v=CilValue::Runtime(RuntimeValue::Machine(self.machines.len()));
                        self.machines.push(BTreeMap::new());
                    }
                    stack.push(v.clone());
                }
                0x7b..=0x7d=>{
                    let token=read_u32(code,&mut pc)?;
                    if token>>24!=4{return Err(CilError::TypeMismatch)}
                    let value=if op==0x7d{Some(stack.pop().ok_or(CilError::StackUnderflow)?)}else{None};
                    match stack.pop() {
                        Some(CilValue::Runtime(RuntimeValue::Machine(id))) => {
                            if op==0x7c && code.get(pc..pc+2)==Some(&[0xfe,0x15][..]){
                                pc+=2;
                                self.check_awaiter(read_u32(code,&mut pc)?)?;
                                self.machines.get_mut(id).ok_or(CilError::TypeMismatch)?.remove(&token);
                                continue
                            }
                            let fields=self.machines.get_mut(id).ok_or(CilError::TypeMismatch)?;
                            if let Some(v)=value{
                                if fields.len()>=64 && !fields.contains_key(&token){return Err(CilError::ResourceLimit)}
                                if !matches!(v,CilValue::Int32(_)|CilValue::Int64(_)|CilValue::Runtime(_)|CilValue::Null){return Err(CilError::TypeMismatch)}
                                fields.insert(token,v);
                            }else{stack.push(fields.get(&token).ok_or(CilError::TypeMismatch)?.clone())}
                        }
                        Some(CilValue::Object(obj)) => {
                            let mut obj = obj.borrow_mut();
                            if let Some(v) = value {
                                obj.fields.insert(token, v);
                            } else {
                                stack.push(obj.fields.get(&token).cloned().unwrap_or(CilValue::Null));
                            }
                        }
                        _ => return Err(CilError::TypeMismatch),
                    }
                }
                0x13 => {
                    let idx = read_u8(code, &mut pc)? as usize;
                    let val = stack.pop().ok_or(CilError::StackUnderflow)?;
                    let slot = locals
                        .get_mut(idx)
                        .ok_or(CilError::InvalidLocalIndex(idx as u16))?;
                    *slot = val;
                }
                // ldc.i4.m1 .. ldc.i4.8
                0x15 => stack.push(CilValue::Int32(-1)),
                0x16..=0x1E => stack.push(CilValue::Int32((op - 0x16) as i32)),
                // ldc.i4.s
                0x1F => {
                    let v = read_u8(code, &mut pc)? as i8;
                    stack.push(CilValue::Int32(v as i32));
                }
                // ldc.i4
                0x20 => {
                    let v = read_i32(code, &mut pc)?;
                    stack.push(CilValue::Int32(v));
                }
                // dup
                0x25 => {
                    let top = stack.last().ok_or(CilError::StackUnderflow)?.clone();
                    stack.push(top);
                }
                // pop
                0x26 => {
                    stack.pop().ok_or(CilError::StackUnderflow)?;
                }
                0x8d => {
                    let token=read_u32(code,&mut pc)?;
                    let n=stack.pop().ok_or(CilError::StackUnderflow)?.as_i32()? as usize;
                    macro_rules! array {
                        ($kind:ident,$zero:expr)=>{{
                            let cost=n.checked_mul(core::mem::size_of_val(&$zero)).ok_or(CilError::ResourceLimit)?;
                            self.array_budget=self.array_budget.checked_sub(cost).ok_or(CilError::ResourceLimit)?;
                            let mut v=Vec::new();
                            v.try_reserve_exact(n).map_err(|_|CilError::ResourceLimit)?;
                            v.resize(n,$zero);
                            CilValue::$kind(alloc::rc::Rc::new(core::cell::RefCell::new(v)))
                        }};
                    }
                    if n>i32::MAX as usize{return Err(CilError::ResourceLimit)}
                    stack.push(match self.assembly.array_types.get(&token){
                        Some(5)=>array!(Bytes,0u8),
                        Some(8)=>array!(Integers,0i32),
                        _=>return Err(CilError::TypeMismatch)
                    });
                }
                0x8e => {
                    let len=match stack.pop(){
                        Some(CilValue::Arguments(a))=>a.len(),
                        Some(CilValue::Bytes(a))=>a.borrow().len(),
                        Some(CilValue::Integers(a))=>a.borrow().len(),
                        _=>return Err(CilError::TypeMismatch)
                    };
                    stack.push(CilValue::Int32(len as i32));
                }
                0xd2=>{
                    let n=stack.pop().ok_or(CilError::StackUnderflow)?.as_i32()?;
                    stack.push(CilValue::Int32(n as u8 as i32));
                }
                0x90 | 0x91 | 0x94 | 0x95 | 0x9c | 0x9e=>{
                    let store=matches!(op,0x9c|0x9e);
                    let value=if store {stack.pop().ok_or(CilError::StackUnderflow)?.as_i32()?}else{0};
                    let i=stack.pop().ok_or(CilError::StackUnderflow)?.as_i32()? as usize;
                    match stack.pop(){
                        Some(CilValue::Bytes(a)) if matches!(op,0x90|0x91|0x9c)=>{
                            let mut data=a.borrow_mut();
                            let cell=data.get_mut(i).ok_or(CilError::IndexOutOfRange)?;
                            if store {*cell=value as u8}else{stack.push(CilValue::Int32(if op==0x90{*cell as i8 as i32}else{*cell as i32}))}
                        }
                        Some(CilValue::Integers(a)) if matches!(op,0x94|0x95|0x9e)=>{
                            let mut data=a.borrow_mut();
                            let cell=data.get_mut(i).ok_or(CilError::IndexOutOfRange)?;
                            if store {*cell=value}else{stack.push(CilValue::Int32(*cell))}
                        }
                        _=>return Err(CilError::TypeMismatch)
                    }
                }
                0x9a => {
                    let i=stack.pop().ok_or(CilError::StackUnderflow)?.as_i32()?;
                    let Some(CilValue::Arguments(args))=stack.pop() else{return Err(CilError::TypeMismatch)};
                    stack.push(CilValue::String(args.get(i as usize).ok_or(CilError::IndexOutOfRange)?.clone()));
                }
                0x69 => {
                    let n=stack.pop().ok_or(CilError::StackUnderflow)?.as_i32()?;
                    stack.push(CilValue::Int32(n));
                }
                0x14 => stack.push(CilValue::Null),
                // call and the supported instance calls on sealed System.String
                0xd0 => {
                    let token=read_u32(code,&mut pc)?;
                    if !self.assembly.type_names.contains_key(&token){return Err(CilError::TypeMismatch)}
                    stack.push(CilValue::Runtime(RuntimeValue::Handle(token)));
                }
                0x7a => {
                    let exc = stack.pop().unwrap_or(CilValue::Null);
                    let throw_pc = (pc - 1) as u32;
                    if let Some(clause) = method.eh_clauses.iter().find(|c| {
                        c.flags == 0
                            && throw_pc >= c.try_offset
                            && throw_pc < c.try_offset.saturating_add(c.try_length)
                    }) {
                        stack.clear();
                        stack.push(exc);
                        pc = clause.handler_offset as usize;
                    } else {
                        return Err(CilError::UnhandledException);
                    }
                }
                0xdc => {
                    return Ok(None);
                }
                0x74 | 0x75 => {
                    let _token = read_u32(code, &mut pc)?;
                    if stack.is_empty() {
                        return Err(CilError::StackUnderflow);
                    }
                }
                0x7e | 0x7f | 0x80 => {
                    let token = read_u32(code, &mut pc)?;
                    if let Some(slot) = self.static_values.get_mut(&token) {
                        if op == 0x7e || op == 0x7f {
                            stack.push(slot.clone());
                        } else {
                            *slot = stack.pop().ok_or(CilError::StackUnderflow)?;
                        }
                    } else {
                        let slot = self.fields.get_mut(&token).ok_or(CilError::TypeMismatch)?;
                        if op == 0x7e || op == 0x7f {
                            stack.push(CilValue::Int32(*slot));
                        } else if let Some(CilValue::Int32(v)) = stack.pop() {
                            *slot = v;
                        } else {
                            return Err(CilError::TypeMismatch);
                        }
                    }
                }
                0x28 | 0x6f | 0x73 => {
                    let token = read_u32(code, &mut pc)?;
                    if let Some(intr) = self.assembly.intrinsics.get(&token) {
                        if let IntrinsicMethod::Runtime(action)=intr {
                            self.invoke_runtime(*action,op,&mut stack,depth,steps)?;
                            continue;
                        }
                        if op == 0x73 {
                            if let IntrinsicMethod::Noop(argc) = intr {
                                for _ in 0..argc.saturating_sub(1) {
                                    let _ = stack.pop().ok_or(CilError::StackUnderflow)?;
                                }
                                stack.push(CilValue::Object(alloc::rc::Rc::new(
                                    core::cell::RefCell::new(ManagedObject {
                                        type_token: token,
                                        fields: BTreeMap::new(),
                                    }),
                                )));
                                continue;
                            }
                            if !matches!(
                                intr,
                                IntrinsicMethod::Desktop(
                                    DesktopOp::Form
                                        | DesktopOp::Window
                                        | DesktopOp::Application
                                        | DesktopOp::TextBox
                                )
                            ) {
                                return Err(CilError::TypeMismatch);
                            }
                        } else if matches!(
                            intr,
                            IntrinsicMethod::Desktop(
                                DesktopOp::Form
                                    | DesktopOp::Window
                                    | DesktopOp::Application
                                    | DesktopOp::TextBox
                            )
                        ) {
                            return Err(CilError::TypeMismatch);
                        }
                        match intr {
                            IntrinsicMethod::StringLength | IntrinsicMethod::StringChar => {
                                let index=if matches!(intr,IntrinsicMethod::StringChar){
                                    Some(stack.pop().ok_or(CilError::StackUnderflow)?.as_i32()? as usize)
                                }else{None};
                                match stack.pop() {
                                    Some(CilValue::String(value)) => {
                                        let n = match index {
                                            None => value.encode_utf16().count() as i32,
                                            Some(i) => value.encode_utf16().nth(i).ok_or(CilError::IndexOutOfRange)? as i32,
                                        };
                                        stack.push(CilValue::Int32(n));
                                    }
                                    Some(CilValue::Null) if index.is_none() => {
                                        stack.push(CilValue::Int32(0));
                                    }
                                    _ => return Err(CilError::TypeMismatch),
                                }
                            }
                            IntrinsicMethod::StringEqual | IntrinsicMethod::StringNotEqual => {
                                let mut take = || match stack.pop() {
                                    Some(v @ (CilValue::String(_) | CilValue::Null)) => Ok(v),
                                    _ => Err(CilError::TypeMismatch),
                                };
                                let right = take()?;
                                let equal = take()? == right;
                                let negate = matches!(intr, IntrinsicMethod::StringNotEqual);
                                stack.push(CilValue::Int32((equal ^ negate) as i32));
                            }
                            IntrinsicMethod::StringIsNullOrEmpty => {
                                let empty = match stack.pop() {
                                    Some(CilValue::Null) => true,
                                    Some(CilValue::String(s)) => s.is_empty(),
                                    _ => return Err(CilError::TypeMismatch),
                                };
                                stack.push(CilValue::Int32(empty as i32));
                            }
                            IntrinsicMethod::Runtime(_)=>return Err(CilError::TypeMismatch),
                            IntrinsicMethod::Desktop(action)=>{
                                use DesktopOp::*;
                                let object=|v:Option<CilValue>|match v {
                                    Some(CilValue::Desktop(i)) if i<self.objects.len()=>Ok(i),
                                    _=>Err(CilError::TypeMismatch),
                                };
                                match *action {
                                    kind @ (Form|Window|Application|TextBox)=>{
                                        if self.objects.len()>=1024{return Err(CilError::TypeMismatch)}
                                        stack.push(CilValue::Desktop(self.objects.len()));
                                        self.objects.push(DesktopObject{kind,text:String::new(),child:None});
                                    }
                                    SetText=>{
                                        let text=match stack.pop(){Some(CilValue::String(s)) if s.len()<=4096=>s,Some(CilValue::Null)=>String::new(),_=>return Err(CilError::TypeMismatch)};
                                        let id=object(stack.pop())?;
                                        self.objects[id].text=text;
                                    }
                                    GetText|Controls=>{
                                        let id=object(stack.pop())?;
                                        stack.push(if *action==Controls{CilValue::Desktop(id)}else{CilValue::String(self.objects[id].text.clone())});
                                    }
                                    Attach=>{
                                        let child=object(stack.pop())?;
                                        let id=object(stack.pop())?;
                                        if !matches!(self.objects[id].kind,Window|Form)||self.objects[child].kind!=TextBox||self.objects[id].child.is_some(){return Err(CilError::TypeMismatch)}
                                        self.objects[id].child=Some(child);
                                    }
                                    RunForms|RunWpf=>{
                                        let id=object(stack.pop())?;
                                        let wpf=*action==RunWpf;
                                        if self.objects[id].kind!=(if wpf{Window}else{Form}) || (wpf && self.objects[object(stack.pop())?].kind!=Application){return Err(CilError::TypeMismatch)}
                                        let child=self.objects[id].child.ok_or(CilError::TypeMismatch)?;
                                        let edited=self.editor.and_then(|f|f(&self.objects[id].text,&self.objects[child].text)).ok_or(CilError::DialogUnavailable)?;
                                        self.objects[child].text=edited;
                                        if wpf{stack.push(CilValue::Int32(0))}
                                    }
                                }
                            }
                            IntrinsicMethod::MessageBox(argc)=>{
                                let argc=*argc;
                                let kind=if argc==3 {stack.pop().ok_or(CilError::StackUnderflow)?.as_i32()? as u32}else{0};
                                if !matches!(kind,0|1|3|4){return Err(CilError::TypeMismatch)}
                                let mut string=||match stack.pop(){
                                    Some(CilValue::String(v))=>Ok(v),
                                    Some(CilValue::Null)=>Ok(String::new()),
                                    _=>Err(CilError::TypeMismatch),
                                };
                                let title=if argc>=2 {string()?}else{String::new()};
                                let text=string()?;
                                let result=self.dialog.and_then(|show|show(&text,&title,kind)).ok_or(CilError::DialogUnavailable)?;
                                stack.push(CilValue::Int32(result));
                            }
                            IntrinsicMethod::FileReadBytes=>{
                                let Some(CilValue::String(path))=stack.pop() else{return Err(CilError::TypeMismatch)};
                                let data=self.read_file.and_then(|open|open(&path,true)).ok_or(CilError::FileReadFailed)?;
                                stack.push(CilValue::Bytes(alloc::rc::Rc::new(core::cell::RefCell::new(data))));
                            }
                            IntrinsicMethod::FileWriteBytes=>{
                                let Some(CilValue::Bytes(data))=stack.pop() else{return Err(CilError::TypeMismatch)};
                                let Some(CilValue::String(path))=stack.pop() else{return Err(CilError::TypeMismatch)};
                                if !self.write_file.is_some_and(|write|write(&path,&data.borrow(),false)){
                                    return Err(CilError::FileWriteFailed)
                                }
                            }
                            IntrinsicMethod::FileWriteText | IntrinsicMethod::FileAppendText=>{
                                let text=match stack.pop(){
                                    Some(CilValue::String(text))=>text,
                                    Some(CilValue::Null)=>String::new(),
                                    _=>return Err(CilError::TypeMismatch)
                                };
                                let Some(CilValue::String(path))=stack.pop() else{return Err(CilError::TypeMismatch)};
                                let append=matches!(intr,IntrinsicMethod::FileAppendText);
                                if !self.write_file.is_some_and(|write|write(&path,text.as_bytes(),append)){
                                    return Err(CilError::FileWriteFailed)
                                }
                            }
                            IntrinsicMethod::FileExists | IntrinsicMethod::FileReadText=>{
                                let read=matches!(intr,IntrinsicMethod::FileReadText);
                                let result=match stack.pop(){
                                    Some(CilValue::String(path))=>self.read_file.and_then(|open|open(&path,read)),
                                    Some(CilValue::Null) if !read=>None,
                                    _=>return Err(CilError::TypeMismatch)
                                };
                                stack.push(if read {CilValue::String(result.as_deref().and_then(decode_file_text).ok_or(CilError::FileReadFailed)?)}
                                    else{CilValue::Int32(result.is_some() as i32)});
                            }
                            IntrinsicMethod::PathCombine=>{
                                let Some(CilValue::String(child))=stack.pop() else{return Err(CilError::TypeMismatch)};
                                let Some(CilValue::String(mut base))=stack.pop() else{return Err(CilError::TypeMismatch)};
                                if base.is_empty() || child.starts_with(['/','\\']) || child.as_bytes().get(1)==Some(&b':'){
                                    base=child;
                                } else if !child.is_empty(){
                                    if !base.ends_with(['/','\\',':']){
                                        base.push(if base.starts_with('/') {'/'}else{'\\'});
                                    }
                                    base.push_str(&child);
                                }
                                stack.push(CilValue::String(base));
                            }
                            IntrinsicMethod::PathFile | IntrinsicMethod::PathExtension | IntrinsicMethod::PathStem=>{
                                let value=match stack.pop(){
                                    Some(CilValue::Null)=>CilValue::Null,
                                    Some(CilValue::String(path))=>{
                                        let file=path.rsplit(['/','\\',':']).next().unwrap_or("");
                                        let dot=file.rfind('.').unwrap_or(file.len());
                                        let part=match intr {
                                            IntrinsicMethod::PathStem=>&file[..dot],
                                            IntrinsicMethod::PathExtension if dot+1<file.len()=>&file[dot..],
                                            IntrinsicMethod::PathExtension=>"",
                                            _=>file,
                                        };
                                        CilValue::String(String::from(part))
                                    }
                                    _=>return Err(CilError::TypeMismatch)
                                };
                                stack.push(value);
                            }
                            IntrinsicMethod::StringConcat=>{
                                let mut take_string=||match stack.pop(){
                                    Some(CilValue::String(s))=>Ok(s),
                                    Some(CilValue::Null)=>Ok(String::new()),
                                    _=>Err(CilError::TypeMismatch)
                                };
                                let right=take_string()?;
                                let mut left=take_string()?;
                                if left.len().saturating_add(right.len())>65536{return Err(CilError::ResourceLimit)}
                                left.push_str(&right);
                                stack.push(CilValue::String(left));
                            }
                            IntrinsicMethod::ConsoleWriteLineString => {
                                let v = stack.pop().ok_or(CilError::StackUnderflow)?;
                                match v {
                                    CilValue::String(s) => self.pal.pal_console_write_line(&s),
                                    CilValue::Runtime(_)
                                    | CilValue::Desktop(_)
                                    | CilValue::Bytes(_)
                                    | CilValue::Integers(_)
                                    | CilValue::Array(_)
                                    | CilValue::Object(_)
                                    | CilValue::Arguments(_) => return Err(CilError::TypeMismatch),
                                    CilValue::Null => self.pal.pal_console_write_line(""),
                                    CilValue::Int32(n) => {
                                        self.pal.pal_console_write_line(&n.to_string())
                                    }
                                    CilValue::Int64(n) => {
                                        self.pal.pal_console_write_line(&n.to_string())
                                    }
                                }
                            }
                            IntrinsicMethod::ConsoleWriteLineInt64 => {
                                let Some(CilValue::Int64(v))=stack.pop() else{return Err(CilError::TypeMismatch)};
                                self.pal.pal_console_write_line(&v.to_string());
                            }
                            IntrinsicMethod::StringStartsWith => {
                                let prefix = match stack.pop() {
                                    Some(CilValue::String(s)) => s,
                                    Some(CilValue::Null) => String::new(),
                                    _ => return Err(CilError::TypeMismatch),
                                };
                                let target = match stack.pop() {
                                    Some(CilValue::String(s)) => s,
                                    Some(CilValue::Null) => String::new(),
                                    _ => return Err(CilError::TypeMismatch),
                                };
                                stack.push(CilValue::Int32(i32::from(target.starts_with(&prefix))));
                            }
                            IntrinsicMethod::StringRemove(pcount) => {
                                let count = if *pcount >= 2 {
                                    Some(stack.pop().ok_or(CilError::StackUnderflow)?.as_i32()? as usize)
                                } else {
                                    None
                                };
                                let start = stack.pop().ok_or(CilError::StackUnderflow)?.as_i32()? as usize;
                                let s = match stack.pop() {
                                    Some(CilValue::String(s)) => s,
                                    Some(CilValue::Null) => String::new(),
                                    _ => return Err(CilError::TypeMismatch),
                                };
                                let mut units: Vec<u16> = s.encode_utf16().collect();
                                if start <= units.len() {
                                    let end = count.map(|c| start.saturating_add(c).min(units.len())).unwrap_or(units.len());
                                    units.drain(start..end);
                                }
                                stack.push(CilValue::String(String::from_utf16_lossy(&units)));
                            }
                            IntrinsicMethod::StringIndexOf(pcount) => {
                                let mut start = 0usize;
                                if *pcount >= 2 {
                                    start = stack.pop().ok_or(CilError::StackUnderflow)?.as_i32()?.max(0) as usize;
                                }
                                let needle = stack.pop().ok_or(CilError::StackUnderflow)?;
                                let hay = match stack.pop() {
                                    Some(CilValue::String(s)) => s,
                                    Some(CilValue::Null) => String::new(),
                                    _ => return Err(CilError::TypeMismatch),
                                };
                                let hay_u16: Vec<u16> = hay.encode_utf16().collect();
                                let idx = if start >= hay_u16.len() {
                                    -1
                                } else {
                                    match needle {
                                        CilValue::Int32(ch) => hay_u16[start..]
                                            .iter()
                                            .position(|&u| u == ch as u16)
                                            .map(|p| (start + p) as i32)
                                            .unwrap_or(-1),
                                        CilValue::String(ns) => {
                                            let n_u16: Vec<u16> = ns.encode_utf16().collect();
                                            if n_u16.is_empty() {
                                                start as i32
                                            } else {
                                                hay_u16[start..]
                                                    .windows(n_u16.len())
                                                    .position(|w| w == n_u16.as_slice())
                                                    .map(|p| (start + p) as i32)
                                                    .unwrap_or(-1)
                                            }
                                        }
                                        _ => -1,
                                    }
                                };
                                stack.push(CilValue::Int32(idx));
                            }
                            IntrinsicMethod::Noop(argc) => {
                                for _ in 0..*argc {
                                    let _ = stack.pop().ok_or(CilError::StackUnderflow)?;
                                }
                            }
                            IntrinsicMethod::NoopRetNull(argc) => {
                                for _ in 0..*argc {
                                    let _ = stack.pop().ok_or(CilError::StackUnderflow)?;
                                }
                                stack.push(CilValue::Null);
                            }
                            IntrinsicMethod::NoopRetZero(argc) => {
                                for _ in 0..*argc {
                                    let _ = stack.pop().ok_or(CilError::StackUnderflow)?;
                                }
                                stack.push(CilValue::Int32(0));
                            }
                            IntrinsicMethod::ConsoleWriteLineInt32 => {
                                let v = stack.pop().ok_or(CilError::StackUnderflow)?.as_i32()?;
                                self.pal.pal_console_write_line(&format!("{v}"));
                            }
                        }
                    } else if let Some(callee) = self.assembly.methods.get(&token) {
                        if op == 0x73 {
                            let explicit_argc = (callee.arg_count as usize).saturating_sub(1);
                            if stack.len() < explicit_argc {
                                return Err(CilError::StackUnderflow);
                            }
                            let split = stack.len() - explicit_argc;
                            let obj = CilValue::Object(alloc::rc::Rc::new(core::cell::RefCell::new(
                                ManagedObject {
                                    type_token: 0,
                                    fields: BTreeMap::new(),
                                },
                            )));
                            let mut call_args = Vec::with_capacity(1 + explicit_argc);
                            call_args.push(obj.clone());
                            call_args.extend(stack.drain(split..));
                            let _ = self.exec_frame(token, &call_args, depth + 1, steps)?;
                            stack.push(obj);
                        } else {
                            let argc = callee.arg_count as usize;
                            if stack.len() < argc {
                                return Err(CilError::StackUnderflow);
                            }
                            let split = stack.len() - argc;
                            let call_args: Vec<CilValue> = stack.drain(split..).collect();
                            let call_pc = (pc - 5) as u32;
                            match self.exec_frame(token, &call_args, depth + 1, steps) {
                                Ok(Some(ret)) => stack.push(ret),
                                Ok(None) => {}
                                Err(CilError::UnhandledException) => {
                                    if let Some(clause) = method.eh_clauses.iter().find(|c| {
                                        c.flags == 0
                                            && call_pc >= c.try_offset
                                            && call_pc < c.try_offset.saturating_add(c.try_length)
                                    }) {
                                        stack.clear();
                                        stack.push(CilValue::Null);
                                        pc = clause.handler_offset as usize;
                                        continue;
                                    }
                                    return Err(CilError::UnhandledException);
                                }
                                Err(e) => return Err(e),
                            }
                        }
                    } else {
                        return Err(CilError::UnknownMethodToken(token));
                    }
                }
                // ret
                0x2A => {
                    return Ok(stack.pop());
                }
                // br.s
                0x2B | 0xde => {
                    if op == 0xde {
                        if method.eh_clauses.is_empty()
                            && !matches!(args.first(), Some(CilValue::Runtime(RuntimeValue::Machine(_))))
                        {
                            return Err(CilError::InvalidOpcode(op as u16));
                        }
                        stack.clear();
                    }
                    let off = read_u8(code, &mut pc)? as i8 as isize;
                    pc = branch_target(pc, off, code.len())?;
                }
                // brfalse.s
                0x2C => {
                    let off = read_u8(code, &mut pc)? as i8 as isize;
                    let v = stack.pop().ok_or(CilError::StackUnderflow)?;
                    if !v.is_truthy() {
                        pc = branch_target(pc, off, code.len())?;
                    }
                }
                // brtrue.s
                0x2D => {
                    let off = read_u8(code, &mut pc)? as i8 as isize;
                    let v = stack.pop().ok_or(CilError::StackUnderflow)?;
                    if v.is_truthy() {
                        pc = branch_target(pc, off, code.len())?;
                    }
                }
                // br
                0x38 | 0xdd => {
                    if op == 0xdd {
                        if method.eh_clauses.is_empty()
                            && !matches!(args.first(), Some(CilValue::Runtime(RuntimeValue::Machine(_))))
                        {
                            return Err(CilError::InvalidOpcode(op as u16));
                        }
                        stack.clear();
                    }
                    let off = read_i32(code, &mut pc)? as isize;
                    pc = branch_target(pc, off, code.len())?;
                }
                // brfalse
                0x39 => {
                    let off = read_i32(code, &mut pc)? as isize;
                    let v = stack.pop().ok_or(CilError::StackUnderflow)?;
                    if !v.is_truthy() {
                        pc = branch_target(pc, off, code.len())?;
                    }
                }
                // brtrue
                0x3A => {
                    let off = read_i32(code, &mut pc)? as isize;
                    let v = stack.pop().ok_or(CilError::StackUnderflow)?;
                    if v.is_truthy() {
                        pc = branch_target(pc, off, code.len())?;
                    }
                }
                // Short and long comparison branches, signed and unsigned int32.
                0x2e..=0x37 | 0x3b..=0x44 => {
                    let (kind,offset)=if op<0x38 {(op,read_u8(code,&mut pc)? as i8 as isize)}
                        else{(op-13,read_i32(code,&mut pc)? as isize)};
                    let rhs = stack.pop().ok_or(CilError::StackUnderflow)?;
                    let lhs = stack.pop().ok_or(CilError::StackUnderflow)?;
                    let take = match (&lhs, &rhs) {
                        (CilValue::Int64(a), CilValue::Int64(b)) => match kind {
                            0x2e => a == b, 0x2f => a >= b, 0x30 => a > b, 0x31 => a <= b, 0x32 => a < b, 0x33 => a != b,
                            0x34 => (*a as u64) >= (*b as u64), 0x35 => (*a as u64) > (*b as u64),
                            0x36 => (*a as u64) <= (*b as u64), _ => (*a as u64) < (*b as u64),
                        },
                        (CilValue::Int32(a), CilValue::Int32(b)) => {
                            let (a, b) = (*a as i64, *b as i64);
                            match kind {
                                0x2e => a == b, 0x2f => a >= b, 0x30 => a > b, 0x31 => a <= b, 0x32 => a < b, 0x33 => a != b,
                                0x34 => (a as u64) >= (b as u64), 0x35 => (a as u64) > (b as u64),
                                0x36 => (a as u64) <= (b as u64), _ => (a as u64) < (b as u64),
                            }
                        }
                        _ if kind == 0x2e => lhs == rhs,
                        _ if kind == 0x33 => lhs != rhs,
                        _ => return Err(CilError::TypeMismatch),
                    };
                    if take{pc=branch_target(pc,offset,code.len())?;}
                }
                // add
                0x45 => {
                    let count=read_u32(code,&mut pc)? as usize;
                    let index=stack.pop().ok_or(CilError::StackUnderflow)?.as_i32()? as usize;
                    if count>(code.len()-pc)/4 {return Err(CilError::InvalidBranchTarget)}
                    let end=pc+count*4;
                    if index<count {
                        let mut entry=pc+index*4;
                        let delta=read_i32(code,&mut entry)? as isize;
                        pc=branch_target(end,delta,code.len())?;
                    }else{pc=end}
                }
                0x5c..=0x64 => {
                    let b=stack.pop().ok_or(CilError::StackUnderflow)?.as_i32()?;
                    let a=stack.pop().ok_or(CilError::StackUnderflow)?.as_i32()?;
                    if op<=0x5e && b==0{return Err(CilError::DivisionByZero)}
                    let n=match op {
                        0x5c=>((a as u32)/(b as u32)) as i32,
                        0x5d=>a.wrapping_rem(b),
                        0x5e=>((a as u32)%(b as u32)) as i32,
                        0x5f=>a&b,0x60=>a|b,0x61=>a^b,
                        0x62=>a.wrapping_shl(b as u32),
                        0x63=>a.wrapping_shr(b as u32),
                        _=>(a as u32).wrapping_shr(b as u32) as i32,
                    };
                    stack.push(CilValue::Int32(n));
                }
                0x65 | 0x66=>{
                    let n=stack.pop().ok_or(CilError::StackUnderflow)?.as_i32()?;
                    stack.push(CilValue::Int32(if op==0x65 {n.wrapping_neg()}else{!n}));
                }
                0x58 => {
                    let b = stack.pop().ok_or(CilError::StackUnderflow)?.as_i32()?;
                    let a = stack.pop().ok_or(CilError::StackUnderflow)?.as_i32()?;
                    stack.push(CilValue::Int32(a.wrapping_add(b)));
                }
                // sub
                0x59 => {
                    let b = stack.pop().ok_or(CilError::StackUnderflow)?.as_i32()?;
                    let a = stack.pop().ok_or(CilError::StackUnderflow)?.as_i32()?;
                    stack.push(CilValue::Int32(a.wrapping_sub(b)));
                }
                // mul
                0x5A => {
                    let b = stack.pop().ok_or(CilError::StackUnderflow)?.as_i32()?;
                    let a = stack.pop().ok_or(CilError::StackUnderflow)?.as_i32()?;
                    stack.push(CilValue::Int32(a.wrapping_mul(b)));
                }
                // div
                0x5B => {
                    let b = stack.pop().ok_or(CilError::StackUnderflow)?.as_i32()?;
                    let a = stack.pop().ok_or(CilError::StackUnderflow)?.as_i32()?;
                    if b == 0 {
                        return Err(CilError::DivisionByZero);
                    }
                    stack.push(CilValue::Int32(a.checked_div(b).ok_or(CilError::ArithmeticOverflow)?));
                }
                // ldstr
                0x72 => {
                    let token = read_u32(code, &mut pc)?;
                    let s = self
                        .assembly
                        .user_strings
                        .get(&token)
                        .ok_or(CilError::UnknownStringToken(token))?;
                    stack.push(CilValue::String(s.clone()));
                }
                // Two-byte 0xFE prefix (ceq, cgt, clt)
                0xFE => {
                    let op2 = read_u8(code, &mut pc)?;
                    if op2==6 {
                        let token=read_u32(code,&mut pc)?;
                        if !self.assembly.callbacks.contains_key(&token) && !self.assembly.methods.contains_key(&token){return Err(CilError::UnknownMethodToken(token))}
                        stack.push(CilValue::Runtime(RuntimeValue::Pointer(token)));
                        continue
                    }
                    let rhs = stack.pop().ok_or(CilError::StackUnderflow)?;
                    let lhs = stack.pop().ok_or(CilError::StackUnderflow)?;
                    let res = match (&lhs, &rhs) {
                        (CilValue::Int64(a), CilValue::Int64(b)) => match op2 {
                            0x01 => i32::from(a == b),
                            0x02 => i32::from(a > b),
                            0x03 => i32::from((*a as u64) > (*b as u64)),
                            0x04 => i32::from(a < b),
                            0x05 => i32::from((*a as u64) < (*b as u64)),
                            _ => return Err(CilError::InvalidOpcode(0xFE00 | (op2 as u16))),
                        },
                        (CilValue::Int32(a), CilValue::Int32(b)) => {
                            let (a, b) = (*a as i64, *b as i64);
                            match op2 {
                                0x01 => i32::from(a == b),
                                0x02 => i32::from(a > b),
                                0x03 => i32::from((a as u64) > (b as u64)),
                                0x04 => i32::from(a < b),
                                0x05 => i32::from((a as u64) < (b as u64)),
                                _ => return Err(CilError::InvalidOpcode(0xFE00 | (op2 as u16))),
                            }
                        }
                        _ if op2 == 0x01 => i32::from(lhs == rhs),
                        _ if op2 == 0x03 => i32::from(lhs != rhs),
                        _ => return Err(CilError::TypeMismatch),
                    };
                    stack.push(CilValue::Int32(res));
                }
                other => return Err(CilError::InvalidOpcode(other as u16)),
            }
        }

        Ok(stack.pop())
    }
}

#[inline]
fn read_u8(code: &[u8], pc: &mut usize) -> Result<u8, CilError> {
    let b = *code.get(*pc).ok_or(CilError::TruncatedMethodHeader)?;
    *pc += 1;
    Ok(b)
}

#[inline]
fn read_u32(code: &[u8], pc: &mut usize) -> Result<u32, CilError> {
    let s = code.get(*pc..*pc + 4).ok_or(CilError::TruncatedMethodHeader)?;
    *pc += 4;
    Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

#[inline]
fn read_i32(code: &[u8], pc: &mut usize) -> Result<i32, CilError> {
    Ok(read_u32(code, pc)? as i32)
}

#[inline]
fn branch_target(pc: usize, offset: isize, len: usize) -> Result<usize, CilError> {
    let target = (pc as isize).checked_add(offset).ok_or(CilError::InvalidBranchTarget)?;
    if target < 0 || (target as usize) >= len {
        return Err(CilError::InvalidBranchTarget);
    }
    Ok(target as usize)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pal_memory_threads_sync_and_file_io() {
        let mut pal = CoreClrPal::new();
        let h = pal.pal_alloc(64).expect("pal_alloc");
        pal.pal_mem_mut(h).unwrap()[0..4].copy_from_slice(b"HKOS");
        assert_eq!(&pal.pal_mem(h).unwrap()[0..4], b"HKOS");
        assert_eq!(pal.mem_stats().active_allocations, 1);
        pal.pal_free(h).expect("pal_free");
        assert_eq!(pal.mem_stats().active_allocations, 0);

        let tid = pal.pal_create_thread("gc-worker");
        assert_eq!(pal.pal_join_thread(tid), Err(PalError::WouldBlock));
        pal.pal_complete_thread(tid, 42).unwrap();
        assert_eq!(pal.pal_join_thread(tid), Ok(42));

        let mutex = PalMutex::new();
        assert!(mutex.try_lock(1));
        assert!(!mutex.try_lock(2));
        assert_eq!(mutex.unlock(2), Err(PalError::PermissionDenied));
        mutex.unlock(1).unwrap();

        let ev = PalEvent::new(false, false);
        assert!(!ev.wait_poll());
        ev.set();
        assert!(ev.wait_poll());
        assert!(!ev.wait_poll()); // auto-reset cleared it

        let sem = PalSemaphore::new(1, 2);
        assert!(sem.try_wait());
        assert!(!sem.try_wait());
        sem.release(2).unwrap();
        assert_eq!(sem.current_count(), 2);

        let fd = pal.pal_open_file("/tmp/clr.txt", PalOpenFlags::CREATE_RW).unwrap();
        assert_eq!(pal.pal_write_file(fd, b"coreclr-pal").unwrap(), 11);
        pal.pal_close_file(fd).unwrap();

        let fd2 = pal.pal_open_file("/tmp/clr.txt", PalOpenFlags::READ_ONLY).unwrap();
        let mut buf = [0u8; 16];
        let n = pal.pal_read_file(fd2, &mut buf).unwrap();
        assert_eq!(&buf[..n], b"coreclr-pal");
        pal.pal_close_file(fd2).unwrap();
    }

    #[test]
    fn cil_interpreter_executes_arithmetic_locals_branches_and_console_writeline() {
        let mut pal = CoreClrPal::new();
        let mut asm = CilAssembly::new();
        const TOK_STR_HELLO: u32 = 0x7000_0001;
        const TOK_WRITELINE_STR: u32 = 0x0A00_0001;
        const TOK_WRITELINE_I32: u32 = 0x0A00_0002;
        const TOK_MAIN: u32 = 0x0600_0001;

        asm.add_user_string(TOK_STR_HELLO, "Hello from HKOS CoreCLR!");
        asm.register_intrinsic(TOK_WRITELINE_STR, IntrinsicMethod::ConsoleWriteLineString);
        asm.register_intrinsic(TOK_WRITELINE_I32, IntrinsicMethod::ConsoleWriteLineInt32);

        // Compute sum = 1..=arg0 in a loop, print greeting + sum, return sum.
        // locals: 0 = sum, 1 = i
        let mut code = Vec::new();
        code.push(0x00); // nop
        code.push(0x16); // ldc.i4.0
        code.push(0x0A); // stloc.0 (sum = 0)
        code.push(0x17); // ldc.i4.1
        code.push(0x0B); // stloc.1 (i = 1)
        let loop_head = code.len();
        code.push(0x07); // ldloc.1 (i)
        code.push(0x02); // ldarg.0 (n)
        code.extend_from_slice(&[0xFE, 0x02]); // cgt (i > n)
        code.push(0x2D); // brtrue.s -> exit
        let br_exit_patch = code.len();
        code.push(0x00); // placeholder offset
        // sum = sum + i
        code.push(0x06); // ldloc.0
        code.push(0x07); // ldloc.1
        code.push(0x58); // add
        code.push(0x0A); // stloc.0
        // i = i + 1
        code.push(0x07); // ldloc.1
        code.push(0x17); // ldc.i4.1
        code.push(0x58); // add
        code.push(0x0B); // stloc.1
        // br.s loop_head
        code.push(0x2B);
        let back_off = (loop_head as isize - (code.len() as isize + 1)) as i8;
        code.push(back_off as u8);

        let loop_exit = code.len();
        code[br_exit_patch] = (loop_exit as isize - (br_exit_patch as isize + 1)) as i8 as u8;

        // Console.WriteLine("Hello from HKOS CoreCLR!")
        code.push(0x72);
        code.extend_from_slice(&TOK_STR_HELLO.to_le_bytes());
        code.push(0x28);
        code.extend_from_slice(&TOK_WRITELINE_STR.to_le_bytes());
        // Console.WriteLine(sum)
        code.push(0x06); // ldloc.0
        code.push(0x28);
        code.extend_from_slice(&TOK_WRITELINE_I32.to_le_bytes());
        // return sum
        code.push(0x06);
        code.push(0x2A);

        asm.add_method(
            TOK_MAIN,
            CilMethod {
                name: String::from("Main"),
                arg_count: 1,
                local_count: 2,
                code,
                eh_clauses: Vec::new(),
            },
        );

        let mut interp = CilInterpreter::new(&mut pal, &asm);
        let ret = interp
            .execute_method(TOK_MAIN, &[CilValue::Int32(10)])
            .expect("CIL execution");
        assert_eq!(ret, Some(CilValue::Int32(55)));
        assert_eq!(
            pal.stdout_lines(),
            &[
                String::from("Hello from HKOS CoreCLR!"),
                String::from("55")
            ]
        );
    }

    #[test]
    fn cil_tiny_method_header_and_math_ops_with_div_zero_guard() {
        // Tiny header: size = 6 bytes -> (6 << 2) | 0x02 = 0x1A
        // ldc.i4.s 20, ldc.i4.s 4, sub, ldc.i4.2, mul, ldc.i4.4, div, ret
        let raw = [0x26u8, 0x1F, 20, 0x1F, 4, 0x59, 0x18, 0x5A, 0x1A, 0x5B, 0x2A];
        // Note: 9 bytes -> (9 << 2) | 0x02 = 0x26
        let parsed = ParsedMethodHeader::parse(&raw).expect("tiny header");
        assert_eq!(parsed.max_stack, 8);
        assert_eq!(parsed.code.len(), 9);

        let mut pal = CoreClrPal::new();
        let mut asm = CilAssembly::new();
        asm.add_method(
            1,
            CilMethod {
                name: String::from("Math"),
                arg_count: 0,
                local_count: 0,
                code: parsed.code.to_vec(),
                eh_clauses: Vec::new(),
            },
        );
        // (20 - 4) * 2 / 4 = 8
        let res = CilInterpreter::new(&mut pal, &asm).execute_method(1, &[]);
        assert_eq!(res, Ok(Some(CilValue::Int32(8))));

        // Division by zero must return CilError::DivisionByZero
        asm.add_method(
            2,
            CilMethod {
                name: String::from("DivZero"),
                arg_count: 0,
                local_count: 0,
                code: vec![0x17, 0x16, 0x5B, 0x2A], // 1 / 0
                eh_clauses: Vec::new(),
            },
        );
        let err = CilInterpreter::new(&mut pal, &asm).execute_method(2, &[]);
        assert_eq!(err, Err(CilError::DivisionByZero));
    }
}

#[cfg(test)]
mod argument_tests {
    use super::*;
    fn run(code:&[u8])->Result<Option<CilValue>,CilError>{
        let mut pal=CoreClrPal::new();
        let mut asm=CilAssembly::new();
        asm.add_method(1,CilMethod{name:"Main".into(),arg_count:1,local_count:0,code:code.to_vec(),eh_clauses:Vec::new()});
        asm.array_types.insert(10,5);
        asm.array_types.insert(11,8);
        asm.register_intrinsic(2,IntrinsicMethod::StringLength);
        asm.register_intrinsic(3,IntrinsicMethod::StringChar);
        asm.register_intrinsic(4,IntrinsicMethod::StringEqual);
        asm.register_intrinsic(5,IntrinsicMethod::StringNotEqual);
        asm.register_intrinsic(6,IntrinsicMethod::StringIsNullOrEmpty);
        let args=CilValue::Arguments(vec![String::from("a🚀")].into());
        CilInterpreter::new(&mut pal,&asm).execute_method(1,&[args])
    }
    #[test]
    fn array_aliases_and_bounds(){
        for (token,load,store,n) in [(10,0x91,0x9c,255),(11,0x94,0x9e,-1)]{
            assert_eq!(run(&[0x17,0x8d,token,0,0,0,0x25,0x16,0x15,store,0x16,load,0x2a]),Ok(Some(CilValue::Int32(n))));
            assert_eq!(run(&[0x17,0x8d,token,0,0,0,0x15,load,0x2a]),Err(CilError::IndexOutOfRange));
        }
    }
    #[test]
    fn managed_args_and_utf16(){
        assert_eq!(run(&[2,0x8e,0x69,0x2a]),Ok(Some(CilValue::Int32(1))));
        assert_eq!(run(&[2,0x16,0x9a,0x6f,2,0,0,0,0x2a]),Ok(Some(CilValue::Int32(3))));
        assert_eq!(run(&[2,0x16,0x9a,0x17,0x6f,3,0,0,0,0x2a]),Ok(Some(CilValue::Int32(0xd83d))));
        assert_eq!(run(&[2,0x15,0x9a,0x2a]),Err(CilError::IndexOutOfRange));
    }
    #[test]
    fn string_comparison_and_null(){
        assert_eq!(run(&[2,0x16,0x9a,2,0x16,0x9a,0x28,4,0,0,0,0x2a]),Ok(Some(CilValue::Int32(1))));
        assert_eq!(run(&[2,0x16,0x9a,0x14,0x28,5,0,0,0,0x2a]),Ok(Some(CilValue::Int32(1))));
        assert_eq!(run(&[0x14,0x28,6,0,0,0,0x2a]),Ok(Some(CilValue::Int32(1))));
    }
    #[test]
    fn switch_and_integer_operations(){
        for (opcode,result) in [(0x63,-1),(0x64,i32::MAX),(0x61,-2),(0x5d,0)]{
            assert_eq!(run(&[0x15,0x17,opcode,0x2a]),Ok(Some(CilValue::Int32(result))));
        }
        assert_eq!(run(&[0x17,0x16,0x5e,0x2a]),Err(CilError::DivisionByZero));
        assert_eq!(run(&[0x16,0x45,1,0,0,0,2,0,0,0,0x16,0x2a,0x17,0x2a]),Ok(Some(CilValue::Int32(1))));
        assert_eq!(run(&[0x16,0x45,1,0,0,0]),Err(CilError::InvalidBranchTarget));
    }
    #[test]
    fn wide_integer_ops(){
        assert_eq!(run(&[0x15,0x6e,0x17,0x6a,0x58,0x2a]),Ok(Some(CilValue::Int64(1i64<<32))));
        assert_eq!(run(&[0x17,0x6a,0x1f,40,0x62,0x17,0x6a,0xfe,2,0x2a]),Ok(Some(CilValue::Int32(1))));
        assert_eq!(run(&[0x17,0x6a,0x16,0x6a,0x5b,0x2a]),Err(CilError::DivisionByZero));
    }
    #[test]
    fn signed_and_unsigned_branches(){
        assert_eq!(run(&[0x15,0x16,0x32,2,0x16,0x2a,0x17,0x2a]),Ok(Some(CilValue::Int32(1))));
        assert_eq!(run(&[0x15,0x16,0x44,2,0,0,0,0x16,0x2a,0x17,0x2a]),Ok(Some(CilValue::Int32(0))));
    }
}

/// Decode text files with the BOM detection used by File.ReadAllText.
pub fn decode_file_text(bytes:&[u8])->Option<String>{
    if bytes.starts_with(&[0xff,0xfe,0,0]) || bytes.starts_with(&[0,0,0xfe,0xff]){
        let mut words=bytes[4..].chunks_exact(4);
        let mut out=String::new();
        for word in &mut words {
            let raw=word.try_into().ok()?;
            let n=if bytes[0]==0xff {u32::from_le_bytes(raw)} else {u32::from_be_bytes(raw)};
            out.push(char::from_u32(n).unwrap_or(char::REPLACEMENT_CHARACTER));
        }
        if !words.remainder().is_empty(){out.push(char::REPLACEMENT_CHARACTER)}
        return Some(out)
    }
    if bytes.starts_with(&[0xfe,0xff]) || bytes.starts_with(&[0xff,0xfe]){
        let words=bytes[2..].chunks_exact(2).map(|w|if bytes[0]==0xff{
            u16::from_le_bytes([w[0],w[1]])
        }else{u16::from_be_bytes([w[0],w[1]])});
        let mut out:String=char::decode_utf16(words).map(|c|c.unwrap_or(char::REPLACEMENT_CHARACTER)).collect();
        if bytes.len()%2!=0{out.push(char::REPLACEMENT_CHARACTER)}
        return Some(out)
    }
    Some(String::from_utf8_lossy(bytes.strip_prefix(&[0xef,0xbb,0xbf]).unwrap_or(bytes)).into_owned())
}

#[test]
fn managed_text_encodings(){
    for bytes in [&[0xef,0xbb,0xbf,65][..],&[0xfe,0xff,0,65],&[0xff,0xfe,65,0],
        &[0,0,0xfe,0xff,0,0,0,65],&[0xff,0xfe,0,0,65,0,0,0]]{
        assert_eq!(decode_file_text(bytes).as_deref(),Some("A"));
    }
    assert_eq!(decode_file_text(&[0xff,0xfe,0x3d,0xd8,0x80,0xde]).as_deref(),Some("🚀"));
}
