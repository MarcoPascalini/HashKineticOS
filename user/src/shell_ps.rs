//! Native, bounded PowerShell-style scalar script subset. Not a CLR host.
use hkos_rt::*;
type Vars = Vec<(String,String)>;
fn value(s:&str, vars:&Vars)->Result<String,&'static str>{
 let s=s.trim();
 if s.starts_with('\'') && s.ends_with('\'') && s.len()>=2 {return Ok(s[1..s.len()-1].to_string());}
 let s=if s.starts_with('"') && s.ends_with('"') && s.len()>=2 {&s[1..s.len()-1]}else{s};
 let mut out=String::new();let mut it=s.chars().peekable();
 while let Some(c)=it.next(){if c=='$'{let mut name=String::new();while it.peek().is_some_and(|c|c.is_ascii_alphanumeric()||*c=='_'){name.push(it.next().unwrap());}if name.is_empty(){return Err("unsupported variable expression");}let n=name.to_ascii_lowercase();if n=="true"||n=="false"{out.push_str(&n);}else if let Some((_,v))=vars.iter().find(|(k,_)|k==&n){out.push_str(v);}}else{if "`|;&<>".contains(c){return Err("unsupported operator");}out.push(c);}if out.len()>8192{return Err("value limit");}}
 Ok(out)
}
fn assign(vars:&mut Vars,k:&str,v:String)->Result<(),&'static str>{let k=k.trim().strip_prefix('$').ok_or("expected variable")?;if k.is_empty()||k.len()>128||!k.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'_'){return Err("invalid variable");}let k=k.to_ascii_lowercase();if k=="true"||k=="false"{return Err("reserved variable");}if let Some((_,old))=vars.iter_mut().find(|(n,_)|n==&k){*old=v;}else{if vars.len()>=128{return Err("variable limit");}vars.push((k,v));}Ok(())}
fn condition(s:&str,vars:&Vars,cwd:&str)->Result<bool,&'static str>{
 let s=s.trim();if let Some(p)=s.strip_prefix("Test-Path ").or_else(||s.strip_prefix("test-path ")){return Ok(stat(&super::resolve(cwd,&value(p,vars)?)).is_ok());}
 for op in [" -eq "," -ne "," -gt "," -ge "," -lt "," -le "]{if let Some((a,b))=s.split_once(op){let a=value(a,vars)?;let b=value(b,vars)?;let cmp=match (a.parse::<i64>(),b.parse::<i64>()){(Ok(a),Ok(b))=>a.cmp(&b),_=>a.to_ascii_lowercase().cmp(&b.to_ascii_lowercase())};use core::cmp::Ordering::*;return Ok(match op{" -eq "=>cmp==Equal," -ne "=>cmp!=Equal," -gt "=>cmp==Greater," -ge "=>cmp!=Less," -lt "=>cmp==Less,_=>cmp!=Greater});}}
 match value(s,vars)?.as_str(){"true"=>Ok(true),"false"=>Ok(false),_=>Err("unsupported condition")}
}
pub fn run(rest:&str,cwd:&str)->Result<i32,&'static str>{
 let args=super::operands(rest).ok_or("invalid quoting")?;let file=args.first().ok_or("usage: psscript FILE.ps1 [ARGS]")?;
 let h=open(&super::resolve(cwd,file),0).map_err(|_|"cannot open script")?;
 let data=(||{let mut data=Vec::new();let mut b=[0u8;4096];loop{let n=read(h,&mut b).map_err(|_|"read failed")?;if n==0{break;}if n>b.len()||data.len()+n>65536{return Err("script too large");}data.extend_from_slice(&b[..n]);}Ok(data)})();close(h).map_err(|_|"close failed")?;let data=data?;
 let text=core::str::from_utf8(&data).map_err(|_|"UTF-8 required")?;let mut vars=Vars::new();for (i,a) in args.iter().skip(1).take(32).enumerate(){assign(&mut vars,&format!("$arg{}",i),a.clone())?;}
 let mut stack:Vec<(bool,bool,bool)>=Vec::new();
 for (i,raw) in text.trim_start_matches('\u{feff}').lines().enumerate(){if i>=4096{return Err("line limit");}let line=raw.trim();if line.is_empty()||line.starts_with('#'){continue;}
 let enabled=stack.last().map(|(p,c,e)|*p&&(*c!=*e)).unwrap_or(true);
 if let Some(test)=line.strip_prefix("if (").and_then(|s|s.strip_suffix(") {")){if stack.len()>=16{return Err("conditional depth limit");}let yes=enabled&&condition(test,&vars,cwd)?;stack.push((enabled,yes,false));continue;}
 if line=="} else {"{let a=stack.last_mut().ok_or("unexpected else")?;if a.2{return Err("duplicate else");}a.2=true;continue;}if line=="}"{stack.pop().ok_or("unexpected brace")?;continue;}if !enabled{continue;}
 if line.starts_with('$'){let (k,v)=line.split_once('=').ok_or("expected assignment")?;let v=value(v,&vars)?;assign(&mut vars,k,v)?;continue;}
 let (cmd,arg)=line.split_once(char::is_whitespace).unwrap_or((line,""));match cmd.to_ascii_lowercase().as_str(){"write-output"|"write-host"|"echo"=>println!("{}",value(arg,&vars)?),"get-location" if arg.is_empty()=>println!("{}",cwd),"test-path"=>println!("{}",if stat(&super::resolve(cwd,&value(arg,&vars)?)).is_ok(){"True"}else{"False"}),"exit"=>return if arg.is_empty(){Ok(0)}else{value(arg,&vars)?.parse().map_err(|_|"invalid exit code")},_=>return Err("unsupported PowerShell statement")}
 }if !stack.is_empty(){return Err("missing closing brace");}Ok(0)
}
