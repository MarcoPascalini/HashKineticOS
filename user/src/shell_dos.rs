//! DOS/CMD command subsets using native HKOS services. No destructive bulk operations.
use hkos_rt::*;
pub const COMMANDS: &[&str] = &["doshelp", "rem", "pause", "pushd", "popd", "vol", "chkdsk", "xcopy", "fc", "more"];
pub struct Dos { stack: Vec<String> }
impl Dos {
    pub fn new() -> Self { Self { stack: Vec::new() } }
    pub fn dispatch(&mut self, cmd: &str, rest: &str, cwd: &mut String) -> bool {
        match cmd {
            "doshelp" => println!("DOS subsets: REM text, PAUSE, PUSHD path, POPD, VOL (drive inventory), CHKDSK (HKFS2 read-only), XCOPY source destination /E (new destination only), FC /B file file, MORE file (first 24 lines). No format or repair switches."),
            "rem" => {},
            "pause" => { if !rest.is_empty() { println!("usage: pause"); } else { println!("Press Enter to continue..."); let mut history = Vec::new(); let _ = super::edit_line(cwd, &mut history, false); } },
            "pushd" => { if self.stack.len() >= 64 { println!("pushd: stack full"); return true; } let Some(a)=super::operands(rest) else { println!("pushd: invalid quoting"); return true; }; if a.len()!=1 { println!("usage: pushd PATH"); return true; } let p=super::normalize(&super::resolve(cwd,&a[0])); match readdir(&p) { Ok(_) => { self.stack.push(cwd.clone()); *cwd=p; }, Err(e)=>println!("pushd: {}",errname(e)) } },
            "popd" => { if !rest.is_empty() { println!("usage: popd"); } else if let Some(p)=self.stack.last() { match readdir(p) { Ok(_) => { if let Some(p)=self.stack.pop(){*cwd=p;} }, Err(e)=>println!("popd: {}",errname(e)) } } else { println!("popd: stack empty"); } },
            "vol" => { if rest.is_empty() { match drives(){Ok(d)=>print!("{}",d),Err(e)=>println!("vol: {}",errname(e))} } else { println!("vol: drive-specific labels unavailable; use drives"); } },
            "chkdsk" => { if rest.is_empty() { print!("{}",fsck()); } else { println!("chkdsk: only read-only HKFS2 check supported; no repair or drive switches"); } },
            "xcopy" => { let Some(a)=super::operands(rest) else {println!("xcopy: invalid quoting");return true;}; if a.len()!=3 || !a[2].eq_ignore_ascii_case("/E") || a[..2].iter().any(|p|p.contains('*')||p.contains('?')) {println!("usage: xcopy SOURCE NEW_DESTINATION /E (directory tree)");return true;} let src=super::normalize(&super::resolve(cwd,&a[0])); let dst=super::normalize(&super::resolve(cwd,&a[1])); if dst.eq_ignore_ascii_case(&src) || dst.to_ascii_lowercase().starts_with(&format!("{}/",src.trim_end_matches('/').to_ascii_lowercase())) || stat(&dst).is_ok() {println!("xcopy: destination must be new and outside source");return true;} if readdir(&src).is_err(){println!("xcopy: source must be a directory");return true;} let mut budget=100000; match super::copy_tree(&src,&dst,0,&mut budget){Ok(())=>println!("copied to {}",dst),Err(e)=>println!("xcopy: {} (destination may be partial)",errname(e))} },
            "fc" if rest.get(..2).is_some_and(|s|s.eq_ignore_ascii_case("/b")) => {let Some(a)=super::operands(rest) else {println!("fc: invalid quoting");return true;}; if a.len()!=3 || !a[0].eq_ignore_ascii_case("/b"){println!("usage: fc /b FILE FILE");return true;} match super::compare_files(&super::resolve(cwd,&a[1]),&super::resolve(cwd,&a[2])){Ok(None)=>println!("files are identical"),Ok(Some(n))=>println!("files differ at byte {}",n),Err(e)=>println!("fc: {}",errname(e))} },
            "more" => {let Some(a)=super::operands(rest) else {println!("more: invalid quoting");return true;}; if a.len()!=1 {println!("usage: more FILE (preview only)");return true;} match open(&super::resolve(cwd,&a[0]),0){Ok(h)=>{let mut b=[0u8;4096];match read(h,&mut b){Ok(n)=>{for l in String::from_utf8_lossy(&b[..n]).lines().take(24){println!("{}",l);}println!("[preview only]");},Err(e)=>println!("more: {}",errname(e))}let _=close(h);},Err(e)=>println!("more: {}",errname(e))} },
            _=>return false,
        } true
    }
}
