// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
#![no_std]
#![no_main]
use hkos_rt::*;
entry!(main);
fn main(args: &str) -> i32 {
    println!("Hello from a native HKOS program! pid={} tid={} args='{}'", getpid(), gettid(), args);
    let v: Vec<u64> = (1..=10).collect();
    println!("heap works: sum(1..=10) = {}", v.iter().sum::<u64>());
    0
}
