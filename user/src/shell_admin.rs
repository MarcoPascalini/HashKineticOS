//! Read-only administration views backed by HKOS runtime syscalls.
use hkos_rt::*;
pub const COMMANDS: &[&str] = &["adminhelp", "lscpu", "lsblk", "id", "vmstat", "get-ciminstance", "get-uptime"];
const HELP: &str = "HKOS administration subsets:\n  lscpu: architecture and online CPUs\n  lsblk: native drive inventory\n  id [-u]: numeric current UID\n  vmstat [-s]: cumulative kernel counters (not Linux column format)\n  Get-Uptime: milliseconds since boot\n  Get-CimInstance Win32_OperatingSystem|Win32_Processor|Win32_LogicalDisk: text views only\n  Existing: devices, lspci, ps, free, df, nethelp, security, audit, fsck\n  Driver loading, service control and mount mutation are not provided by this module.";
fn cpu() { let s = sysinfo(); println!("Architecture: x86_64\nOnline CPUs: {}", s.cpus); }
fn disks() -> i32 { match drives() { Ok(v) => { print!("{}", v); 0 }, Err(e) => { println!("lsblk: {}", errname(e)); 1 } } }
fn counters() { let s = sysinfo(); println!("{} total pages\n{} free pages\n{} processes\n{} kernel objects\n{} context switches\n{} scheduler ticks\n{} milliseconds uptime", s.total_pages, s.free_pages, s.processes, s.kernel_objects, s.switches, s.ticks, s.uptime_ms); }
pub fn dispatch(cmd: &str, rest: &str) -> Option<i32> {
    if !COMMANDS.contains(&cmd) { return None; }
    let arg = rest.trim();
    let status = match cmd {
        "adminhelp" if arg.is_empty() => { println!("{}", HELP); 0 },
        "lscpu" if arg.is_empty() => { cpu(); 0 },
        "lsblk" if arg.is_empty() => disks(),
        "id" if arg == "-u" => { println!("{}", getuid()); 0 },
        "id" if arg.is_empty() => { println!("uid={} (group information unavailable)", getuid()); 0 },
        "vmstat" if arg.is_empty() || arg == "-s" => { counters(); 0 },
        "get-uptime" if arg.is_empty() => { println!("{} ms", sysinfo().uptime_ms); 0 },
        "get-ciminstance" => match arg.to_ascii_lowercase().as_str() {
            "win32_operatingsystem" => { println!("HKOS (native system view)"); counters(); 0 },
            "win32_processor" => { cpu(); 0 },
            "win32_logicaldisk" => disks(),
            _ => { println!("get-ciminstance: unsupported class; see adminhelp"); 2 }
        },
        _ => { println!("{}: unsupported arguments; see adminhelp", cmd); 2 }
    };
    Some(status)
}
