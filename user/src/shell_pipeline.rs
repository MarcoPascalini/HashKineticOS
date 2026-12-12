//! Bounded, synchronous text pipelines. No process descriptor inheritance.
use hkos_rt::*;
const LIMIT: usize = 1024 * 1024;
struct Plan { stages: Vec<String>, input: Option<String>, output: Option<(String,bool)> }
fn parse(line: &str) -> Result<Option<Plan>, &'static str> {
    let mut parts = Vec::new(); let mut ops = Vec::new(); let mut start = 0; let mut quote = None;
    let mut it = line.char_indices().peekable();
    while let Some((i,c)) = it.next() {
        if c=='\'' || c=='"' { if quote==Some(c) {quote=None;} else if quote.is_none(){quote=Some(c);} continue; }
        if quote.is_some() {continue;}
        if c=='|' || c=='<' || c=='>' {
            if c=='>' && line[..i].ends_with('2') {return Err("stderr redirection is not supported");}
            parts.push(line[start..i].trim().to_string());
            let mut end=i+1; let mut op=c;
            if it.peek().is_some_and(|&(_,n)| n==c) { if c!='>' {return Err("unsupported compound operator");} it.next(); end+=1; op='a'; }
            ops.push(op); start=end;
        }
    }
    if ops.is_empty(){return Ok(None);}
    if quote.is_some(){return Err("unclosed quote");}
    parts.push(line[start..].trim().to_string());
    if parts.iter().any(|p|p.is_empty()) || ops.len()>16 {return Err("empty operand or too many operators");}
    let mut p=Plan{stages:vec![parts[0].clone()],input:None,output:None};
    for (i,op) in ops.iter().enumerate(){
        let v=parts[i+1].clone();
        match *op {
            '|' if p.output.is_none()=>p.stages.push(v),
            '<' if p.stages.len()==1 && p.input.is_none() && p.output.is_none()=>p.input=Some(v),
            '>'|'a' if p.output.is_none() && i+1==ops.len()=>p.output=Some((v,*op=='a')),
            _=>return Err("unsupported redirection order"),
        }
    }
    Ok(Some(p))
}
fn path(cwd:&str,s:&str)->Result<String,&'static str>{let a=super::operands(s).ok_or("invalid path quoting")?; if a.len()!=1 || a[0].is_empty(){return Err("expected one path");} Ok(super::resolve(cwd,&a[0]))}
fn load(p:&str)->Result<Vec<u8>, &'static str>{
    let h=open(p,0).map_err(|_|"cannot open input")?;
    let result=(||{let mut out=Vec::new();let mut b=[0u8;4096];loop{let n=read(h,&mut b).map_err(|_|"input read failed")?;if n==0{break;}if n>b.len() || out.len()+n>LIMIT{return Err("input exceeds pipeline limit");}out.extend_from_slice(&b[..n]);}Ok(out)})();
    let closed=close(h); if closed.is_err(){return Err("input close failed");} result
}
fn stage(s:&str,cwd:&str,input:Option<Vec<u8>>)->Result<Vec<u8>, &'static str>{
    let a=super::operands(s).ok_or("invalid command quoting")?; let cmd=a.first().ok_or("empty command")?.to_ascii_lowercase(); let args=&a[1..];
    if cmd=="echo" || cmd=="write-output" {if input.is_some(){return Err("echo does not consume pipeline input");}return Ok(format!("{}\n",args.join(" ")).into_bytes());}
    if cmd=="pwd" || cmd=="get-location" {if input.is_some() || !args.is_empty(){return Err("pwd takes no operands");}return Ok(format!("{}\n",cwd).into_bytes());}
    if matches!(cmd.as_str(), "cksum"|"sum"|"od"|"fold"|"expand"|"unexpand") { return super::shell_coreutils::filter(&cmd,args,&input.ok_or("filter requires input")?); }
    let data=match cmd.as_str(){
        "cat"|"type"|"get-content"=>{return match (input,args){(Some(v),[])=>Ok(v),(None,[p])=>load(&super::resolve(cwd,p)),_=>Err("cat requires one file or pipeline input")};},
        "sort"|"sort-object"|"uniq"|"wc"|"measure-object"|"head"|"tail"|"grep"|"findstr"|"select-string"=>input.ok_or("filter requires pipeline input or input redirection")?,
        _=>return Err("command does not support pipelines yet"),
    };
    let text=core::str::from_utf8(&data).map_err(|_|"filter requires UTF-8 input")?;
    let mut lines:Vec<&str>=text.lines().collect();
    let result=match cmd.as_str(){
        "sort"|"sort-object" if args.is_empty()=>{lines.sort_unstable();lines},
        "uniq" if args.is_empty()=>{lines.dedup();lines},
        "wc"|"measure-object" if args.is_empty()=>return Ok(format!("{} {} {}\n",data.iter().filter(|&&b|b==b'\n').count(),text.split_whitespace().count(),data.len()).into_bytes()),
        "grep"|"findstr"|"select-string" if args.len()==1=>{lines.retain(|l|l.contains(args[0].as_str()));lines},
        "head"|"tail"=>{let n=match args{[]=>10,[flag,n] if flag=="-n"=>n.parse::<usize>().map_err(|_|"invalid line count")?,_=>return Err("expected -n COUNT")};if cmd=="head"{lines.truncate(n);}else{let skip=lines.len().saturating_sub(n);lines.drain(..skip);}lines},
        _=>return Err("unsupported filter arguments"),
    };
    let mut out=Vec::new();for l in result{if out.len()+l.len()+1>LIMIT{return Err("output exceeds pipeline limit");}out.extend_from_slice(l.as_bytes());out.push(b'\n');}Ok(out)
}
pub fn execute(line:&str,cwd:&str)->Option<i32>{
    let p=match parse(line){Ok(None)=>return None,Ok(Some(p))=>p,Err(e)=>{println!("pipeline: {}",e);return Some(2);}};
    let result=(||{let mut data=match p.input{Some(s)=>Some(load(&path(cwd,&s)?)?),None=>None};for s in p.stages{data=Some(stage(&s,cwd,data)?);}let data=data.unwrap_or_default();
        if let Some((s,append))=p.output{write_file(&path(cwd,&s)?,&data,append).map_err(|_|"output write failed (destination may be partial)")?;}else{write_all_handle(1,&data).map_err(|_|"terminal write failed")?;}Ok::<(),&'static str>(())})();
    match result{Ok(())=>Some(0),Err(e)=>{println!("pipeline: {}",e);Some(1)}}
}

// Read-only test hooks: exercise the production parser and stages without writing files.
pub(super) fn selftest() -> [bool; 5] {
    [matches!(parse("echo x | sort"), Ok(Some(p)) if p.stages.len()==2),
     parse("echo x || sort").is_err(),
     matches!(parse("echo 'a|b'"), Ok(None)),
     matches!(stage("sort", "/", Some(b"b\na\n".to_vec())), Ok(v) if v.as_slice()==b"a\nb\n"),
     matches!(stage("wc", "/", Some(b"abc\n".to_vec())), Ok(v) if v.as_slice()==b"1 1 4\n")]
}
