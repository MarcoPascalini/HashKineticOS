#![no_std]
#![no_main]
extern crate alloc;

use alloc::string::String;
use alloc::vec::Vec;
use hkos_rt::*;

entry!(main);

fn main(arg: &str) -> i32 {
    let parts: Vec<&str> = arg.split_whitespace().collect();
    let mut idx = 0usize;
    if idx < parts.len() && (parts[idx] == "root" || parts[idx] == "-") {
        idx += 1;
    }
    let sh_args = if idx < parts.len() && parts[idx] == "-c" && idx + 1 < parts.len() {
        alloc::format!("-c {}", parts[idx + 1..].join(" "))
    } else if idx < parts.len() {
        parts[idx..].join(" ")
    } else {
        String::new()
    };
    match spawn("/bin/sh", &sh_args).and_then(wait) {
        Ok(code) => code as i32,
        Err(e) => {
            println!("su: /bin/sh: error {}", e);
            1
        }
    }
}
