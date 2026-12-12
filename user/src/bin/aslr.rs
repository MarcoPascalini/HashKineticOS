// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
#![no_std]
#![no_main]
use hkos_rt::*;
entry!(main);
// Prints where the stack and a fresh heap mapping landed; differs per run under ASLR.
fn main(_: &str) -> i32 {
    let local = 0u64;
    let v: Vec<u8> = vec![0u8; 1 << 20];
    println!("aslr stack={:#x} mmap={:#x}", &local as *const u64 as u64, v.as_ptr() as u64);
    0
}
