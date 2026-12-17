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
pub enum CilValue {
    Int32(i32),
    Int64(i64),
    String(String),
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
            Self::String(_) => true,
            Self::Null => false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CilError {
    TruncatedMethodHeader,
    InvalidOpcode(u16),
    StackUnderflow,
    InvalidLocalIndex(u16),
    InvalidArgIndex(u16),
    InvalidBranchTarget,
    DivisionByZero,
    TypeMismatch,
    UnknownStringToken(u32),
    UnknownMethodToken(u32),
    StepLimitExceeded,
    RecursionLimitExceeded,
}

/// Parsed ECMA-335 method body header + IL slice (II.25.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParsedMethodHeader<'a> {
    pub max_stack: u16,
    pub init_locals: bool,
    pub code: &'a [u8],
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
                    code,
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
                let code = bytes
                    .get(header_bytes..header_bytes + code_size)
                    .ok_or(CilError::TruncatedMethodHeader)?;
                Ok(Self {
                    max_stack,
                    init_locals: (flags & 0x0010) != 0,
                    code,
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
}

#[derive(Debug, Clone)]
pub struct CilMethod {
    pub name: String,
    pub arg_count: u16,
    pub local_count: u16,
    pub code: Vec<u8>,
}

/// Metadata + IL container for executing ECMA-335 CIL methods on `CoreClrPal`.
#[derive(Debug, Default)]
pub struct CilAssembly {
    pub user_strings: BTreeMap<u32, String>,
    pub intrinsics: BTreeMap<u32, IntrinsicMethod>,
    pub methods: BTreeMap<u32, CilMethod>,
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
pub struct CilInterpreter<'a> {
    pub pal: &'a mut CoreClrPal,
    pub assembly: &'a CilAssembly,
    pub max_steps: usize,
    pub max_depth: usize,
}

impl<'a> CilInterpreter<'a> {
    pub fn new(pal: &'a mut CoreClrPal, assembly: &'a CilAssembly) -> Self {
        Self {
            pal,
            assembly,
            max_steps: 100_000,
            max_depth: 64,
        }
    }

    pub fn execute_method(
        &mut self,
        method_token: u32,
        args: &[CilValue],
    ) -> Result<Option<CilValue>, CilError> {
        let mut steps = 0usize;
        self.exec_frame(method_token, args, 0, &mut steps)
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
            if *steps > self.max_steps {
                return Err(CilError::StepLimitExceeded);
            }

            let op = code[pc];
            pc += 1;

            match op {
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
                // call
                0x28 => {
                    let token = read_u32(code, &mut pc)?;
                    if let Some(intr) = self.assembly.intrinsics.get(&token) {
                        match intr {
                            IntrinsicMethod::ConsoleWriteLineString => {
                                let v = stack.pop().ok_or(CilError::StackUnderflow)?;
                                match v {
                                    CilValue::String(s) => self.pal.pal_console_write_line(&s),
                                    CilValue::Null => self.pal.pal_console_write_line(""),
                                    CilValue::Int32(n) => {
                                        self.pal.pal_console_write_line(&n.to_string())
                                    }
                                    CilValue::Int64(n) => {
                                        self.pal.pal_console_write_line(&n.to_string())
                                    }
                                }
                            }
                            IntrinsicMethod::ConsoleWriteLineInt32 => {
                                let v = stack.pop().ok_or(CilError::StackUnderflow)?.as_i32()?;
                                self.pal.pal_console_write_line(&format!("{v}"));
                            }
                        }
                    } else if let Some(callee) = self.assembly.methods.get(&token) {
                        let argc = callee.arg_count as usize;
                        if stack.len() < argc {
                            return Err(CilError::StackUnderflow);
                        }
                        let split = stack.len() - argc;
                        let call_args: Vec<CilValue> = stack.drain(split..).collect();
                        if let Some(ret) = self.exec_frame(token, &call_args, depth + 1, steps)? {
                            stack.push(ret);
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
                0x2B => {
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
                0x38 => {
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
                // add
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
                    stack.push(CilValue::Int32(a.wrapping_div(b)));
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
                    let b = stack.pop().ok_or(CilError::StackUnderflow)?.as_i32()?;
                    let a = stack.pop().ok_or(CilError::StackUnderflow)?.as_i32()?;
                    let res = match op2 {
                        0x01 => i32::from(a == b), // ceq
                        0x02 => i32::from(a > b),  // cgt
                        0x04 => i32::from(a < b),  // clt
                        _ => return Err(CilError::InvalidOpcode(0xFE00 | (op2 as u16))),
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
            },
        );
        let err = CilInterpreter::new(&mut pal, &asm).execute_method(2, &[]);
        assert_eq!(err, Err(CilError::DivisionByZero));
    }
}
