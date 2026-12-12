//! Bounded native utility subsets; byte-preserving where applicable.
use hkos_rt::*;
pub const COMMANDS: &[&str] = &["corehelp", "od", "cksum", "comm", "paste", "fold", "expand", "unexpand", "sum"];
const LIMIT: usize = 1024 * 1024;
fn load(cwd: &str, p: &str) -> Result<Vec<u8>, &'static str> {
    let h = open(&super::resolve(cwd,p),0).map_err(|_| "open failed")?;
    let result = (|| { let mut out=Vec::new(); let mut b=[0u8;4096]; loop { let n=read(h,&mut b).map_err(|_|"read failed")?; if n==0 {return Ok(out);} if n>b.len() || out.len()+n>LIMIT {return Err("input limit exceeded");} out.extend_from_slice(&b[..n]); } })();
    let closed=close(h); if closed.is_err(){return Err("close failed");} result
}
fn crc_step(mut crc:u32,b:u8)->u32 { crc ^= (b as u32)<<24; for _ in 0..8 {crc=if crc & 0x80000000 !=0 {(crc<<1)^0x04c11db7}else{crc<<1};} crc }
fn checksum(data:&[u8])->u32 {let mut crc=0; for &b in data {crc=crc_step(crc,b);} let mut n=data.len(); while n!=0 {crc=crc_step(crc,n as u8);n>>=8;} !crc}
fn text(data:&[u8])->Result<&str,&'static str>{core::str::from_utf8(data).map_err(|_|"UTF-8 input required")}
fn add(out:&mut Vec<u8>, b:&[u8])->Result<(),&'static str>{if out.len()+b.len()>LIMIT{return Err("output limit exceeded");}out.extend_from_slice(b);Ok(())}
pub fn filter(cmd:&str,args:&[String],data:&[u8])->Result<Vec<u8>, &'static str>{
    let mut out=Vec::new();
    match cmd {
        "cksum" if args.is_empty()=>return Ok(format!("{} {}\n",checksum(data),data.len()).into_bytes()),
        "sum" if args.is_empty()=>{let mut s=0u16;for &b in data{s=s.rotate_right(1).wrapping_add(b as u16);}return Ok(format!("{:05} {}\n",s,(data.len()+1023)/1024).into_bytes());},
        "od" if args.is_empty()=>{for (i,chunk) in data.chunks(16).enumerate(){add(&mut out,format!("{:07o}",i*16).as_bytes())?;for pair in chunk.chunks(2){let v=u16::from_le_bytes([pair[0],*pair.get(1).unwrap_or(&0)]);add(&mut out,format!(" {:06o}",v).as_bytes())?;}add(&mut out,b"\n")?;}add(&mut out,format!("{:07o}\n",data.len()).as_bytes())?;},
        "fold"|"expand"|"unexpand"=>{let flag=if cmd=="fold"{"-w"}else{"-t"};let width=match args{[]=>if cmd=="fold"{80}else{8},[f,n] if f==flag=>n.parse::<usize>().map_err(|_|"invalid width")?,_=>return Err("unsupported options")};if width==0||width>256{return Err("width must be 1..256");}let t=text(data)?;if !t.is_ascii(){return Err("ASCII input required for column operations");}let mut col=0usize;let mut pending=0usize;let mut leading=true;
            for b in t.bytes(){if cmd=="unexpand" {if leading&&b==b' ' {pending+=1;col+=1;if col%width==0{add(&mut out,b"\t")?;pending=0;}continue;}while pending>0{add(&mut out,b" ")?;pending-=1;}if b==b'\n'{leading=true;col=0;}else if b==b'\t'&&leading{col+=width-col%width;}else{leading=false;}add(&mut out,&[b])?;continue;}
                if b==b'\n'{add(&mut out,&[b])?;col=0;continue;}if b==b'\r'||b==8{return Err("control characters unsupported");}if cmd=="expand"&&b==b'\t'{let n=width-col%width;for _ in 0..n{add(&mut out,b" ")?;}col+=n;continue;}if cmd=="fold"&&b==b'\t'{return Err("expand tabs before fold");}if cmd=="fold"&&col==width{add(&mut out,b"\n")?;col=0;}add(&mut out,&[b])?;col+=1;
            }while pending>0{add(&mut out,b" ")?;pending-=1;}
        },
        _=>return Err("unsupported utility or options"),
    }Ok(out)
}
pub fn dispatch(cmd:&str,rest:&str,cwd:&str)->Option<i32>{if !COMMANDS.contains(&cmd){return None;} let a=match super::operands(rest){Some(a)=>a,None=>{println!("{}: invalid quoting",cmd);return Some(1);}};dispatch_words(cmd,&a,cwd)}
pub fn dispatch_words(cmd:&str,a:&[String],cwd:&str)->Option<i32>{if !COMMANDS.contains(&cmd){return None;}if cmd=="corehelp"{println!("cksum FILE; sum FILE; od FILE; fold [-w N] FILE; expand/unexpand [-t N] FILE; comm SORTED1 SORTED2; paste FILE1 FILE2. Bounded subsets; ASCII column operations.");return Some(0);}
    let result=(||{let out=if cmd=="comm"||cmd=="paste"{if a.len()!=2{return Err("expected two files");}let x=load(cwd,&a[0])?;let y=load(cwd,&a[1])?;let mut l=text(&x)?.split_terminator('\n').peekable();let mut r=text(&y)?.split_terminator('\n').peekable();let mut out=Vec::new();if cmd=="comm" {if !text(&x)?.split_terminator('\n').zip(text(&x)?.split_terminator('\n').skip(1)).all(|(a,b)|a<=b)||!text(&y)?.split_terminator('\n').zip(text(&y)?.split_terminator('\n').skip(1)).all(|(a,b)|a<=b){return Err("inputs must be sorted bytewise");}while l.peek().is_some()||r.peek().is_some(){let (prefix,line)=match(l.peek().copied(),r.peek().copied()){(Some(a),Some(b)) if a==b=>{r.next();("\t\t",l.next().unwrap())},(Some(a),Some(b)) if a<b=>("",l.next().unwrap()),(None,Some(_))=>("\t",r.next().unwrap()),(Some(_),None)=>("",l.next().unwrap()),_=>("\t",r.next().unwrap())};add(&mut out,prefix.as_bytes())?;add(&mut out,line.as_bytes())?;add(&mut out,b"\n")?;}}else{while l.peek().is_some()||r.peek().is_some(){add(&mut out,l.next().unwrap_or("").as_bytes())?;add(&mut out,b"\t")?;add(&mut out,r.next().unwrap_or("").as_bytes())?;add(&mut out,b"\n")?;}}out}else{let p=a.last().ok_or("expected file")?;let data=load(cwd,p)?;filter(cmd,&a[..a.len()-1],&data)?};write_all_handle(1,&out).map_err(|_|"terminal write failed")?;Ok::<(),&'static str>(())})();Some(match result{Ok(())=>0,Err(e)=>{println!("{}: {}",cmd,e);1}})
}
