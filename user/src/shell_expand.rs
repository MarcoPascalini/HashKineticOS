//! Bounded session-variable expansion. Not a Bash/CMD/PowerShell parser.
use hkos_rt::*;

pub fn expand<F>(line: &str, mode: &str, mut lookup: F) -> Result<String, &'static str>
where F: FnMut(&str) -> Option<String> {
    let mut out = String::new();
    let mut quote = None;
    let mut chars = line.char_indices().peekable();
    while let Some((i,c)) = chars.next() {
        if mode == "posix" && c == '\\' && quote != Some('\'') {
            if let Some(&(_, n)) = chars.peek() {
                if quote.is_none() || matches!(n, '$' | '`' | '"' | '\\' | '\n') {
                    chars.next();
                    if n != '\n' { out.push(c); out.push(n); }
                    if out.len()>8192 { return Err("expanded command exceeds 8192 bytes"); }
                    continue;
                }
            }
        }
        if c == '\'' || c == '"' {
            if quote == Some(c) { quote = None; } else if quote.is_none() { quote = Some(c); }
            out.push(c); continue;
        }
        if quote != Some('\'') && c == '$' && mode != "dos" {
            if chars.peek().is_some_and(|&(_,v)| v=='?') {
                if let Some(value)=lookup("?") { chars.next(); append(&mut out,Some(value),quote)?; continue; }
            }
            let start = i+1;
            let braced = chars.peek().is_some_and(|&(_,v)| v=='{');
            if braced { chars.next(); }
            let name_start = start + usize::from(braced);
            let mut end = name_start;
            while let Some(&(j,v)) = chars.peek() {
                if !(v.is_ascii_alphanumeric() || v=='_') { break; }
                chars.next(); end=j+1;
            }
            if braced {
                if end==name_start || !chars.peek().is_some_and(|&(_,v)| v=='}') { return Err("invalid braced variable"); }
                chars.next();
            }
            if end==name_start { out.push(c); } else { append(&mut out, lookup(&line[name_start..end]), quote)?; }
        } else if c=='%' && (mode=="dos" || mode=="universal") && quote!=Some('\'') {
            let mut probe=chars.clone();
            let mut end=i+1;
            while let Some(&(j,v))=probe.peek() { if !(v.is_ascii_alphanumeric() || v=='_') { break; } probe.next(); end=j+1; }
            if end>i+1 && probe.peek().is_some_and(|&(_,v)| v=='%') {
                probe.next(); chars=probe; append(&mut out,lookup(&line[i+1..end]),quote)?;
            } else { out.push(c); }
        } else { out.push(c); }
        if out.len()>8192 { return Err("expanded command exceeds 8192 bytes"); }
    }
    if quote.is_some() { return Err("unclosed quote"); }
    Ok(out)
}

fn append(out: &mut String, value: Option<String>, quote: Option<char>) -> Result<(), &'static str> {
    let value=value.ok_or("unknown session variable")?;
    // Existing dispatchers parse raw text differently. Reject injected syntax and
    // unquoted whitespace instead of silently changing argument boundaries.
    if value.chars().any(|c| c.is_control() || "\"'<>|;&`".contains(c) || (quote.is_none() && c.is_whitespace())) {
        return Err("variable contains unsupported syntax or unquoted whitespace");
    }
    out.push_str(&value); Ok(())
}
