// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! printf-family formatting for the HKOS Windows personality's msvcrt subset (no Wine). Windows x64
//! passes every variadic argument in an 8-byte slot (doubles too, as raw bits), so the caller supplies
//! slots in order and a reader for strings in program memory. Pure, bounded and host-tested.
use alloc::{format, string::String, vec::Vec};

/// Upper bound on one formatted result (bytes) and on one string argument.
pub const MAX_OUT: usize = 1 << 20; pub const MAX_STR: usize = 1 << 16;

pub trait Args { fn next(&mut self) -> u64; fn string(&mut self, ptr: u64, wide: bool) -> Option<Vec<u8>>; }

/// Conservative subset of wide printf syntax supported by the byte-oriented formatter.
/// Reject unknown conversions and explicit string/character length modifiers rather than
/// returning a successful but incorrectly decoded result.
pub fn supported_secure_wide_format(fmt: &[u8]) -> bool {
    if !fmt.is_ascii() { return false; }
    let mut i = 0;
    while i < fmt.len() {
        if fmt[i] != b'%' { i += 1; continue; }
        i += 1;
        if i < fmt.len() && fmt[i] == b'%' { i += 1; continue; }
        while i < fmt.len() && b"-+ #0".contains(&fmt[i]) { i += 1; }
        if i < fmt.len() && fmt[i] == b'*' { i += 1; } else { while i < fmt.len() && fmt[i].is_ascii_digit() { i += 1; } }
        if i < fmt.len() && fmt[i] == b'.' { i += 1; if i < fmt.len() && fmt[i] == b'*' { i += 1; } else { while i < fmt.len() && fmt[i].is_ascii_digit() { i += 1; } } }
        let start = i;
        if i < fmt.len() && fmt[i] == b'I' { i += 1; if fmt[i..].starts_with(b"64") || fmt[i..].starts_with(b"32") { i += 2; } }
        else if i < fmt.len() && b"hlzjtwL".contains(&fmt[i]) { let c = fmt[i]; i += 1; if i < fmt.len() && (c == b'h' || c == b'l') && fmt[i] == c { i += 1; } }
        if i >= fmt.len() { return false; }
        let c = fmt[i]; i += 1;
        if !b"diuxXopcsSfFeEgG".contains(&c) || (start != i - 1 && b"csS".contains(&c)) { return false; }
    }
    true
}

/// Apply the secure wide-buffer rules to the formatter's ASCII subset. A negative result
/// indicates truncation or invalid input; `error` is an errno to publish when present.
/// Non-ASCII output is refused until width and precision are measured in UTF-16 units.
pub fn secure_wide_ascii(out: &[u8], capacity: u64, count: u64) -> (Vec<u16>, i64, Option<u32>) {
    if capacity == 0 { return (Vec::new(), -1, Some(22)); }
    if !out.is_ascii() || out.len() >= MAX_OUT { return (alloc::vec![0], -1, Some(42)); }
    let len = out.len() as u64;
    if count == 0 { return (alloc::vec![0], -1, None); }
    if count != u64::MAX && count >= capacity && len >= capacity { return (alloc::vec![0], -1, Some(34)); }
    let n = len.min(capacity - 1).min(count);
    let mut result: Vec<u16> = out[..n as usize].iter().map(|&b| b as u16).collect();
    result.push(0);
    (result, if n == len { n as i64 } else { -1 }, None)
}

fn pad(out: &mut Vec<u8>, body: &[u8], width: usize, left: bool, zero: bool) {
    let n = body.len(); if n >= width { out.extend_from_slice(body); return; }
    if left { out.extend_from_slice(body); out.extend(core::iter::repeat_n(b' ', width - n)); return; }
    if zero { let sign = body.first().is_some_and(|c| matches!(c, b'-' | b'+' | b' ')); let pre = if sign { 1 } else if body.len() > 1 && body[0] == b'0' && (body[1] | 0x20) == b'x' { 2 } else { 0 };
        out.extend_from_slice(&body[..pre]); out.extend(core::iter::repeat_n(b'0', width - n)); out.extend_from_slice(&body[pre..]); }
    else { out.extend(core::iter::repeat_n(b' ', width - n)); out.extend_from_slice(body); }
}
/// %e mantissa/exponent in C style (at least two exponent digits).
fn exp_fmt(v: f64, prec: usize, upper: bool) -> String {
    let s = format!("{:.*e}", prec, v); let (m, e) = s.split_once('e').unwrap_or((&s, "0"));
    let ev: i32 = e.parse().unwrap_or(0);
    let r = format!("{}e{}{:02}", m, if ev < 0 { '-' } else { '+' }, ev.abs()); if upper { r.to_ascii_uppercase() } else { r }
}
fn trim_zeros(s: String) -> String { if !s.contains('.') { return s; } let (m, e) = match s.find(['e', 'E']) { Some(i) => (&s[..i], &s[i..]), None => (&s[..], "") }; let m = m.trim_end_matches('0').trim_end_matches('.'); format!("{}{}", m, e) }
fn float(v: f64, conv: u8, prec: Option<usize>, alt: bool) -> String {
    if v.is_nan() { return String::from(if conv.is_ascii_uppercase() { "NAN" } else { "nan" }); }
    if v.is_infinite() { return String::from(match (v < 0.0, conv.is_ascii_uppercase()) { (true, false) => "-inf", (false, false) => "inf", (true, true) => "-INF", _ => "INF" }); }
    let p = prec.unwrap_or(6);
    match conv {
        b'f' | b'F' => format!("{:.*}", p, v),
        b'e' | b'E' => exp_fmt(v, p, conv == b'E'),
        _ => { // %g: shortest of %e/%f with P significant digits
            let p = if p == 0 { 1 } else { p };
            let x = if v == 0.0 { 0 } else { let s = format!("{:.*e}", p - 1, v); s.split_once('e').and_then(|(_, e)| e.parse::<i32>().ok()).unwrap_or(0) };
            let s = if x < -4 || x >= p as i32 { exp_fmt(v, p - 1, conv == b'G') } else { format!("{:.*}", (p as i32 - 1 - x).max(0) as usize, v) };
            if alt { s } else { trim_zeros(s) }
        }
    }
}

/// Formats `fmt` (bytes, already narrowed from UTF-16 for wide variants) with arguments from `a`.
pub fn format(fmt: &[u8], a: &mut dyn Args) -> Vec<u8> {
    format_mode(fmt,a,false)
}

/// Legacy Microsoft wide printf. Explicit h/l modifiers override the default
/// string width. The legacy API writes no terminator on an exact fit.
pub fn legacy_wide(fmt:&[u8],a:&mut dyn Args,capacity:u64)->(Vec<u16>,i32) {
    let output=format_mode(fmt,a,true);
    let mut units:Vec<u16>=String::from_utf8_lossy(&output).encode_utf16().collect();
    let len=units.len() as u64;
    if len>capacity {units.truncate(capacity as usize);return (units,-1);}
    if len<capacity {units.push(0);}
    (units,len as i32)
}

fn format_mode(fmt:&[u8],a:&mut dyn Args,wide_default:bool)->Vec<u8> {
    let mut out = Vec::new(); let mut i = 0;
    while i < fmt.len() && out.len() < MAX_OUT {
        let c = fmt[i]; i += 1;
        if c != b'%' { out.push(c); continue; }
        if i < fmt.len() && fmt[i] == b'%' { out.push(b'%'); i += 1; continue; }
        let (mut left, mut plus, mut space, mut alt, mut zero) = (false, false, false, false, false);
        while i < fmt.len() { match fmt[i] { b'-' => left = true, b'+' => plus = true, b' ' => space = true, b'#' => alt = true, b'0' => zero = true, _ => break } i += 1; }
        let mut width = 0usize;
        if i < fmt.len() && fmt[i] == b'*' { let w = a.next() as u32 as i32; if w < 0 { left = true; } width = w.unsigned_abs() as usize; i += 1; }
        else { while i < fmt.len() && fmt[i].is_ascii_digit() { width = width.saturating_mul(10).saturating_add((fmt[i] - b'0') as usize).min(4096); i += 1; } }
        let mut prec = None;
        if i < fmt.len() && fmt[i] == b'.' { i += 1; if i < fmt.len() && fmt[i] == b'*' { let p = a.next() as u32 as i32; prec = if p < 0 { None } else { Some(p as usize) }; i += 1; }
            else { let mut p: usize = 0; while i < fmt.len() && fmt[i].is_ascii_digit() { p = p.saturating_mul(10).saturating_add((fmt[i] - b'0') as usize).min(4096); i += 1; } prec = Some(p); } }
        let width = width.min(4096); let prec = prec.map(|p| p.min(4096));
        // Length: 64-bit for l? on Windows `long` is 32-bit; ll, I64, z, j, t are 64-bit.
        let mut bits = 32; let mut wide_hint = None;
        loop {
            if i >= fmt.len() { break; }
            match fmt[i] { b'h' => { bits = if bits == 16 { 8 } else { 16 }; wide_hint = Some(false); i += 1; }
                b'l' => { if i + 1 < fmt.len() && fmt[i + 1] == b'l' { bits = 64; i += 2; } else { wide_hint = Some(true); i += 1; } }
                b'z' | b'j' | b't' => { bits = 64; i += 1; } b'L' => i += 1, b'w' => { wide_hint = Some(true); i += 1; }
                b'I' => { if fmt[i..].starts_with(b"I64") { bits = 64; i += 3; } else if fmt[i..].starts_with(b"I32") { bits = 32; i += 3; } else { bits = 64; i += 1; } }
                _ => break }
        }
        if i >= fmt.len() { break; }
        let conv = fmt[i]; i += 1;
        let body: Vec<u8> = match conv {
            b'd' | b'i' => { let raw = a.next(); let v: i64 = match bits { 8 => raw as i8 as i64, 16 => raw as i16 as i64, 32 => raw as i32 as i64, _ => raw as i64 };
                let mut d = format!("{}", v.unsigned_abs()); if let Some(p) = prec { if p == 0 && v == 0 { d.clear(); } while d.len() < p { d.insert(0, '0'); } }
                let sign = if v < 0 { "-" } else if plus { "+" } else if space { " " } else { "" }; format!("{}{}", sign, d).into_bytes() }
            b'u' | b'x' | b'X' | b'o' => { let raw = a.next(); let v: u64 = match bits { 8 => raw as u8 as u64, 16 => raw as u16 as u64, 32 => raw as u32 as u64, _ => raw };
                let mut d = match conv { b'u' => format!("{}", v), b'x' => format!("{:x}", v), b'X' => format!("{:X}", v), _ => format!("{:o}", v) };
                if let Some(p) = prec { if p == 0 && v == 0 { d.clear(); } while d.len() < p { d.insert(0, '0'); } }
                if alt && v != 0 { match conv { b'x' => d.insert_str(0, "0x"), b'X' => d.insert_str(0, "0X"), b'o' if !d.starts_with('0') => d.insert(0, '0'), _ => {} } } d.into_bytes() }
            b'p' => format!("{:016X}", a.next()).into_bytes(),
            b'c' | b'C' => { let v = a.next() as u32; let wide=wide_hint.unwrap_or((conv==b'C') ^ wide_default);
                if wide { char::from_u32(v & 0xFFFF).map(|ch| { let mut b = [0u8; 4]; ch.encode_utf8(&mut b).as_bytes().to_vec() }).unwrap_or_default() } else { alloc::vec![v as u8] } }
            b's' | b'S' => { let ptr = a.next(); let wide=wide_hint.unwrap_or((conv==b'S') ^ wide_default);
                let mut s = if ptr == 0 { b"(null)".to_vec() } else { a.string(ptr, wide).unwrap_or_default() };
                if let Some(p) = prec { if s.len() > p { let mut k = p; while k > 0 && k < s.len() && (s[k] & 0xC0) == 0x80 { k -= 1; } s.truncate(k); } } s }
            b'f' | b'F' | b'e' | b'E' | b'g' | b'G' => { let v = f64::from_bits(a.next()); let mut s = float(v, conv, prec, alt);
                if !s.starts_with('-') { if plus { s.insert(0, '+'); } else if space { s.insert(0, ' '); } } s.into_bytes() }
            b'n' => { let _ = a.next(); Vec::new() } // %n writes are refused (classic format-string attack vector)
            other => alloc::vec![b'%', other],
        };
        let zero = zero && !left && !(matches!(conv, b'd' | b'i' | b'u' | b'x' | b'X' | b'o') && prec.is_some()) && !matches!(conv, b's' | b'S' | b'c' | b'C');
        pad(&mut out, &body, width, left, zero);
    }
    out.truncate(MAX_OUT); out
}

#[cfg(test)]
mod tests {
    use super::*;
    struct A { v: Vec<u64>, i: usize, strs: Vec<(u64, &'static str)> }
    impl Args for A { fn next(&mut self) -> u64 { let x = self.v.get(self.i).copied().unwrap_or(0); self.i += 1; x }
        fn string(&mut self, p: u64, _w: bool) -> Option<Vec<u8>> { self.strs.iter().find(|s| s.0 == p).map(|s| s.1.as_bytes().to_vec()) } }
    fn f(fmt: &str, v: &[u64]) -> String { let mut a = A { v: v.to_vec(), i: 0, strs: alloc::vec![(0x1000, "world"), (0x2000, "\u{e9}t\u{e9}")] }; String::from_utf8(format(fmt.as_bytes(), &mut a)).unwrap() }
    #[test] fn integers() {
        assert_eq!(f("%d|%5d|%-5d|%05d|%+d", &[(-42i64) as u64, 7, 7, (-7i64) as u64, 3]), "-42|    7|7    |-0007|+3");
        assert_eq!(f("%u %x %X %#x %o %#o", &[u32::MAX as u64, 255, 255, 255, 8, 8]), "4294967295 ff FF 0xff 10 010");
        assert_eq!(f("%d", &[0x1_0000_0005]), "5"); // int is 32-bit
        assert_eq!(f("%lld %I64u %zu", &[(-1i64) as u64, u64::MAX, 9]), "-1 18446744073709551615 9");
        assert_eq!(f("%ld %hd %hhu", &[(-1i32) as u32 as u64, 0x1FFFF, 0x1FF]), "-1 -1 255"); // long is 32-bit on Windows
        assert_eq!(f("%.3d|%.0d|%*d|%-*d|", &[5, 0, 4, 1, (-3i64) as u64, 2]), "005||   1|2  |");
        assert_eq!(f("%#010x", &[255]), "0x000000ff");
    }
    #[test] fn strings_chars_pointers() {
        assert_eq!(f("hello %s!", &[0x1000]), "hello world!"); assert_eq!(f("[%8s][%-8s][%.3s]", &[0x1000, 0x1000, 0x1000]), "[   world][world   ][wor]");
        assert_eq!(f("%s", &[0]), "(null)"); assert_eq!(f("%c%c", &[b'o' as u64, b'k' as u64]), "ok"); assert_eq!(f("%lc", &[0xE9]), "\u{e9}");
        assert_eq!(f("%p", &[0x1234]), "0000000000001234"); assert_eq!(f("100%%", &[]), "100%"); assert_eq!(f("%.2s", &[0x2000]), "\u{e9}");
    }
    #[test] fn floats_from_raw_bits() {
        let b = |x: f64| x.to_bits();
        assert_eq!(f("%f %.2f %8.3f %-8.1f|", &[b(3.5), b(2.3456), b(-1.0), b(0.25)]), "3.500000 2.35   -1.000 0.2     |");
        assert_eq!(f("%e %E", &[b(12345.678), b(0.00012)]), "1.234568e+04 1.200000E-04");
        assert_eq!(f("%g %g %g %g", &[b(100000.0), b(1000000.0), b(0.0001), b(1.5)]), "100000 1e+06 0.0001 1.5");
        assert_eq!(f("%+.1f %f", &[b(2.0), b(f64::INFINITY)]), "+2.0 inf");
    }
    #[test] fn refuses_percent_n_and_bounds() {
        assert_eq!(f("a%nb", &[0x1000]), "ab"); assert_eq!(f("%q", &[]), "%q"); assert_eq!(f("trailing %", &[]), "trailing ");
        assert!(f("%99999d", &[1]).len() <= 4096);
        assert!(f("%999999999999999999999999999999999999d", &[1]).len() <= 4096);
        assert!(f("%.999999999999999999999999999999999999d", &[1]).len() <= 4096);
    }
    #[test] fn secure_wide_buffer_boundaries() {
        assert_eq!(secure_wide_ascii(b"hello", 6, 5), (alloc::vec![104,101,108,108,111,0], 5, None));
        assert_eq!(secure_wide_ascii(b"hello", 8, 3), (alloc::vec![104,101,108,0], -1, None));
        assert_eq!(secure_wide_ascii(b"hello", 4, u64::MAX), (alloc::vec![104,101,108,0], -1, None));
        assert_eq!(secure_wide_ascii(b"hello", 4, 4), (alloc::vec![0], -1, Some(34)));
        assert_eq!(secure_wide_ascii(b"hello", 4, 0), (alloc::vec![0], -1, None));
        assert_eq!(secure_wide_ascii("é".as_bytes(), 8, 7), (alloc::vec![0], -1, Some(42)));
        assert!(supported_secure_wide_format(b"%d %s %I64u %%"));
        assert!(!supported_secure_wide_format(b"%n"));
        assert!(!supported_secure_wide_format(b"%ls"));
        assert!(!supported_secure_wide_format(b"%q"));
        assert!(!supported_secure_wide_format(b"%"));
        assert_eq!(secure_wide_ascii(b"a", 0, 1), (Vec::new(), -1, Some(22)));
        assert_eq!(secure_wide_ascii(b"", 1, 1), (alloc::vec![0], 0, None));
    }
    #[test] fn nan_inf_and_length_modifier_boundaries() {
        let b = |x: f64| x.to_bits();
        assert_eq!(f("%f %F %f %F", &[b(f64::NAN), b(f64::NAN), b(f64::NEG_INFINITY), b(f64::NEG_INFINITY)]), "nan NAN -inf -INF");
        assert_eq!(f("%.0g %#.3g", &[b(12.34), b(1.5)]), "1e+01 1.50");
        assert_eq!(f("%hhd %I32d %td %.*d", &[0xFF, 0x1_0000_0007, (-5i64) as u64, (-2i64) as u64, 42]), "-1 7 -5 42");
    }
}

/// Round a binary32 value toward +infinity without using the kernel FPU.
/// Preserve signed zeros, infinities and the payload of quiet NaNs.
pub fn ceilf_bits(bits:u32)->u32 {
    let magnitude=bits & 0x7fff_ffff;
    let exponent=magnitude>>23;
    if magnitude==0 || exponent>=150 {
        return if magnitude>0x7f80_0000 {bits|0x0040_0000} else {bits};
    }
    if exponent<127 {return if bits>>31==0 {0x3f80_0000} else {0x8000_0000};}
    let unit=1u32<<(150-exponent);
    if bits&(unit-1)==0 {return bits;}
    (bits+if bits>>31==0 {unit} else {0}) & !(unit-1)
}

#[test]
fn ceilf_matches_native_rounding() {
    for exponent in 0..255 {
        for fraction in [0,1,0x123456,0x400000,0x7fffff] {
            for sign in [0,0x80000000] {
                let v=sign|(exponent<<23)|fraction;
                assert_eq!(ceilf_bits(v),f32::from_bits(v).ceil().to_bits());
            }
        }
    }
    assert_eq!(ceilf_bits(0xff800000),0xff800000);
    assert_eq!(ceilf_bits(0x7f800001),0x7fc00001);
}

/// Windows date and time pattern fields for the en-US desktop locale.
pub fn calendar_format(fields:[u16;8], date:bool, flags:u32, custom:Option<&str>)->Option<String>{
    use core::fmt::Write;
    let [year,month,_,day,hour,minute,second,_]=fields;
    let weekdays=["Sunday","Monday","Tuesday","Wednesday","Thursday","Friday","Saturday"];
    let months=["January","February","March","April","May","June","July","August","September","October","November","December"];
    let mut weekday=0;
    if date {
        if year<1601 || year>9999 || month>12 || day>31 {return None;}
        let y=if year<1970 {year+400} else {year};
        weekday=((crate::civil_time::unix_seconds(y,month as u8,day as u8,0,0,0)?/86400+4)%7) as usize;
    } else if hour>23 || minute>59 || second>59 {return None;}
    let default;
    let pattern=if let Some(pattern)=custom {
        if flags!=0 {return None;}
        pattern
    } else if date {
        match flags {0|1=>"M/d/yyyy",2=>"dddd, MMMM d, yyyy",8=>"MMMM yyyy",_=>return None}
    } else {
        if flags & !15 != 0 {return None;}
        let mut time=String::from(if flags&8!=0 {"H"} else {"h"});
        if flags&1==0 {time.push_str(":mm");if flags&2==0 {time.push_str(":ss");}}
        if flags&4==0 {time.push_str(" tt");}
        default=time;
        &default
    };
    let mut chars=pattern.chars().peekable();
    let mut literal=false;
    let mut out=String::new();
    while let Some(c)=chars.next(){
        if c=='\'' {
            if chars.peek()==Some(&c){chars.next();out.push(c);}else{literal=!literal;}
            continue;
        }
        if literal {out.push(c);continue;}
        let mut n=1usize;
        while chars.peek()==Some(&c){chars.next();n+=1;}
        match (date,c){
            (true,'d'|'M') if n>=3=>{
                let word=if c=='d'{weekdays[weekday]}else{months[month as usize-1]};
                out.push_str(if n==3 {&word[..3]} else {word});
            }
            (true,'y')=>{
                let y=if n<=2 {year%100}else{year};
                write!(out,"{:0width$}",y,width=n.min(4)).ok()?;
            }
            (false,'t')=>{
                out.push(if hour<12 {'A'}else{'P'});
                if n>1 {out.push('M');}
            }
            (true,'d'|'M')|(false,'H'|'h'|'m'|'s')=>{
                let number=match c {'d'=>day,'M'=>month,'H'=>hour,'h'=>(hour+11)%12+1,'m'=>minute,_=>second};
                write!(out,"{:0width$}",number,width=n.min(2)).ok()?;
            }
            _=>for _ in 0..n {out.push(c);}
        }
    }
    Some(out)
}

#[test]
fn calendar_patterns_and_leap_dates(){
    let mut d=[2024,2,0,29,0,3,7,0];
    assert_eq!(calendar_format(d,true,2,None).as_deref(),Some("Thursday, February 29, 2024"));
    assert_eq!(calendar_format(d,true,0,Some("yyyy'-'MM'-'dd")).as_deref(),Some("2024-02-29"));
    assert_eq!(calendar_format(d,false,0,None).as_deref(),Some("12:03:07 AM"));
    d[4]=13;
    assert_eq!(calendar_format(d,false,14,None).as_deref(),Some("13:03"));
    d[0]=2023;
    assert_eq!(calendar_format(d,true,0,None),None);
}

#[test]
fn legacy_wide_lengths_and_argument_types() {
    struct Input;
    impl Args for Input {
        fn next(&mut self)->u64 {7}
        fn string(&mut self,_:u64,wide:bool)->Option<Vec<u8>> {
            Some(if wide {b"W".to_vec()} else {b"N".to_vec()})
        }
    }
    assert_eq!(legacy_wide(b"%s%S%ls%hs",&mut Input,5),(alloc::vec![87,78,87,78,0],4));
    assert_eq!(legacy_wide(b"%d",&mut Input,1),(alloc::vec![55],1));
    assert_eq!(legacy_wide(b"abc",&mut Input,2),(alloc::vec![97,98],-1));
    assert_eq!(legacy_wide(b"abc",&mut Input,0),(Vec::new(),-1));
}
