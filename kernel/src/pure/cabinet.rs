// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Clean-room `#![no_std]` + `alloc` Microsoft Cabinet (`MSCF`) parser and extractor.
//! Supports uncompressed (`typeCompress == 0`) and MSZIP (`typeCompress == 1`) folders
//! with full bounds checking and no panics on malformed or truncated input.

#[cfg(test)]
extern crate alloc;

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

/// Magic bytes at offset 0 of every Microsoft Cabinet file (`"MSCF"`).
pub const CAB_MAGIC: [u8; 4] = *b"MSCF";

/// Compression type: no compression.
pub const COMPRESS_NONE: u16 = 0;
/// Compression type: MSZIP (`"CK"` + raw deflate stream per `CFDATA` block).
pub const COMPRESS_MSZIP: u16 = 1;

/// Header flag: previous cabinet fields (`szCabinetPrev`, `szDiskPrev`) present.
const FLAG_PREV_CABINET: u16 = 0x0001;
/// Header flag: next cabinet fields (`szCabinetNext`, `szDiskNext`) present.
const FLAG_NEXT_CABINET: u16 = 0x0002;
/// Header flag: reserve-size fields (`cbCFHeader`, `cbCFFolder`, `cbCFData`, `abReserve`) present.
const FLAG_RESERVE_PRESENT: u16 = 0x0004;

/// File attribute flag: `szName` is UTF-8 encoded.
const ATTRIB_NAME_UTF8: u16 = 0x0080;

/// Minimum size of `CFHEADER` in bytes.
const CFHEADER_MIN_SIZE: usize = 36;
/// Fixed part of `CFFILE` in bytes.
const CFFILE_FIXED_SIZE: usize = 16;
/// Fixed part of `CFDATA` in bytes.
const CFDATA_FIXED_SIZE: usize = 8;

/// Maximum uncompressed size of a single `CFDATA` block (32 KiB per CAB spec, allow up to 64 KiB).
const MAX_CFDATA_UNCOMP: usize = 65536;
/// Maximum total uncompressed bytes per folder to guard against malformed size bombs.
const MAX_FOLDER_UNCOMP: usize = 256 * 1024 * 1024;

/// Errors returned while parsing or extracting a Microsoft Cabinet archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CabError {
    /// Input is shorter than required or truncated mid-structure.
    Truncated,
    /// Missing or invalid `"MSCF"` signature or invalid header size.
    InvalidSignature,
    /// An offset, length, or index points outside the archive or folder bounds.
    OutOfBounds,
    /// Unsupported compression method (only NONE and MSZIP are supported).
    UnsupportedCompression(u16),
    /// Unsupported multi-cabinet continuation folder index.
    UnsupportedMultiCabinet,
    /// Corrupt `CFDATA` block (e.g. missing `"CK"` MSZIP signature, size mismatch, or inflate failure).
    CorruptData,
    /// Malformed or unterminated string in header or file entry.
    InvalidString,
}

impl fmt::Display for CabError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CabError::Truncated => write!(f, "truncated cabinet archive"),
            CabError::InvalidSignature => write!(f, "invalid cabinet signature or header"),
            CabError::OutOfBounds => write!(f, "cabinet offset or length out of bounds"),
            CabError::UnsupportedCompression(t) => write!(f, "unsupported compression type {t}"),
            CabError::UnsupportedMultiCabinet => write!(f, "multi-cabinet continuation not supported"),
            CabError::CorruptData => write!(f, "corrupt cabinet data block"),
            CabError::InvalidString => write!(f, "invalid or unterminated cabinet string"),
        }
    }
}

/// Parsed `CFHEADER` metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CabHeader {
    pub cb_cabinet: u32,
    pub coff_files: u32,
    pub version_minor: u8,
    pub version_major: u8,
    pub c_folders: u16,
    pub c_files: u16,
    pub flags: u16,
    pub set_id: u16,
    pub i_cabinet: u16,
    pub cb_cf_folder: u8,
    pub cb_cf_data: u8,
}

/// Parsed `CFFOLDER` entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CabFolder {
    pub coff_cab_start: u32,
    pub c_cf_data: u16,
    pub type_compress: u16,
}

/// Parsed `CFFILE` entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CabFile {
    pub name: String,
    pub cb_file: u32,
    pub uoff_folder_start: u32,
    pub i_folder: u16,
    pub date: u16,
    pub time: u16,
    pub attribs: u16,
}

/// Parsed Microsoft Cabinet (`MSCF`) archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CabinetArchive {
    pub header: CabHeader,
    pub folders: Vec<CabFolder>,
    pub files: Vec<CabFile>,
}

struct Cursor<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn new(data: &'a [u8], pos: usize) -> Result<Self, CabError> {
        if pos > data.len() {
            return Err(CabError::OutOfBounds);
        }
        Ok(Self { data, pos })
    }

    fn read_bytes(&mut self, len: usize) -> Result<&'a [u8], CabError> {
        let end = self.pos.checked_add(len).ok_or(CabError::OutOfBounds)?;
        let slice = self.data.get(self.pos..end).ok_or(CabError::Truncated)?;
        self.pos = end;
        Ok(slice)
    }

    fn read_u8(&mut self) -> Result<u8, CabError> {
        Ok(self.read_bytes(1)?[0])
    }

    fn read_u16_le(&mut self) -> Result<u16, CabError> {
        let b: [u8; 2] = self.read_bytes(2)?.try_into().map_err(|_| CabError::Truncated)?;
        Ok(u16::from_le_bytes(b))
    }

    fn read_u32_le(&mut self) -> Result<u32, CabError> {
        let b: [u8; 4] = self.read_bytes(4)?.try_into().map_err(|_| CabError::Truncated)?;
        Ok(u32::from_le_bytes(b))
    }

    fn skip(&mut self, len: usize) -> Result<(), CabError> {
        let end = self.pos.checked_add(len).ok_or(CabError::OutOfBounds)?;
        if end > self.data.len() {
            return Err(CabError::Truncated);
        }
        self.pos = end;
        Ok(())
    }

    fn read_cstr(&mut self, utf8: bool) -> Result<String, CabError> {
        let rem = self.data.get(self.pos..).ok_or(CabError::Truncated)?;
        let nul = rem.iter().position(|&b| b == 0).ok_or(CabError::InvalidString)?;
        let raw = &rem[..nul];
        self.pos += nul + 1;
        if utf8 {
            let s = core::str::from_utf8(raw).map_err(|_| CabError::InvalidString)?;
            Ok(String::from(s))
        } else {
            Ok(String::from_utf8_lossy(raw).into_owned())
        }
    }
}

impl CabinetArchive {
    /// Returns `true` if `data` starts with a plausible `MSCF` cabinet header.
    pub fn is_cabinet(data: &[u8]) -> bool {
        if data.len() < CFHEADER_MIN_SIZE {
            return false;
        }
        if data[0..4] != CAB_MAGIC {
            return false;
        }
        let cb_cabinet = u32::from_le_bytes([data[8], data[9], data[10], data[11]]);
        (cb_cabinet as usize) >= CFHEADER_MIN_SIZE
    }

    /// Parses `CFHEADER`, `CFFOLDER`, and `CFFILE` tables from `data`.
    pub fn parse(data: &[u8]) -> Result<CabinetArchive, CabError> {
        if data.len() < CFHEADER_MIN_SIZE {
            return Err(CabError::Truncated);
        }
        let mut cur = Cursor::new(data, 0)?;
        let sig = cur.read_bytes(4)?;
        if sig != CAB_MAGIC {
            return Err(CabError::InvalidSignature);
        }
        let _reserved1 = cur.read_u32_le()?;
        let cb_cabinet = cur.read_u32_le()?;
        if (cb_cabinet as usize) < CFHEADER_MIN_SIZE {
            return Err(CabError::InvalidSignature);
        }
        if (cb_cabinet as usize) > data.len() {
            return Err(CabError::Truncated);
        }
        let cab_data = &data[..cb_cabinet as usize];
        cur = Cursor::new(cab_data, 12)?;

        let _reserved2 = cur.read_u32_le()?;
        let coff_files = cur.read_u32_le()?;
        let _reserved3 = cur.read_u32_le()?;
        let version_minor = cur.read_u8()?;
        let version_major = cur.read_u8()?;
        let c_folders = cur.read_u16_le()?;
        let c_files = cur.read_u16_le()?;
        let flags = cur.read_u16_le()?;
        let set_id = cur.read_u16_le()?;
        let i_cabinet = cur.read_u16_le()?;

        let mut cb_cf_folder = 0u8;
        let mut cb_cf_data = 0u8;
        if flags & FLAG_RESERVE_PRESENT != 0 {
            let cb_cf_header = cur.read_u16_le()? as usize;
            cb_cf_folder = cur.read_u8()?;
            cb_cf_data = cur.read_u8()?;
            cur.skip(cb_cf_header)?;
        }
        if flags & FLAG_PREV_CABINET != 0 {
            let _ = cur.read_cstr(false)?;
            let _ = cur.read_cstr(false)?;
        }
        if flags & FLAG_NEXT_CABINET != 0 {
            let _ = cur.read_cstr(false)?;
            let _ = cur.read_cstr(false)?;
        }

        let header = CabHeader {
            cb_cabinet,
            coff_files,
            version_minor,
            version_major,
            c_folders,
            c_files,
            flags,
            set_id,
            i_cabinet,
            cb_cf_folder,
            cb_cf_data,
        };

        let mut folders = Vec::with_capacity(c_folders as usize);
        for _ in 0..c_folders {
            let coff_cab_start = cur.read_u32_le()?;
            let c_cf_data = cur.read_u16_le()?;
            let type_compress = cur.read_u16_le()?;
            cur.skip(cb_cf_folder as usize)?;
            folders.push(CabFolder {
                coff_cab_start,
                c_cf_data,
                type_compress,
            });
        }

        let mut files_cur = Cursor::new(cab_data, coff_files as usize)?;
        let mut files = Vec::with_capacity(c_files as usize);
        for _ in 0..c_files {
            if files_cur.pos.checked_add(CFFILE_FIXED_SIZE).is_none() {
                return Err(CabError::OutOfBounds);
            }
            let cb_file = files_cur.read_u32_le()?;
            let uoff_folder_start = files_cur.read_u32_le()?;
            let i_folder = files_cur.read_u16_le()?;
            let date = files_cur.read_u16_le()?;
            let time = files_cur.read_u16_le()?;
            let attribs = files_cur.read_u16_le()?;
            let name = files_cur.read_cstr(attribs & ATTRIB_NAME_UTF8 != 0)?;
            if name.is_empty() {
                return Err(CabError::InvalidString);
            }
            if i_folder >= 0xFFFD {
                return Err(CabError::UnsupportedMultiCabinet);
            }
            if i_folder >= c_folders {
                return Err(CabError::OutOfBounds);
            }
            files.push(CabFile {
                name,
                cb_file,
                uoff_folder_start,
                i_folder,
                date,
                time,
                attribs,
            });
        }

        Ok(CabinetArchive {
            header,
            folders,
            files,
        })
    }

    /// Decompresses all folders and extracts every file as `(filename, bytes)`.
    pub fn extract_all(&self, data: &[u8]) -> Result<Vec<(String, Vec<u8>)>, CabError> {
        let cab_len = self.header.cb_cabinet as usize;
        let cab_data = data.get(..cab_len).ok_or(CabError::Truncated)?;

        let mut folder_streams = Vec::with_capacity(self.folders.len());
        for folder in &self.folders {
            let comp_method = folder.type_compress & 0x000F;
            if comp_method != COMPRESS_NONE && comp_method != COMPRESS_MSZIP {
                return Err(CabError::UnsupportedCompression(folder.type_compress));
            }

            let mut cur = Cursor::new(cab_data, folder.coff_cab_start as usize)?;
            let mut stream = Vec::new();
            for _ in 0..folder.c_cf_data {
                if cur.pos.checked_add(CFDATA_FIXED_SIZE).is_none() {
                    return Err(CabError::OutOfBounds);
                }
                let _csum = cur.read_u32_le()?;
                let cb_data = cur.read_u16_le()? as usize;
                let cb_uncomp = cur.read_u16_le()? as usize;
                if cb_uncomp > MAX_CFDATA_UNCOMP {
                    return Err(CabError::CorruptData);
                }
                let next_total = stream
                    .len()
                    .checked_add(cb_uncomp)
                    .ok_or(CabError::OutOfBounds)?;
                if next_total > MAX_FOLDER_UNCOMP {
                    return Err(CabError::OutOfBounds);
                }

                cur.skip(self.header.cb_cf_data as usize)?;
                let payload = cur.read_bytes(cb_data)?;

                match comp_method {
                    COMPRESS_NONE => {
                        if cb_data != cb_uncomp {
                            return Err(CabError::CorruptData);
                        }
                        stream.extend_from_slice(payload);
                    }
                    COMPRESS_MSZIP => {
                        if payload.len() < 2 || &payload[0..2] != b"CK" {
                            return Err(CabError::CorruptData);
                        }
                        let raw = miniz_oxide::inflate::decompress_to_vec(&payload[2..])
                            .map_err(|_| CabError::CorruptData)?;
                        if raw.len() != cb_uncomp {
                            return Err(CabError::CorruptData);
                        }
                        stream.extend_from_slice(&raw);
                    }
                    _ => return Err(CabError::UnsupportedCompression(folder.type_compress)),
                }
            }
            folder_streams.push(stream);
        }

        let mut out = Vec::with_capacity(self.files.len());
        for file in &self.files {
            let folder_buf = folder_streams
                .get(file.i_folder as usize)
                .ok_or(CabError::OutOfBounds)?;
            let start = file.uoff_folder_start as usize;
            let end = start
                .checked_add(file.cb_file as usize)
                .ok_or(CabError::OutOfBounds)?;
            let bytes = folder_buf.get(start..end).ok_or(CabError::OutOfBounds)?;
            out.push((file.name.clone(), bytes.to_vec()));
        }

        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    struct CabFileSpec<'a> {
        name: &'a str,
        data: &'a [u8],
        attribs: u16,
    }

    fn build_synthetic_cab(
        files: &[CabFileSpec<'_>],
        type_compress: u16,
        flags: u16,
        reserve: Option<(u16, u8, u8)>,
    ) -> Vec<u8> {
        let mut folder_raw = Vec::new();
        let mut file_offsets = Vec::with_capacity(files.len());
        for f in files {
            file_offsets.push(folder_raw.len() as u32);
            folder_raw.extend_from_slice(f.data);
        }

        let mut blocks: Vec<(Vec<u8>, usize)> = Vec::new();
        if folder_raw.is_empty() {
            // 0-byte file still needs at least 0 blocks or 1 empty block; emit 1 empty block if any files.
            if !files.is_empty() {
                let payload = match type_compress {
                    COMPRESS_NONE => Vec::new(),
                    COMPRESS_MSZIP => {
                        let mut p = b"CK".to_vec();
                        p.extend_from_slice(&miniz_oxide::deflate::compress_to_vec(&[], 6));
                        p
                    }
                    _ => Vec::new(),
                };
                blocks.push((payload, 0));
            }
        } else {
            for chunk in folder_raw.chunks(32768) {
                let payload = match type_compress {
                    COMPRESS_NONE => chunk.to_vec(),
                    COMPRESS_MSZIP => {
                        let mut p = b"CK".to_vec();
                        p.extend_from_slice(&miniz_oxide::deflate::compress_to_vec(chunk, 6));
                        p
                    }
                    _ => chunk.to_vec(),
                };
                blocks.push((payload, chunk.len()));
            }
        }

        let mut out = Vec::new();
        // CFHEADER (36 bytes)
        out.extend_from_slice(&CAB_MAGIC);
        out.extend_from_slice(&0u32.to_le_bytes()); // reserved1
        out.extend_from_slice(&0u32.to_le_bytes()); // cbCabinet placeholder
        out.extend_from_slice(&0u32.to_le_bytes()); // reserved2
        out.extend_from_slice(&0u32.to_le_bytes()); // coffFiles placeholder
        out.extend_from_slice(&0u32.to_le_bytes()); // reserved3
        out.push(3); // versionMinor
        out.push(1); // versionMajor
        out.extend_from_slice(&1u16.to_le_bytes()); // cFolders
        out.extend_from_slice(&(files.len() as u16).to_le_bytes()); // cFiles
        out.extend_from_slice(&flags.to_le_bytes());
        out.extend_from_slice(&0x1234u16.to_le_bytes()); // setID
        out.extend_from_slice(&0u16.to_le_bytes()); // iCabinet

        let (cb_cf_folder, cb_cf_data) = if flags & FLAG_RESERVE_PRESENT != 0 {
            let (h, fld, dat) = reserve.unwrap_or((0, 0, 0));
            out.extend_from_slice(&h.to_le_bytes());
            out.push(fld);
            out.push(dat);
            out.resize(out.len() + h as usize, 0xAA);
            (fld, dat)
        } else {
            (0, 0)
        };
        if flags & FLAG_PREV_CABINET != 0 {
            out.extend_from_slice(b"prev.cab\0disk1\0");
        }
        if flags & FLAG_NEXT_CABINET != 0 {
            out.extend_from_slice(b"next.cab\0disk2\0");
        }

        // CFFOLDER (at current pos)
        let folder_pos = out.len();
        out.extend_from_slice(&0u32.to_le_bytes()); // coffCabStart placeholder
        out.extend_from_slice(&(blocks.len() as u16).to_le_bytes());
        out.extend_from_slice(&type_compress.to_le_bytes());
        out.resize(out.len() + cb_cf_folder as usize, 0xBB);

        // CFFILEs
        let coff_files = out.len() as u32;
        for (idx, f) in files.iter().enumerate() {
            out.extend_from_slice(&(f.data.len() as u32).to_le_bytes());
            out.extend_from_slice(&file_offsets[idx].to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes()); // iFolder
            out.extend_from_slice(&0x5821u16.to_le_bytes()); // date
            out.extend_from_slice(&0x4000u16.to_le_bytes()); // time
            out.extend_from_slice(&f.attribs.to_le_bytes());
            out.extend_from_slice(f.name.as_bytes());
            out.push(0);
        }

        // CFDATA blocks
        let coff_cab_start = out.len() as u32;
        for (payload, uncomp_len) in blocks {
            out.extend_from_slice(&0u32.to_le_bytes()); // csum
            out.extend_from_slice(&(payload.len() as u16).to_le_bytes());
            out.extend_from_slice(&(uncomp_len as u16).to_le_bytes());
            out.resize(out.len() + cb_cf_data as usize, 0xCC);
            out.extend_from_slice(&payload);
        }

        let cb_cabinet = out.len() as u32;
        out[8..12].copy_from_slice(&cb_cabinet.to_le_bytes());
        out[16..20].copy_from_slice(&coff_files.to_le_bytes());
        out[folder_pos..folder_pos + 4].copy_from_slice(&coff_cab_start.to_le_bytes());
        out
    }

    #[test]
    fn is_cabinet_checks_magic_and_size() {
        assert!(!CabinetArchive::is_cabinet(b""));
        assert!(!CabinetArchive::is_cabinet(b"MSCF"));
        assert!(!CabinetArchive::is_cabinet(&[0u8; 36]));
        let cab = build_synthetic_cab(
            &[CabFileSpec {
                name: "hello.txt",
                data: b"hello",
                attribs: 0x20,
            }],
            COMPRESS_NONE,
            0,
            None,
        );
        assert!(CabinetArchive::is_cabinet(&cab));
    }

    #[test]
    fn parse_and_extract_uncompressed_multiple_files() {
        let big = vec![b'X'; 40000];
        let cab = build_synthetic_cab(
            &[
                CabFileSpec {
                    name: "dir\\alpha.txt",
                    data: b"Hello, CAB world!",
                    attribs: 0x20,
                },
                CabFileSpec {
                    name: "empty.bin",
                    data: b"",
                    attribs: 0x20,
                },
                CabFileSpec {
                    name: "large.bin",
                    data: &big,
                    attribs: ATTRIB_NAME_UTF8,
                },
            ],
            COMPRESS_NONE,
            0,
            None,
        );

        let parsed = CabinetArchive::parse(&cab).expect("parse uncompressed cab");
        assert_eq!(parsed.header.c_folders, 1);
        assert_eq!(parsed.header.c_files, 3);
        assert_eq!(parsed.folders[0].c_cf_data, 2);

        let extracted = parsed.extract_all(&cab).expect("extract uncompressed cab");
        assert_eq!(extracted.len(), 3);
        assert_eq!(extracted[0].0, "dir\\alpha.txt");
        assert_eq!(extracted[0].1, b"Hello, CAB world!");
        assert_eq!(extracted[1].0, "empty.bin");
        assert_eq!(extracted[1].1, b"");
        assert_eq!(extracted[2].0, "large.bin");
        assert_eq!(extracted[2].1, big);
    }

    #[test]
    fn parse_and_extract_mszip_with_reserve_and_flags() {
        let payload_a = b"The quick brown fox jumps over the lazy dog. ".repeat(50);
        let payload_b = b"MSZIP block boundary check! ".repeat(1500); // > 32 KiB
        let cab = build_synthetic_cab(
            &[
                CabFileSpec {
                    name: "fox.txt",
                    data: &payload_a,
                    attribs: 0x20,
                },
                CabFileSpec {
                    name: "boundary.txt",
                    data: &payload_b,
                    attribs: 0x20 | ATTRIB_NAME_UTF8,
                },
            ],
            COMPRESS_MSZIP,
            FLAG_RESERVE_PRESENT | FLAG_PREV_CABINET | FLAG_NEXT_CABINET,
            Some((8, 4, 2)),
        );

        let parsed = CabinetArchive::parse(&cab).expect("parse mszip cab");
        assert_eq!(parsed.header.cb_cf_folder, 4);
        assert_eq!(parsed.header.cb_cf_data, 2);
        assert_eq!(parsed.folders[0].type_compress, COMPRESS_MSZIP);

        let extracted = parsed.extract_all(&cab).expect("extract mszip cab");
        assert_eq!(extracted.len(), 2);
        assert_eq!(extracted[0].0, "fox.txt");
        assert_eq!(extracted[0].1, payload_a);
        assert_eq!(extracted[1].0, "boundary.txt");
        assert_eq!(extracted[1].1, payload_b);
    }

    #[test]
    fn rejects_malformed_and_truncated_cabs() {
        // Too short
        assert_eq!(CabinetArchive::parse(b"MSCF"), Err(CabError::Truncated));

        // Bad magic
        let mut bad_magic = build_synthetic_cab(
            &[CabFileSpec {
                name: "a.txt",
                data: b"abc",
                attribs: 0,
            }],
            COMPRESS_NONE,
            0,
            None,
        );
        bad_magic[0] = b'X';
        assert_eq!(CabinetArchive::parse(&bad_magic), Err(CabError::InvalidSignature));

        // Truncated cbCabinet
        let cab = build_synthetic_cab(
            &[CabFileSpec {
                name: "a.txt",
                data: b"abc",
                attribs: 0,
            }],
            COMPRESS_NONE,
            0,
            None,
        );
        let truncated = &cab[..cab.len() - 1];
        assert_eq!(CabinetArchive::parse(truncated), Err(CabError::Truncated));

        // Unsupported compression type (e.g. LZX = 3)
        let mut lzx = build_synthetic_cab(
            &[CabFileSpec {
                name: "a.txt",
                data: b"abc",
                attribs: 0,
            }],
            3,
            0,
            None,
        );
        let parsed_lzx = CabinetArchive::parse(&lzx).expect("header parses");
        assert_eq!(
            parsed_lzx.extract_all(&lzx),
            Err(CabError::UnsupportedCompression(3))
        );

        // Corrupt MSZIP signature (break 'CK')
        let mut bad_ck = build_synthetic_cab(
            &[CabFileSpec {
                name: "a.txt",
                data: b"hello mszip",
                attribs: 0,
            }],
            COMPRESS_MSZIP,
            0,
            None,
        );
        let parsed_ck = CabinetArchive::parse(&bad_ck).unwrap();
        let data_start = parsed_ck.folders[0].coff_cab_start as usize;
        bad_ck[data_start + 8] = b'X';
        assert_eq!(parsed_ck.extract_all(&bad_ck), Err(CabError::CorruptData));

        // Out-of-bounds file offset
        let coff_files = u32::from_le_bytes(lzx[16..20].try_into().unwrap()) as usize;
        lzx[coff_files + 4..coff_files + 8].copy_from_slice(&9999u32.to_le_bytes());
        // Change compression back to NONE to reach file extraction bounds check
        let mut oob = build_synthetic_cab(
            &[CabFileSpec {
                name: "a.txt",
                data: b"abc",
                attribs: 0,
            }],
            COMPRESS_NONE,
            0,
            None,
        );
        let cf = u32::from_le_bytes(oob[16..20].try_into().unwrap()) as usize;
        oob[cf + 4..cf + 8].copy_from_slice(&9999u32.to_le_bytes());
        let parsed_oob = CabinetArchive::parse(&oob).unwrap();
        assert_eq!(parsed_oob.extract_all(&oob), Err(CabError::OutOfBounds));

        // Multi-cabinet continuation folder index (>= 0xFFFD)
        let mut multi = build_synthetic_cab(
            &[CabFileSpec {
                name: "a.txt",
                data: b"abc",
                attribs: 0,
            }],
            COMPRESS_NONE,
            0,
            None,
        );
        let cf_multi = u32::from_le_bytes(multi[16..20].try_into().unwrap()) as usize;
        multi[cf_multi + 8..cf_multi + 10].copy_from_slice(&0xFFFFu16.to_le_bytes());
        assert_eq!(
            CabinetArchive::parse(&multi),
            Err(CabError::UnsupportedMultiCabinet)
        );

        // NONE compression with mismatched cbData vs cbUncomp
        let mut mismatch = build_synthetic_cab(
            &[CabFileSpec {
                name: "a.txt",
                data: b"abc",
                attribs: 0,
            }],
            COMPRESS_NONE,
            0,
            None,
        );
        let p_mis = CabinetArchive::parse(&mismatch).unwrap();
        let d_mis = p_mis.folders[0].coff_cab_start as usize;
        mismatch[d_mis + 6..d_mis + 8].copy_from_slice(&99u16.to_le_bytes());
        assert_eq!(p_mis.extract_all(&mismatch), Err(CabError::CorruptData));
    }
}
