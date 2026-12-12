//! Shared POSIX simple-word decoder.
use hkos_rt::*;
pub fn simple_words(input: &str) -> Option<Vec<String>> {
    let mut words=Vec::new(); let mut word=String::new(); let mut started=false;
    let mut quote=None; let mut chars=input.chars().peekable();
    while let Some(c)=chars.next() {
        if c=='\\' && quote!=Some('\'') {
            let n=chars.next()?;
            if quote==Some('"') && !matches!(n,'$'|'`'|'"'|'\\'|'\n') {word.push(c);}
            if n!='\n' {word.push(n);started=true;} continue;
        }
        if let Some(q)=quote {if c==q {quote=None;} else {word.push(c);} continue;}
        match c {
            '\''|'"'=>{quote=Some(c);started=true;},
            '|'|'<'|'>'|'&'|';'|'('|')'=>return None,
            c if c.is_whitespace()=>{if started {words.push(core::mem::take(&mut word));started=false;}},
            _=>{word.push(c);started=true;}
        }
    }
    if quote.is_some(){return None;} if started{words.push(word);} Some(words)
}

