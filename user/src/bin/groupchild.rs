#![no_std]
#![no_main]
use hkos_rt::*;
entry!(main);
fn main(args: &str) -> i32 {
    if let Some(raw) = args.trim().strip_prefix("foreign-group ") {
        let group = match raw.parse::<u64>() { Ok(g) if g != 0 => g, _ => return 30 };
        for sig in [2, 9, 18, 19] {
            if signal_pipeline_group(group, sig) != Err(-3) { return 31; }
        }
        if pipeline_group_active(group) != Err(-3) { return 32; }
        if pipeline_stop_snapshot(group) != Err(-3) || pipeline_park_snapshot(group) != Err(-3) { return 33; }
        if release_pipeline_group(group) != Err(-3) { return 34; }
        match spawn_pipeline_member("/bin/groupchild", "exit", [0,1,2], group) {
            Err(-1) => {}, Ok(pid) => { let _ = kill(pid); return 35; }, Err(_) => return 36,
        }
        return 0;
    }
    match args.trim() {
        "console-denied" => {
            if raw_input(true) != Err(-13) { return 11; }
            let mut b = [0u8; 1];
            if read(0, &mut b) != Err(-13) { return 12; }
            0
        },
        "console-allowed" => {
            if raw_input(false).is_err() { return 13; }
            0
        },
        "threads" | "stress-threads" => {
            let duration = if args.trim() == "stress-threads" { 30000 } else { 4000 };
            let start = sysinfo().uptime_ms;
            let a = match spawn_thread(move || {
                while sysinfo().uptime_ms.saturating_sub(start) < duration { sleep_ms(10); }
            }) { Ok(t) => t, Err(_) => return 21 };
            let b = match spawn_thread(move || {
                while sysinfo().uptime_ms.saturating_sub(start) < duration { sleep_ms(10); }
            }) { Ok(t) => t, Err(_) => return 22 };
            while sysinfo().uptime_ms.saturating_sub(start) < duration { sleep_ms(10); }
            a.join(); b.join(); 0
        },
        "exit" => 0,
        "short" => { sleep_ms(300); 0 },
        "sleep" => { sleep_ms(10000); 0 },
        "descendant" => match spawn("/bin/groupchild", "sleep") {
            Ok(pid) => { match wait(pid) { Ok(code) => code as i32, Err(_) => 3 } },
            Err(_) => 2,
        },
        _ => 2,
    }
}
