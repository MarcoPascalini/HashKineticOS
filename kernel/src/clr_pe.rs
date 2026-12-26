//! Clean-room PE + ECMA-335 CLR metadata loader (`no_std` + `alloc`).
//!
//! Extracted from `kernel/src/windows.rs` and upgraded to support full
//! `FieldDef` static/instance fields, `TypeDef` hierarchy, `StandAloneSig` locals,
//! `TypeSpec`/`MethodSpec`, `MemberRef`, and fat exception clauses.

extern crate alloc;

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

#[cfg(feature = "kernel_crate")]
use crate::pure::clr_runtime::{
    AssemblyFileInfo, AssemblyRefInfo, CilAssembly, CilMethod, CilValue, CustomAttributeInfo,
    DeclSecurityInfo, DesktopOp, ExportedTypeInfo, GenericParamInfo, IntrinsicMethod,
    ManifestResourceInfo, MethodSpecInfo, PInvokeFlags, PInvokeInfo, ParsedMethodHeader, RuntimeOp,
};

#[cfg(not(feature = "kernel_crate"))]
use super::clr_runtime::{
    AssemblyFileInfo, AssemblyRefInfo, CilAssembly, CilMethod, CilValue, CustomAttributeInfo,
    DeclSecurityInfo, DesktopOp, ExportedTypeInfo, GenericParamInfo, IntrinsicMethod,
    ManifestResourceInfo, MethodSpecInfo, PInvokeFlags, PInvokeInfo, ParsedMethodHeader, RuntimeOp,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClrPeError {
    InvalidPe,
    NoClrHeader,
    InvalidMetadata,
    Truncated,
}

#[derive(Debug, Clone, Copy)]
pub struct ClrHeaderInfo {
    pub metadata_rva: u32,
    pub metadata_size: u32,
    pub flags: u32,
    pub entry_point_token: u32,
}

pub struct ClrLoadedAssembly {
    pub asm: CilAssembly,
    pub entry_token: u32,
    pub is_gui: bool,
}

#[inline]
fn u16_le(b: &[u8], off: usize) -> Option<u16> {
    let s = b.get(off..off + 2)?;
    Some(u16::from_le_bytes([s[0], s[1]]))
}

#[inline]
fn u32_le(b: &[u8], off: usize) -> Option<u32> {
    let s = b.get(off..off + 4)?;
    Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

#[inline]
fn u64_le(b: &[u8], off: usize) -> Option<u64> {
    let s = b.get(off..off + 8)?;
    Some(u64::from_le_bytes([
        s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7],
    ]))
}

fn compressed_uint(b: &[u8], off: &mut usize) -> Option<usize> {
    let b0 = *b.get(*off)?;
    if b0 & 0x80 == 0 {
        *off += 1;
        Some(b0 as usize)
    } else if b0 & 0xC0 == 0x80 {
        let b1 = *b.get(*off + 1)?;
        *off += 2;
        Some((((b0 & 0x3F) as usize) << 8) | (b1 as usize))
    } else if b0 & 0xE0 == 0xC0 {
        let b1 = *b.get(*off + 1)?;
        let b2 = *b.get(*off + 2)?;
        let b3 = *b.get(*off + 3)?;
        *off += 4;
        Some(
            (((b0 & 0x1F) as usize) << 24)
                | ((b1 as usize) << 16)
                | ((b2 as usize) << 8)
                | (b3 as usize),
        )
    } else {
        None
    }
}

fn read_idx(b: &[u8], off: &mut usize, sz: usize) -> Option<usize> {
    let v = match sz {
        2 => u16_le(b, *off)? as usize,
        4 => u32_le(b, *off)? as usize,
        _ => return None,
    };
    *off += sz;
    Some(v)
}

fn read_cstr(heap: &[u8], idx: usize) -> String {
    let Some(tail) = heap.get(idx..) else {
        return String::new();
    };
    let end = tail.iter().position(|&b| b == 0).unwrap_or(tail.len());
    String::from_utf8_lossy(&tail[..end]).into_owned()
}

fn read_blob(heap: &[u8], idx: usize) -> Option<&[u8]> {
    let mut off = idx;
    let len = compressed_uint(heap, &mut off)?;
    heap.get(off..off.checked_add(len)?)
}

/// Section table entry for raw PE file RVA -> file offset translation.
#[derive(Clone, Copy)]
struct PeSection {
    va: u32,
    vsize: u32,
    raw_ptr: u32,
    raw_size: u32,
}

fn parse_pe_sections_and_clr(
    file: &[u8],
) -> Result<(Vec<PeSection>, ClrHeaderInfo, bool), ClrPeError> {
    if file.len() < 0x40 || u16_le(file, 0) != Some(0x5A4D) {
        return Err(ClrPeError::InvalidPe);
    }
    let pe_off = u32_le(file, 0x3C).ok_or(ClrPeError::InvalidPe)? as usize;
    if u32_le(file, pe_off) != Some(0x0000_4550) {
        return Err(ClrPeError::InvalidPe);
    }
    let num_sections = u16_le(file, pe_off + 6).ok_or(ClrPeError::InvalidPe)? as usize;
    let opt_size = u16_le(file, pe_off + 20).ok_or(ClrPeError::InvalidPe)? as usize;
    let opt_off = pe_off + 24;
    let magic = u16_le(file, opt_off).ok_or(ClrPeError::InvalidPe)?;
    let (subsystem_off, dd_off) = match magic {
        0x010B => (opt_off + 68, opt_off + 96),  // PE32
        0x020B => (opt_off + 68, opt_off + 112), // PE32+
        _ => return Err(ClrPeError::InvalidPe),
    };
    let subsystem = u16_le(file, subsystem_off).ok_or(ClrPeError::InvalidPe)?;
    let is_gui = subsystem == 2;

    // DataDirectory[14] = CLR Runtime Header
    let clr_dd = dd_off + 14 * 8;
    let clr_rva = u32_le(file, clr_dd).ok_or(ClrPeError::NoClrHeader)?;
    let clr_size = u32_le(file, clr_dd + 4).ok_or(ClrPeError::NoClrHeader)?;
    if clr_rva == 0 || clr_size < 0x48 {
        return Err(ClrPeError::NoClrHeader);
    }

    let sec_off = opt_off + opt_size;
    let mut sections = Vec::with_capacity(num_sections);
    for i in 0..num_sections {
        let base = sec_off + i * 40;
        let vsize = u32_le(file, base + 8).ok_or(ClrPeError::InvalidPe)?;
        let va = u32_le(file, base + 12).ok_or(ClrPeError::InvalidPe)?;
        let raw_size = u32_le(file, base + 16).ok_or(ClrPeError::InvalidPe)?;
        let raw_ptr = u32_le(file, base + 20).ok_or(ClrPeError::InvalidPe)?;
        sections.push(PeSection {
            va,
            vsize,
            raw_ptr,
            raw_size,
        });
    }

    let clr_off = rva_to_file_offset(&sections, clr_rva).ok_or(ClrPeError::NoClrHeader)?;
    let metadata_rva = u32_le(file, clr_off + 8).ok_or(ClrPeError::NoClrHeader)?;
    let metadata_size = u32_le(file, clr_off + 12).ok_or(ClrPeError::NoClrHeader)?;
    let flags = u32_le(file, clr_off + 16).ok_or(ClrPeError::NoClrHeader)?;
    let entry_point_token = u32_le(file, clr_off + 20).ok_or(ClrPeError::NoClrHeader)?;

    Ok((
        sections,
        ClrHeaderInfo {
            metadata_rva,
            metadata_size,
            flags,
            entry_point_token,
        },
        is_gui,
    ))
}

fn rva_to_file_offset(sections: &[PeSection], rva: u32) -> Option<usize> {
    for s in sections {
        let span = s.vsize.max(s.raw_size);
        if rva >= s.va && rva < s.va.saturating_add(span) {
            let delta = rva - s.va;
            if delta < s.raw_size {
                return Some((s.raw_ptr + delta) as usize);
            }
        }
    }
    None
}

/// Parse a raw on-disk PE/.NET executable into a `ClrLoadedAssembly`.
pub fn parse_pe_clr_raw(file: &[u8]) -> Result<ClrLoadedAssembly, ClrPeError> {
    let (sections, clr, is_gui) = parse_pe_sections_and_clr(file)?;
    let meta_off = rva_to_file_offset(&sections, clr.metadata_rva).ok_or(ClrPeError::InvalidMetadata)?;
    let meta_end = meta_off
        .checked_add(clr.metadata_size as usize)
        .ok_or(ClrPeError::Truncated)?;
    let meta = file.get(meta_off..meta_end).ok_or(ClrPeError::Truncated)?;
    let asm = parse_clr_metadata(meta, |rva| {
        let off = rva_to_file_offset(&sections, rva)?;
        file.get(off..)
    })?;
    Ok(ClrLoadedAssembly {
        asm,
        entry_token: clr.entry_point_token,
        is_gui,
    })
}

/// Parse an already-mapped PE/.NET image (where RVAs index directly into `mem`).
pub fn parse_pe_clr_mapped(
    mem: &[u8],
    clr: &ClrHeaderInfo,
    is_gui: bool,
) -> Result<ClrLoadedAssembly, ClrPeError> {
    let meta_end = (clr.metadata_rva as usize)
        .checked_add(clr.metadata_size as usize)
        .ok_or(ClrPeError::Truncated)?;
    let meta = mem
        .get(clr.metadata_rva as usize..meta_end)
        .ok_or(ClrPeError::Truncated)?;
    let asm = parse_clr_metadata(meta, |rva| mem.get(rva as usize..))?;
    Ok(ClrLoadedAssembly {
        asm,
        entry_token: clr.entry_point_token,
        is_gui,
    })
}

fn default_value_for_field_sig(sig: &[u8]) -> CilValue {
    // FieldSig starts with 0x06 (IMAGE_CEE_CS_CALLCONV_FIELD), followed by type element.
    let elem = if sig.first() == Some(&0x06) {
        sig.get(1).copied().unwrap_or(0)
    } else {
        0
    };
    match elem {
        0x02..=0x09 => CilValue::Int32(0), // BOOLEAN, CHAR, I1, U1, I2, U2, I4, U4
        0x0A | 0x0B => CilValue::Int64(0), // I8, U8
        0x0C | 0x0D => CilValue::Int64(0), // R4, R8 (placeholder)
        _ => CilValue::Null,               // STRING, CLASS, VALUETYPE, OBJECT, SZARRAY, etc.
    }
}

fn parse_clr_metadata<'a, F>(meta: &'a [u8], rva_slice: F) -> Result<CilAssembly, ClrPeError>
where
    F: Fn(u32) -> Option<&'a [u8]>,
{
    if u32_le(meta, 0) != Some(0x424A_5342) {
        return Err(ClrPeError::InvalidMetadata);
    }
    let ver_len = u32_le(meta, 12).ok_or(ClrPeError::InvalidMetadata)? as usize;
    let ver_padded = (ver_len.checked_add(3).ok_or(ClrPeError::InvalidMetadata)?) & !3;
    let hdr_after_ver = 16usize
        .checked_add(ver_padded)
        .ok_or(ClrPeError::InvalidMetadata)?;
    let stream_count = u16_le(meta, hdr_after_ver + 2).ok_or(ClrPeError::InvalidMetadata)? as usize;
    let mut cur = hdr_after_ver + 4;

    let mut s_tables: &[u8] = &[];
    let mut s_strings: &[u8] = &[];
    let mut s_us: &[u8] = &[];
    let mut s_blob: &[u8] = &[];

    for _ in 0..stream_count {
        let off = u32_le(meta, cur).ok_or(ClrPeError::InvalidMetadata)? as usize;
        let sz = u32_le(meta, cur + 4).ok_or(ClrPeError::InvalidMetadata)? as usize;
        cur += 8;
        let name_end = meta
            .get(cur..)
            .ok_or(ClrPeError::InvalidMetadata)?
            .iter()
            .position(|&b| b == 0)
            .ok_or(ClrPeError::InvalidMetadata)?;
        let name = core::str::from_utf8(&meta[cur..cur + name_end])
            .map_err(|_| ClrPeError::InvalidMetadata)?;
        cur += (name_end + 1 + 3) & !3;
        let slice = meta
            .get(off..off.checked_add(sz).ok_or(ClrPeError::InvalidMetadata)?)
            .ok_or(ClrPeError::InvalidMetadata)?;
        match name {
            "#~" | "#-" => s_tables = slice,
            "#Strings" => s_strings = slice,
            "#US" => s_us = slice,
            "#Blob" => s_blob = slice,
            _ => {}
        }
    }
    if s_tables.len() < 24 {
        return Err(ClrPeError::InvalidMetadata);
    }

    let mut asm = CilAssembly::new();

    // #US user strings (token 0x7000_0000 | offset)
    if s_us.len() > 1 {
        let mut us_off = 1usize;
        while us_off < s_us.len() {
            let tok_off = us_off as u32;
            let mut val_off = us_off;
            let Some(blen) = compressed_uint(s_us, &mut val_off) else {
                break;
            };
            if blen == 0 {
                us_off = val_off;
                continue;
            }
            let Some(raw) = s_us.get(val_off..val_off + blen) else {
                break;
            };
            let units: Vec<u16> = raw[..blen & !1]
                .chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect();
            asm.add_user_string(0x7000_0000 | tok_off, &String::from_utf16_lossy(&units));
            us_off = val_off + blen;
        }
    }

    let heap_sizes = s_tables[6];
    let str_sz = if heap_sizes & 0x01 != 0 { 4 } else { 2 };
    let guid_sz = if heap_sizes & 0x02 != 0 { 4 } else { 2 };
    let blob_sz = if heap_sizes & 0x04 != 0 { 4 } else { 2 };
    let valid = u64_le(s_tables, 8).ok_or(ClrPeError::InvalidMetadata)?;

    let mut rows = [0u32; 64];
    let mut tcur = 24usize;
    for t in 0..64 {
        if (valid >> t) & 1 != 0 {
            rows[t] = u32_le(s_tables, tcur).ok_or(ClrPeError::InvalidMetadata)?;
            tcur += 4;
        }
    }
    let idx_sz = |t: usize| -> usize { if rows[t] >= 65536 { 4 } else { 2 } };
    let coded_sz = |tbls: &[usize], tag_bits: u32| -> usize {
        let max_r = tbls.iter().map(|&t| rows[t]).max().unwrap_or(0);
        if max_r >= (1u32 << (16 - tag_bits)) {
            4
        } else {
            2
        }
    };
    let resolution_scope_sz = coded_sz(&[0x00, 0x1A, 0x23, 0x01], 2);
    let type_def_or_ref_sz = coded_sz(&[0x02, 0x01, 0x1B], 2);
    let member_ref_parent_sz = coded_sz(&[0x02, 0x01, 0x1A, 0x06, 0x1B], 3);

    let mut type_ref_off = None;
    let mut types_off = None;
    let mut fields_off = None;
    let mut method_def_off = None;
    let mut constant_off = None;
    let mut custom_attr_off = None;
    let mut decl_security_off = None;
    let mut interface_impl_off = None;
    let mut method_impl_off = None;
    let mut module_ref_off = None;
    let mut type_spec_off = None;
    let mut assembly_ref_off = None;
    let mut file_off = None;
    let mut exported_type_off = None;
    let mut manifest_resource_off = None;
    let mut nested_class_off = None;
    let mut impl_map_off = None;
    let mut field_rva_off = None;
    let mut generic_param_off = None;
    let mut generic_param_constraint_off = None;
    let mut member_ref_off = None;
    let mut standalone_sig_off = None;
    let mut method_spec_off = None;
    let method_def_or_ref_sz = coded_sz(&[0x06, 0x0A], 1);

    for t in 0..=0x2C {
        if (valid >> t) & 1 == 0 {
            continue;
        }
        let row_sz = match t {
            0x00 => 2 + str_sz + guid_sz * 3,
            0x01 => {
                type_ref_off = Some(tcur);
                resolution_scope_sz + str_sz * 2
            }
            0x02 => {
                types_off = Some(tcur);
                4 + str_sz * 2 + type_def_or_ref_sz + idx_sz(0x04) + idx_sz(0x06)
            }
            0x03 => idx_sz(0x04),
            0x04 => {
                fields_off = Some(tcur);
                2 + str_sz + blob_sz
            }
            0x05 => idx_sz(0x06),
            0x06 => {
                method_def_off = Some(tcur);
                4 + 2 + 2 + str_sz + blob_sz + idx_sz(0x08)
            }
            0x07 => idx_sz(0x08),
            0x08 => 2 + 2 + str_sz,
            0x09 => {
                interface_impl_off = Some(tcur);
                idx_sz(0x02) + type_def_or_ref_sz
            }
            0x0A => {
                member_ref_off = Some(tcur);
                member_ref_parent_sz + str_sz + blob_sz
            }
            0x0B => {
                constant_off = Some(tcur);
                2 + coded_sz(&[0x04, 0x08, 0x17], 2) + blob_sz
            }
            0x0C => {
                custom_attr_off = Some(tcur);
                coded_sz(&[0x06, 0x04, 0x01, 0x02, 0x08, 0x09, 0x0A, 0x00, 0x0E, 0x17, 0x14, 0x11, 0x1A, 0x1B, 0x20, 0x23, 0x26, 0x27, 0x28], 5)
                    + coded_sz(&[0x06, 0x0A], 3)
                    + blob_sz
            }
            0x0D => coded_sz(&[0x04, 0x17], 1) + blob_sz,
            0x0E => {
                decl_security_off = Some(tcur);
                2 + coded_sz(&[0x02, 0x06, 0x20], 2) + blob_sz
            }
            0x0F => 2 + 4 + idx_sz(0x02),
            0x10 => 4 + idx_sz(0x04),
            0x11 => {
                standalone_sig_off = Some(tcur);
                blob_sz
            }
            0x12 => idx_sz(0x02) + idx_sz(0x14),
            0x14 => 2 + str_sz + type_def_or_ref_sz,
            0x15 => idx_sz(0x02) + idx_sz(0x17),
            0x17 => 2 + str_sz + blob_sz,
            0x18 => 2 + idx_sz(0x06) + coded_sz(&[0x14, 0x17], 1),
            0x19 => {
                method_impl_off = Some(tcur);
                idx_sz(0x02) + method_def_or_ref_sz * 2
            }
            0x1A => {
                module_ref_off = Some(tcur);
                str_sz
            }
            0x1B => {
                type_spec_off = Some(tcur);
                blob_sz
            }
            0x1C => {
                impl_map_off = Some(tcur);
                2 + coded_sz(&[0x04, 0x06], 1) + str_sz + idx_sz(0x1A)
            }
            0x1D => {
                field_rva_off = Some(tcur);
                4 + idx_sz(0x04)
            }
            0x20 => 16 + blob_sz + str_sz * 2,
            0x23 => {
                assembly_ref_off = Some(tcur);
                12 + blob_sz * 2 + str_sz * 2
            }
            0x26 => {
                file_off = Some(tcur);
                4 + str_sz + blob_sz
            }
            0x27 => {
                exported_type_off = Some(tcur);
                8 + str_sz * 2 + coded_sz(&[0x26, 0x23, 0x27], 2)
            }
            0x28 => {
                manifest_resource_off = Some(tcur);
                8 + str_sz + coded_sz(&[0x26, 0x23, 0x27], 2)
            }
            0x29 => {
                nested_class_off = Some(tcur);
                idx_sz(0x02) * 2
            }
            0x2A => {
                generic_param_off = Some(tcur);
                4 + coded_sz(&[0x02, 0x06], 1) + str_sz
            }
            0x2B => {
                method_spec_off = Some(tcur);
                method_def_or_ref_sz + blob_sz
            }
            0x2C => {
                generic_param_constraint_off = Some(tcur);
                idx_sz(0x2A) + type_def_or_ref_sz
            }
            _ => 0,
        };
        tcur = tcur
            .checked_add(
                (rows[t] as usize)
                    .checked_mul(row_sz)
                    .ok_or(ClrPeError::InvalidMetadata)?,
            )
            .ok_or(ClrPeError::InvalidMetadata)?;
        if tcur > s_tables.len() {
            return Err(ClrPeError::InvalidMetadata);
        }
    }

    // TypeRef
    let mut type_ref_names = Vec::new();
    if let Some(mut off) = type_ref_off {
        for _ in 0..rows[0x01] {
            let _scope = read_idx(s_tables, &mut off, resolution_scope_sz)
                .ok_or(ClrPeError::InvalidMetadata)?;
            let name_i = read_idx(s_tables, &mut off, str_sz).ok_or(ClrPeError::InvalidMetadata)?;
            let ns_i = read_idx(s_tables, &mut off, str_sz).ok_or(ClrPeError::InvalidMetadata)?;
            let ns = read_cstr(s_strings, ns_i);
            let name = read_cstr(s_strings, name_i);
            if ns == "System" && matches!(name.as_str(), "Byte" | "Int32") {
                asm.array_types.insert(
                    0x0100_0001 + type_ref_names.len() as u32,
                    if name == "Byte" { 5 } else { 8 },
                );
            }
            type_ref_names.push((ns, name));
        }
    }
    for (i, pair) in type_ref_names.iter().enumerate() {
        asm.type_names.insert(0x0100_0001 + i as u32, pair.clone());
    }

    // TypeDef
    let mut type_methods = Vec::new();
    if let Some(mut off) = types_off {
        for row in 1..=rows[0x02] {
            off += 4;
            let name = read_idx(s_tables, &mut off, str_sz).ok_or(ClrPeError::InvalidMetadata)?;
            let ns = read_idx(s_tables, &mut off, str_sz).ok_or(ClrPeError::InvalidMetadata)?;
            asm.type_names.insert(
                0x0200_0000 | row,
                (read_cstr(s_strings, ns), read_cstr(s_strings, name)),
            );
            off += type_def_or_ref_sz + idx_sz(0x04);
            type_methods.push(
                read_idx(s_tables, &mut off, idx_sz(0x06)).ok_or(ClrPeError::InvalidMetadata)?,
            );
        }
    }

    // FieldDef: populate ALL static fields (flags & 0x10 != 0) with typed default values
    if let Some(mut off) = fields_off {
        for row in 1..=rows[0x04] {
            let flags = read_idx(s_tables, &mut off, 2).ok_or(ClrPeError::InvalidMetadata)?;
            off += str_sz;
            let sig_idx = read_idx(s_tables, &mut off, blob_sz).ok_or(ClrPeError::InvalidMetadata)?;
            if flags & 0x10 != 0 {
                let sig = read_blob(s_blob, sig_idx).unwrap_or(&[]);
                let val = default_value_for_field_sig(sig);
                if matches!(val, CilValue::Int32(0)) {
                    asm.static_ints.insert(0x0400_0000 | row, 0);
                }
                asm.static_fields.insert(0x0400_0000 | row, val);
            }
        }
    }

    // StandAloneSig local counts (token 0x1100_0000 | row)
    let mut sig_locals: BTreeMap<u32, u16> = BTreeMap::new();
    if let Some(mut off) = standalone_sig_off {
        for row in 1..=rows[0x11] {
            let sig_idx = read_idx(s_tables, &mut off, blob_sz).ok_or(ClrPeError::InvalidMetadata)?;
            if let Some(blob) = read_blob(s_blob, sig_idx) {
                if blob.first() == Some(&0x07) {
                    let mut b_off = 1usize;
                    if let Some(cnt) = compressed_uint(blob, &mut b_off) {
                        sig_locals.insert(0x1100_0000 | row, cnt as u16);
                    }
                }
            }
        }
    }

    // MethodDef (0x0600_0001..)
    let mut move_next_by_type: BTreeMap<u32, u32> = BTreeMap::new();
    if let Some(mut off) = method_def_off {
        for row_i in 1..=rows[0x06] {
            let rva = u32_le(s_tables, off).ok_or(ClrPeError::InvalidMetadata)?;
            let flags = *s_tables.get(off + 6).ok_or(ClrPeError::InvalidMetadata)?;
            off += 8;
            let name_i = read_idx(s_tables, &mut off, str_sz).ok_or(ClrPeError::InvalidMetadata)?;
            let sig_i = read_idx(s_tables, &mut off, blob_sz).ok_or(ClrPeError::InvalidMetadata)?;
            let _param =
                read_idx(s_tables, &mut off, idx_sz(0x08)).ok_or(ClrPeError::InvalidMetadata)?;
            if rva == 0 {
                let sig = read_blob(s_blob, sig_i).unwrap_or(&[]);
                let mut s_off = 0usize;
                if let Some(&cc) = sig.get(s_off) {
                    s_off += 1;
                    if cc & 0x10 != 0 {
                        let _ = compressed_uint(sig, &mut s_off);
                    }
                    let pcount = compressed_uint(sig, &mut s_off).unwrap_or(0) as u8;
                    let has_this = u8::from((cc & 0x20) != 0);
                    let argc = has_this.saturating_add(pcount);
                    let ret_type = sig.get(s_off).copied().unwrap_or(0x01);
                    let intr = if ret_type == 0x01 {
                        IntrinsicMethod::Noop(argc)
                    } else if matches!(ret_type, 0x02..=0x0B) {
                        IntrinsicMethod::NoopRetZero(argc)
                    } else {
                        IntrinsicMethod::NoopRetNull(argc)
                    };
                    asm.register_intrinsic(0x0600_0000 | row_i, intr);
                }
                continue;
            }
            let Some(mbytes) = rva_slice(rva) else {
                continue;
            };
            let Ok(parsed) = ParsedMethodHeader::parse(mbytes) else {
                continue;
            };
            let mut arg_count = 0u16;
            if let Some(sig) = read_blob(s_blob, sig_i) {
                let mut s_off = 1usize;
                if sig.first().map(|&b| b & 0x10 != 0).unwrap_or(false) {
                    let _ = compressed_uint(sig, &mut s_off);
                }
                if let Some(p) = compressed_uint(sig, &mut s_off) {
                    arg_count = p as u16 + u16::from(sig.first().map(|&b| b & 0x20 != 0).unwrap_or(false));
                }
            }
            let local_count = parsed
                .local_var_sig_tok
                .and_then(|tok| sig_locals.get(&tok).copied())
                .unwrap_or(32);
            let mname = read_cstr(s_strings, name_i);
            let token = 0x0600_0000 | row_i;
            let owner = type_methods
                .iter()
                .rposition(|&m| m <= row_i as usize)
                .map(|i| 0x0200_0001 + i as u32)
                .unwrap_or(0);
            if mname == "MoveNext" && owner != 0 {
                move_next_by_type.insert(owner, token);
            }
            if flags & 0x07 == 0x06 {
                asm.public_methods
                    .entry((owner, mname.clone()))
                    .and_modify(|e| *e = None)
                    .or_insert(Some(token));
            }
            asm.add_method(
                token,
                CilMethod {
                    name: mname,
                    arg_count,
                    local_count,
                    code: parsed.code.to_vec(),
                    eh_clauses: parsed.eh_clauses,
                },
            );
        }
    }

    // MemberRef (0x0A00_0001..)
    let mut builder_start_refs: BTreeMap<u32, bool> = BTreeMap::new();
    if let Some(mut off) = member_ref_off {
        for row_i in 1..=rows[0x0A] {
            let parent_coded = read_idx(s_tables, &mut off, member_ref_parent_sz)
                .ok_or(ClrPeError::InvalidMetadata)?;
            let name_i = read_idx(s_tables, &mut off, str_sz).ok_or(ClrPeError::InvalidMetadata)?;
            let sig_i = read_idx(s_tables, &mut off, blob_sz).ok_or(ClrPeError::InvalidMetadata)?;
            let name = read_cstr(s_strings, name_i);
            let tag = parent_coded & 0x07;
            let row_1 = parent_coded >> 3;
            let (ns, tname) = if tag == 1 && row_1 >= 1 {
                type_ref_names
                    .get(row_1 - 1)
                    .map(|(a, b)| (a.as_str(), b.as_str()))
                    .unwrap_or(("", ""))
            } else {
                ("", "")
            };
            let sig = read_blob(s_blob, sig_i).unwrap_or(&[]);
            let token = 0x0A00_0000 | row_i;
            if sig.first() == Some(&0x06) {
                let val = if (ns, tname, name.as_str()) == ("System", "String", "Empty") {
                    CilValue::String(String::new())
                } else {
                    default_value_for_field_sig(sig)
                };
                asm.static_fields.insert(token, val);
                continue;
            }
            let intr = match (ns, tname, name.as_str()) {
                ("System", "Console", "WriteLine") => match sig.get(3) {
                    Some(0x0E | 0x1C) => Some(IntrinsicMethod::ConsoleWriteLineString),
                    Some(0x08) => Some(IntrinsicMethod::ConsoleWriteLineInt32),
                    Some(0x0A) => Some(IntrinsicMethod::ConsoleWriteLineInt64),
                    _ => None,
                },
                ("System", "Object", ".ctor")
                | ("System", "ValueType", ".ctor")
                | ("System", "Attribute", ".ctor")
                | ("System", "EventArgs", ".ctor") => Some(IntrinsicMethod::Noop(1)),
                ("System", "String", "get_Length") => Some(IntrinsicMethod::StringLength),
                ("System", "String", "get_Chars") => Some(IntrinsicMethod::StringChar),
                ("System", "String", "Concat") => Some(IntrinsicMethod::StringConcat),
                ("System", "String", "op_Equality") => Some(IntrinsicMethod::StringEqual),
                ("System", "String", "op_Inequality") => Some(IntrinsicMethod::StringNotEqual),
                ("System", "String", "IsNullOrEmpty") => Some(IntrinsicMethod::StringIsNullOrEmpty),
                ("System", "String", "StartsWith") => Some(IntrinsicMethod::StringStartsWith),
                ("System", "String", "Remove") => {
                    Some(IntrinsicMethod::StringRemove(sig.get(1).copied().unwrap_or(1)))
                }
                ("System", "String", "IndexOf") => {
                    Some(IntrinsicMethod::StringIndexOf(sig.get(1).copied().unwrap_or(1)))
                }
                ("System", "StringComparer", "get_OrdinalIgnoreCase")
                | ("System", "StringComparer", "get_Ordinal")
                | ("System", "StringComparer", "get_InvariantCultureIgnoreCase")
                | ("System", "StringComparer", "get_CurrentCultureIgnoreCase") => {
                    Some(IntrinsicMethod::NoopRetNull(0))
                }
                ("System.Windows.Forms" | "System.Windows", "MessageBox", "Show") => {
                    Some(IntrinsicMethod::MessageBox(sig.get(1).copied().unwrap_or(1)))
                }
                ("System.Windows.Forms", "Form", ".ctor") => {
                    Some(IntrinsicMethod::Desktop(DesktopOp::Form))
                }
                ("System.Windows.Forms" | "System.Windows.Controls", "TextBox", ".ctor") => {
                    Some(IntrinsicMethod::Desktop(DesktopOp::TextBox))
                }
                ("System.Windows.Forms", "Control", "get_Controls") => {
                    Some(IntrinsicMethod::Desktop(DesktopOp::Controls))
                }
                ("System.Windows.Forms", "Control" | "Form" | "TextBox" | "TextBoxBase", "set_Text")
                | ("System.Windows.Controls", "TextBox", "set_Text") => {
                    Some(IntrinsicMethod::Desktop(DesktopOp::SetText))
                }
                ("System.Windows.Forms", "Control" | "Form" | "TextBox" | "TextBoxBase", "get_Text")
                | ("System.Windows.Controls", "TextBox", "get_Text") => {
                    Some(IntrinsicMethod::Desktop(DesktopOp::GetText))
                }
                ("" | "System.Windows.Forms" | "System.Windows.Forms.Control", "ControlCollection", "Add") => {
                    Some(IntrinsicMethod::Desktop(DesktopOp::Attach))
                }
                ("System.Windows.Forms", "Application", "Run") => {
                    Some(IntrinsicMethod::Desktop(DesktopOp::RunForms))
                }
                ("System.Windows", "Window", ".ctor") => {
                    Some(IntrinsicMethod::Desktop(DesktopOp::Window))
                }
                ("System.Windows", "Window", "set_Title") => {
                    Some(IntrinsicMethod::Desktop(DesktopOp::SetText))
                }
                ("System.Windows", "Window", "get_Title") => {
                    Some(IntrinsicMethod::Desktop(DesktopOp::GetText))
                }
                ("System.Windows", "Window", "set_Content")
                | ("System.Windows.Controls", "ContentControl", "set_Content") => {
                    Some(IntrinsicMethod::Desktop(DesktopOp::Attach))
                }
                ("System.Windows", "Application", ".ctor") => {
                    Some(IntrinsicMethod::Desktop(DesktopOp::Application))
                }
                ("System.Windows", "Application", "Run") => {
                    Some(IntrinsicMethod::Desktop(DesktopOp::RunWpf))
                }
                ("System.IO", "File", "ReadAllBytes") => Some(IntrinsicMethod::FileReadBytes),
                ("System.IO", "File", "WriteAllBytes") => Some(IntrinsicMethod::FileWriteBytes),
                ("System.IO", "File", "Exists") => Some(IntrinsicMethod::FileExists),
                ("System.IO", "File", "ReadAllText") => Some(IntrinsicMethod::FileReadText),
                ("System.IO", "File", "WriteAllText") => Some(IntrinsicMethod::FileWriteText),
                ("System.IO", "File", "AppendAllText") => Some(IntrinsicMethod::FileAppendText),
                ("System.IO", "Path", "Combine") => Some(IntrinsicMethod::PathCombine),
                ("System.IO", "Path", "GetFileName") => Some(IntrinsicMethod::PathFile),
                ("System.IO", "Path", "GetExtension") => Some(IntrinsicMethod::PathExtension),
                ("System.IO", "Path", "GetFileNameWithoutExtension") => {
                    Some(IntrinsicMethod::PathStem)
                }
                ("System", "Type", "GetTypeFromHandle") => {
                    Some(IntrinsicMethod::Runtime(RuntimeOp::TypeFromHandle))
                }
                ("System", "Type", "GetMethod") => {
                    Some(IntrinsicMethod::Runtime(RuntimeOp::GetMethod))
                }
                ("System.Reflection", "MemberInfo", "get_DeclaringType") => {
                    Some(IntrinsicMethod::Runtime(RuntimeOp::DeclaringType))
                }
                ("System.Reflection", "MethodBase", "Invoke") => {
                    Some(IntrinsicMethod::Runtime(RuntimeOp::Invoke))
                }
                ("System.Reflection", "MemberInfo", "get_Name") => {
                    Some(IntrinsicMethod::Runtime(RuntimeOp::Name))
                }
                ("System", "Type", "get_FullName") => {
                    Some(IntrinsicMethod::Runtime(RuntimeOp::FullName))
                }
                ("System", "Type", "get_Namespace") => {
                    Some(IntrinsicMethod::Runtime(RuntimeOp::Namespace))
                }
                ("System", "Type", "get_Assembly") => Some(IntrinsicMethod::NoopRetNull(1)),
                ("System.Reflection", "Assembly", "GetType") => {
                    Some(IntrinsicMethod::NoopRetNull(2))
                }
                ("System.Reflection", "Assembly", "GetExecutingAssembly")
                | ("System.Reflection", "Assembly", "GetEntryAssembly")
                | ("System.Reflection", "Assembly", "GetCallingAssembly") => {
                    Some(IntrinsicMethod::Runtime(RuntimeOp::AssemblyObject))
                }
                ("System.Reflection", "Assembly", "get_Location")
                | ("System.Reflection", "Assembly", "get_CodeBase")
                | ("System.Reflection", "AssemblyName", "get_CodeBase") => {
                    Some(IntrinsicMethod::Runtime(RuntimeOp::AssemblyLocation))
                }
                ("System.Reflection", "Assembly", "GetName") => {
                    Some(IntrinsicMethod::NoopRetNull(1))
                }
                ("System.Threading", "ThreadStart", ".ctor") => {
                    Some(IntrinsicMethod::Runtime(RuntimeOp::DelegateCtor(true)))
                }
                ("System", "Environment", "get_CurrentManagedThreadId") => {
                    Some(IntrinsicMethod::Runtime(RuntimeOp::CurrentId))
                }
                ("System.Threading", "ParameterizedThreadStart", ".ctor") => {
                    Some(IntrinsicMethod::Runtime(RuntimeOp::DelegateCtor(false)))
                }
                ("System", "Action", ".ctor") => {
                    Some(IntrinsicMethod::Runtime(RuntimeOp::DelegateCtor(false)))
                }
                ("System.Threading", "Thread", ".ctor") => {
                    Some(IntrinsicMethod::Runtime(RuntimeOp::ThreadCtor))
                }
                ("System.Threading", "Thread", "Start") => {
                    Some(IntrinsicMethod::Runtime(RuntimeOp::Start))
                }
                ("System.Threading", "Thread", "Join") => {
                    Some(IntrinsicMethod::Runtime(RuntimeOp::Join))
                }
                ("System.Threading", "Thread", "get_ManagedThreadId") => {
                    Some(IntrinsicMethod::Runtime(RuntimeOp::CurrentId))
                }
                ("System.Threading.Tasks", "Task", "Run") => {
                    Some(IntrinsicMethod::Runtime(RuntimeOp::Run))
                }
                ("System.Threading.Tasks", "Task", "Delay") => {
                    Some(IntrinsicMethod::Runtime(RuntimeOp::Delay))
                }
                ("System.Threading.Tasks", "Task", "Wait") => {
                    Some(IntrinsicMethod::Runtime(RuntimeOp::Wait))
                }
                ("System.Threading.Tasks", "Task", "get_IsCompleted") => {
                    Some(IntrinsicMethod::Runtime(RuntimeOp::IsCompleted))
                }
                ("System.Runtime.CompilerServices", "AsyncTaskMethodBuilder", "Create") => {
                    Some(IntrinsicMethod::Runtime(RuntimeOp::BuilderCreate))
                }
                ("System.Runtime.CompilerServices", "AsyncTaskMethodBuilder", "get_Task") => {
                    Some(IntrinsicMethod::Runtime(RuntimeOp::BuilderTask))
                }
                ("System.Runtime.CompilerServices", "AsyncTaskMethodBuilder", "SetResult") => {
                    Some(IntrinsicMethod::Runtime(RuntimeOp::Complete))
                }
                ("System.Runtime.CompilerServices", "TaskAwaiter", "get_IsCompleted") => {
                    Some(IntrinsicMethod::Runtime(RuntimeOp::AwaiterCompleted))
                }
                ("System.Runtime.CompilerServices", "TaskAwaiter", "GetResult") => {
                    Some(IntrinsicMethod::Runtime(RuntimeOp::GetResult))
                }
                ("System.Runtime.CompilerServices", "AsyncTaskMethodBuilder", "Start") => {
                    builder_start_refs.insert(0x0A00_0000 | row_i, true);
                    None
                }
                ("System.Runtime.CompilerServices", "AsyncTaskMethodBuilder", "AwaitUnsafeOnCompleted") => {
                    builder_start_refs.insert(0x0A00_0000 | row_i, false);
                    None
                }
                ("System.Runtime.CompilerServices", "TaskAwaiter", "OnCompleted") => {
                    Some(IntrinsicMethod::Runtime(RuntimeOp::OnCompleted))
                }
                ("System.Threading.Tasks", "Task", "GetAwaiter") => {
                    Some(IntrinsicMethod::Runtime(RuntimeOp::GetAwaiter))
                }
                _ => None,
            };
            let intr = intr.or_else(|| {
                let mut s_off = 0usize;
                let cc = *sig.get(s_off)?;
                s_off += 1;
                if cc & 0x10 != 0 {
                    let _ = compressed_uint(sig, &mut s_off);
                }
                let pcount = compressed_uint(sig, &mut s_off).unwrap_or(0) as u8;
                let has_this = u8::from((cc & 0x20) != 0);
                let argc = has_this.saturating_add(pcount);
                let ret_type = sig.get(s_off).copied().unwrap_or(0x01);
                if name == ".ctor" || ret_type == 0x01 {
                    Some(IntrinsicMethod::Noop(argc))
                } else if matches!(ret_type, 0x02..=0x0B) {
                    Some(IntrinsicMethod::NoopRetZero(argc))
                } else {
                    Some(IntrinsicMethod::NoopRetNull(argc))
                }
            });
            if let Some(op) = intr {
                asm.register_intrinsic(token, op);
            } else {
                asm.public_methods.insert((token, format!("{ns}.{tname}::{name}")), None);
            }
        }
    }

    // MethodSpec (0x2B00_0001..)
    if let Some(mut off) = method_spec_off {
        for row_i in 1..=rows[0x2B] {
            let method_coded = read_idx(s_tables, &mut off, method_def_or_ref_sz)
                .ok_or(ClrPeError::InvalidMetadata)?;
            let inst_i = read_idx(s_tables, &mut off, blob_sz).ok_or(ClrPeError::InvalidMetadata)?;
            let method_tok = if method_coded & 1 == 0 {
                0x0600_0000 | (method_coded as u32 >> 1)
            } else {
                0x0A00_0000 | (method_coded as u32 >> 1)
            };
            if let Some(&is_start) = builder_start_refs.get(&method_tok) {
                if let Some(sig) = read_blob(s_blob, inst_i) {
                    let mut s_off = 0usize;
                    if sig.get(s_off) == Some(&0x0A) {
                        s_off += 1;
                        let argc = compressed_uint(sig, &mut s_off).unwrap_or(0);
                        let mut last_type = 0u32;
                        for _ in 0..argc {
                            let Some(elem) = sig.get(s_off).copied() else {
                                break;
                            };
                            s_off += 1;
                            if matches!(elem, 0x11 | 0x12) {
                                if let Some(enc) = compressed_uint(sig, &mut s_off) {
                                    if enc & 3 == 0 {
                                        last_type = 0x0200_0000 | (enc as u32 >> 2);
                                    }
                                }
                            }
                        }
                        if let Some(&move_next) = move_next_by_type.get(&last_type) {
                            let op = if is_start {
                                RuntimeOp::BuilderStart(move_next)
                            } else {
                                RuntimeOp::Suspend(move_next)
                            };
                            asm.register_intrinsic(0x2B00_0000 | row_i, IntrinsicMethod::Runtime(op));
                        }
                    }
                }
            }
        }
    }

    // ModuleRef (0x1A) + ImplMap (0x1C) — P/Invoke metadata (ported from Mono metadata/loader.c).
    if let Some(mut off) = module_ref_off {
        for row in 1..=rows[0x1A] {
            let name_i = read_idx(s_tables, &mut off, str_sz).ok_or(ClrPeError::InvalidMetadata)?;
            asm.module_refs
                .insert(0x1A00_0000 | row, read_cstr(s_strings, name_i));
        }
    }
    if let Some(mut off) = impl_map_off {
        let member_forwarded_sz = coded_sz(&[0x04, 0x06], 1);
        let module_ref_idx_sz = idx_sz(0x1A);
        for _ in 0..rows[0x1C] {
            let flags = u16_le(s_tables, off).ok_or(ClrPeError::InvalidMetadata)?;
            off += 2;
            let member_forwarded =
                read_idx(s_tables, &mut off, member_forwarded_sz).ok_or(ClrPeError::InvalidMetadata)?;
            let import_name_i =
                read_idx(s_tables, &mut off, str_sz).ok_or(ClrPeError::InvalidMetadata)?;
            let import_scope =
                read_idx(s_tables, &mut off, module_ref_idx_sz).ok_or(ClrPeError::InvalidMetadata)?;

            // MemberForwarded tag: 0 = Field (0x04), 1 = MethodDef (0x06)
            if (member_forwarded & 1) == 1 {
                let method_row = (member_forwarded >> 1) as u32;
                if method_row != 0 {
                    let module_name = asm
                        .module_refs
                        .get(&(0x1A00_0000 | (import_scope as u32)))
                        .cloned()
                        .unwrap_or_default();
                    asm.pinvoke_map.insert(
                        0x0600_0000 | method_row,
                        PInvokeInfo {
                            flags: PInvokeFlags(flags),
                            import_name: read_cstr(s_strings, import_name_i),
                            module_name,
                        },
                    );
                }
            }
        }
    }

    // InterfaceImpl (0x09) + MethodImpl (0x19) — interface/override mapping (Mono metadata/class-init.c).
    if let Some(mut off) = interface_impl_off {
        let type_def_idx_sz = idx_sz(0x02);
        for _ in 0..rows[0x09] {
            let class_row =
                read_idx(s_tables, &mut off, type_def_idx_sz).ok_or(ClrPeError::InvalidMetadata)? as u32;
            let iface_coded =
                read_idx(s_tables, &mut off, type_def_or_ref_sz).ok_or(ClrPeError::InvalidMetadata)? as u32;
            let iface_tok = match iface_coded & 0x3 {
                0 => 0x0200_0000 | (iface_coded >> 2),
                1 => 0x0100_0000 | (iface_coded >> 2),
                2 => 0x1B00_0000 | (iface_coded >> 2),
                _ => 0,
            };
            if class_row != 0 && iface_tok != 0 {
                asm.interface_impls
                    .entry(0x0200_0000 | class_row)
                    .or_default()
                    .push(iface_tok);
            }
        }
    }
    if let Some(mut off) = method_impl_off {
        let type_def_idx_sz = idx_sz(0x02);
        for _ in 0..rows[0x19] {
            let class_row =
                read_idx(s_tables, &mut off, type_def_idx_sz).ok_or(ClrPeError::InvalidMetadata)? as u32;
            let body_coded =
                read_idx(s_tables, &mut off, method_def_or_ref_sz).ok_or(ClrPeError::InvalidMetadata)? as u32;
            let decl_coded =
                read_idx(s_tables, &mut off, method_def_or_ref_sz).ok_or(ClrPeError::InvalidMetadata)? as u32;
            let decode_method = |c: u32| -> u32 {
                let row = c >> 1;
                if row == 0 {
                    0
                } else if (c & 1) == 0 {
                    0x0600_0000 | row
                } else {
                    0x0A00_0000 | row
                }
            };
            let body_tok = decode_method(body_coded);
            let decl_tok = decode_method(decl_coded);
            if class_row != 0 && body_tok != 0 && decl_tok != 0 {
                asm.method_impls
                    .insert((0x0200_0000 | class_row, decl_tok), body_tok);
            }
        }
    }

    // Constant (0x0B) + FieldRVA (0x1D) — constant/static field initialization (Mono metadata/metadata.c).
    if let Some(mut off) = constant_off {
        let has_constant_sz = coded_sz(&[0x04, 0x08, 0x17], 2);
        for _ in 0..rows[0x0B] {
            off += 2; // Type (1) + Padding (1)
            let parent_coded =
                read_idx(s_tables, &mut off, has_constant_sz).ok_or(ClrPeError::InvalidMetadata)? as u32;
            let val_idx = read_idx(s_tables, &mut off, blob_sz).ok_or(ClrPeError::InvalidMetadata)?;
            let parent_tok = match parent_coded & 0x3 {
                0 => 0x0400_0000 | (parent_coded >> 2),
                1 => 0x0800_0000 | (parent_coded >> 2),
                2 => 0x1700_0000 | (parent_coded >> 2),
                _ => 0,
            };
            if parent_tok != 0 {
                if let Some(blob) = read_blob(s_blob, val_idx) {
                    asm.constants.insert(parent_tok, blob.to_vec());
                }
            }
        }
    }
    if let Some(mut off) = field_rva_off {
        let field_idx_sz = idx_sz(0x04);
        for _ in 0..rows[0x1D] {
            let rva = u32_le(s_tables, off).ok_or(ClrPeError::InvalidMetadata)?;
            off += 4;
            let field_row =
                read_idx(s_tables, &mut off, field_idx_sz).ok_or(ClrPeError::InvalidMetadata)? as u32;
            if field_row != 0 {
                asm.field_rvas.insert(0x0400_0000 | field_row, rva);
            }
        }
    }

    // GenericParam (0x2A) + GenericParamConstraint (0x2C) — generic parameters (Mono metadata/metadata.c).
    if let Some(mut off) = generic_param_off {
        let type_or_method_def_sz = coded_sz(&[0x02, 0x06], 1);
        for _ in 0..rows[0x2A] {
            let number = u16_le(s_tables, off).ok_or(ClrPeError::InvalidMetadata)?;
            let flags = u16_le(s_tables, off + 2).ok_or(ClrPeError::InvalidMetadata)?;
            off += 4;
            let owner_coded =
                read_idx(s_tables, &mut off, type_or_method_def_sz).ok_or(ClrPeError::InvalidMetadata)? as u32;
            let name_i = read_idx(s_tables, &mut off, str_sz).ok_or(ClrPeError::InvalidMetadata)?;
            let owner_row = owner_coded >> 1;
            if owner_row != 0 {
                let owner_tok = if (owner_coded & 1) == 0 {
                    0x0200_0000 | owner_row
                } else {
                    0x0600_0000 | owner_row
                };
                asm.generic_params
                    .entry(owner_tok)
                    .or_default()
                    .push(GenericParamInfo {
                        number,
                        flags,
                        name: read_cstr(s_strings, name_i),
                    });
            }
        }
    }
    if let Some(mut off) = generic_param_constraint_off {
        let gp_idx_sz = idx_sz(0x2A);
        for _ in 0..rows[0x2C] {
            let gp_row =
                read_idx(s_tables, &mut off, gp_idx_sz).ok_or(ClrPeError::InvalidMetadata)? as u32;
            let constraint_coded =
                read_idx(s_tables, &mut off, type_def_or_ref_sz).ok_or(ClrPeError::InvalidMetadata)? as u32;
            let constraint_tok = match constraint_coded & 0x3 {
                0 => 0x0200_0000 | (constraint_coded >> 2),
                1 => 0x0100_0000 | (constraint_coded >> 2),
                2 => 0x1B00_0000 | (constraint_coded >> 2),
                _ => 0,
            };
            if gp_row != 0 && constraint_tok != 0 {
                asm.generic_param_constraints
                    .entry(0x2A00_0000 | gp_row)
                    .or_default()
                    .push(constraint_tok);
            }
        }
    }

    // TypeSpec (0x1B) + CustomAttribute (0x0C) — generic/array type specs and attributes (Mono metadata/reflection.c).
    if let Some(mut off) = type_spec_off {
        for row in 1..=rows[0x1B] {
            let sig_idx = read_idx(s_tables, &mut off, blob_sz).ok_or(ClrPeError::InvalidMetadata)?;
            if let Some(blob) = read_blob(s_blob, sig_idx) {
                asm.type_specs.insert(0x1B00_0000 | row, blob.to_vec());
            }
        }
    }
    if let Some(mut off) = custom_attr_off {
        let has_ca_sz = coded_sz(
            &[0x06, 0x04, 0x01, 0x02, 0x08, 0x09, 0x0A, 0x00, 0x0E, 0x17, 0x14, 0x11, 0x1A, 0x1B, 0x20, 0x23, 0x26, 0x27, 0x28],
            5,
        );
        let ca_type_sz = coded_sz(&[0x06, 0x0A], 3);
        for _ in 0..rows[0x0C] {
            let parent_coded =
                read_idx(s_tables, &mut off, has_ca_sz).ok_or(ClrPeError::InvalidMetadata)? as u32;
            let ctor_coded =
                read_idx(s_tables, &mut off, ca_type_sz).ok_or(ClrPeError::InvalidMetadata)? as u32;
            let val_idx = read_idx(s_tables, &mut off, blob_sz).ok_or(ClrPeError::InvalidMetadata)?;
            let parent_tbl = match parent_coded & 0x1F {
                0 => 0x06, 1 => 0x04, 2 => 0x01, 3 => 0x02, 4 => 0x08, 5 => 0x09,
                6 => 0x0A, 7 => 0x00, 8 => 0x0E, 9 => 0x17, 10 => 0x14, 11 => 0x11,
                12 => 0x1A, 13 => 0x1B, 14 => 0x20, 15 => 0x23, 16 => 0x26, 17 => 0x27,
                18 => 0x28, _ => 0xFF,
            };
            let parent_row = parent_coded >> 5;
            let ctor_row = ctor_coded >> 3;
            let ctor_tok = match ctor_coded & 0x7 {
                2 if ctor_row != 0 => 0x0600_0000 | ctor_row,
                3 if ctor_row != 0 => 0x0A00_0000 | ctor_row,
                _ => 0,
            };
            if parent_tbl != 0xFF && parent_row != 0 && ctor_tok != 0 {
                let parent_tok = (parent_tbl << 24) | parent_row;
                let value = read_blob(s_blob, val_idx).map(|b| b.to_vec()).unwrap_or_default();
                asm.custom_attributes
                    .entry(parent_tok)
                    .or_default()
                    .push(CustomAttributeInfo { ctor_token: ctor_tok, value });
            }
        }
    }

    // StandAloneSig (0x11) + MethodSpec (0x2B) — local/calli signatures and generic method specs (Mono metadata/metadata.c).
    if let Some(mut off) = standalone_sig_off {
        for row in 1..=rows[0x11] {
            let sig_idx = read_idx(s_tables, &mut off, blob_sz).ok_or(ClrPeError::InvalidMetadata)?;
            if let Some(blob) = read_blob(s_blob, sig_idx) {
                asm.standalone_sigs.insert(0x1100_0000 | row, blob.to_vec());
            }
        }
    }
    if let Some(mut off) = method_spec_off {
        for row in 1..=rows[0x2B] {
            let method_coded =
                read_idx(s_tables, &mut off, method_def_or_ref_sz).ok_or(ClrPeError::InvalidMetadata)? as u32;
            let inst_idx = read_idx(s_tables, &mut off, blob_sz).ok_or(ClrPeError::InvalidMetadata)?;
            let method_row = method_coded >> 1;
            let method_tok = if method_row == 0 {
                0
            } else if (method_coded & 1) == 0 {
                0x0600_0000 | method_row
            } else {
                0x0A00_0000 | method_row
            };
            if method_tok != 0 {
                let instantiation = read_blob(s_blob, inst_idx).map(|b| b.to_vec()).unwrap_or_default();
                asm.method_specs.insert(
                    0x2B00_0000 | row,
                    MethodSpecInfo {
                        method_token: method_tok,
                        instantiation,
                    },
                );
            }
        }
    }

    // DeclSecurity (0x0E) + ManifestResource (0x28) — security permissions and manifest resources (Mono metadata/metadata.c).
    if let Some(mut off) = decl_security_off {
        let has_decl_sec_sz = coded_sz(&[0x02, 0x06, 0x20], 2);
        for _ in 0..rows[0x0E] {
            let action = u16_le(s_tables, off).ok_or(ClrPeError::InvalidMetadata)?;
            off += 2;
            let parent_coded =
                read_idx(s_tables, &mut off, has_decl_sec_sz).ok_or(ClrPeError::InvalidMetadata)? as u32;
            let perm_idx = read_idx(s_tables, &mut off, blob_sz).ok_or(ClrPeError::InvalidMetadata)?;
            let parent_row = parent_coded >> 2;
            let parent_tok = match parent_coded & 0x3 {
                0 if parent_row != 0 => 0x0200_0000 | parent_row,
                1 if parent_row != 0 => 0x0600_0000 | parent_row,
                2 if parent_row != 0 => 0x2000_0000 | parent_row,
                _ => 0,
            };
            if parent_tok != 0 {
                let permission_set = read_blob(s_blob, perm_idx).map(|b| b.to_vec()).unwrap_or_default();
                asm.decl_security
                    .entry(parent_tok)
                    .or_default()
                    .push(DeclSecurityInfo {
                        action,
                        permission_set,
                    });
            }
        }
    }
    if let Some(mut off) = manifest_resource_off {
        let impl_sz = coded_sz(&[0x26, 0x23, 0x27], 2);
        for row in 1..=rows[0x28] {
            let offset = u32_le(s_tables, off).ok_or(ClrPeError::InvalidMetadata)?;
            let flags = u32_le(s_tables, off + 4).ok_or(ClrPeError::InvalidMetadata)?;
            off += 8;
            let name_i = read_idx(s_tables, &mut off, str_sz).ok_or(ClrPeError::InvalidMetadata)?;
            let impl_coded =
                read_idx(s_tables, &mut off, impl_sz).ok_or(ClrPeError::InvalidMetadata)? as u32;
            let impl_row = impl_coded >> 2;
            let implementation_token = match impl_coded & 0x3 {
                0 if impl_row != 0 => 0x2600_0000 | impl_row,
                1 if impl_row != 0 => 0x2300_0000 | impl_row,
                2 if impl_row != 0 => 0x2700_0000 | impl_row,
                _ => 0,
            };
            asm.manifest_resources.insert(
                0x2800_0000 | row,
                ManifestResourceInfo {
                    offset,
                    flags,
                    name: read_cstr(s_strings, name_i),
                    implementation_token,
                },
            );
        }
    }

    // ExportedType (0x27) + NestedClass (0x29) — type forwarding and nested class hierarchy (Mono metadata/metadata.c).
    if let Some(mut off) = exported_type_off {
        let impl_sz = coded_sz(&[0x26, 0x23, 0x27], 2);
        for row in 1..=rows[0x27] {
            let flags = u32_le(s_tables, off).ok_or(ClrPeError::InvalidMetadata)?;
            let type_def_id = u32_le(s_tables, off + 4).ok_or(ClrPeError::InvalidMetadata)?;
            off += 8;
            let name_i = read_idx(s_tables, &mut off, str_sz).ok_or(ClrPeError::InvalidMetadata)?;
            let ns_i = read_idx(s_tables, &mut off, str_sz).ok_or(ClrPeError::InvalidMetadata)?;
            let impl_coded =
                read_idx(s_tables, &mut off, impl_sz).ok_or(ClrPeError::InvalidMetadata)? as u32;
            let impl_row = impl_coded >> 2;
            let implementation_token = match impl_coded & 0x3 {
                0 if impl_row != 0 => 0x2600_0000 | impl_row,
                1 if impl_row != 0 => 0x2300_0000 | impl_row,
                2 if impl_row != 0 => 0x2700_0000 | impl_row,
                _ => 0,
            };
            asm.exported_types.insert(
                0x2700_0000 | row,
                ExportedTypeInfo {
                    flags,
                    type_def_id,
                    name: read_cstr(s_strings, name_i),
                    namespace: read_cstr(s_strings, ns_i),
                    implementation_token,
                },
            );
        }
    }
    if let Some(mut off) = nested_class_off {
        let td_idx_sz = idx_sz(0x02);
        for _ in 0..rows[0x29] {
            let nested_row =
                read_idx(s_tables, &mut off, td_idx_sz).ok_or(ClrPeError::InvalidMetadata)? as u32;
            let enclosing_row =
                read_idx(s_tables, &mut off, td_idx_sz).ok_or(ClrPeError::InvalidMetadata)? as u32;
            if nested_row != 0 && enclosing_row != 0 {
                asm.nested_classes
                    .insert(0x0200_0000 | nested_row, 0x0200_0000 | enclosing_row);
            }
        }
    }

    // AssemblyRef (0x23) + File (0x26) — referenced assemblies and module files (Mono metadata/assembly.c).
    if let Some(mut off) = assembly_ref_off {
        for row in 1..=rows[0x23] {
            let major_version = u16_le(s_tables, off).ok_or(ClrPeError::InvalidMetadata)?;
            let minor_version = u16_le(s_tables, off + 2).ok_or(ClrPeError::InvalidMetadata)?;
            let build_number = u16_le(s_tables, off + 4).ok_or(ClrPeError::InvalidMetadata)?;
            let revision_number = u16_le(s_tables, off + 6).ok_or(ClrPeError::InvalidMetadata)?;
            let flags = u32_le(s_tables, off + 8).ok_or(ClrPeError::InvalidMetadata)?;
            off += 12;
            let _pubkey_idx = read_idx(s_tables, &mut off, blob_sz).ok_or(ClrPeError::InvalidMetadata)?;
            let name_i = read_idx(s_tables, &mut off, str_sz).ok_or(ClrPeError::InvalidMetadata)?;
            let culture_i = read_idx(s_tables, &mut off, str_sz).ok_or(ClrPeError::InvalidMetadata)?;
            let _hash_idx = read_idx(s_tables, &mut off, blob_sz).ok_or(ClrPeError::InvalidMetadata)?;
            asm.assembly_refs.insert(
                0x2300_0000 | row,
                AssemblyRefInfo {
                    major_version,
                    minor_version,
                    build_number,
                    revision_number,
                    flags,
                    name: read_cstr(s_strings, name_i),
                    culture: read_cstr(s_strings, culture_i),
                },
            );
        }
    }
    if let Some(mut off) = file_off {
        for row in 1..=rows[0x26] {
            let flags = u32_le(s_tables, off).ok_or(ClrPeError::InvalidMetadata)?;
            off += 4;
            let name_i = read_idx(s_tables, &mut off, str_sz).ok_or(ClrPeError::InvalidMetadata)?;
            let hash_idx = read_idx(s_tables, &mut off, blob_sz).ok_or(ClrPeError::InvalidMetadata)?;
            let hash_value = read_blob(s_blob, hash_idx).map(|b| b.to_vec()).unwrap_or_default();
            asm.files.insert(
                0x2600_0000 | row,
                AssemblyFileInfo {
                    flags,
                    name: read_cstr(s_strings, name_i),
                    hash_value,
                },
            );
        }
    }

    Ok(asm)
}
