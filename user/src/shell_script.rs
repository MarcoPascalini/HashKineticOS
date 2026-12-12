//! Bounded POSIX-style script subset; no external execution.
use hkos_rt::*;
pub fn run(rest:&str,cwd:&str)->Result<i32,&'static str>{
 let args=super::operands(rest).ok_or("invalid quoting")?;
 let file=args.first().ok_or("usage: shscript FILE.sh [ARGS]")?;
 let h=open(&super::resolve(cwd,file),0).map_err(|_|"cannot open script")?;
 let data=(||{let mut data=Vec::new();let mut b=[0u8;4096];loop{let n=read(h,&mut b).map_err(|_|"read failed")?;if n==0{break;}if n>b.len()||data.len()+n>65536{return Err("script too large");}data.extend_from_slice(&b[..n]);}Ok(data)})();
 close(h).map_err(|_|"close failed")?;let data=data?;
 let text=core::str::from_utf8(&data).map_err(|_|"UTF-8 required")?;
 execute(text.trim_start_matches('\u{feff}'),&args,cwd)
}
fn expand(s:&str,vars:&[(String,String)],args:&[String],status:i32)->Result<String,&'static str>{
 let mut out=String::new();let mut q=None;let mut it=s.chars().peekable();
 while let Some(c)=it.next(){if c=='\''||c=='"'{if q==Some(c){q=None;}else if q.is_none(){q=Some(c);}else{out.push(c);}}else if c=='$'&&q!=Some('\''){
 let mut k=String::new();if it.peek()==Some(&'?'){it.next();out.push_str(&format!("{}",status));}else if it.peek().is_some_and(|c|c.is_ascii_digit()){let n=it.next().unwrap().to_digit(10).unwrap() as usize;if let Some(v)=args.get(n){out.push_str(v);}}else{let brace=it.peek()==Some(&'{');if brace{it.next();}while it.peek().is_some_and(|c|c.is_ascii_alphanumeric()||*c=='_'){k.push(it.next().unwrap());}if brace&&it.next()!=Some('}'){return Err("invalid expansion");}if k.is_empty(){return Err("unsupported expansion");}if let Some((_,v))=vars.iter().find(|(n,_)|n==&k){out.push_str(v);}}}else{if q.is_none()&&"|&;<>`\\".contains(c){return Err("unsupported shell operator");}out.push(c);}if out.len()>8192{return Err("expanded line too long");}}
 if q.is_some(){return Err("unclosed quote");}Ok(out)
}
fn execute(text:&str,args:&[String],cwd:&str)->Result<i32,&'static str>{
 let mut vars:Vec<(String,String)>=Vec::new();let mut active:Vec<(bool,bool,bool)>=Vec::new();let mut status=0;
 for (i,raw) in text.lines().enumerate(){if i>=4096{return Err("line limit");}let line=raw.trim();if line.is_empty()||line.starts_with('#'){continue;}
 let enabled=active.last().map(|(p,c,e)|*p&&(*c!=*e)).unwrap_or(true);
 if let Some(test)=line.strip_prefix("if ").and_then(|s|s.strip_suffix("; then")){
 if active.len()>=16{return Err("conditional depth limit");}let yes=if !enabled{false}else{let t=expand(test,&vars,args,status)?;if t=="true"{true}else if t=="false"{false}else if let Some(p)=t.strip_prefix("test -e "){stat(&super::resolve(cwd,p)).is_ok()}else{return Err("unsupported condition");}};active.push((enabled,yes,false));continue;}
 if line=="else"{let a=active.last_mut().ok_or("unexpected else")?;if a.2{return Err("duplicate else");}a.2=true;continue;}if line=="fi"{active.pop().ok_or("unexpected fi")?;continue;}if !enabled{continue;}
 let (cmd,rest)=line.split_once(char::is_whitespace).unwrap_or((line,""));let rest=rest.trim();
 match cmd{"echo"=>{println!("{}",expand(rest,&vars,args,status)?);status=0;},"pwd" if rest.is_empty()=>{println!("{}",cwd);status=0;},"true" if rest.is_empty()=>status=0,"false" if rest.is_empty()=>status=1,"exit"=>{return if rest.is_empty(){Ok(status)}else{expand(rest,&vars,args,status)?.parse().map_err(|_|"invalid exit code")};},_=>{let assignment=if cmd=="export"{rest}else{line};let (k,v)=assignment.split_once('=').ok_or("unsupported script statement")?;if k.is_empty()||k.len()>128||k.as_bytes()[0].is_ascii_digit()||!k.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'_'){return Err("invalid variable name");}let v=expand(v,&vars,args,status)?;vars.retain(|(n,_)|n!=k);if vars.len()>=128{return Err("variable limit");}vars.push((k.to_string(),v));status=0;}}
 }if !active.is_empty(){return Err("missing fi");}Ok(status)
}
