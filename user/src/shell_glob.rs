//! Bounded, single-directory wildcard listing. Never mutates files.
use hkos_rt::*;
fn matches(pattern: &str, name: &str, fold: bool) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let n: Vec<char> = name.chars().collect();
    if p.len()>256 || n.len()>256 { return false; }
    let mut row=vec![false;n.len()+1]; row[0]=true;
    for c in p {
        let mut next=vec![false;n.len()+1];
        if c=='*' { next[0]=row[0]; }
        for j in 1..=n.len() {
            next[j]=if c=='*' {row[j] || next[j-1]} else {row[j-1] && (c=='?' || c==n[j-1] || (fold && c.eq_ignore_ascii_case(&n[j-1])))};
        }
        row=next;
    }
    row[n.len()]
}
pub fn listing(cmd:&str, rest:&str, cwd:&str) {
    let Some(args)=super::operands(rest) else {println!("listing: unclosed quote");return;};
    let dos=cmd=="dir"; let ps=cmd=="get-childitem";
    let mut all=dos || ps; let mut bare=false; let mut long=false; let mut reverse=false; let mut path=None;
    for a in &args {
        let lower=a.to_ascii_lowercase();
        match lower.as_str() {
            "/b" if dos=>bare=true,
            "/a" if dos=>all=true,
            "-name" if ps=>bare=true,
            "-force" if ps=>all=true,
            _ if !dos && !ps && a.starts_with('-')=>{for c in a[1..].chars(){match c {'a'=>all=true,'l'=>long=true,'r'=>reverse=true,'1'=>bare=true,_=>{println!("ls: unsupported switch {}",c);return;}}}},
            _=>{if path.is_some(){println!("listing: expected one path or pattern");return;}path=Some(a.as_str());}
        }
    }
    let target=path.map(|p|super::resolve(cwd,p)).unwrap_or_else(||cwd.to_string());
    let (dir,pattern)=if target.contains('*') || target.contains('?') {
        let Some((parent,pat))=target.rsplit_once('/') else {println!("listing: invalid pattern");return;};
        if parent.contains('*') || parent.contains('?'){println!("listing: wildcard directories unsupported");return;}
        (if parent.is_empty(){"/".to_string()}else if parent.ends_with(':'){format!("{}/",parent)}else{parent.to_string()},Some(pat))
    }else{(target.clone(),None)};
    let entries=match readdir(&dir){Ok(v)=>v,Err(e)=>{if pattern.is_none(){if let Ok(info)=stat(&target){if info.contains("kind=file"){println!("{}",if bare {target.as_str()}else{info.as_str()});return;}}}println!("listing: {}",errname(e));return;}};
    let mut rows:Vec<(&str,&str)>=Vec::new();
    for line in entries.lines(){let Some((name,size))=line.split_once('\t') else {continue;};let plain=name.trim_end_matches('/');
        if !all && plain.starts_with('.') {continue;}
        if let Some(p)=pattern {if !matches(if dos && p=="*.*" {"*"}else{p},plain,dos||ps){continue;}}
        if rows.len()>=4096{println!("listing: entry limit exceeded");return;}rows.push((name,size));
    }
    rows.sort_unstable_by(|a,b|a.0.cmp(b.0));if reverse{rows.reverse();}
    for (name,size) in rows {if bare {println!("{}",name.trim_end_matches('/'));}else if long {println!("{}\t{}",size,name);}else if name.ends_with('/') {println!("  {:<28} <dir>",name);}else{println!("  {:<28} {} bytes",name,size);}}
}
