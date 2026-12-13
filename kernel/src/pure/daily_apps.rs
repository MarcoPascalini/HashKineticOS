// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Wave 10 Track 7 (ST-DESK-02): Daily productivity suite core.
//! Pure `no_std` + `alloc` building blocks: UTF-8 `TextDocument`, fixed-point `CalcEngine`,
//! and bounds-checked `MediaProbe` (PNG/BMP/WAV/PDF). Zero `unsafe`, no floats.

#[cfg(test)]
extern crate alloc;

use alloc::{string::String, vec::Vec};

/// Fixed-point scale factor (10^6) used by `CalcEngine`.
pub const CALC_SCALE: i64 = 1_000_000;
/// Maximum recursion depth for `CalcEngine` expressions.
const MAX_CALC_DEPTH: usize = 64;
/// Maximum input size accepted by `MediaProbe` (64 MiB).
pub const MAX_MEDIA_BYTES: usize = 64 * 1024 * 1024;
/// Maximum image dimension (width or height) accepted by `MediaProbe`.
pub const MAX_IMAGE_DIM: u32 = 16_384;

// ---------------------------------------------------------------------------
// 1. TextDocument
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextError {
    InvalidOffset,
    EmptyNeedle,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum EditOp {
    Insert { pos: usize, text: String },
    Delete { pos: usize, text: String },
    Replace { pos: usize, old: String, new: String },
}

#[derive(Debug, Clone)]
pub struct TextDocument {
    buf: String,
    undo: Vec<EditOp>,
    redo: Vec<EditOp>,
    max_history: usize,
}

impl TextDocument {
    pub fn new(max_history: usize) -> Self {
        Self { buf: String::new(), undo: Vec::new(), redo: Vec::new(), max_history }
    }

    pub fn from_str(text: &str, max_history: usize) -> Self {
        Self { buf: String::from(text), undo: Vec::new(), redo: Vec::new(), max_history }
    }

    pub fn as_str(&self) -> &str { &self.buf }
    pub fn len(&self) -> usize { self.buf.len() }
    pub fn is_empty(&self) -> bool { self.buf.is_empty() }

    pub fn line_count(&self) -> usize {
        if self.buf.is_empty() {
            0
        } else {
            self.buf.bytes().filter(|&b| b == b'\n').count().saturating_add(1)
        }
    }

    fn push_bounded(stack: &mut Vec<EditOp>, max: usize, op: EditOp) {
        if max == 0 {
            return;
        }
        if stack.len() >= max {
            stack.remove(0);
        }
        stack.push(op);
    }

    pub fn insert(&mut self, pos: usize, text: &str) -> Result<(), TextError> {
        if pos > self.buf.len() || !self.buf.is_char_boundary(pos) {
            return Err(TextError::InvalidOffset);
        }
        if text.is_empty() {
            return Ok(());
        }
        self.buf.insert_str(pos, text);
        Self::push_bounded(&mut self.undo, self.max_history, EditOp::Insert { pos, text: String::from(text) });
        self.redo.clear();
        Ok(())
    }

    pub fn delete(&mut self, pos: usize, len: usize) -> Result<String, TextError> {
        let end = pos.checked_add(len).ok_or(TextError::InvalidOffset)?;
        if end > self.buf.len() || !self.buf.is_char_boundary(pos) || !self.buf.is_char_boundary(end) {
            return Err(TextError::InvalidOffset);
        }
        if len == 0 {
            return Ok(String::new());
        }
        let removed: String = self.buf.drain(pos..end).collect();
        Self::push_bounded(&mut self.undo, self.max_history, EditOp::Delete { pos, text: removed.clone() });
        self.redo.clear();
        Ok(removed)
    }

    pub fn undo(&mut self) -> bool {
        let Some(op) = self.undo.pop() else { return false };
        match &op {
            EditOp::Insert { pos, text } => {
                let end = pos.saturating_add(text.len());
                self.buf.drain(*pos..end);
            }
            EditOp::Delete { pos, text } => self.buf.insert_str(*pos, text),
            EditOp::Replace { pos, old, new } => {
                let end = pos.saturating_add(new.len());
                self.buf.replace_range(*pos..end, old);
            }
        }
        Self::push_bounded(&mut self.redo, self.max_history, op);
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(op) = self.redo.pop() else { return false };
        match &op {
            EditOp::Insert { pos, text } => self.buf.insert_str(*pos, text),
            EditOp::Delete { pos, text } => {
                let end = pos.saturating_add(text.len());
                self.buf.drain(*pos..end);
            }
            EditOp::Replace { pos, old, new } => {
                let end = pos.saturating_add(old.len());
                self.buf.replace_range(*pos..end, new);
            }
        }
        Self::push_bounded(&mut self.undo, self.max_history, op);
        true
    }

    pub fn find(&self, needle: &str, from: usize) -> Result<Option<usize>, TextError> {
        if needle.is_empty() {
            return Err(TextError::EmptyNeedle);
        }
        if from > self.buf.len() || !self.buf.is_char_boundary(from) {
            return Err(TextError::InvalidOffset);
        }
        Ok(self.buf[from..].find(needle).map(|i| from.saturating_add(i)))
    }

    pub fn replace_first(&mut self, needle: &str, replacement: &str) -> Result<bool, TextError> {
        let Some(pos) = self.find(needle, 0)? else { return Ok(false) };
        let end = pos.checked_add(needle.len()).ok_or(TextError::InvalidOffset)?;
        self.buf.replace_range(pos..end, replacement);
        Self::push_bounded(
            &mut self.undo,
            self.max_history,
            EditOp::Replace { pos, old: String::from(needle), new: String::from(replacement) },
        );
        self.redo.clear();
        Ok(true)
    }

    pub fn replace_all(&mut self, needle: &str, replacement: &str) -> Result<usize, TextError> {
        if needle.is_empty() {
            return Err(TextError::EmptyNeedle);
        }
        let mut count = 0usize;
        let mut cursor = 0usize;
        while let Some(pos) = self.find(needle, cursor)? {
            let end = pos.checked_add(needle.len()).ok_or(TextError::InvalidOffset)?;
            self.buf.replace_range(pos..end, replacement);
            Self::push_bounded(
                &mut self.undo,
                self.max_history,
                EditOp::Replace { pos, old: String::from(needle), new: String::from(replacement) },
            );
            self.redo.clear();
            cursor = pos.saturating_add(replacement.len());
            count = count.saturating_add(1);
        }
        Ok(count)
    }
}

// ---------------------------------------------------------------------------
// 2. CalcEngine (fixed-point 10^6 scale)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CalcError {
    Syntax,
    DivByZero,
    Overflow,
    DepthExceeded,
}

pub struct CalcEngine;

impl CalcEngine {
    /// Evaluate an arithmetic expression into fixed-point (scaled by `CALC_SCALE` = 10^6).
    pub fn eval(input: &str) -> Result<i64, CalcError> {
        let mut p = CalcParser { bytes: input.as_bytes(), pos: 0, depth: 0 };
        let val = p.parse_expr()?;
        p.skip_ws();
        if p.pos != p.bytes.len() {
            return Err(CalcError::Syntax);
        }
        Ok(val)
    }
}

struct CalcParser<'a> {
    bytes: &'a [u8],
    pos: usize,
    depth: usize,
}

impl<'a> CalcParser<'a> {
    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_ws();
        self.bytes.get(self.pos).copied()
    }

    fn parse_expr(&mut self) -> Result<i64, CalcError> {
        let mut acc = self.parse_term()?;
        while let Some(op) = self.peek() {
            if op != b'+' && op != b'-' {
                break;
            }
            self.pos += 1;
            let rhs = self.parse_term()?;
            acc = if op == b'+' {
                acc.checked_add(rhs).ok_or(CalcError::Overflow)?
            } else {
                acc.checked_sub(rhs).ok_or(CalcError::Overflow)?
            };
        }
        Ok(acc)
    }

    fn parse_term(&mut self) -> Result<i64, CalcError> {
        let mut acc = self.parse_unary()?;
        while let Some(op) = self.peek() {
            if op != b'*' && op != b'/' {
                break;
            }
            self.pos += 1;
            let rhs = self.parse_unary()?;
            acc = if op == b'*' {
                let prod = (acc as i128).checked_mul(rhs as i128).ok_or(CalcError::Overflow)?;
                i64::try_from(prod / (CALC_SCALE as i128)).map_err(|_| CalcError::Overflow)?
            } else {
                if rhs == 0 {
                    return Err(CalcError::DivByZero);
                }
                let num = (acc as i128).checked_mul(CALC_SCALE as i128).ok_or(CalcError::Overflow)?;
                i64::try_from(num / (rhs as i128)).map_err(|_| CalcError::Overflow)?
            };
        }
        Ok(acc)
    }

    fn parse_unary(&mut self) -> Result<i64, CalcError> {
        self.depth = self.depth.checked_add(1).ok_or(CalcError::DepthExceeded)?;
        if self.depth > MAX_CALC_DEPTH {
            return Err(CalcError::DepthExceeded);
        }
        let res = match self.peek() {
            Some(b'-') => {
                self.pos += 1;
                self.parse_unary()?.checked_neg().ok_or(CalcError::Overflow)
            }
            Some(b'+') => {
                self.pos += 1;
                self.parse_unary()
            }
            _ => self.parse_primary(),
        };
        self.depth -= 1;
        res
    }

    fn parse_primary(&mut self) -> Result<i64, CalcError> {
        match self.peek() {
            Some(b'(') => {
                self.pos += 1;
                let v = self.parse_expr()?;
                if self.peek() != Some(b')') {
                    return Err(CalcError::Syntax);
                }
                self.pos += 1;
                Ok(v)
            }
            Some(b) if b.is_ascii_digit() => self.parse_number(),
            _ => Err(CalcError::Syntax),
        }
    }

    fn parse_number(&mut self) -> Result<i64, CalcError> {
        let mut int_part: i64 = 0;
        let mut saw_digit = false;
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
            saw_digit = true;
            let d = (self.bytes[self.pos] - b'0') as i64;
            int_part = int_part.checked_mul(10).and_then(|v| v.checked_add(d)).ok_or(CalcError::Overflow)?;
            self.pos += 1;
        }
        if !saw_digit {
            return Err(CalcError::Syntax);
        }
        let mut frac_part: i64 = 0;
        if self.pos < self.bytes.len() && self.bytes[self.pos] == b'.' {
            self.pos += 1;
            let mut scale = CALC_SCALE / 10;
            let mut saw_frac = false;
            while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
                saw_frac = true;
                let d = (self.bytes[self.pos] - b'0') as i64;
                if scale > 0 {
                    frac_part = frac_part.checked_add(d * scale).ok_or(CalcError::Overflow)?;
                    scale /= 10;
                }
                self.pos += 1;
            }
            if !saw_frac {
                return Err(CalcError::Syntax);
            }
        }
        int_part.checked_mul(CALC_SCALE).and_then(|v| v.checked_add(frac_part)).ok_or(CalcError::Overflow)
    }
}

// ---------------------------------------------------------------------------
// 3. MediaProbe (PNG, BMP, WAV, PDF)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaInfo {
    Png { width: u32, height: u32 },
    Bmp { width: u32, height: u32 },
    Wav { sample_rate: u32, channels: u16 },
    Pdf { major: u8, minor: u8 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaError {
    Empty,
    Oversized,
    Truncated,
    Malformed,
    Unsupported,
}

pub struct MediaProbe;

impl MediaProbe {
    pub fn probe(data: &[u8]) -> Result<MediaInfo, MediaError> {
        if data.is_empty() {
            return Err(MediaError::Empty);
        }
        if data.len() > MAX_MEDIA_BYTES {
            return Err(MediaError::Oversized);
        }
        if data.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
            Self::probe_png(data)
        } else if data.starts_with(b"BM") {
            Self::probe_bmp(data)
        } else if data.starts_with(b"RIFF") {
            Self::probe_wav(data)
        } else if data.starts_with(b"%PDF-") {
            Self::probe_pdf(data)
        } else {
            Err(MediaError::Unsupported)
        }
    }

    fn probe_png(data: &[u8]) -> Result<MediaInfo, MediaError> {
        if data.len() < 33 {
            return Err(MediaError::Truncated);
        }
        let ihdr_len = u32::from_be_bytes([data[8], data[9], data[10], data[11]]);
        if ihdr_len != 13 || &data[12..16] != b"IHDR" {
            return Err(MediaError::Malformed);
        }
        let width = u32::from_be_bytes([data[16], data[17], data[18], data[19]]);
        let height = u32::from_be_bytes([data[20], data[21], data[22], data[23]]);
        if width == 0 || height == 0 || width > MAX_IMAGE_DIM || height > MAX_IMAGE_DIM {
            return Err(MediaError::Malformed);
        }
        Ok(MediaInfo::Png { width, height })
    }

    fn probe_bmp(data: &[u8]) -> Result<MediaInfo, MediaError> {
        if data.len() < 26 {
            return Err(MediaError::Truncated);
        }
        let dib_size = u32::from_le_bytes([data[14], data[15], data[16], data[17]]) as usize;
        if dib_size < 40 {
            return Err(MediaError::Malformed);
        }
        let header_end = 14usize.checked_add(dib_size).ok_or(MediaError::Malformed)?;
        if data.len() < header_end {
            return Err(MediaError::Truncated);
        }
        let w = i32::from_le_bytes([data[18], data[19], data[20], data[21]]);
        let h = i32::from_le_bytes([data[22], data[23], data[24], data[25]])
            .checked_abs()
            .ok_or(MediaError::Malformed)?;
        if w <= 0 || h <= 0 || (w as u32) > MAX_IMAGE_DIM || (h as u32) > MAX_IMAGE_DIM {
            return Err(MediaError::Malformed);
        }
        Ok(MediaInfo::Bmp { width: w as u32, height: h as u32 })
    }

    fn probe_wav(data: &[u8]) -> Result<MediaInfo, MediaError> {
        if data.len() < 12 {
            return Err(MediaError::Truncated);
        }
        if &data[8..12] != b"WAVE" {
            return Err(MediaError::Malformed);
        }
        let mut off = 12usize;
        while off < data.len() {
            let hdr_end = off.checked_add(8).ok_or(MediaError::Malformed)?;
            if hdr_end > data.len() {
                return Err(MediaError::Truncated);
            }
            let id = &data[off..off + 4];
            let sz = u32::from_le_bytes([data[off + 4], data[off + 5], data[off + 6], data[off + 7]]) as usize;
            let body_end = hdr_end.checked_add(sz).ok_or(MediaError::Malformed)?;
            if body_end > data.len() {
                return Err(MediaError::Truncated);
            }
            if id == b"fmt " {
                if sz < 16 {
                    return Err(MediaError::Malformed);
                }
                let channels = u16::from_le_bytes([data[hdr_end + 2], data[hdr_end + 3]]);
                let sample_rate = u32::from_le_bytes([
                    data[hdr_end + 4],
                    data[hdr_end + 5],
                    data[hdr_end + 6],
                    data[hdr_end + 7],
                ]);
                if channels == 0 || channels > 16 || sample_rate == 0 || sample_rate > 384_000 {
                    return Err(MediaError::Malformed);
                }
                return Ok(MediaInfo::Wav { sample_rate, channels });
            }
            off = body_end.checked_add(sz & 1).ok_or(MediaError::Malformed)?;
        }
        Err(MediaError::Truncated)
    }

    fn probe_pdf(data: &[u8]) -> Result<MediaInfo, MediaError> {
        if data.len() < 8 {
            return Err(MediaError::Truncated);
        }
        if data[5] != b'1' || data[6] != b'.' || !data[7].is_ascii_digit() {
            return Err(MediaError::Malformed);
        }
        if data.len() > 8 && !matches!(data[8], b'\r' | b'\n' | b' ') {
            return Err(MediaError::Malformed);
        }
        Ok(MediaInfo::Pdf { major: 1, minor: data[7] - b'0' })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_document_edit_undo_redo_and_search() {
        let mut doc = TextDocument::new(2);
        assert_eq!(doc.line_count(), 0);
        doc.insert(0, "hello\nworld").unwrap();
        assert_eq!(doc.line_count(), 2);
        doc.insert(5, " rust").unwrap();
        assert_eq!(doc.as_str(), "hello rust\nworld");
        // History bounded to 2: third edit evicts the first.
        let del = doc.delete(0, 6).unwrap();
        assert_eq!(del, "hello ");
        assert_eq!(doc.as_str(), "rust\nworld");
        assert!(doc.undo());
        assert_eq!(doc.as_str(), "hello rust\nworld");
        assert!(doc.undo());
        assert_eq!(doc.as_str(), "hello\nworld");
        assert!(!doc.undo()); // bounded at 2
        assert!(doc.redo());
        assert_eq!(doc.as_str(), "hello rust\nworld");

        assert_eq!(doc.find("rust", 0).unwrap(), Some(6));
        assert!(doc.replace_first("rust", "hkos").unwrap());
        assert_eq!(doc.as_str(), "hello hkos\nworld");
        assert_eq!(doc.replace_all("l", "L").unwrap(), 3);
        assert_eq!(doc.as_str(), "heLLo hkos\nworLd");
        assert_eq!(doc.find("", 0), Err(TextError::EmptyNeedle));
        assert_eq!(doc.insert(999, "x"), Err(TextError::InvalidOffset));
    }

    #[test]
    fn calc_engine_eval_and_errors() {
        assert_eq!(CalcEngine::eval("1 + 2 * 3").unwrap(), 7 * CALC_SCALE);
        assert_eq!(CalcEngine::eval("(1.5 + 2.25) * -2").unwrap(), -7_500_000);
        assert_eq!(CalcEngine::eval("10 / 4").unwrap(), 2_500_000);
        assert_eq!(CalcEngine::eval("-(-3.5)").unwrap(), 3_500_000);
        assert_eq!(CalcEngine::eval("1 / 0"), Err(CalcError::DivByZero));
        assert_eq!(CalcEngine::eval("9999999999999999999999"), Err(CalcError::Overflow));
        assert_eq!(CalcEngine::eval("(1 + 2"), Err(CalcError::Syntax));
        assert_eq!(CalcEngine::eval("1 + * 2"), Err(CalcError::Syntax));
        assert_eq!(CalcEngine::eval(""), Err(CalcError::Syntax));
    }

    #[test]
    fn media_probe_valid_and_invalid() {
        let mut png = [0u8; 33];
        png[..8].copy_from_slice(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
        png[8..12].copy_from_slice(&13u32.to_be_bytes());
        png[12..16].copy_from_slice(b"IHDR");
        png[16..20].copy_from_slice(&640u32.to_be_bytes());
        png[20..24].copy_from_slice(&480u32.to_be_bytes());
        assert_eq!(MediaProbe::probe(&png), Ok(MediaInfo::Png { width: 640, height: 480 }));
        assert_eq!(MediaProbe::probe(&png[..20]), Err(MediaError::Truncated));

        let mut bmp = [0u8; 54];
        bmp[..2].copy_from_slice(b"BM");
        bmp[14..18].copy_from_slice(&40u32.to_le_bytes());
        bmp[18..22].copy_from_slice(&320i32.to_le_bytes());
        bmp[22..26].copy_from_slice(&(-240i32).to_le_bytes());
        assert_eq!(MediaProbe::probe(&bmp), Ok(MediaInfo::Bmp { width: 320, height: 240 }));

        let mut wav = [0u8; 36];
        wav[..4].copy_from_slice(b"RIFF");
        wav[8..12].copy_from_slice(b"WAVE");
        wav[12..16].copy_from_slice(b"fmt ");
        wav[16..20].copy_from_slice(&16u32.to_le_bytes());
        wav[22..24].copy_from_slice(&2u16.to_le_bytes());
        wav[24..28].copy_from_slice(&44100u32.to_le_bytes());
        assert_eq!(MediaProbe::probe(&wav), Ok(MediaInfo::Wav { sample_rate: 44100, channels: 2 }));

        assert_eq!(MediaProbe::probe(b"%PDF-1.7\n"), Ok(MediaInfo::Pdf { major: 1, minor: 7 }));
        assert_eq!(MediaProbe::probe(b"%PDF-2.0\n"), Err(MediaError::Malformed));
        assert_eq!(MediaProbe::probe(b""), Err(MediaError::Empty));
        assert_eq!(MediaProbe::probe(b"UNKNOWN"), Err(MediaError::Unsupported));
    }
}
