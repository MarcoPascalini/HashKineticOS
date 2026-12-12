// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Text layout independent of the rasterizer: ellipsis fitting and word wrapping by measured
//! width, so no label, title or paragraph can run past its box.
use alloc::{string::String, vec::Vec};

/// `s` unchanged if it fits in `max` pixels, otherwise the longest prefix followed by "…".
pub fn fit(s: &str, max: i32, measure: &dyn Fn(&str) -> i32) -> String {
    if measure(s) <= max { return String::from(s); }
    let ell = "\u{2026}";
    if measure(ell) > max { return String::new(); }
    let chars: Vec<(usize, char)> = s.char_indices().collect();
    let (mut lo, mut hi) = (0usize, chars.len());
    while lo < hi { // largest n with prefix(n)+… fitting
        let mid = (lo + hi + 1) / 2;
        let end = chars.get(mid).map(|c| c.0).unwrap_or(s.len());
        let mut t = String::from(s[..end].trim_end()); t.push_str(ell);
        if measure(&t) <= max { lo = mid; } else { hi = mid - 1; }
    }
    let end = chars.get(lo).map(|c| c.0).unwrap_or(s.len());
    let mut t = String::from(s[..end].trim_end()); t.push_str(ell); t
}
/// Wrap to lines no wider than `max`, breaking at spaces; words longer than a line are split.
/// Existing newlines are kept.
pub fn wrap(s: &str, max: i32, measure: &dyn Fn(&str) -> i32) -> Vec<String> {
    let mut out = Vec::new();
    for para in s.split('\n') {
        let mut line = String::new();
        for word in para.split(' ') {
            let cand = if line.is_empty() { String::from(word) } else { let mut c = line.clone(); c.push(' '); c.push_str(word); c };
            if measure(&cand) <= max { line = cand; continue; }
            if !line.is_empty() { out.push(core::mem::take(&mut line)); }
            let mut piece = String::new();
            for ch in word.chars() {
                piece.push(ch);
                if measure(&piece) > max && piece.chars().count() > 1 { let last = piece.pop().unwrap(); out.push(core::mem::take(&mut piece)); piece.push(last); }
            }
            line = piece;
        }
        out.push(line);
    }
    out
}

#[cfg(test)] mod tests {
    use super::*;
    fn m(s: &str) -> i32 { s.chars().count() as i32 * 10 }
    #[test] fn fit_keeps_short_text_and_ellipsizes_long_text_within_width() {
        assert_eq!(fit("Terminal", 100, &m), "Terminal");
        let f = fit("My Computer - System Information", 100, &m);
        assert!(m(&f) <= 100 && f.ends_with('\u{2026}') && f.starts_with("My Comp"), "{f}");
        assert_eq!(fit("abc", 5, &m), "");
    }
    #[test] fn wrap_never_exceeds_width_and_keeps_every_word() {
        let s = "No supported network adapter found on this computer averyveryverylongwordthatmustsplit\nnext";
        let lines = wrap(s, 120, &m);
        assert!(lines.iter().all(|l| m(l) <= 120), "{lines:?}");
        let joined: String = lines.concat().chars().filter(|c| *c != ' ').collect();
        assert_eq!(joined, s.chars().filter(|c| *c != ' ' && *c != '\n').collect::<String>());
        assert_eq!(lines.last().unwrap(), "next");
    }
}
