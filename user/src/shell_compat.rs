//! Additional bounded userspace utilities. No privileged operations or fake cmdlets.
use hkos_rt::*;
pub const COMMANDS: &[&str] = &["shellhelp", "shellmode", "basename", "dirname", "sort", "uniq", "rev", "nl", "tac", "cut", "seq", "sleep", "date", "get-date", "write-output", "test-path", "get-filehash", "get-command", "find", "env", "printenv", "export", "unset", "set", "set-variable", "get-variable", "remove-variable", "shellvars", "get-alias", "measure-object", "select-string", "findstr", "sha256sum"];
pub struct Session { mode: &'static str, vars: Vec<(String, String)> }
impl Session {
    pub fn new() -> Self { Self { mode: "universal", vars: Vec::new() } }
    pub fn is_linux(&self) -> bool { self.mode == "linux" }
    pub fn variables(&self) -> &[(String, String)] { &self.vars }
    pub fn expand_status(&self, line: &str, status: Option<i32>) -> Result<String, &'static str> {
        super::shell_expand::expand(line, self.mode, |name| {
            if name=="?" {return status.map(|v|format!("{}",v));}
            self.vars.iter().find(|(k,_)| if self.mode == "dos" || self.mode == "powershell" { k.eq_ignore_ascii_case(name) } else { k == name }).map(|(_,v)| v.clone())
        })
    }
    pub fn expand_posix(&self, line: &str, status: i32) -> Result<String, &'static str> {
        super::shell_expand::expand(line, "posix", |name| {
            if name == "?" { return Some(format!("{}", status)); }
            self.vars.iter().find(|(k,_)| k == name).map(|(_,v)| v.clone())
        })
    }
    pub fn dispatch(&mut self, cmd: &str, rest: &str, cwd: &str) -> bool {
        match cmd {
            "env" | "shellvars" | "printenv" | "get-variable" | "set" if rest.is_empty() => {
                for (k,v) in &self.vars { println!("{}={}",k,v); }
            }
            "export" | "set" | "set-variable" => {
                let pair = if cmd == "set-variable" { rest.split_once(' ') } else { rest.split_once('=') };
                if let Some((key,value)) = pair {
                    let key=key.trim();
                    if key.is_empty() || key.len()>128 || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b==b'_') || key.as_bytes()[0].is_ascii_digit() || value.len()>4096 { println!("invalid variable name or value too long"); }
                    else if let Some(item)=self.vars.iter_mut().find(|(k,_)| k==key) { item.1=value.to_string(); }
                    else if self.vars.len()<128 { self.vars.push((key.to_string(),value.to_string())); }
                    else { println!("session variable limit reached"); }
                } else { println!("usage: export NAME=VALUE / set NAME=VALUE / Set-Variable NAME VALUE"); }
            }
            "printenv" | "get-variable" => {
                if let Some((_,v))=self.vars.iter().find(|(k,_)| k==rest) { println!("{}",v); } else { println!("variable not found"); }
            }
            "unset" | "remove-variable" => { self.vars.retain(|(k,_)| k!=rest); }
            "get-alias" => { if rest.is_empty() { println!("dir=ls\ntype=cat\ncls=clear\ncopy=cp\nmove=mv\nGet-Location=pwd\nGet-ChildItem=ls\nGet-Content=cat\nGet-Process=ps"); } else { println!("usage: Get-Alias (built-in subset)"); } }
            "measure-object" => {
                match super::operands(rest) { Some(a) if a.len()==1 => match bounded_read(&super::resolve(cwd,&a[0])) { Ok(d)=> { let t=String::from_utf8_lossy(&d); println!("Lines: {}  Words: {}  Bytes: {}",t.lines().count(),t.split_whitespace().count(),d.len()); }, Err(e)=>println!("measure: {}",errname(e)) }, _=>println!("usage: Measure-Object FILE (HKOS text subset)") }
            }
            "select-string" | "findstr" => {
                match super::operands(rest) { Some(a) if a.len()==2 && !a[0].starts_with('-') && !a[0].starts_with('/') => match bounded_read(&super::resolve(cwd,&a[1])) { Ok(d)=> { for (i,l) in String::from_utf8_lossy(&d).lines().enumerate() { if l.contains(&a[0]) { println!("{}:{}:{}",a[1],i+1,l); } } }, Err(e)=>println!("search: {}",errname(e)) }, _=>println!("usage: {} TEXT FILE (literal case-sensitive subset)",cmd) }
            }

            "shellmode" => { match rest.to_ascii_lowercase().as_str() { "" => {}, "universal" => self.mode="universal", "linux" => self.mode="linux", "dos" => self.mode="dos", "powershell" => self.mode="powershell", _ => { println!("usage: shellmode [universal|linux|dos|powershell]"); return true; } }; println!("{} command profile (Linux enables POSIX lists)",self.mode); }
            "shellhelp" => println!("Additional utilities: basename PATH, dirname PATH, sort FILE, uniq FILE, rev FILE, nl FILE, tac FILE, cut -c N FILE, seq END or seq START END, sleep SECONDS, date, Get-Date, Write-Output TEXT, Test-Path PATH, Get-FileHash PATH (SHA256), Get-Command NAME. shellmode selects find semantics; Linux find PATH displays a bounded directory tree; DOS find TEXT FILE searches literal text. Session variables: export NAME=VALUE, set NAME=VALUE, Set-Variable NAME VALUE, printenv NAME, Get-Variable NAME, unset NAME, shellvars. Variables are session-only; bounded $NAME, ${{NAME}} and %NAME% expansion by profile; no child inheritance. Single quotes suppress expansion. Unknown variables are errors. Text: Measure-Object FILE, Select-String TEXT FILE, findstr TEXT FILE, sha256sum FILE, Get-Alias. Other commands: help. No Bash/CMD/PowerShell scripting in this extension."),
            "basename" | "dirname" => { if rest.is_empty() { println!("usage: {} PATH",cmd); } else { let p=rest.trim_matches('"').replace('\\',"/"); let p=if p.chars().all(|c| c=='/') { "/" } else { p.trim_end_matches('/') }; let (d,b)=p.rsplit_once('/').unwrap_or((".",p)); println!("{}",if cmd=="basename" { if p=="/" { "/" } else { b } } else if d.is_empty() { "/" } else { d }); } }
            "sort" | "uniq" | "rev" | "nl" | "tac" | "cut" => {
                let Some(mut args)=super::operands(rest) else { println!("unclosed quote"); return true; };
                let mut column=0usize;
                if cmd=="cut" { if args.len()!=3 || args[0]!="-c" { println!("usage: cut -c N FILE"); return true; } column=args[1].parse().unwrap_or(0); if column==0 { println!("invalid column"); return true; } args.drain(..2); }
                if args.len()!=1 || args[0].starts_with('-') { println!("usage: {} FILE (no other options)",cmd); return true; }
                match bounded_read(&super::resolve(cwd,&args[0])) { Ok(data) => { let Ok(t)=core::str::from_utf8(&data) else { println!("UTF-8 text required"); return true; }; let mut lines:Vec<&str>=t.lines().collect(); match cmd { "sort"=>lines.sort_unstable(), "uniq"=>lines.dedup(), "tac"=>lines.reverse(), _=>{} } for (i,l) in lines.iter().enumerate() { match cmd { "rev"=>println!("{}",l.chars().rev().collect::<String>()), "nl"=>println!("{:>6}\t{}",i+1,l), "cut"=>println!("{}",l.chars().nth(column-1).map(|c|c.to_string()).unwrap_or_default()), _=>println!("{}",l) } } }, Err(e)=>println!("{}: {}",cmd,errname(e)) }
            }
            "seq" => { let a:Vec<&str>=rest.split_whitespace().collect(); let bounds=match a.as_slice(){ [end]=>end.parse::<i64>().ok().map(|e|(1,e)), [start,end]=>start.parse::<i64>().ok().zip(end.parse::<i64>().ok()), _=>None }; if let Some((a,b))=bounds { if b.saturating_sub(a)>10000 { println!("sequence exceeds 10001 items"); } else { for n in a..=b { println!("{}",n); } } } else { println!("usage: seq [START] END"); } }
            "sleep" => match rest.parse::<u64>() { Ok(n) if n<=3600=>sleep_ms(n*1000), _=>println!("usage: sleep SECONDS (0..3600)") },
            "date" | "get-date" => { if !rest.is_empty(){println!("options not supported; UTC Unix seconds only");} else { match time_unix(){Ok(t)=>println!("{} (UTC Unix seconds)",t),Err(e)=>println!("clock: {}",errname(e))} } }
            "write-output" => println!("{}",rest),
            "test-path" => { if rest.is_empty(){println!("usage: Test-Path PATH");}else{match stat(&super::resolve(cwd,rest)){Ok(_)=>println!("True"),Err(-2)=>println!("False"),Err(e)=>println!("Test-Path: {}",errname(e))}} }
            "get-filehash" | "sha256sum" => { use sha2::{Digest,Sha256}; if rest.is_empty(){println!("usage: Get-FileHash PATH");return true;} let p=super::resolve(cwd,rest); match open(&p,0){Ok(h)=>{let mut hash=Sha256::new();let mut b=[0u8;4096];let result=loop{match read(h,&mut b){Ok(0)=>break Ok(()),Ok(n)=>hash.update(&b[..n]),Err(e)=>break Err(e)}};let closed=close(h);match result.and(closed.map(|_|())){Ok(())=>{for x in hash.finalize(){print!("{:02x}",x);}println!("  {}",p);},Err(e)=>println!("hash: {}",errname(e))}},Err(e)=>println!("hash: {}",errname(e))} }
            "get-command" => { let name=rest.to_ascii_lowercase(); if COMMANDS.contains(&name.as_str()) || super::COMMANDS.contains(&name.as_str()) || super::shell_dos::COMMANDS.contains(&name.as_str()) || hkos_rt::nettools::COMMANDS.contains(&name.as_str()){println!("{}: HKOS built-in",rest);}else if let Some(p)=super::program_candidates(rest,cwd).into_iter().find(|p|stat(p).is_ok_and(|s|s.contains("kind=file"))){println!("{}",p);}else{println!("command not found");} }
            "find" if self.mode=="linux" => { if rest.starts_with('-') || rest.is_empty(){println!("usage: find PATH (no predicates)");}else{let p=super::resolve(cwd,rest);println!("{}",p);super::tree(&p,"",0);} }
            "find" if self.mode=="dos" => { let Some(a)=super::operands(rest) else {println!("unclosed quote");return true;}; if a.len()!=2 || a[0].starts_with('/') {println!("usage: find TEXT FILE (literal case-sensitive search)");}else{match bounded_read(&super::resolve(cwd,&a[1])){Ok(d)=>for l in String::from_utf8_lossy(&d).lines(){if l.contains(&a[0]){println!("{}",l);}},Err(e)=>println!("find: {}",errname(e))}} }
            _=>return false,
        } true
    }
}

fn bounded_read(path: &str) -> Result<Vec<u8>, i64> {
    let h = open(path, 0)?;
    let result = (|| { let mut out = Vec::new(); let mut b = [0u8; 4096]; loop { let n = read(h, &mut b)?; if n == 0 { return Ok(out); } if n > b.len() || out.len() + n > 1024 * 1024 { return Err(-7); } out.extend_from_slice(&b[..n]); } })();
    let closed = close(h); result.and_then(|v| closed.map(|_| v))
}
