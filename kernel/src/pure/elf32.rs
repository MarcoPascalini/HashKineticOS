// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Pure ELF32/i386 (EM_386) header/program-header parser and 32-bit initial user stack builder.
//! No `unsafe`, `no_std` + `alloc` compatible, checked 32-bit arithmetic throughout.
extern crate alloc;

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

pub const ELF_MAGIC: [u8; 4] = *b"\x7fELF";
pub const ELFCLASS32: u8 = 1;
pub const ELFDATA2LSB: u8 = 1;
pub const EV_CURRENT: u8 = 1;

pub const ET_EXEC: u16 = 2;
pub const ET_DYN: u16 = 3;
pub const EM_386: u16 = 3;

pub const PT_LOAD: u32 = 1;
pub const PT_DYNAMIC: u32 = 2;
pub const PT_INTERP: u32 = 3;
pub const PT_PHDR: u32 = 6;
pub const PT_TLS: u32 = 7;

pub const PF_X: u32 = 1;
pub const PF_W: u32 = 2;
pub const PF_R: u32 = 4;

pub const EHDR32_SIZE: usize = 52;
pub const PHDR32_SIZE: usize = 32;
pub const MAX_PHDRS: usize = 128;
pub const PAGE_SIZE: u32 = 4096;
pub const USER32_LIMIT: u32 = 0xc000_0000;

pub mod at32 {
    pub const NULL: u32 = 0;
    pub const PHDR: u32 = 3;
    pub const PHENT: u32 = 4;
    pub const PHNUM: u32 = 5;
    pub const PAGESZ: u32 = 6;
    pub const BASE: u32 = 7;
    pub const FLAGS: u32 = 8;
    pub const ENTRY: u32 = 9;
    pub const UID: u32 = 11;
    pub const EUID: u32 = 12;
    pub const GID: u32 = 13;
    pub const EGID: u32 = 14;
    pub const RANDOM: u32 = 25;
    pub const EXECFN: u32 = 31;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Elf32Error {
    TooShort,
    BadMagic,
    UnsupportedClass,
    UnsupportedEndian,
    UnsupportedVersion,
    UnsupportedType,
    UnsupportedMachine,
    BadHeaderSize,
    BadPhdrTable,
    SegmentOutOfBounds,
    SegmentOverflow,
    SegmentOverlap,
    WritableExecutable,
    UnalignedSegment,
    BadInterp,
    NoLoadSegments,
    EntryNotExecutable,
    InvalidStackBounds,
    StackOverflow,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Elf32Segment {
    pub offset: u32,
    pub vaddr: u32,
    pub filesz: u32,
    pub memsz: u32,
    pub flags: u32,
    pub align: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Elf32Image {
    pub etype: u16,
    pub entry: u32,
    pub phoff: u32,
    pub phentsize: u16,
    pub phnum: u16,
    pub phdr_vaddr: Option<u32>,
    pub interp: Option<String>,
    pub segments: Vec<Elf32Segment>,
    pub lo: u32,
    pub hi: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Auxv32 {
    pub a_type: u32,
    pub a_val: u32,
}

fn read_u16(b: &[u8], off: usize) -> Result<u16, Elf32Error> {
    let s = b.get(off..off + 2).ok_or(Elf32Error::TooShort)?;
    Ok(u16::from_le_bytes([s[0], s[1]]))
}

fn read_u32(b: &[u8], off: usize) -> Result<u32, Elf32Error> {
    let s = b.get(off..off + 4).ok_or(Elf32Error::TooShort)?;
    Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn page_down(v: u32) -> u32 {
    v & !(PAGE_SIZE - 1)
}

fn page_up(v: u32) -> Result<u32, Elf32Error> {
    v.checked_add(PAGE_SIZE - 1)
        .map(|x| x & !(PAGE_SIZE - 1))
        .ok_or(Elf32Error::SegmentOverflow)
}

/// Parse and validate an ELF32 little-endian i386 executable or shared object.
pub fn parse_elf32(data: &[u8]) -> Result<Elf32Image, Elf32Error> {
    if data.len() < EHDR32_SIZE {
        return Err(Elf32Error::TooShort);
    }
    if data[0..4] != ELF_MAGIC {
        return Err(Elf32Error::BadMagic);
    }
    if data[4] != ELFCLASS32 {
        return Err(Elf32Error::UnsupportedClass);
    }
    if data[5] != ELFDATA2LSB {
        return Err(Elf32Error::UnsupportedEndian);
    }
    if data[6] != EV_CURRENT {
        return Err(Elf32Error::UnsupportedVersion);
    }

    let etype = read_u16(data, 16)?;
    if etype != ET_EXEC && etype != ET_DYN {
        return Err(Elf32Error::UnsupportedType);
    }
    if read_u16(data, 18)? != EM_386 {
        return Err(Elf32Error::UnsupportedMachine);
    }
    if read_u32(data, 20)? != EV_CURRENT as u32 {
        return Err(Elf32Error::UnsupportedVersion);
    }

    let entry = read_u32(data, 24)?;
    let phoff = read_u32(data, 28)?;
    let ehsize = read_u16(data, 40)?;
    let phentsize = read_u16(data, 42)?;
    let phnum = read_u16(data, 44)?;

    if ehsize as usize != EHDR32_SIZE || phentsize as usize != PHDR32_SIZE {
        return Err(Elf32Error::BadHeaderSize);
    }
    let phnum_usize = phnum as usize;
    if phnum_usize == 0 || phnum_usize > MAX_PHDRS {
        return Err(Elf32Error::BadPhdrTable);
    }
    let table_bytes = phnum_usize
        .checked_mul(PHDR32_SIZE)
        .ok_or(Elf32Error::BadPhdrTable)?;
    let table_end = (phoff as usize)
        .checked_add(table_bytes)
        .ok_or(Elf32Error::BadPhdrTable)?;
    if table_end > data.len() {
        return Err(Elf32Error::BadPhdrTable);
    }

    let mut segments = Vec::new();
    let mut phdr_vaddr = None;
    let mut interp = None;
    let mut lo = u32::MAX;
    let mut hi = 0u32;

    for i in 0..phnum_usize {
        let o = (phoff as usize) + i * PHDR32_SIZE;
        let p_type = read_u32(data, o)?;
        let p_offset = read_u32(data, o + 4)?;
        let p_vaddr = read_u32(data, o + 8)?;
        let p_filesz = read_u32(data, o + 16)?;
        let p_memsz = read_u32(data, o + 20)?;
        let p_flags = read_u32(data, o + 24)?;
        let p_align = read_u32(data, o + 28)?;

        match p_type {
            PT_PHDR => phdr_vaddr = Some(p_vaddr),
            PT_INTERP => {
                let end = (p_offset as usize)
                    .checked_add(p_filesz as usize)
                    .ok_or(Elf32Error::BadInterp)?;
                let raw = data.get(p_offset as usize..end).ok_or(Elf32Error::BadInterp)?;
                let trimmed = raw.strip_suffix(&[0]).unwrap_or(raw);
                if trimmed.is_empty() || trimmed.contains(&0) {
                    return Err(Elf32Error::BadInterp);
                }
                let s = core::str::from_utf8(trimmed).map_err(|_| Elf32Error::BadInterp)?;
                interp = Some(String::from(s));
            }
            PT_LOAD => {
                if p_filesz > p_memsz {
                    return Err(Elf32Error::SegmentOutOfBounds);
                }
                if p_flags & (PF_W | PF_X) == (PF_W | PF_X) {
                    return Err(Elf32Error::WritableExecutable);
                }
                let file_end = (p_offset as usize)
                    .checked_add(p_filesz as usize)
                    .ok_or(Elf32Error::SegmentOverflow)?;
                if file_end > data.len() {
                    return Err(Elf32Error::SegmentOutOfBounds);
                }
                if p_offset % PAGE_SIZE != p_vaddr % PAGE_SIZE {
                    return Err(Elf32Error::UnalignedSegment);
                }
                if p_memsz == 0 {
                    continue;
                }
                let mem_end = p_vaddr
                    .checked_add(p_memsz)
                    .ok_or(Elf32Error::SegmentOverflow)?;
                let page_lo = page_down(p_vaddr);
                let page_hi = page_up(mem_end)?;
                if page_hi > USER32_LIMIT {
                    return Err(Elf32Error::SegmentOutOfBounds);
                }
                lo = lo.min(page_lo);
                hi = hi.max(page_hi);
                segments.push(Elf32Segment {
                    offset: p_offset,
                    vaddr: p_vaddr,
                    filesz: p_filesz,
                    memsz: p_memsz,
                    flags: p_flags,
                    align: p_align,
                });
            }
            _ => {}
        }
    }

    if segments.is_empty() {
        return Err(Elf32Error::NoLoadSegments);
    }
    segments.sort_by_key(|s| s.vaddr);
    for w in segments.windows(2) {
        let prev_end = page_up(
            w[0].vaddr
                .checked_add(w[0].memsz)
                .ok_or(Elf32Error::SegmentOverflow)?,
        )?;
        if prev_end > page_down(w[1].vaddr) {
            return Err(Elf32Error::SegmentOverlap);
        }
    }
    let entry_ok = segments.iter().any(|s| {
        s.flags & PF_X != 0
            && entry >= s.vaddr
            && s.vaddr.checked_add(s.memsz).is_some_and(|end| entry < end)
    });
    if !entry_ok {
        return Err(Elf32Error::EntryNotExecutable);
    }

    Ok(Elf32Image {
        etype,
        entry,
        phoff,
        phentsize,
        phnum,
        phdr_vaddr,
        interp,
        segments,
        lo,
        hi,
    })
}

/// Build an i386 initial user stack image `[sp..stack_top)` containing argc, argv, envp,
/// 32-bit auxv (with AT_RANDOM, AT_EXECFN, AT_NULL), and NUL-terminated string payloads.
/// The returned `sp` is 16-byte aligned and bounds-checked against `stack_top - stack_size`.
pub fn build_i386_stack(
    stack_top: u32,
    stack_size: u32,
    argv: &[&str],
    envp: &[&str],
    auxv: &[Auxv32],
    random: &[u8; 16],
    execfn: &str,
) -> Result<(Vec<u8>, u32), Elf32Error> {
    if stack_size < PAGE_SIZE || stack_top % 16 != 0 {
        return Err(Elf32Error::InvalidStackBounds);
    }
    let stack_base = stack_top
        .checked_sub(stack_size)
        .ok_or(Elf32Error::InvalidStackBounds)?;

    let mut payload: Vec<u8> = Vec::new();
    let mut cur_top = stack_top;

    let mut push_bytes = |bytes: &[u8]| -> Result<u32, Elf32Error> {
        let len = u32::try_from(bytes.len()).map_err(|_| Elf32Error::StackOverflow)?;
        let next = cur_top.checked_sub(len).ok_or(Elf32Error::StackOverflow)?;
        if next < stack_base {
            return Err(Elf32Error::StackOverflow);
        }
        cur_top = next;
        payload.splice(0..0, bytes.iter().copied());
        Ok(cur_top)
    };

    let push_cstr = |s: &str, push: &mut dyn FnMut(&[u8]) -> Result<u32, Elf32Error>| -> Result<u32, Elf32Error> {
        let mut buf = Vec::with_capacity(s.len().checked_add(1).ok_or(Elf32Error::StackOverflow)?);
        buf.extend_from_slice(s.as_bytes());
        buf.push(0);
        push(&buf)
    };

    let execfn_ptr = push_cstr(execfn, &mut push_bytes)?;
    let random_ptr = push_bytes(random)?;

    let mut env_ptrs = Vec::with_capacity(envp.len());
    for e in envp.iter().rev() {
        env_ptrs.push(push_cstr(e, &mut push_bytes)?);
    }
    env_ptrs.reverse();

    let mut arg_ptrs = Vec::with_capacity(argv.len());
    for a in argv.iter().rev() {
        arg_ptrs.push(push_cstr(a, &mut push_bytes)?);
    }
    arg_ptrs.reverse();

    let argc = u32::try_from(argv.len()).map_err(|_| Elf32Error::StackOverflow)?;
    let mut words: Vec<u32> = Vec::new();
    words.push(argc);
    words.extend_from_slice(&arg_ptrs);
    words.push(0);
    words.extend_from_slice(&env_ptrs);
    words.push(0);
    for entry in auxv {
        if entry.a_type != at32::NULL {
            words.push(entry.a_type);
            words.push(entry.a_val);
        }
    }
    words.push(at32::RANDOM);
    words.push(random_ptr);
    words.push(at32::EXECFN);
    words.push(execfn_ptr);
    words.push(at32::NULL);
    words.push(0);

    let words_bytes = u32::try_from(words.len())
        .ok()
        .and_then(|n| n.checked_mul(4))
        .ok_or(Elf32Error::StackOverflow)?;
    let sp = cur_top
        .checked_sub(words_bytes)
        .ok_or(Elf32Error::StackOverflow)?
        & !15u32;
    if sp < stack_base {
        return Err(Elf32Error::StackOverflow);
    }

    let total = (stack_top - sp) as usize;
    let mut out = vec![0u8; total];
    for (i, w) in words.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&w.to_le_bytes());
    }
    let payload_off = (cur_top - sp) as usize;
    out[payload_off..payload_off + payload.len()].copy_from_slice(&payload);
    Ok((out, sp))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_elf32(etype: u16, entry: u32, phdrs: &[(u32, u32, u32, u32, u32, u32)]) -> Vec<u8> {
        let mut buf = vec![0u8; 4096 * 2];
        buf[0..4].copy_from_slice(&ELF_MAGIC);
        buf[4] = ELFCLASS32;
        buf[5] = ELFDATA2LSB;
        buf[6] = EV_CURRENT;
        buf[16..18].copy_from_slice(&etype.to_le_bytes());
        buf[18..20].copy_from_slice(&EM_386.to_le_bytes());
        buf[20..24].copy_from_slice(&1u32.to_le_bytes());
        buf[24..28].copy_from_slice(&entry.to_le_bytes());
        buf[28..32].copy_from_slice(&(EHDR32_SIZE as u32).to_le_bytes());
        buf[40..42].copy_from_slice(&(EHDR32_SIZE as u16).to_le_bytes());
        buf[42..44].copy_from_slice(&(PHDR32_SIZE as u16).to_le_bytes());
        buf[44..46].copy_from_slice(&(phdrs.len() as u16).to_le_bytes());
        for (i, &(ty, off, va, fsz, msz, flags)) in phdrs.iter().enumerate() {
            let o = EHDR32_SIZE + i * PHDR32_SIZE;
            buf[o..o + 4].copy_from_slice(&ty.to_le_bytes());
            buf[o + 4..o + 8].copy_from_slice(&off.to_le_bytes());
            buf[o + 8..o + 12].copy_from_slice(&va.to_le_bytes());
            buf[o + 16..o + 20].copy_from_slice(&fsz.to_le_bytes());
            buf[o + 20..o + 24].copy_from_slice(&msz.to_le_bytes());
            buf[o + 24..o + 28].copy_from_slice(&flags.to_le_bytes());
            buf[o + 28..o + 32].copy_from_slice(&PAGE_SIZE.to_le_bytes());
        }
        buf
    }

    #[test]
    fn parses_valid_static_i386_elf() {
        let img = make_elf32(
            ET_EXEC,
            0x0804_8100,
            &[
                (PT_LOAD, 0, 0x0804_8000, 0x1000, 0x1000, PF_R | PF_X),
                (PT_LOAD, 0x1000, 0x0804_9000, 0x200, 0x1000, PF_R | PF_W),
            ],
        );
        let parsed = parse_elf32(&img).expect("valid elf32");
        assert_eq!(parsed.etype, ET_EXEC);
        assert_eq!(parsed.entry, 0x0804_8100);
        assert_eq!(parsed.segments.len(), 2);
        assert_eq!(parsed.lo, 0x0804_8000);
        assert_eq!(parsed.hi, 0x0804_a000);
    }

    #[test]
    fn rejects_wx_and_overlap_and_bad_entry() {
        let wx = make_elf32(
            ET_EXEC,
            0x0804_8000,
            &[(PT_LOAD, 0, 0x0804_8000, 0x100, 0x100, PF_R | PF_W | PF_X)],
        );
        assert_eq!(parse_elf32(&wx), Err(Elf32Error::WritableExecutable));

        let overlap = make_elf32(
            ET_EXEC,
            0x0804_8000,
            &[
                (PT_LOAD, 0, 0x0804_8000, 0x100, 0x100, PF_R | PF_X),
                (PT_LOAD, 0x200, 0x0804_8200, 0x100, 0x100, PF_R | PF_W),
            ],
        );
        assert_eq!(parse_elf32(&overlap), Err(Elf32Error::SegmentOverlap));

        let bad_entry = make_elf32(
            ET_EXEC,
            0x0804_9000,
            &[(PT_LOAD, 0, 0x0804_8000, 0x100, 0x100, PF_R | PF_X)],
        );
        assert_eq!(parse_elf32(&bad_entry), Err(Elf32Error::EntryNotExecutable));
    }

    #[test]
    fn builds_aligned_i386_stack_with_auxv() {
        let top = 0xbff0_0000u32;
        let rnd = [0x42u8; 16];
        let aux = [
            Auxv32 { a_type: at32::PAGESZ, a_val: 4096 },
            Auxv32 { a_type: at32::ENTRY, a_val: 0x0804_8100 },
        ];
        let (buf, sp) = build_i386_stack(
            top,
            64 * 1024,
            &["/bin/hello", "--flag"],
            &["HOME=/root"],
            &aux,
            &rnd,
            "/bin/hello",
        )
        .expect("stack");
        assert_eq!(sp % 16, 0);
        assert_eq!(buf.len(), (top - sp) as usize);

        let word = |idx: usize| u32::from_le_bytes(buf[idx * 4..idx * 4 + 4].try_into().unwrap());
        assert_eq!(word(0), 2); // argc
        let argv0 = word(1);
        let argv1 = word(2);
        assert_eq!(word(3), 0); // argv terminator
        let env0 = word(4);
        assert_eq!(word(5), 0); // envp terminator
        assert_eq!(word(6), at32::PAGESZ);
        assert_eq!(word(7), 4096);
        assert_eq!(word(8), at32::ENTRY);
        assert_eq!(word(9), 0x0804_8100);
        assert_eq!(word(10), at32::RANDOM);
        let rnd_ptr = word(11);
        assert_eq!(word(12), at32::EXECFN);
        assert_eq!(word(14), at32::NULL);

        let cstr = |ptr: u32| -> String {
            let off = (ptr - sp) as usize;
            let end = buf[off..].iter().position(|&b| b == 0).unwrap();
            String::from_utf8(buf[off..off + end].to_vec()).unwrap()
        };
        assert_eq!(cstr(argv0), "/bin/hello");
        assert_eq!(cstr(argv1), "--flag");
        assert_eq!(cstr(env0), "HOME=/root");
        let rnd_off = (rnd_ptr - sp) as usize;
        assert_eq!(&buf[rnd_off..rnd_off + 16], &rnd);
    }

    #[test]
    fn stack_builder_rejects_overflow() {
        let res = build_i386_stack(
            0xbff0_0000,
            PAGE_SIZE,
            &["a"; 2000],
            &[],
            &[],
            &[0; 16],
            "/bin/a",
        );
        assert_eq!(res, Err(Elf32Error::StackOverflow));
    }
}
