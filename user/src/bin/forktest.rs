// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
#![no_std]
#![no_main]
//! fork() with copy-on-write: parent and child see independent memory.
use hkos_rt::*;
entry!(main);
static mut VALUE: u64 = 1;
fn main(_: &str) -> i32 {
    let data = vec![42u8; 100_000];
    match fork() {
        Ok(0) => {
            unsafe { VALUE = 2; }
            let mut d = data; d[0] = 7;
            exit(if d[99_999] == 42 && unsafe { VALUE } == 2 { 33 } else { 1 });
        }
        Ok(pid) => {
            let code = wait(pid).unwrap_or(-1);
            let ok = code == 33 && unsafe { VALUE } == 1 && data[0] == 42;
            println!("fork: child {} exited {}, parent value={} data[0]={}: {}", pid, code, unsafe { VALUE }, data[0], if ok { "COW OK" } else { "FAILED" });
            log(if ok { "HKOS_USER_FORK_COW_OK" } else { "HKOS_USER_FORK_COW_ERROR" });
            if ok { 0 } else { 1 }
        }
        Err(e) => { println!("fork failed: {}", errname(e)); 1 }
    }
}
