#![no_std]
#![no_main]
use hkos_rt::*;
entry!(main);
#[path="../posix_words.rs"]
mod posix_words;
use posix_words::simple_words;

fn main(raw:&str)->i32 {
    let (cmd,args)=raw.split_once(' ').unwrap_or((raw,""));
    if cmd=="pwd" {return if args.is_empty() || write_all_handle(1,format!("{}\n",args).as_bytes()).is_err(){1}else{0};}
    let Some(words)=simple_words(args) else{return 2;};
    match cmd {
        "true"|":"=>0,"false"=>1,
        "echo"=>if write_all_handle(1,format!("{}\n",words.join(" ")).as_bytes()).is_ok(){0}else{1},
        "cat"=>{
            let Some((cwd, files))=words.split_first() else{return 2;};
            if files.is_empty(){return stream(0);}
            let mut status=0;
            for file in files {
                if file=="-" {if stream(0)!=0{return 1;} continue;}
                let path=resolve(cwd,file);
                match open(&path,0) {
                    Ok(h)=>{let code=stream(h);let _=close(h);if code!=0{return 1;}},
                    Err(e)=>{let _=write_all_handle(2,format!("cat: {}: {}\n",file,errname(e)).as_bytes());status=1;}
                }
            }
            status
        },
        "cd"=>{
            let Some((cwd, operands))=words.split_first() else{return 2;};
            if operands.len()>1{return 2;}
            let path=operands.first().map(|p|resolve(cwd,p)).unwrap_or_else(||String::from("/home/user"));
            match readdir(&path){Ok(_)=>0,Err(e)=>{let _=write_all_handle(2,format!("cd: {}: {}\n",path,errname(e)).as_bytes());1}}
        },
        _=>2
    }
}

fn resolve(cwd:&str,p:&str)->String {
    let p=p.replace('\\',"/");
    if p.starts_with('/') || p.as_bytes().get(1)==Some(&b':'){p}else{format!("{}/{}",cwd.trim_end_matches('/'),p)}
}
fn stream(h:u64)->i32 {
    let mut b=[0u8;4096];
    loop {match read(h,&mut b){Ok(0)=>return 0,Ok(n) if n<=b.len()=>{if write_all_handle(1,&b[..n]).is_err(){return 1;}},_=>return 1}}
}
