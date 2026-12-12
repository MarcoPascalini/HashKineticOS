// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
#![no_std]
#![no_main]
//! Deliberately faults: the kernel must kill only this process.
use hkos_rt::*;
entry!(main);
fn main(args: &str) -> i32 {
    println!("crash: touching kernel memory from user mode (expect this process to be terminated)");
    let addr: u64 = match args.trim() { "null" => 0, "write-code" => _start as *const () as u64, _ => 0xffff_8000_0000_1000 };
    unsafe { core::ptr::write_volatile(addr as *mut u64, 1); }
    println!("crash: unexpectedly survived");
    1
}
