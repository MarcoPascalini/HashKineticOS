#![no_std]
#![no_main]
use hkos_rt::*;
entry!(main);
fn main(args: &str) -> i32 {
    let expected = match args.trim().parse::<usize>() { Ok(n) if n <= 16777216 => n, _ => return 2 };
    let mut buf = [0u8; 1024];
    let mut offset = 0;
    loop {
        let n = match read(0,&mut buf) { Ok(n) if n <= buf.len() => n, _ => return 3 };
        if n == 0 { break; }
        if n > expected-offset { return 4; }
        for i in 0..n { if buf[i] != ((offset+i)%251) as u8 { return 4; } }
        offset += n;
    }
    if offset != expected { return 4; }
    println!("PASS pipe bytes: {}",offset);
    0
}
