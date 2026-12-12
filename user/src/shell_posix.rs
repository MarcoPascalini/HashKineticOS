//! Bounded native command-list grammar. Original stage text is preserved for the native pipeline parser.
use hkos_rt::*;
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Gate { Always, Success, Failure }
pub struct Command<'a> { pub text: &'a str, pub gate: Gate, pub background: bool }
pub fn parse(input: &str) -> Result<Vec<Command<'_>>, (usize, &'static str)> {
    if input.len() > 16384 { return Err((0,"input limit exceeded")); }
    let b=input.as_bytes(); let mut out=Vec::new(); let mut start=0; let mut i=0;
    let mut quote=0u8; let mut gate=Gate::Always;
    while i<b.len() {
        let c=b[i];
        if c==b'\\' && quote!=b'\'' { if i+1==b.len(){return Err((i,"unfinished escape"));} i+=2; continue; }
        if quote!=0 { if c==quote {quote=0;} i+=1; continue; }
        if c==b'\'' || c==b'"' {quote=c;i+=1;continue;}
        // Descriptor duplication belongs to the underlying pipeline grammar.
        if c==b'&' && i>0 && (b[i-1]==b'>' || b[i-1]==b'<') {i+=1;continue;}
        if c==b'\n' && input[start..i].trim_end().ends_with('|') {i+=1;continue;}
        let (next,n,bg)=match c {
            b';' | b'\n' => (Gate::Always,1,false),
            b'&' if b.get(i+1)==Some(&b'&') => (Gate::Success,2,false),
            b'|' if b.get(i+1)==Some(&b'|') => (Gate::Failure,2,false),
            b'&' => (Gate::Always,1,true),
            _ => {i+=1;continue;}
        };
        let text=input[start..i].trim();
        if text.is_empty(){if c==b'\n' {i+=1;start=i;continue;} return Err((i,"missing command"));}
        if out.len()>=64{return Err((i,"command limit exceeded"));}
        out.push(Command{text,gate,background:bg}); gate=next;i+=n;start=i;
    }
    if quote!=0{return Err((b.len(),"unclosed quote"));}
    let text=input[start..].trim();
    if !text.is_empty(){if out.len()>=64{return Err((start,"command limit exceeded"));}out.push(Command{text,gate,background:false});}
    else if gate!=Gate::Always{return Err((start,"missing command"));}
    Ok(out)
}
/// Strip comments only at an unquoted word boundary, retaining byte offsets.
pub fn strip_comments(input: &str) -> String {
    let mut out=String::new(); let mut quote=None; let mut escaped=false;
    let mut boundary=true; let mut comment=false;
    for c in input.chars() {
        if comment { if c=='\n' {comment=false;boundary=true;out.push(c);} else {for _ in 0..c.len_utf8(){out.push(' ');}} continue; }
        if escaped {escaped=false;if c!='\n'{boundary=false;}out.push(c);continue;}
        if c=='\\' && quote!=Some('\'') {escaped=true;out.push(c);continue;}
        if let Some(q)=quote {if c==q {quote=None;}out.push(c);continue;}
        if c=='#' && boundary {comment=true;out.push(' ');continue;}
        if c=='\'' || c=='"' {quote=Some(c);boundary=false;} else {boundary=matches!(c,' '| '\t'|'\n'|';'|'&'|'|'|'<'|'>');}
        out.push(c);
    } out
}
/// Only end-of-input errors are eligible for interactive continuation.
pub fn needs_more(input: &str) -> bool {
    let cleaned=strip_comments(input);
    if cleaned.len()>=16384 {return false;}
    let mut q=None; let mut escaped=false; let mut pipe=false;
    for c in cleaned.chars() {
        if escaped {escaped=false;pipe=false;continue;}
        if c=='\\' && q!=Some('\'') {escaped=true;pipe=false;continue;}
        if let Some(v)=q {if c==v {q=None;}continue;}
        if matches!(c,'\''|'"') {q=Some(c);pipe=false;continue;}
        if !c.is_whitespace(){pipe=c=='|';}
    }
    if pipe && q.is_none(){return true;}
    match parse(&cleaned) {
        Err((_, "unclosed quote" | "unfinished escape")) => true,
        Err((offset,"missing command")) => cleaned[offset..].trim().is_empty(),
        _ => false,
    }
}
/// Route supported built-ins and unquoted POSIX operators in Linux mode.
/// Keep legacy single commands and management commands on their existing path.
pub fn implicit_list(input: &str) -> bool {
    let input=input.trim_start();
    let first=input.split_whitespace().next().unwrap_or("");
    if matches!(first,"shellmode"|"posixlist"|"nativepipe"|"nativebg"|"nativebgi"|"psscript"|"shscript"|"batch") {return false;}
    if matches!(first,"command"|"echo"|"pwd"|"cd"|"cat"|"true"|"false"|":") {return true;}
    let mut q=None; let mut escaped=false;
    for c in input.chars() {
        if escaped {escaped=false;continue;}
        if c=='\\' && q!=Some('\'') {escaped=true;continue;}
        if let Some(v)=q {if c==v {q=None;}continue;}
        if matches!(c,'\''|'"') {q=Some(c);continue;}
        if matches!(c,';'|'|'|'&'|'<'|'>'|'\n') {return true;}
    }
    input.starts_with('#')
}
pub fn selftest()->i32 {
    let ok=implicit_list("echo x") && implicit_list("a && b") && !implicit_list("shellmode dos") && !implicit_list("nativepipe a | b") && !implicit_list("ls 'a|b'")
        && redirected_words("echo a > x 2>&1 >> y").is_some_and(|(w,r)|w.len()==2 && r==vec![Redirect::File(1,String::from("x"),false),Redirect::Duplicate(2,1),Redirect::File(1,String::from("y"),true)])
        && redirected_words("echo a | b").is_none()
        && redirected_words("cd < missing").is_some()
        && builtin_words("echo 'a>b' >> 'a b'").is_some_and(|(w,r)|w.len()==2 && w[1]=="a>b" && r==Some((String::from("a b"),true)))
        && needs_more("a |") && !needs_more("echo '|'")
        && parse("a |\n b").is_ok_and(|v|v.len()==1)
        && super::shell_expand::expand("echo \\$? '$?' \"$?\"", "posix", |_|Some(String::from("7"))).is_ok_and(|v|v=="echo \\$? '$?' \"7\"")
        && needs_more("echo 'unfinished") && needs_more("a &&")
        && needs_more("a || # comment") && !needs_more("a ;; b")
        && !needs_more("echo '#'") && !needs_more("a; b")
        && parse("a && b || c; d &").is_ok_and(|v|v.len()==4 && v[1].gate==Gate::Success && v[2].gate==Gate::Failure && v[3].background)
        && parse("a 'x;y' | b 2>&1; c").is_ok_and(|v|v.len()==2 && v[0].text=="a 'x;y' | b 2>&1")
        && parse("a &&").is_err() && parse("a ;; b").is_err() && parse("a 'x").is_err()
        && parse("a \\; b").is_ok_and(|v|v.len()==1)
        && simple_words("echo 'a b' \\; \"\"").is_some_and(|v|v.len()==4 && v[1]=="a b" && v[2]==";" && v[3].is_empty())
        && simple_words("echo a | b").is_none()
        && strip_comments("echo x#y #abc") == "echo x#y     "
        && strip_comments("echo '#x'") == "echo '#x'"
        && parse(&strip_comments("# comment\na\nb")).is_ok_and(|v|v.len()==2)
        && parse("a &&\n b").is_ok_and(|v|v.len()==2 && v[1].gate==Gate::Success);
    println!("posixlisttest: {}",if ok{"PASS"}else{"FAIL"}); if ok{0}else{1}
}

/// Decode simple words only. Operators must be handled by the pipeline engine.
#[path="posix_words.rs"]
mod posix_words;
pub use posix_words::simple_words;

/// One stdout redirection, following simple built-in arguments. Other forms
/// remain the responsibility of the native executable pipeline parser.
pub fn builtin_words(input: &str) -> Option<(Vec<String>,Option<(String,bool)>)> {
    let mut q=None; let mut escaped=false;
    for (i,c) in input.char_indices() {
        if escaped {escaped=false;continue;}
        if c=='\\' && q!=Some('\'') {escaped=true;continue;}
        if let Some(v)=q {if c==v {q=None;}continue;}
        if matches!(c,'\''|'"') {q=Some(c);continue;}
        if c=='>' {
            if input[..i].ends_with(|c:char| c.is_ascii_digit()) {return None;}
            let append=input[i..].starts_with(">>");
            let words=simple_words(&input[..i])?;
            let mut target=simple_words(&input[i+if append {2}else{1}..])?;
            if target.len()!=1 || target[0].is_empty(){return None;}
            return Some((words,Some((target.remove(0),append))));
        }
        if matches!(c,'|'|'<'|'&'|';'|'('|')'){return None;}
    }
    Some((simple_words(input)?,None))
}

#[derive(Debug,PartialEq,Eq)]
pub enum Redirect { File(u8,String,bool), Input(String), Duplicate(u8,u8) }
/// Parse foreground simple commands with ordered descriptor actions (0..2).
pub fn redirected_words(input:&str)->Option<(Vec<String>,Vec<Redirect>)>{
    let mut words=Vec::new(); let mut actions=Vec::new(); let mut i=0;
    let b=input.as_bytes();
    while i<b.len(){
        if b[i].is_ascii_whitespace(){i+=1;continue;}
        let mut fd=None;
        if b[i].is_ascii_digit() && matches!(b.get(i+1),Some(b'>')|Some(b'<')) {fd=Some(b[i]-b'0');i+=1;}
        if matches!(b[i],b'>'|b'<'){
            let input_mode=b[i]==b'<'; i+=1;
            let dest=fd.unwrap_or(if input_mode{0}else{1});
            if dest>2{return None;}
            if b.get(i)==Some(&b'&'){
                i+=1; let src=*b.get(i)?;i+=1;
                if !(b'0'..=b'2').contains(&src) || b.get(i).is_some_and(|c|!c.is_ascii_whitespace() && *c!=b'>' && *c!=b'<'){return None;}
                actions.push(Redirect::Duplicate(dest,src-b'0'));continue;
            }
            let append=!input_mode && b.get(i)==Some(&b'>');if append{i+=1;}
            while i<b.len() && b[i].is_ascii_whitespace(){i+=1;}
            let end=word_end(input,i)?;let mut target=simple_words(&input[i..end])?;
            if target.len()!=1 || target[0].is_empty(){return None;}
            let path=target.remove(0);i=end;
            if input_mode {if dest!=0{return None;}actions.push(Redirect::Input(path));}
            else {actions.push(Redirect::File(dest,path,append));}
        }else{
            let end=word_end(input,i)?;let mut w=simple_words(&input[i..end])?;
            if w.len()!=1{return None;}words.push(w.remove(0));i=end;
        }
        if actions.len()>32{return None;}
    }
    Some((words,actions))
}
fn word_end(input:&str,start:usize)->Option<usize>{
    let mut q=None;let mut esc=false;let mut end=start;
    for (offset,c) in input[start..].char_indices(){
        if esc{esc=false;}else if c=='\\' && q!=Some('\''){esc=true;}
        else if let Some(v)=q{if c==v{q=None;}}
        else if matches!(c,'\''|'"'){q=Some(c);}
        else if c.is_whitespace() || matches!(c,'>'|'<'|'|'|'&'|';'|'('|')'){break;}
        end=start+offset+c.len_utf8();
    }
    if end==start || esc || q.is_some(){None}else{Some(end)}
}
