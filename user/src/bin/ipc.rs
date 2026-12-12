// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
#![no_std]
#![no_main]
//! Channel IPC round-trip between two threads.
use hkos_rt::*;
entry!(main);
fn main(_: &str) -> i32 {
    let (a, b) = match channel() { Ok(p) => p, Err(e) => { println!("channel: {}", errname(e)); return 1; } };
    let echo = spawn_thread(move || {
        let mut buf = [0u8; 256];
        loop { match recv(b, &mut buf, 2000) { Ok(n) => { if &buf[..n] == b"quit" { break; } let mut r = buf[..n].to_vec(); r.reverse(); let _ = send(b, &r); } Err(_) => break } }
    }).unwrap();
    let mut ok = true; let mut buf = [0u8; 256];
    let t0 = clock_ms(); let rounds = 200;
    for i in 0..rounds {
        let msg = format!("message-{}", i);
        if send(a, msg.as_bytes()).is_err() { ok = false; break; }
        match recv(a, &mut buf, 2000) { Ok(n) => { let mut e = msg.into_bytes(); e.reverse(); if buf[..n] != e[..] { ok = false; } } Err(_) => { ok = false; break; } }
    }
    let _ = send(a, b"quit"); echo.join();
    println!("ipc: {} round trips in {} ms: {}", rounds, clock_ms() - t0, if ok { "OK" } else { "FAILED" });
    log(if ok { "HKOS_USER_IPC_OK" } else { "HKOS_USER_IPC_ERROR" });
    if ok { 0 } else { 1 }
}
