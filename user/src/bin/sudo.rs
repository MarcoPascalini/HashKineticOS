#![no_std]
#![no_main]
extern crate alloc;

use alloc::string::String;
use alloc::vec::Vec;
use hkos_rt::*;

entry!(main);

fn main(arg: &str) -> i32 {
    let parts: Vec<&str> = arg.split_whitespace().collect();
    if parts.is_empty() {
        println!("usage: sudo <command> [args...]");
        return 1;
    }
    let cmd = parts[0];
    let path = if cmd.starts_with('/') {
        String::from(cmd)
    } else {
        alloc::format!("/bin/{}", cmd)
    };
    let rest = if parts.len() > 1 {
        parts[1..].join(" ")
    } else {
        String::new()
    };
    match spawn(&path, &rest).and_then(wait) {
        Ok(code) => code as i32,
        Err(e) => {
            println!("sudo: {}: error {}", path, e);
            1
        }
    }
}
