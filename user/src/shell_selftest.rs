//! Read-only guest regression checks. Not a full compatibility certification.
use hkos_rt::*;
pub fn run(cwd: &str) -> i32 {
    let mut total=0usize; let mut failed=0usize;
    let mut check=|name:&str, pass:bool| {total+=1; if !pass {failed+=1;} println!("{} {}", if pass {"PASS"} else {"FAIL"}, name);};
    check("quoted operands", matches!(super::operands("one 'two words'"), Some(v) if v.len()==2 && v[1]=="two words"));
    check("unclosed operand", super::operands("'bad").is_none());
    check("relative path", super::resolve(cwd,"test.txt").ends_with("/test.txt"));
    check("linux expansion", matches!(super::shell_expand::expand("$TEST", "linux", |_| Some("abc".to_string())), Ok(v) if v=="abc"));
    check("DOS expansion", matches!(super::shell_expand::expand("%TEST%", "dos", |_| Some("abc".to_string())), Ok(v) if v=="abc"));
    check("unknown variable", super::shell_expand::expand("$TEST", "linux", |_| None).is_err());
    let names=["pipeline parse","compound operator rejected","quoted pipe","sort stage","wc stage"];
    for (name,pass) in names.iter().zip(super::shell_pipeline::selftest().iter()) {check(name,*pass);}
    check("POSIX checksum", matches!(super::shell_coreutils::filter("cksum", &[], b"abc\n"), Ok(v) if v.as_slice()==b"1112837078 4\n"));
    check("invalid utility", super::shell_coreutils::filter("unknown", &[], b"").is_err());
    check("native kernel information", super::shell_objects::execute("Get-HkosInfo | Measure-Object", cwd)==Some(0));
    println!("SHELL SELFTEST: {} passed, {} failed, {} total",total-failed,failed,total);
    if failed==0 {0} else {1}
}
