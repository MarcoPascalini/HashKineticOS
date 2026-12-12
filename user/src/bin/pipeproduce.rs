#![no_std]
#![no_main]
use hkos_rt::*;
entry!(main);
fn main(args: &str) -> i32 {
    let n = match args.trim().parse::<usize>() { Ok(n) if n <= 16777216 => n, _ => return 2 };
    let mut buf = [0u8; 1024];
    let mut offset = 0;
    while offset < n {
        let len = (n-offset).min(buf.len());
        for i in 0..len { buf[i] = ((offset+i)%251) as u8; }
        if write_all_handle(1,&buf[..len]).is_err() { return 3; }
        offset += len;
    }
    0
}
