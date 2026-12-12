//! Native provider discovery and read-only resource inspection.
use hkos_rt::*;
pub const COMMANDS: &[&str] = &["providerhelp", "get-psprovider", "get-psdrive", "get-item", "get-itemproperty", "get-module", "get-command", "get-help"];
fn commands() -> Vec<&'static str> {
 let mut v: Vec<&'static str> = super::COMMANDS.iter().chain(super::shell_compat::COMMANDS.iter()).chain(super::shell_managed::COMMANDS.iter()).chain(super::shell_objects::COMMANDS.iter()).chain(super::shell_admin::COMMANDS.iter()).chain(super::shell_coreutils::COMMANDS.iter()).chain(super::shell_dos::COMMANDS.iter()).chain(hkos_rt::nettools::COMMANDS.iter()).chain(COMMANDS.iter()).copied().collect();
 v.sort_unstable(); v.dedup(); v
}
const HELP: &str = "Get-PSProvider; Get-PSDrive; Get-Item PATH; Get-ItemProperty PATH; Get-Module; Get-Command [NAME]; Get-Help [NAME]. Env:NAME and Variable:NAME refer to shell-local variables, not process environment. Filesystem metadata is native HKOS text. Module inventory lists built-in extensions only; dynamic loading and Registry are unavailable.";
pub fn dispatch(cmd: &str, rest: &str, cwd: &str, session: &super::shell_compat::Session) -> Option<i32> {
 if !COMMANDS.contains(&cmd) { return None; }
 let args = match super::operands(rest) { Some(a) => a, None => { println!("invalid arguments"); return Some(2); } };
 let status = match cmd {
 "providerhelp" | "get-help" if args.is_empty() => { println!("{}", HELP); 0 },
 "get-psprovider" if args.is_empty() => { println!("FileSystem\nEnvironment (shell-local)\nVariable (shell-local)"); 0 },
 "get-psdrive" if args.is_empty() => match drives() { Ok(v) => { print!("{}",v); println!("Env:\nVariable:"); 0 }, Err(e) => { println!("{}",errname(e)); 1 } },
 "get-module" if args.is_empty() => { println!("HKOS.Compatibility\nHKOS.Coreutils\nHKOS.Administration\nHKOS.Objects\nHKOS.Providers\n(built-in extensions; not PowerShell modules)"); 0 },
 "get-item" | "get-itemproperty" if args.len()==1 => {
 let p=&args[0]; let (prefix,name)=p.split_once(':').unwrap_or(("", ""));
 if prefix.eq_ignore_ascii_case("env") || prefix.eq_ignore_ascii_case("variable") {
 if name.is_empty() { for (k,v) in session.variables() { println!("{}={}",k,v); } 0 }
 else if let Some((k,v))=session.variables().iter().find(|(k,_)|k.eq_ignore_ascii_case(name)) { println!("Name: {}\nValue: {}",k,v); 0 } else { println!("variable not found"); 1 }
 } else { let path=super::resolve(cwd,p); match stat(&path) { Ok(s)=>{println!("Path: {}\n{}",path,s);0},Err(e)=>{println!("{}: {}",path,errname(e));1} } }
 },
 "get-command" if args.is_empty() => { for c in commands(){println!("{}",c);} 0 },
 "get-command" | "get-help" if args.len()==1 => { let n=args[0].to_ascii_lowercase(); if commands().contains(&n.as_str()) { println!("{}: HKOS built-in",n); if cmd=="get-help" { println!("See help, shellhelp, adminhelp, corehelp, doshelp, objecthelp or providerhelp for supported syntax."); } 0 } else if cmd=="get-command" { if let Some(p)=super::program_candidates(&args[0],cwd).into_iter().find(|p|stat(p).is_ok_and(|s|s.contains("kind=file"))) { println!("{}",p);0 } else { println!("command not found");1 } } else { println!("help topic not found");1 } },
 _ => { println!("{}: unsupported arguments; see providerhelp",cmd);2 }
 }; Some(status)
}
