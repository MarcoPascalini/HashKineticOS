// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! CMOS real-time clock (wall-clock time at boot and on demand).
use crate::arch::cpu::{inb, outb};
#[derive(Clone, Copy, Debug, Default)]
pub struct DateTime { pub year: u16, pub month: u8, pub day: u8, pub hour: u8, pub minute: u8, pub second: u8 }
fn reg(r: u8) -> u8 { unsafe { outb(0x70, r); inb(0x71) } }
pub fn now() -> DateTime {
    for _ in 0..10000 { if reg(0x0A) & 0x80 == 0 { break; } }
    let b = reg(0x0B);
    let bcd = |v: u8| if b & 4 == 0 { (v & 0x0f) + (v >> 4) * 10 } else { v };
    let mut hour = reg(0x04);
    let pm = hour & 0x80 != 0; hour = bcd(hour & 0x7f);
    if b & 2 == 0 && pm { hour = (hour % 12) + 12; }
    DateTime { second: bcd(reg(0x00)), minute: bcd(reg(0x02)), hour, day: bcd(reg(0x07)), month: bcd(reg(0x08)), year: 2000 + bcd(reg(0x09)) as u16 }
}

/// Clock setting (UTC or local-time hardware clock, display offset); saved in CLOCK_FILE.
pub static CLOCK: crate::sync::SpinLock<hkos_kernel::civil_time::ClockCfg> = crate::sync::SpinLock::new(hkos_kernel::civil_time::ClockCfg { rtc_local: false, offset_min: 0 });
pub const CLOCK_FILE: &str = "/home/.hkos/clock.conf";
fn from_unix(t: u64) -> DateTime { let (year, month, day, hour, minute, second) = hkos_kernel::civil_time::civil(t); DateTime { year, month, day, hour, minute, second } }
/// Real UTC Unix time (None if the hardware clock reads an impossible date).
pub fn unix_now() -> Option<u64> { let t = now(); hkos_kernel::civil_time::unix_seconds(t.year, t.month, t.day, t.hour, t.minute, t.second).map(|r| CLOCK.lock().utc_from_rtc(r)) }
pub fn utc_now() -> DateTime { unix_now().map(from_unix).unwrap_or_else(now) }
/// Time to show on the desktop (UTC plus the chosen offset).
pub fn local_now() -> DateTime { let c = *CLOCK.lock(); unix_now().map(|u| from_unix(c.local_from_utc(u))).unwrap_or_else(now) }
pub fn load_clock() { if let Ok(b) = crate::fs::read_all(CLOCK_FILE) { *CLOCK.lock() = hkos_kernel::civil_time::ClockCfg::parse(&alloc::string::String::from_utf8_lossy(&b)); } }
pub fn save_clock(c: hkos_kernel::civil_time::ClockCfg) -> bool {
    *CLOCK.lock() = c;
    if crate::fs::lookup("/home/.hkos").is_err() { let _ = crate::fs::mkdir_as("/home/.hkos", 0, 0); }
    let ok = crate::fs::open_as(CLOCK_FILE, crate::fs::O_WRITE | crate::fs::O_CREATE | crate::fs::O_TRUNC, 0, 0).and_then(|f| f.write(c.format().as_bytes())).is_ok();
    crate::kprintln!("HKOS_CLOCK_SAVED ok={} rtc={} offset={}", ok, if c.rtc_local { "local" } else { "utc" }, c.offset_min); ok
}
