// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Windows PE32+ (x86-64) executable parsing for the HKOS Windows personality (no Wine):
//! headers, sections, imports and base relocations, all bounds-checked over untrusted bytes.
//! Pure and host-tested; the kernel maps what this returns (kernel/src/windows.rs).
use alloc::{string::String, vec::Vec};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PeError { NotPe, NotX64, NotPe32Plus, BadHeader, BadSection, BadImport, BadReloc, Dll }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PeBitness { Pe32, Pe32Plus }

pub const SCN_EXEC: u32 = 0x2000_0000; pub const SCN_READ: u32 = 0x4000_0000; pub const SCN_WRITE: u32 = 0x8000_0000;
pub const SUBSYSTEM_GUI: u16 = 2; pub const SUBSYSTEM_CONSOLE: u16 = 3;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section { pub name: String, pub rva: u32, pub vsize: u32, pub raw_off: u32, pub raw_size: u32, pub flags: u32 }
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Symbol { Name(String), Ordinal(u16) }
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Import { pub dll: String, pub symbol: Symbol, /// RVA of the IAT slot the loader fills.
    pub iat_rva: u32 }
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    pub image_base: u64, pub entry_rva: u32, pub size_of_image: u32, pub size_of_headers: u32, pub subsystem: u16,
    pub stack_reserve: u64, pub sections: Vec<Section>, pub imports: Vec<Import>, pub relocs: Vec<u32>, pub dynamic_base: bool,
}

fn u16_at(b: &[u8], o: usize) -> Option<u16> { Some(u16::from_le_bytes(b.get(o..o.checked_add(2)?)?.try_into().ok()?)) }
fn u32_at(b: &[u8], o: usize) -> Option<u32> { Some(u32::from_le_bytes(b.get(o..o.checked_add(4)?)?.try_into().ok()?)) }
fn u64_at(b: &[u8], o: usize) -> Option<u64> { Some(u64::from_le_bytes(b.get(o..o.checked_add(8)?)?.try_into().ok()?)) }

/// File offset of an RVA inside a section's raw data (or the headers).
pub fn rva_to_off(img: &Image, rva: u32) -> Option<usize> {
    if rva < img.size_of_headers { return Some(rva as usize); }
    let s = img.sections.iter().find(|s| rva >= s.rva && (rva as u64) < s.rva as u64 + s.vsize.max(s.raw_size) as u64)?;
    let d = rva - s.rva; if d >= s.raw_size { return None; }
    Some(s.raw_off.checked_add(d)? as usize)
}
/// Require the entire range to reside in one file-backed section or headers.
fn raw_range(img: &Image, rva: u32, len: u32) -> Option<usize> {
    let end = rva.checked_add(len)?;
    if rva < img.size_of_headers { return (end <= img.size_of_headers).then_some(rva as usize); }
    let section = img.sections.iter().find(|s| rva >= s.rva && end <= s.rva.checked_add(s.raw_size).unwrap_or(0))?;
    Some(section.raw_off.checked_add(rva - section.rva)? as usize)
}
fn cstr(b: &[u8], off: usize, max: usize) -> Option<String> {
    let s = b.get(off..)?; let n = s.iter().take(max).position(|&c| c == 0)?;
    core::str::from_utf8(&s[..n]).ok().map(String::from)
}

/// Import strings must terminate within their own file-backed RVA range.
fn raw_cstr(b: &[u8], img: &Image, rva: u32, max: usize) -> Option<String> {
    let end = if rva < img.size_of_headers { img.size_of_headers } else {
        img.sections.iter().find_map(|s| {
            let end = s.rva.checked_add(s.raw_size)?;
            (rva >= s.rva && rva < end).then_some(end)
        })?
    };
    let len = max.min((end - rva) as usize);
    let off = raw_range(img, rva, len as u32)?;
    cstr(b.get(off..off.checked_add(len)?)?, 0, len)
}

/// Detect whether a PE image is 32-bit PE32 (i386, magic 0x010b) or 64-bit PE32+ (x86-64, magic 0x020b).
pub fn detect_bitness(b: &[u8]) -> Result<PeBitness, PeError> {
    if b.len() < 0x40 || &b[..2] != b"MZ" { return Err(PeError::NotPe); }
    let pe = u32_at(b, 0x3c).ok_or(PeError::NotPe)? as usize;
    if pe > b.len().saturating_sub(24) || b.get(pe..pe + 4) != Some(b"PE\0\0") { return Err(PeError::NotPe); }
    let coff = pe + 4;
    let machine = u16_at(b, coff).ok_or(PeError::BadHeader)?;
    let opt = coff + 20;
    let magic = u16_at(b, opt).ok_or(PeError::BadHeader)?;
    match (machine, magic) {
        (0x014c, 0x010b) => Ok(PeBitness::Pe32),
        (0x8664, 0x020b) => Ok(PeBitness::Pe32Plus),
        _ => Err(PeError::BadHeader),
    }
}

pub fn parse(b: &[u8]) -> Result<Image, PeError> { parse_kind(b, false, PeBitness::Pe32Plus) }
pub fn parse_library(b: &[u8]) -> Result<Image, PeError> { parse_kind(b, true, PeBitness::Pe32Plus) }
pub fn parse_pe32(b: &[u8]) -> Result<Image, PeError> { parse_kind(b, false, PeBitness::Pe32) }
pub fn parse_pe32_library(b: &[u8]) -> Result<Image, PeError> { parse_kind(b, true, PeBitness::Pe32) }

fn parse_kind(b: &[u8], library: bool, bitness: PeBitness) -> Result<Image, PeError> {
    if b.len() < 0x40 || &b[..2] != b"MZ" { return Err(PeError::NotPe); }
    let pe = u32_at(b, 0x3c).ok_or(PeError::NotPe)? as usize;
    if pe > b.len().saturating_sub(24) || b.get(pe..pe + 4) != Some(b"PE\0\0") { return Err(PeError::NotPe); }
    let coff = pe + 4;
    let machine = u16_at(b, coff).ok_or(PeError::BadHeader)?;
    match bitness {
        PeBitness::Pe32Plus => if machine != 0x8664 { return Err(PeError::NotX64); },
        PeBitness::Pe32 => if machine != 0x014c { return Err(PeError::BadHeader); },
    }
    let nsec = u16_at(b, coff + 2).ok_or(PeError::BadHeader)? as usize; let opt_size = u16_at(b, coff + 16).ok_or(PeError::BadHeader)? as usize;
    let chars = u16_at(b, coff + 18).ok_or(PeError::BadHeader)?;
    if (chars & 0x2000 != 0) != library { return Err(PeError::Dll); }
    let opt = coff + 20;
    let magic = u16_at(b, opt).ok_or(PeError::BadHeader)?;
    let min_opt = match bitness {
        PeBitness::Pe32Plus => { if magic != 0x20b { return Err(PeError::NotPe32Plus); } 112usize }
        PeBitness::Pe32 => { if magic != 0x10b { return Err(PeError::BadHeader); } 96usize }
    };
    if opt.checked_add(opt_size).is_none_or(|end| end > b.len()) || opt_size < min_opt || nsec == 0 || nsec > 96 { return Err(PeError::BadHeader); }
    let g32 = |o: usize| u32_at(b, opt + o).ok_or(PeError::BadHeader); let g64 = |o: usize| u64_at(b, opt + o).ok_or(PeError::BadHeader);
    let entry_rva = g32(16)?;
    let image_base = match bitness { PeBitness::Pe32Plus => g64(24)?, PeBitness::Pe32 => g32(28)? as u64 };
    let sect_align = g32(32)?; let size_of_image = g32(56)?; let size_of_headers = g32(60)?;
    let subsystem = u16_at(b, opt + 68).ok_or(PeError::BadHeader)?; let dllchars = u16_at(b, opt + 70).ok_or(PeError::BadHeader)?;
    let stack_reserve = match bitness { PeBitness::Pe32Plus => g64(72)?, PeBitness::Pe32 => g32(72)? as u64 };
    let ndirs = g32(min_opt - 4)? as usize;
    if size_of_image % 4096 != 0 || image_base % 0x10000 != 0 || sect_align < 0x1000 || sect_align % 0x1000 != 0 || size_of_image == 0 || size_of_image > 1 << 30 || size_of_headers as usize > b.len() || size_of_headers >= size_of_image { return Err(PeError::BadHeader); }
    let dir = |i: usize| -> Result<(u32, u32), PeError> { if i >= ndirs || min_opt + i * 8 + 8 > opt_size { return Ok((0, 0)); } Ok((g32(min_opt + i * 8)?, g32(min_opt + 4 + i * 8)?)) };
    if ndirs > (opt_size - min_opt) / 8 { return Err(PeError::BadHeader); }
    let st = opt + opt_size;
    if st.checked_add(nsec * 40).is_none_or(|end| end > size_of_headers as usize) { return Err(PeError::BadHeader); }
    let mut sections = Vec::new();
    for i in 0..nsec {
        let o = st + i * 40; let h = b.get(o..o + 40).ok_or(PeError::BadSection)?;
        let name = String::from_utf8_lossy(&h[..8]).trim_end_matches('\0').into();
        let s = Section { name, vsize: u32_at(h, 8).unwrap(), rva: u32_at(h, 12).unwrap(), raw_size: u32_at(h, 16).unwrap(), raw_off: u32_at(h, 20).unwrap(), flags: u32_at(h, 36).unwrap() };
        let span = s.vsize.max(s.raw_size);
        if s.rva % 0x1000 != 0 || s.rva < ((size_of_headers + 4095) & !4095) || s.rva.checked_add(span).is_none_or(|e| e > size_of_image) { return Err(PeError::BadSection); }
        if s.raw_size != 0 && (s.raw_off as usize).checked_add(s.raw_size as usize).is_none_or(|e| e > b.len()) { return Err(PeError::BadSection); }
        if sections.iter().any(|t: &Section| s.rva < t.rva + t.vsize.max(t.raw_size).max(1) && t.rva < s.rva + span.max(1)) { return Err(PeError::BadSection); }
        sections.push(s);
    }
    let mut img = Image { image_base, entry_rva, size_of_image, size_of_headers, subsystem, stack_reserve, sections, imports: Vec::new(), relocs: Vec::new(), dynamic_base: dllchars & 0x40 != 0 };
    let (clr_rva, clr_size) = dir(DIR_CLR)?;
    if clr_rva != 0 && (clr_rva >= size_of_image || clr_rva.checked_add(clr_size).is_none_or(|e| e > size_of_image)) {
        return Err(PeError::BadHeader);
    }
    if !((library || clr_rva != 0) && entry_rva == 0)
        && (entry_rva == 0 || !img.sections.iter().any(|s| s.flags & SCN_EXEC != 0 && entry_rva >= s.rva && entry_rva < s.rva + s.vsize.max(s.raw_size)))
    {
        return Err(PeError::BadHeader);
    }
    // Imports: IMAGE_IMPORT_DESCRIPTOR[20 bytes] until all-zero.
    let thunk_bytes: u32 = match bitness { PeBitness::Pe32Plus => 8, PeBitness::Pe32 => 4 };
    let (irva, isize) = dir(1)?;
    if irva != 0 && isize != 0 {
        let mut terminated = false;
        for k in 0..(isize as usize / 20).min(512) {
            let rva = irva.checked_add((k * 20) as u32).ok_or(PeError::BadImport)?;
            let o = raw_range(&img, rva, 20).ok_or(PeError::BadImport)?;
            let d = b.get(o..o + 20).ok_or(PeError::BadImport)?;
            let (ilt, name, iat) = (u32_at(d, 0).unwrap(), u32_at(d, 12).unwrap(), u32_at(d, 16).unwrap());
            if d.iter().all(|&v| v == 0) { terminated = true; break; }
            if name == 0 || iat == 0 { return Err(PeError::BadImport); }
            let dll = raw_cstr(b, &img, name, 256).ok_or(PeError::BadImport)?.to_ascii_lowercase();
            let lookup = if ilt != 0 { ilt } else { iat };
            let mut thunk_terminated = false;
            for j in 0..65536u32 {
                let rva = lookup.checked_add(j.checked_mul(thunk_bytes).ok_or(PeError::BadImport)?).ok_or(PeError::BadImport)?;
                let eo = raw_range(&img, rva, thunk_bytes).ok_or(PeError::BadImport)?;
                let symbol = match bitness {
                    PeBitness::Pe32Plus => {
                        let e = u64_at(b, eo).ok_or(PeError::BadImport)?;
                        if e == 0 { thunk_terminated = true; break; }
                        if e & (1 << 63) != 0 {
                            if e & 0x7fff_ffff_ffff_0000 != 0 { return Err(PeError::BadImport); }
                            Symbol::Ordinal(e as u16)
                        } else {
                            let name_rva = u32::try_from(e).map_err(|_| PeError::BadImport)?;
                            raw_range(&img, name_rva, 2).ok_or(PeError::BadImport)?;
                            Symbol::Name(raw_cstr(b, &img, name_rva.checked_add(2).ok_or(PeError::BadImport)?, 512).ok_or(PeError::BadImport)?)
                        }
                    }
                    PeBitness::Pe32 => {
                        let e = u32_at(b, eo).ok_or(PeError::BadImport)?;
                        if e == 0 { thunk_terminated = true; break; }
                        if e & (1 << 31) != 0 {
                            if e & 0x7fff_0000 != 0 { return Err(PeError::BadImport); }
                            Symbol::Ordinal(e as u16)
                        } else {
                            raw_range(&img, e, 2).ok_or(PeError::BadImport)?;
                            Symbol::Name(raw_cstr(b, &img, e.checked_add(2).ok_or(PeError::BadImport)?, 512).ok_or(PeError::BadImport)?)
                        }
                    }
                };
                let iat_rva = iat.checked_add(j.checked_mul(thunk_bytes).ok_or(PeError::BadImport)?).ok_or(PeError::BadImport)?;
                if iat_rva as u64 + thunk_bytes as u64 > size_of_image as u64 { return Err(PeError::BadImport); }
                img.imports.push(Import { dll: dll.clone(), symbol, iat_rva });
            }
            if !thunk_terminated { return Err(PeError::BadImport); }
        }
        if !terminated { return Err(PeError::BadImport); }
    } else if irva != 0 || isize != 0 {
        return Err(PeError::BadImport);
    }
    // Base relocations: blocks of (page rva, size, u16 entries); DIR64 (10) on PE32+, HIGHLOW (3) on PE32, plus ABSOLUTE (0).
    let (reloc_kind, reloc_width): (u16, u64) = match bitness { PeBitness::Pe32Plus => (10, 8), PeBitness::Pe32 => (3, 4) };
    let (rrva, rsize) = dir(5)?;
    if rrva != 0 && rsize != 0 {
        let mut off = 0u32;
        while rsize - off >= 8 {
            let rva = rrva.checked_add(off).ok_or(PeError::BadReloc)?;
            let o = raw_range(&img, rva, 8).ok_or(PeError::BadReloc)?;
            let page = u32_at(b, o).ok_or(PeError::BadReloc)?; let bsz = u32_at(b, o + 4).ok_or(PeError::BadReloc)?;
            if bsz < 8 || bsz > rsize - off || bsz % 2 != 0 { return Err(PeError::BadReloc); }
            raw_range(&img, rva, bsz).ok_or(PeError::BadReloc)?;
            for k in 0..((bsz - 8) / 2) as usize {
                let e = u16_at(b, o + 8 + k * 2).ok_or(PeError::BadReloc)?;
                match e >> 12 {
                    0 => {}
                    t if t == reloc_kind => {
                        let r = page.checked_add((e & 0xfff) as u32).ok_or(PeError::BadReloc)?;
                        if r as u64 + reloc_width > size_of_image as u64 { return Err(PeError::BadReloc); }
                        img.relocs.push(r);
                    }
                    _ => return Err(PeError::BadReloc),
                }
            }
            off += bsz;
        }
        if off != rsize { return Err(PeError::BadReloc); }
    }
    if (rrva == 0) != (rsize == 0) { return Err(PeError::BadReloc); }
    Ok(img)
}

/// Lay the image out as it appears in memory (headers + sections, zero-filled), size_of_image bytes.
pub fn layout(b: &[u8], img: &Image) -> Vec<u8> {
    try_layout(b, img).expect("PE image allocation")
}

/// Materialize a parsed image without aborting on a failed heap reservation.
pub fn try_layout(b: &[u8], img: &Image) -> Result<Vec<u8>, alloc::collections::TryReserveError> {
    let mut m = Vec::new();
    m.try_reserve_exact(img.size_of_image as usize)?;
    m.resize(img.size_of_image as usize, 0);
    let h = (img.size_of_headers as usize).min(b.len()); m[..h].copy_from_slice(&b[..h]);
    for s in &img.sections {
        let n = s.raw_size.min(s.vsize.max(s.raw_size)) as usize; if n == 0 { continue; }
        let n = n.min(m.len() - s.rva as usize);
        m[s.rva as usize..s.rva as usize + n].copy_from_slice(&b[s.raw_off as usize..s.raw_off as usize + n]);
    }
    Ok(m)
}
/// Apply DIR64 relocations for a load at `base`.
pub fn relocate(mem: &mut [u8], img: &Image, base: u64) {
    let delta = base.wrapping_sub(img.image_base); if delta == 0 { return; }
    for &r in &img.relocs { let o = r as usize; let v = u64::from_le_bytes(mem[o..o + 8].try_into().unwrap()); mem[o..o + 8].copy_from_slice(&v.wrapping_add(delta).to_le_bytes()); }
}
/// Apply HIGHLOW (32-bit) relocations for a PE32 load at `base`.
pub fn relocate_pe32(mem: &mut [u8], img: &Image, base: u32) {
    let delta = base.wrapping_sub(img.image_base as u32); if delta == 0 { return; }
    for &r in &img.relocs {
        let o = r as usize;
        if let Some(slot) = mem.get_mut(o..o + 4) {
            let v = u32::from_le_bytes(slot.try_into().unwrap());
            slot.copy_from_slice(&v.wrapping_add(delta).to_le_bytes());
        }
    }
}
/// Windows command line quoting (CommandLineToArgvW rules) for the argv HKOS passes.
pub fn command_line(args: &[&str]) -> String {
    let mut out = String::new();
    for (i, a) in args.iter().enumerate() {
        if i > 0 { out.push(' '); }
        if !a.is_empty() && !a.contains([' ', '\t', '"']) { out.push_str(a); continue; }
        out.push('"'); let mut bs = 0;
        for c in a.chars() {
            match c { '\\' => bs += 1, '"' => { for _ in 0..bs * 2 + 1 { out.push('\\'); } bs = 0; out.push('"'); } _ => { for _ in 0..bs { out.push('\\'); } bs = 0; out.push(c); } }
        }
        for _ in 0..bs * 2 { out.push('\\'); } out.push('"');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Minimal PE32+: headers at 0, .text at 0x1000 (exec), .data at 0x2000 with an import table
    /// (kernel32.dll!ExitProcess) and one DIR64 relocation.
    fn sample() -> Vec<u8> {
        let mut b = alloc::vec![0u8; 0x600];
        b[..2].copy_from_slice(b"MZ"); b[0x3c..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        b[0x80..0x84].copy_from_slice(b"PE\0\0");
        let c = 0x84; b[c..c + 2].copy_from_slice(&0x8664u16.to_le_bytes()); b[c + 2..c + 4].copy_from_slice(&2u16.to_le_bytes());
        b[c + 16..c + 18].copy_from_slice(&240u16.to_le_bytes()); b[c + 18..c + 20].copy_from_slice(&0x22u16.to_le_bytes());
        let o = c + 20; let p32 = |b: &mut Vec<u8>, at: usize, v: u32| b[at..at + 4].copy_from_slice(&v.to_le_bytes());
        b[o..o + 2].copy_from_slice(&0x20bu16.to_le_bytes()); p32(&mut b, o + 16, 0x1000);
        b[o + 24..o + 32].copy_from_slice(&0x1_4000_0000u64.to_le_bytes()); p32(&mut b, o + 32, 0x1000); p32(&mut b, o + 36, 0x200);
        p32(&mut b, o + 56, 0x3000); p32(&mut b, o + 60, 0x200); b[o + 68..o + 70].copy_from_slice(&3u16.to_le_bytes()); b[o + 70..o + 72].copy_from_slice(&0x60u16.to_le_bytes());
        b[o + 72..o + 80].copy_from_slice(&0x100000u64.to_le_bytes()); p32(&mut b, o + 108, 16);
        p32(&mut b, o + 112 + 8, 0x2000); p32(&mut b, o + 116 + 8, 40); // import dir
        p32(&mut b, o + 112 + 40, 0x2100); p32(&mut b, o + 116 + 40, 12); // reloc dir
        let s = o + 240;
        b[s..s + 5].copy_from_slice(b".text"); p32(&mut b, s + 8, 0x10); p32(&mut b, s + 12, 0x1000); p32(&mut b, s + 16, 0x200); p32(&mut b, s + 20, 0x200); p32(&mut b, s + 36, SCN_EXEC | SCN_READ);
        let s = s + 40;
        b[s..s + 5].copy_from_slice(b".data"); p32(&mut b, s + 8, 0x200); p32(&mut b, s + 12, 0x2000); p32(&mut b, s + 16, 0x200); p32(&mut b, s + 20, 0x400); p32(&mut b, s + 36, SCN_READ | SCN_WRITE);
        b[0x200] = 0xc3;
        let d = 0x400; // .data at file 0x400 = rva 0x2000
        p32(&mut b, d, 0x2040); p32(&mut b, d + 12, 0x2060); p32(&mut b, d + 16, 0x2050); // ILT, name, IAT
        b[d + 0x40..d + 0x48].copy_from_slice(&0x2070u64.to_le_bytes()); b[d + 0x50..d + 0x58].copy_from_slice(&0x2070u64.to_le_bytes());
        b[d + 0x60..d + 0x6c].copy_from_slice(b"KERNEL32.dll"); b[d + 0x72..d + 0x7d].copy_from_slice(b"ExitProcess");
        p32(&mut b, d + 0x100, 0x2000); p32(&mut b, d + 0x104, 12); b[d + 0x108..d + 0x10a].copy_from_slice(&0xa080u16.to_le_bytes());
        b[d + 0x80..d + 0x88].copy_from_slice(&0x1_4000_1000u64.to_le_bytes());
        b
    }
    #[test] fn parses_sections_imports_and_relocations() {
        let b = sample(); let i = parse(&b).unwrap();
        assert_eq!((i.image_base, i.entry_rva, i.subsystem, i.dynamic_base), (0x1_4000_0000, 0x1000, SUBSYSTEM_CONSOLE, true));
        assert_eq!(i.sections.len(), 2);
        assert_eq!(i.imports, alloc::vec![Import { dll: "kernel32.dll".into(), symbol: Symbol::Name("ExitProcess".into()), iat_rva: 0x2050 }]);
        assert_eq!(i.relocs, alloc::vec![0x2080]);
        let mut m = layout(&b, &i); assert_eq!(m[0x1000], 0xc3);
        relocate(&mut m, &i, 0x7_0000_0000);
        assert_eq!(u64::from_le_bytes(m[0x2080..0x2088].try_into().unwrap()), 0x7_0000_1000);
    }
    #[test] fn rejects_malformed_or_unsupported_images() {
        let b = sample();
        assert_eq!(parse(&b[..0x30]), Err(PeError::NotPe));
        let mut x = b.clone(); x[0x84] = 0x4c; x[0x85] = 0x01; assert_eq!(parse(&x), Err(PeError::NotX64)); // i386
        let mut x = b.clone(); x[0x98] = 0x0b; x[0x99] = 0x01; assert_eq!(parse(&x), Err(PeError::NotPe32Plus));
        let mut x = b.clone(); x[0x97] |= 0x20; assert_eq!(parse(&x), Err(PeError::Dll)); // IMAGE_FILE_DLL (0x2000 high byte)
        let mut x = b.clone(); let s = 0x98 + 240 + 40; x[s + 12..s + 16].copy_from_slice(&0x1000u32.to_le_bytes()); assert_eq!(parse(&x), Err(PeError::BadSection)); // overlap
        let mut x = b.clone(); x[0x400 + 12..0x400 + 16].copy_from_slice(&0x9000u32.to_le_bytes()); assert_eq!(parse(&x), Err(PeError::BadImport));
        let mut x = b.clone(); x[0x508..0x50a].copy_from_slice(&0x3080u16.to_le_bytes()); assert_eq!(parse(&x), Err(PeError::BadReloc)); // HIGHLOW is not x64
        let mut x = b.clone(); x[0x98 + 16..0x98 + 20].copy_from_slice(&0x2000u32.to_le_bytes()); assert_eq!(parse(&x), Err(PeError::BadHeader)); // entry in data
    }
    #[test] fn library_requires_dll_flag_and_allows_no_entry() {
        let mut b=sample(); b[0x97]|=0x20; b[0xa8..0xac].fill(0);
        assert!(parse_library(&b).is_ok()); assert_eq!(parse(&b),Err(PeError::Dll));
        assert_eq!(parse_library(&sample()),Err(PeError::Dll));
    }
    #[test] fn pure_il_clr_allows_zero_entry_rva() {
        let mut b = sample();
        // Zero AddressOfEntryPoint (optional header + 16 = 0x98 + 16 = 0xa8).
        b[0xa8..0xac].fill(0);
        // Without CLR directory, entry_rva == 0 is rejected for executables.
        assert_eq!(parse(&b), Err(PeError::BadHeader));
        // Set DataDirectory[14] (CLR runtime header) within size_of_image (0x3000).
        let clr_dir = 0x98 + 112 + DIR_CLR * 8;
        b[clr_dir..clr_dir + 4].copy_from_slice(&0x1000u32.to_le_bytes());
        b[clr_dir + 4..clr_dir + 8].copy_from_slice(&72u32.to_le_bytes());
        let img = parse(&b).unwrap();
        assert_eq!(img.entry_rva, 0);
        // Out-of-bounds clr_rva / clr_rva + clr_size must still fail.
        let mut bad = b.clone();
        bad[clr_dir..clr_dir + 4].copy_from_slice(&0x3000u32.to_le_bytes());
        assert_eq!(parse(&bad), Err(PeError::BadHeader));
        let mut bad_span = b.clone();
        bad_span[clr_dir..clr_dir + 4].copy_from_slice(&0x2ff0u32.to_le_bytes());
        assert_eq!(parse(&bad_span), Err(PeError::BadHeader));

        // Pure-IL PE32 executable also allows entry_rva == 0 when clr_rva != 0.
        let mut b32 = sample_pe32();
        b32[0xa8..0xac].fill(0);
        assert_eq!(parse_pe32(&b32), Err(PeError::BadHeader));
        let clr_dir32 = 0x98 + 96 + DIR_CLR * 8;
        b32[clr_dir32..clr_dir32 + 4].copy_from_slice(&0x1000u32.to_le_bytes());
        b32[clr_dir32 + 4..clr_dir32 + 8].copy_from_slice(&72u32.to_le_bytes());
        let img32 = parse_pe32(&b32).unwrap();
        assert_eq!(img32.entry_rva, 0);
    }
    #[test] fn relocation_overflows_and_partial_blocks_are_rejected() {
        let b = sample();
        let mut x = b.clone(); x[0x500..0x504].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(parse(&x), Err(PeError::BadReloc));
        let mut x = b.clone(); x[0x504..0x508].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(parse(&x), Err(PeError::BadReloc));
        let mut x = b.clone(); x[0x98 + 116 + 40..0x98 + 120 + 40].copy_from_slice(&13u32.to_le_bytes());
        assert_eq!(parse(&x), Err(PeError::BadReloc));
    }
    #[test] fn import_directory_requires_a_bounded_terminator() {
        let b = sample();
        let mut x = b.clone(); x[0x98 + 116 + 8..0x98 + 120 + 8].copy_from_slice(&20u32.to_le_bytes());
        assert_eq!(parse(&x), Err(PeError::BadImport));
        let mut x = b.clone(); x[0x98 + 116 + 8..0x98 + 120 + 8].copy_from_slice(&0u32.to_le_bytes());
        assert_eq!(parse(&x), Err(PeError::BadImport));
    }
    #[test] fn parses_a_real_clang_lld_link_executable() {
        let b = include_bytes!("../../tests-fixtures/windows/hkwin.exe"); let i = parse(b).unwrap();
        assert_eq!((i.image_base, i.subsystem, i.dynamic_base), (0x1_4000_0000, SUBSYSTEM_CONSOLE, true));
        assert!(i.imports.iter().all(|m| m.dll == "kernel32.dll") && i.imports.len() >= 20);
        assert!(i.imports.iter().any(|m| m.symbol == Symbol::Name("CreateFileA".into())));
        assert!(!i.relocs.is_empty()); // the pointer table needs DIR64 fixups
        let m = parse(include_bytes!("../../tests-fixtures/windows/hkmsg.exe")).unwrap();
        assert!(m.imports.iter().any(|x| x.dll == "user32.dll" && x.symbol == Symbol::Name("TrackPopupMenu".into())));
        let g = parse(include_bytes!("../../tests-fixtures/windows/hkgui.exe")).unwrap();
        assert_eq!(g.subsystem, SUBSYSTEM_GUI);
        for (d, n) in [("user32.dll", "CreateWindowExA"), ("user32.dll", "DispatchMessageA"), ("gdi32.dll", "Rectangle"), ("kernel32.dll", "OutputDebugStringA")] { assert!(g.imports.iter().any(|x| x.dll == d && x.symbol == Symbol::Name(n.into())), "{}", n); }
        let c = parse(include_bytes!("../../tests-fixtures/windows/hkcrt.exe")).unwrap();
        assert!(c.imports.iter().any(|x| x.dll == "msvcrt.dll" && x.symbol == Symbol::Name("printf".into())));
    }
    #[test] fn rejects_inconsistent_directory_and_header_sizes() {
        let mut b = sample(); b[0x98+108..0x98+112].copy_from_slice(&17u32.to_le_bytes());
        assert_eq!(parse(&b), Err(PeError::BadHeader));
        let mut b = sample(); b[0x98+60..0x98+64].copy_from_slice(&0x100u32.to_le_bytes());
        assert_eq!(parse(&b), Err(PeError::BadHeader));
        let mut b = sample(); b[0x98+116+40..0x98+120+40].fill(0);
        assert_eq!(parse(&b), Err(PeError::BadReloc));
        let mut b = sample(); b[0x400+24] = 1;
        assert_eq!(parse(&b), Err(PeError::BadImport));
    }
    #[test] fn command_line_quotes_like_windows() {
        assert_eq!(command_line(&["C:\\a b\\x.exe", "plain", "say \"hi\"", "end\\"]), "\"C:\\a b\\x.exe\" plain \"say \\\"hi\\\"\" end\\");
        assert_eq!(command_line(&["", "tail\\ x"]), "\"\" \"tail\\ x\"");
    }
    /// Minimal PE32 (i386, magic 0x010b): .text at 0x1000, .data at 0x2000 with named + ordinal imports and one HIGHLOW reloc.
    fn sample_pe32() -> Vec<u8> {
        let mut b = alloc::vec![0u8; 0x600];
        let p32 = |b: &mut Vec<u8>, at: usize, v: u32| b[at..at + 4].copy_from_slice(&v.to_le_bytes());
        b[..2].copy_from_slice(b"MZ"); p32(&mut b, 0x3c, 0x80);
        b[0x80..0x84].copy_from_slice(b"PE\0\0");
        let c = 0x84;
        b[c..c + 2].copy_from_slice(&0x014cu16.to_le_bytes()); // IMAGE_FILE_MACHINE_I386
        b[c + 2..c + 4].copy_from_slice(&2u16.to_le_bytes());
        b[c + 16..c + 18].copy_from_slice(&224u16.to_le_bytes()); // IMAGE_OPTIONAL_HEADER32 size
        b[c + 18..c + 20].copy_from_slice(&0x0102u16.to_le_bytes()); // EXECUTABLE | 32BIT_MACHINE
        let o = c + 20;
        b[o..o + 2].copy_from_slice(&0x010bu16.to_le_bytes()); // PE32 magic
        p32(&mut b, o + 16, 0x1000); // entry_rva
        p32(&mut b, o + 28, 0x0040_0000); // image_base (offset 28 in PE32)
        p32(&mut b, o + 32, 0x1000); p32(&mut b, o + 36, 0x200);
        p32(&mut b, o + 56, 0x3000); p32(&mut b, o + 60, 0x200);
        b[o + 68..o + 70].copy_from_slice(&3u16.to_le_bytes()); // CONSOLE
        b[o + 70..o + 72].copy_from_slice(&0x0040u16.to_le_bytes()); // DYNAMIC_BASE
        p32(&mut b, o + 72, 0x100000); // stack_reserve
        p32(&mut b, o + 92, 16); // NumberOfRvaAndSizes (offset 92 in PE32)
        p32(&mut b, o + 96 + 8, 0x2000); p32(&mut b, o + 100 + 8, 40); // import dir
        p32(&mut b, o + 96 + 40, 0x2100); p32(&mut b, o + 100 + 40, 12); // reloc dir
        let s = o + 224;
        b[s..s + 5].copy_from_slice(b".text"); p32(&mut b, s + 8, 0x10); p32(&mut b, s + 12, 0x1000); p32(&mut b, s + 16, 0x200); p32(&mut b, s + 20, 0x200); p32(&mut b, s + 36, SCN_EXEC | SCN_READ);
        let s = s + 40;
        b[s..s + 5].copy_from_slice(b".data"); p32(&mut b, s + 8, 0x200); p32(&mut b, s + 12, 0x2000); p32(&mut b, s + 16, 0x200); p32(&mut b, s + 20, 0x400); p32(&mut b, s + 36, SCN_READ | SCN_WRITE);
        b[0x200] = 0xc3;
        let d = 0x400; // .data at file 0x400 = rva 0x2000
        p32(&mut b, d, 0x2040); p32(&mut b, d + 12, 0x2060); p32(&mut b, d + 16, 0x2050);
        p32(&mut b, d + 0x40, 0x2070); p32(&mut b, d + 0x44, 0x8000_0007); // named + ordinal #7
        p32(&mut b, d + 0x50, 0x2070); p32(&mut b, d + 0x54, 0x8000_0007);
        b[d + 0x60..d + 0x6c].copy_from_slice(b"KERNEL32.dll");
        b[d + 0x72..d + 0x7d].copy_from_slice(b"ExitProcess");
        p32(&mut b, d + 0x100, 0x2000); p32(&mut b, d + 0x104, 12);
        b[d + 0x108..d + 0x10a].copy_from_slice(&0x3080u16.to_le_bytes()); // HIGHLOW (3) at +0x80
        p32(&mut b, d + 0x80, 0x0040_1000);
        b
    }
    #[test] fn detects_bitness_and_parses_pe32_imports_and_relocs() {
        let b64 = sample();
        assert_eq!(detect_bitness(&b64), Ok(PeBitness::Pe32Plus));
        let b32 = sample_pe32();
        assert_eq!(detect_bitness(&b32), Ok(PeBitness::Pe32));
        assert_eq!(parse(&b32), Err(PeError::NotX64));
        let i = parse_pe32(&b32).unwrap();
        assert_eq!((i.image_base, i.entry_rva, i.subsystem, i.dynamic_base), (0x0040_0000, 0x1000, SUBSYSTEM_CONSOLE, true));
        assert_eq!(i.imports, alloc::vec![
            Import { dll: "kernel32.dll".into(), symbol: Symbol::Name("ExitProcess".into()), iat_rva: 0x2050 },
            Import { dll: "kernel32.dll".into(), symbol: Symbol::Ordinal(7), iat_rva: 0x2054 },
        ]);
        assert_eq!(i.relocs, alloc::vec![0x2080]);
        let mut m = layout(&b32, &i);
        relocate_pe32(&mut m, &i, 0x1000_0000);
        assert_eq!(u32::from_le_bytes(m[0x2080..0x2084].try_into().unwrap()), 0x1000_1000);
    }
    #[test] fn pe32_rejects_dir64_reloc_and_bad_ordinal_and_supports_dll() {
        let b32 = sample_pe32();
        let mut x = b32.clone();
        x[0x508..0x50a].copy_from_slice(&0xa080u16.to_le_bytes()); // DIR64 invalid in PE32
        assert_eq!(parse_pe32(&x), Err(PeError::BadReloc));
        let mut x = b32.clone();
        x[0x444..0x448].copy_from_slice(&0x8001_0007u32.to_le_bytes()); // nonzero high ordinal bits
        assert_eq!(parse_pe32(&x), Err(PeError::BadImport));
        let mut dll = b32.clone();
        dll[0x97] |= 0x20; dll[0xa8..0xac].fill(0);
        assert!(parse_pe32_library(&dll).is_ok());
        assert_eq!(parse_pe32(&dll), Err(PeError::Dll));
    }
}

/// Read a PE32+ data directory without trusting the directory count.
pub fn directory(b: &[u8], index: usize) -> Option<(u32,u32)> {
    if index >= 16 { return None; }
    if b.get(..2)? != b"MZ" { return None; }
    let pe = u32_at(b,0x3c)? as usize;
    if b.get(pe..pe.checked_add(4)?)? != b"PE\0\0" {return None;}
    let opt = pe.checked_add(24)?;
    let size = u16_at(b,opt-4)? as usize;
    let header = b.get(opt..opt.checked_add(size)?)?;
    let (count, start) = match u16_at(header,0)? {0x10b => (92,96),0x20b => (108,112),_=>return None};
    if u32_at(header,count)? as usize <= index {return None;}
    let off=start+index*8;
    Some((u32_at(header,off)?,u32_at(header,off+4)?))
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExportTarget { Direct(u32), Forward(String, Symbol) }
/// Resolve a direct or bounded forwarded export from a laid-out image.
pub fn export_target(mem: &[u8], dir: (u32,u32), symbol: &Symbol) -> Option<ExportTarget> {
    let (rva,size)=dir; let d=rva as usize;
    let end=rva.checked_add(size)?;
    if rva==0 || size<40 || end as usize>mem.len() { return None; }
    let base=u32_at(mem,d+16)?; let count=u32_at(mem,d+20)?;
    let names=u32_at(mem,d+24)?; let funcs=u32_at(mem,d+28)? as usize;
    let nt=u32_at(mem,d+32)? as usize; let ot=u32_at(mem,d+36)? as usize;
    if count>65536 || names>65536 { return None; }
    let idx=match symbol {
        Symbol::Ordinal(o)=> (*o as u32).checked_sub(base)?,
        Symbol::Name(name)=> { let mut found=None; for i in 0..names as usize {
            let n=u32_at(mem,nt.checked_add(i*4)?)? as usize;
            if cstr(mem,n,512).as_ref()==Some(name) { found=Some(u16_at(mem,ot.checked_add(i*2)?)? as u32); break; }
        } found? }
    };
    if idx>=count { return None; }
    let target=u32_at(mem,funcs.checked_add(idx as usize*4)?)?;
    if target==0 || target as usize>=mem.len() { return None; }
    if target>=rva && target<end {
        let f=cstr(mem,target as usize,((end-target) as usize).min(512))?;
        let (dll,name)=f.rsplit_once('.')?;
        if dll.is_empty() || name.is_empty() || !dll.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b,b'_'|b'-'|b'.')) { return None; }
        let sym=if let Some(n)=name.strip_prefix('#') { Symbol::Ordinal(n.parse().ok()?) } else { Symbol::Name(String::from(name)) };
        return Some(ExportTarget::Forward(String::from(dll),sym));
    }
    Some(ExportTarget::Direct(target))
}

/// Direct-only API retained for existing callers.
pub fn export(mem: &[u8], dir: (u32,u32), symbol: &Symbol) -> Option<u32> {
    match export_target(mem,dir,symbol)? { ExportTarget::Direct(r)=>Some(r), _=>None }
}

pub const DIR_EXPORT: usize = 0;
pub const DIR_IMPORT: usize = 1;
pub const DIR_RESOURCE: usize = 2;
pub const DIR_RELOC: usize = 5;
pub const DIR_TLS: usize = 9;
pub const DIR_CLR: usize = 14;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TlsDir {
    pub raw_data_start: u64,
    pub raw_data_end: u64,
    pub address_of_index: u64,
    pub address_of_callbacks: u64,
    pub size_of_zero_fill: u32,
    pub characteristics: u32,
}

/// Parse and bounds-check a PE32+ IMAGE_TLS_DIRECTORY64 (40 bytes) from a laid-out image.
pub fn parse_tls(mem: &[u8], dir: (u32, u32)) -> Option<TlsDir> {
    let (rva, size) = dir;
    if rva == 0 || size < 40 { return None; }
    let d = rva as usize;
    let end = rva.checked_add(size)? as usize;
    if end > mem.len() { return None; }
    let raw_data_start = u64_at(mem, d)?;
    let raw_data_end = u64_at(mem, d + 8)?;
    if raw_data_end < raw_data_start { return None; }
    Some(TlsDir {
        raw_data_start,
        raw_data_end,
        address_of_index: u64_at(mem, d + 16)?,
        address_of_callbacks: u64_at(mem, d + 24)?,
        size_of_zero_fill: u32_at(mem, d + 32)?,
        characteristics: u32_at(mem, d + 36)?,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClrHeader {
    pub cb: u32,
    pub major_runtime_version: u16,
    pub minor_runtime_version: u16,
    pub metadata_rva: u32,
    pub metadata_size: u32,
    pub flags: u32,
    pub entry_point_token: u32,
}

/// Parse and bounds-check an IMAGE_COR20_HEADER (CLR directory, index 14) from a laid-out image.
pub fn parse_clr(mem: &[u8], dir: (u32, u32)) -> Option<ClrHeader> {
    let (rva, size) = dir;
    if rva == 0 || size < 72 { return None; }
    let d = rva as usize;
    let end = rva.checked_add(size)? as usize;
    if end > mem.len() { return None; }
    let cb = u32_at(mem, d)?;
    if cb < 72 || cb > size { return None; }
    let metadata_rva = u32_at(mem, d + 8)?;
    let metadata_size = u32_at(mem, d + 12)?;
    if metadata_rva != 0 || metadata_size != 0 {
        let mend = metadata_rva.checked_add(metadata_size)? as usize;
        if metadata_rva == 0 || metadata_size == 0 || mend > mem.len() { return None; }
    }
    Some(ClrHeader {
        cb,
        major_runtime_version: u16_at(mem, d + 4)?,
        minor_runtime_version: u16_at(mem, d + 6)?,
        metadata_rva,
        metadata_size,
        flags: u32_at(mem, d + 16)?,
        entry_point_token: u32_at(mem, d + 20)?,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResourceDir {
    pub characteristics: u32,
    pub named_entries: u16,
    pub id_entries: u16,
}

/// Parse and bounds-check the root IMAGE_RESOURCE_DIRECTORY (16 bytes + 8-byte entries).
pub fn parse_resource_root(mem: &[u8], dir: (u32, u32)) -> Option<ResourceDir> {
    let (rva, size) = dir;
    if rva == 0 || size < 16 { return None; }
    let d = rva as usize;
    let end = rva.checked_add(size)? as usize;
    if end > mem.len() { return None; }
    let characteristics = u32_at(mem, d)?;
    let named_entries = u16_at(mem, d + 12)?;
    let id_entries = u16_at(mem, d + 14)?;
    let total = (named_entries as usize).checked_add(id_entries as usize)?;
    let table_bytes = 16usize.checked_add(total.checked_mul(8)?)?;
    if table_bytes > size as usize { return None; }
    Some(ResourceDir { characteristics, named_entries, id_entries })
}

#[cfg(test)]
mod forward_tests {
    use super::*;
    #[test] fn bounded_forwarder() {
        let mut b=[0u8;256];
        for (o,v) in [(48,1u32),(52,1),(60,100),(100,120)] { b[o..o+4].copy_from_slice(&v.to_le_bytes()); }
        b[120..134].copy_from_slice(b"KERNEL32.Sleep");
        assert_eq!(export_target(&b,(32,120),&Symbol::Ordinal(1)),Some(ExportTarget::Forward(String::from("KERNEL32"),Symbol::Name(String::from("Sleep")))));
        assert_eq!(export(&b,(32,120),&Symbol::Ordinal(1)),None);
        assert_eq!(export_target(&b,(32,101),&Symbol::Ordinal(1)),None);
    }
    #[test] fn forwarder_ordinal_and_malformed_cases() {
        let mut b = [0u8; 256];
        for (o, v) in [(48, 1u32), (52, 1), (60, 100), (100, 120)] { b[o..o + 4].copy_from_slice(&v.to_le_bytes()); }
        b[120..133].copy_from_slice(b"NTDLL.#42\0\0\0\0");
        assert_eq!(export_target(&b, (32, 120), &Symbol::Ordinal(1)), Some(ExportTarget::Forward(String::from("NTDLL"), Symbol::Ordinal(42))));
        // Missing dot
        b[120..133].copy_from_slice(b"NODOTSYMBOL\0\0");
        assert_eq!(export_target(&b, (32, 120), &Symbol::Ordinal(1)), None);
        // Invalid DLL character
        b[120..133].copy_from_slice(b"BAD/DLL.Fn\0\0\0");
        assert_eq!(export_target(&b, (32, 120), &Symbol::Ordinal(1)), None);
        // Direct export outside directory range
        b[100..104].copy_from_slice(&200u32.to_le_bytes());
        assert_eq!(export_target(&b, (32, 120), &Symbol::Ordinal(1)), Some(ExportTarget::Direct(200)));
        assert_eq!(export(&b, (32, 120), &Symbol::Ordinal(1)), Some(200));
    }
    #[test] fn tls_clr_and_resource_directory_parsing() {
        let mut m = [0u8; 256];
        // TLS at RVA 32, size 40
        m[32..40].copy_from_slice(&0x1000u64.to_le_bytes());
        m[40..48].copy_from_slice(&0x1020u64.to_le_bytes());
        m[48..56].copy_from_slice(&0x2000u64.to_le_bytes());
        m[56..64].copy_from_slice(&0x3000u64.to_le_bytes());
        m[64..68].copy_from_slice(&16u32.to_le_bytes());
        m[68..72].copy_from_slice(&0x0010_0000u32.to_le_bytes());
        let tls = parse_tls(&m, (32, 40)).unwrap();
        assert_eq!((tls.raw_data_start, tls.raw_data_end, tls.size_of_zero_fill), (0x1000, 0x1020, 16));
        assert_eq!(parse_tls(&m, (32, 39)), None);
        // Inverted start > end rejected
        m[40..48].copy_from_slice(&0x0500u64.to_le_bytes());
        assert_eq!(parse_tls(&m, (32, 40)), None);

        // CLR at RVA 80, size 72, metadata at RVA 160, size 32
        m[80..84].copy_from_slice(&72u32.to_le_bytes());
        m[84..86].copy_from_slice(&2u16.to_le_bytes());
        m[86..88].copy_from_slice(&5u16.to_le_bytes());
        m[88..92].copy_from_slice(&160u32.to_le_bytes());
        m[92..96].copy_from_slice(&32u32.to_le_bytes());
        m[96..100].copy_from_slice(&1u32.to_le_bytes());
        m[100..104].copy_from_slice(&0x0600_0001u32.to_le_bytes());
        let clr = parse_clr(&m, (80, 72)).unwrap();
        assert_eq!((clr.major_runtime_version, clr.minor_runtime_version, clr.metadata_rva, clr.entry_point_token), (2, 5, 160, 0x0600_0001));
        assert_eq!(parse_clr(&m, (80, 71)), None);
        m[92..96].copy_from_slice(&200u32.to_le_bytes()); // metadata exceeds mem.len()
        assert_eq!(parse_clr(&m, (80, 72)), None);

        // Resource root at RVA 192, size 32 (16 header + 2 entries * 8)
        m[192 + 12..192 + 14].copy_from_slice(&1u16.to_le_bytes());
        m[192 + 14..192 + 16].copy_from_slice(&1u16.to_le_bytes());
        assert_eq!(parse_resource_root(&m, (192, 32)), Some(ResourceDir { characteristics: 0, named_entries: 1, id_entries: 1 }));
        assert_eq!(parse_resource_root(&m, (192, 24)), None); // not enough space for 2 entries
    }
    #[test] fn directory_handles_pe32_and_bounds() {
        let mut b = [0u8; 0x200];
        b[..2].copy_from_slice(b"MZ");
        b[0x3c..0x40].copy_from_slice(&0x40u32.to_le_bytes());
        b[0x40..0x44].copy_from_slice(b"PE\0\0");
        b[0x54..0x56].copy_from_slice(&224u16.to_le_bytes()); // opt header size
        let opt = 0x58;
        b[opt..opt + 2].copy_from_slice(&0x10bu16.to_le_bytes()); // PE32
        b[opt + 92..opt + 96].copy_from_slice(&16u32.to_le_bytes());
        b[opt + 96 + DIR_CLR * 8..opt + 96 + DIR_CLR * 8 + 4].copy_from_slice(&0x2000u32.to_le_bytes());
        b[opt + 96 + DIR_CLR * 8 + 4..opt + 96 + DIR_CLR * 8 + 8].copy_from_slice(&72u32.to_le_bytes());
        assert_eq!(directory(&b, DIR_CLR), Some((0x2000, 72)));
        assert_eq!(directory(&b, 16), None);
    }
}

#[cfg(test)]
mod offset_overflow_tests {
    use super::*;
    #[test] fn oversized_offsets_are_rejected() {
        assert_eq!(u16_at(&[], usize::MAX), None);
        assert_eq!(u32_at(&[], usize::MAX), None);
        assert_eq!(u64_at(&[], usize::MAX), None);
    }
}
