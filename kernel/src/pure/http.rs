// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! HTTP/1.x response framing (M1-B3), shared by the user HTTPS client (included by path) and host
//! tests. Bodies are only accepted when their framing is complete: a short Content-Length body or a
//! broken chunked stream is an error, never a silently truncated download.
use alloc::vec::Vec;

#[derive(Debug, PartialEq, Eq)]
pub enum BodyError { NoHeader, BadStatus, BadChunk, Truncated, TooLarge, Conflicting }

/// Status code from an HTTP/1.0 or HTTP/1.1 status line.
pub fn parse_status(head: &[u8]) -> Option<u16> {
    let line = head.split(|&b| b == b'\n').next()?;
    let line = line.strip_suffix(b"\r").unwrap_or(line);
    let rest = line.strip_prefix(b"HTTP/1.1 ").or_else(|| line.strip_prefix(b"HTTP/1.0 "))?;
    if rest.len() < 3 || (rest.len() > 3 && rest[3] != b' ') || !rest[..3].iter().all(u8::is_ascii_digit) { return None; }
    let c = (rest[0] - b'0') as u16 * 100 + (rest[1] - b'0') as u16 * 10 + (rest[2] - b'0') as u16;
    (100..600).contains(&c).then_some(c)
}

fn header<'a>(head: &'a [u8], name: &str) -> impl Iterator<Item = &'a [u8]> + 'a {
    let name: Vec<u8> = name.bytes().collect();
    head.split(|&b| b == b'\n').skip(1).filter_map(move |l| {
        let l = l.strip_suffix(b"\r").unwrap_or(l);
        let i = l.iter().position(|&b| b == b':')?;
        if l[..i].eq_ignore_ascii_case(&name) { Some(trim(&l[i + 1..])) } else { None }
    })
}
fn trim(mut v: &[u8]) -> &[u8] { while let [b' ' | b'\t', r @ ..] = v { v = r; } while let [r @ .., b' ' | b'\t'] = v { v = r; } v }

/// Split a raw response into (status, head, body) and decode the body's framing.
/// Returns `exact = false` when the body was delimited only by the connection closing.
pub fn decode(raw: &[u8], max_body: usize) -> Result<(u16, &[u8], Vec<u8>, bool), BodyError> {
    let split = raw.windows(4).position(|w| w == b"\r\n\r\n").ok_or(BodyError::NoHeader)?;
    let head = &raw[..split]; let rest = &raw[split + 4..];
    let status = parse_status(head).ok_or(BodyError::BadStatus)?;
    let chunked = header(head, "transfer-encoding").any(|v| v.eq_ignore_ascii_case(b"chunked"));
    let lens: Vec<&[u8]> = header(head, "content-length").collect();
    if chunked {
        if !lens.is_empty() { return Err(BodyError::Conflicting); }
        return dechunk(rest, max_body).map(|b| (status, head, b, true));
    }
    if let Some(first) = lens.first() {
        if lens.iter().any(|l| l != first) { return Err(BodyError::Conflicting); }
        if first.is_empty() || first.len() > 19 || !first.iter().all(u8::is_ascii_digit) { return Err(BodyError::Conflicting); }
        let n: usize = core::str::from_utf8(first).ok().and_then(|s| s.parse().ok()).ok_or(BodyError::Conflicting)?;
        if n > max_body { return Err(BodyError::TooLarge); }
        if rest.len() < n { return Err(BodyError::Truncated); }
        return Ok((status, head, rest[..n].to_vec(), true));
    }
    if rest.len() > max_body { return Err(BodyError::TooLarge); }
    Ok((status, head, rest.to_vec(), false))
}

fn dechunk(mut p: &[u8], max_body: usize) -> Result<Vec<u8>, BodyError> {
    let mut out = Vec::new();
    loop {
        let eol = p.windows(2).position(|w| w == b"\r\n").ok_or(BodyError::Truncated)?;
        let line = &p[..eol];
        let size_part = line.split(|&b| b == b';').next().unwrap_or(&[]);
        let size_part = trim(size_part);
        if size_part.is_empty() || size_part.len() > 15 || !size_part.iter().all(u8::is_ascii_hexdigit) { return Err(BodyError::BadChunk); }
        let n = usize::from_str_radix(core::str::from_utf8(size_part).map_err(|_| BodyError::BadChunk)?, 16).map_err(|_| BodyError::BadChunk)?;
        p = &p[eol + 2..];
        if n == 0 { return Ok(out); } // trailers, if any, are ignored
        if out.len().checked_add(n).is_none_or(|t| t > max_body) { return Err(BodyError::TooLarge); }
        if p.len() < n + 2 { return Err(BodyError::Truncated); }
        if &p[n..n + 2] != b"\r\n" { return Err(BodyError::BadChunk); }
        out.extend_from_slice(&p[..n]); p = &p[n + 2..];
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn status_lines() {
        assert_eq!(parse_status(b"HTTP/1.1 200 OK"), Some(200));
        assert_eq!(parse_status(b"HTTP/1.0 404"), Some(404));
        assert_eq!(parse_status(b"HTTP/2 200 OK"), None);
        assert_eq!(parse_status(b"HTTP/1.1 2000 OK"), None);
        assert_eq!(parse_status(b"HTTP/1.1 099 x"), None);
        assert_eq!(parse_status(b"garbage"), None);
    }
    #[test] fn content_length_exact_and_truncated() {
        let (s, _, b, exact) = decode(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nhello", 100).unwrap();
        assert_eq!((s, b.as_slice(), exact), (200, &b"hello"[..], true));
        assert_eq!(decode(b"HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\nhello", 100), Err(BodyError::Truncated));
        assert_eq!(decode(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\ncontent-length: 6\r\n\r\nhello!", 100), Err(BodyError::Conflicting));
        assert_eq!(decode(b"HTTP/1.1 200 OK\r\nContent-Length: -1\r\n\r\n", 100), Err(BodyError::Conflicting));
        assert_eq!(decode(b"HTTP/1.1 200 OK\r\nContent-Length: 500\r\n\r\n", 100), Err(BodyError::TooLarge));
    }
    #[test] fn chunked() {
        let r = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n6;ext=1\r\n world\r\n0\r\n\r\n";
        assert_eq!(decode(r, 100).unwrap().2, b"hello world");
        assert_eq!(decode(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhel", 100), Err(BodyError::Truncated));
        assert_eq!(decode(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nzz\r\nhello\r\n0\r\n\r\n", 100), Err(BodyError::BadChunk));
        assert_eq!(decode(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhelloXX0\r\n\r\n", 100), Err(BodyError::BadChunk));
        assert_eq!(decode(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nfffffffffffffff\r\n", 100), Err(BodyError::TooLarge));
        assert_eq!(decode(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nContent-Length: 3\r\n\r\n0\r\n\r\n", 100), Err(BodyError::Conflicting));
    }
    #[test] fn close_delimited_is_flagged() { assert!(!decode(b"HTTP/1.0 200 OK\r\n\r\nabc", 100).unwrap().3); }
    #[test] fn random_input_never_panics() {
        let mut x = 0x1234_5678u32;
        for _ in 0..20000 {
            let mut v = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n".to_vec();
            for _ in 0..(x % 64) { x ^= x << 13; x ^= x >> 17; x ^= x << 5; v.push(b"0123456789abcdef\r\n;xZ"[(x % 21) as usize]); }
            let _ = decode(&v, 1 << 20);
            let _ = decode(&v[..(x as usize % v.len())], 1 << 20);
        }
    }
}
