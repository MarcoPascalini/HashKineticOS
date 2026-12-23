// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
#![no_std]
#![no_main]
//! /bin/init: first user process; supervises the shell and restarts it.
use hkos_rt::*;
entry!(main);
fn main(_: &str) -> i32 {
    println!("init: HashKineticOS user space started (pid {})", getpid());
    log("HKOS_USER_MODE_OK");
    // Never execute package payloads on boot. hk verifies signed archives
    // and recreates their files before exposing the interactive shell.
    if stat(hkdb::RESTORE_LIST).is_ok() {
        println!("Checking installed packages...");
        if spawn("/bin/hk", "restore").and_then(wait) != Ok(0) {
            println!("Package restore incomplete. Run hk restore for details.");
        }
    }
    // Offline boot-loop quarantine check before starting watcher or shell.
    if option_env!("HKOS_DRIVER_PUBLIC_KEY").is_some() && stat(hkdb::DRIVER_STATE).is_ok() {
        let _ = spawn("/bin/hk", "driver boot-check").and_then(wait);
    }
    // Only distributor-configured builds start an automatic driver worker.
    if option_env!("HKOS_DRIVER_PUBLIC_KEY").is_some()
        && (option_env!("HKOS_DRIVER_REPOSITORY").is_some() || stat(hkdb::DRIVER_CONFIG).is_ok())
    {
        if spawn("/bin/hk","driver watch").is_err(){log("HKOS_DRIVER_WATCH_UNAVAILABLE");}
    }
    let mut restarts = 0;
    loop {
        match spawn("/bin/sh", "") {
            Ok(pid) => {
                let code = wait(pid).unwrap_or(-1);
                println!("init: shell exited with code {}; restarting", code);
                restarts += 1;
                if restarts > 20 { println!("init: too many restarts; giving up"); return 1; }
            }
            Err(e) => { println!("init: cannot start /bin/sh: {}", errname(e)); sleep_ms(1000); }
        }
    }
}
