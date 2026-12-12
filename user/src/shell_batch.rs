//! Bounded CMD batch subset. Explicit invocation; unsupported statements fail closed.
use hkos_rt::*;
const LIMIT: usize = 65536;
pub fn run(rest: &str, cwd: &str) -> Result<i32, &'static str> {
    let args = super::operands(rest).ok_or("invalid quoting")?;
    let file = args.first().ok_or("usage: batch FILE.bat [ARGS]")?;
    let lower = file.to_ascii_lowercase();
    if !lower.ends_with(".bat") && !lower.ends_with(".cmd") { return Err("expected .bat or .cmd"); }
    let h = open(&super::resolve(cwd,file),0).map_err(|_|"cannot open script")?;
    let result = (|| { let mut data=Vec::new(); let mut b=[0u8;4096]; loop { let n=read(h,&mut b).map_err(|_|"read failed")?; if n==0 {break;} if n>b.len() || data.len()+n>LIMIT {return Err("script too large");} data.extend_from_slice(&b[..n]); } Ok(data) })();
    let closed=close(h); if closed.is_err(){return Err("close failed");} let data=result?;
    let text=core::str::from_utf8(&data).map_err(|_|"UTF-8 script required")?;
    execute(text.trim_start_matches('\u{feff}'), &args, cwd)
}
fn expand(s:&str,args:&[String],vars:&[(String,String)],status:i32)->Result<String,&'static str>{
    let mut out=String::new(); let mut it=s.chars();
    while let Some(c)=it.next(){if c!='%' {out.push(c);} else {let n=it.next().ok_or("unclosed expansion")?; if n=='%' {out.push('%');} else if n.is_ascii_digit(){if let Some(v)=args.get(n.to_digit(10).unwrap_or(0) as usize){out.push_str(v);}} else {let mut key=String::new();key.push(n);loop{let c=it.next().ok_or("unclosed expansion")?;if c=='%'{break;}key.push(c);} if key.eq_ignore_ascii_case("errorlevel"){out.push_str(&format!("{}",status));}else if let Some((_,v))=vars.iter().find(|(k,_)|k.eq_ignore_ascii_case(&key)){out.push_str(v);}}} if out.len()>8192{return Err("expanded line too long");}}
    Ok(out)
}
fn execute(text:&str,args:&[String],cwd:&str)->Result<i32,&'static str>{
    let lines:Vec<&str>=text.lines().collect(); if lines.len()>4096{return Err("too many lines");}
    let mut vars:Vec<(String,String)>=Vec::new(); let mut scopes:Vec<Vec<(String,String)>>=Vec::new(); let mut calls:Vec<usize>=Vec::new(); let mut pc=0usize; let mut status=0i32; let mut echo=true;
    for _ in 0..10000 { if pc>=lines.len(){return Ok(status);} let raw=lines[pc].trim();pc+=1; if raw.is_empty()||raw.starts_with(':'){continue;} let silent=raw.starts_with('@');let raw=raw.trim_start_matches('@'); if raw.eq_ignore_ascii_case("rem")||raw.to_ascii_lowercase().starts_with("rem "){continue;}
        let expanded=expand(raw,args,&vars,status)?; let mut line=expanded.trim(); if echo&&!silent{println!("{}",line);}
        if line.to_ascii_lowercase().starts_with("if "){let tail=&line[3..];let mut a=tail.splitn(3,char::is_whitespace);let kind=a.next().unwrap_or("");let value=a.next().ok_or("invalid IF")?;let action=a.next().ok_or("missing IF action")?.trim();let yes=if kind.eq_ignore_ascii_case("errorlevel"){status>=value.parse::<i32>().map_err(|_|"invalid errorlevel")?}else if kind.eq_ignore_ascii_case("exist"){stat(&super::resolve(cwd,value)).is_ok()}else{return Err("only IF ERRORLEVEL and IF EXIST supported");};if !yes{continue;}line=action;}
        let (cmd,rest)=line.split_once(char::is_whitespace).unwrap_or((line,""));let rest=rest.trim();match cmd.to_ascii_lowercase().as_str(){
            "echo"=>{if rest.eq_ignore_ascii_case("off"){echo=false;}else if rest.eq_ignore_ascii_case("on"){echo=true;}else{println!("{}",rest);}},
            "set"=>{let (k,v)=rest.split_once('=').ok_or("expected SET NAME=VALUE")?;if k.is_empty()||k.len()>128||!k.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'_'){return Err("invalid variable name");}vars.retain(|(n,_)|!n.eq_ignore_ascii_case(k));if !v.is_empty(){if vars.len()>=128{return Err("variable limit");}vars.push((k.to_string(),v.to_string()));}},
            "setlocal" if rest.is_empty()=>{if scopes.len()>=8{return Err("scope limit");}scopes.push(vars.clone());},
            "endlocal" if rest.is_empty()=>{vars=scopes.pop().ok_or("no SETLOCAL scope")?;},
            "goto"|"call"=>{let label=rest.trim_start_matches(':');if cmd.eq_ignore_ascii_case("goto")&&label.eq_ignore_ascii_case("eof"){if let Some(p)=calls.pop(){pc=p;continue;}return Ok(status);}if cmd.eq_ignore_ascii_case("call"){if !rest.starts_with(':')||calls.len()>=16{return Err("only bounded CALL :label supported");}calls.push(pc);}pc=lines.iter().position(|l|l.trim().strip_prefix(':').is_some_and(|s|s.eq_ignore_ascii_case(label))).ok_or("label not found")?+1;},
            "exit"=>{let (flag,code)=rest.split_once(' ').unwrap_or((rest,""));if !flag.eq_ignore_ascii_case("/b"){return Err("only EXIT /B supported");}if !code.trim().is_empty(){status=code.trim().parse().map_err(|_|"invalid exit code")?;}if let Some(p)=calls.pop(){pc=p;}else{return Ok(status);}},
            _=>return Err("unsupported batch statement (no external execution or redirection)"),
        }
    } Err("batch instruction limit reached")
}
