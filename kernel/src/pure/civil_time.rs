// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Calendar date (UTC, as the CMOS clock reports it) to Unix seconds. Used for the TIME_UNIX
//! syscall that TLS certificate validity checks rely on; impossible dates are rejected.
pub fn unix_seconds(year: u16, month: u8, day: u8, hour: u8, minute: u8, second: u8) -> Option<u64> {
    if !(1970..=9999).contains(&year) || !(1..=12).contains(&month) || hour > 23 || minute > 59 || second > 60 { return None; }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let mdays = [31, if leap { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    if day == 0 || day > mdays[month as usize - 1] { return None; }
    // Days from civil (Howard Hinnant's algorithm).
    let y = year as i64 - if month <= 2 { 1 } else { 0 };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = month as i64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + day as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    Some(days as u64 * 86400 + hour as u64 * 3600 + minute as u64 * 60 + second.min(59) as u64)
}

/// Unix seconds back to (year, month, day, hour, minute, second).
pub fn civil(t: u64) -> (u16, u8, u8, u8, u8, u8) {
    let days = (t / 86400) as i64; let sec = t % 86400;
    let z = days + 719468; let era = z.div_euclid(146097); let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1; let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    (y as u16, m as u8, d as u8, (sec / 3600) as u8, (sec / 60 % 60) as u8, (sec % 60) as u8)
}
/// How the hardware clock is kept and which time zone the desktop shows.
/// Windows keeps the CMOS clock in local time by default; Linux and HKOS keep UTC.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct ClockCfg { pub rtc_local: bool, pub offset_min: i16 }
pub const OFFSET_RANGE: (i16, i16) = (-12 * 60, 14 * 60);
impl ClockCfg {
    pub fn format(&self) -> alloc::string::String { alloc::format!("rtc={}\noffset={}\n", if self.rtc_local { "local" } else { "utc" }, self.offset_min) }
    pub fn parse(t: &str) -> ClockCfg {
        let mut c = ClockCfg::default();
        for l in t.lines() { match l.split_once('=') { Some(("rtc", v)) => c.rtc_local = v.trim() == "local", Some(("offset", v)) => c.offset_min = v.trim().parse().unwrap_or(0), _ => {} } }
        c.offset_min = c.offset_min.clamp(OFFSET_RANGE.0, OFFSET_RANGE.1) / 15 * 15; c
    }
    /// Real (UTC) Unix time from what the hardware clock reads.
    pub fn utc_from_rtc(&self, rtc_unix: u64) -> u64 { if self.rtc_local { (rtc_unix as i64 - self.offset_min as i64 * 60).max(0) as u64 } else { rtc_unix } }
    /// Wall-clock time to show the user.
    pub fn local_from_utc(&self, utc: u64) -> u64 { (utc as i64 + self.offset_min as i64 * 60).max(0) as u64 }
    pub fn step(&mut self, dir: i16) { self.offset_min = (self.offset_min + dir * 15).clamp(OFFSET_RANGE.0, OFFSET_RANGE.1); }
    pub fn offset_text(&self) -> alloc::string::String { let o = self.offset_min.unsigned_abs(); alloc::format!("UTC{}{:02}:{:02}", if self.offset_min < 0 { '-' } else { '+' }, o / 60, o % 60) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn civil_inverts_unix_seconds() {
        for t in [0u64, 951_868_800, 1_709_208_000, 1_796_574_605, 4_102_444_799] { let (y, m, d, h, mi, s) = civil(t); assert_eq!(unix_seconds(y, m, d, h, mi, s), Some(t)); }
    }
    #[test] fn local_hardware_clock_is_converted_to_utc() {
        let rtc = unix_seconds(2026, 12, 6, 19, 0, 0).unwrap(); // Windows dual-boot, Bucharest winter UTC+02:00
        let c = ClockCfg { rtc_local: true, offset_min: 120 };
        assert_eq!(civil(c.utc_from_rtc(rtc)), (2026, 12, 6, 17, 0, 0));
        assert_eq!(civil(c.local_from_utc(c.utc_from_rtc(rtc))), (2026, 12, 6, 19, 0, 0));
        let u = ClockCfg { rtc_local: false, offset_min: 120 }; assert_eq!(u.utc_from_rtc(rtc), rtc); assert_eq!(civil(u.local_from_utc(rtc)).3, 21);
        assert_eq!(ClockCfg::parse(&c.format()), c); assert_eq!(ClockCfg::parse("rtc=local\noffset=9999\n").offset_min, 840);
        assert_eq!(ClockCfg::parse("offset=-37").offset_min, -30); assert_eq!(ClockCfg { rtc_local: false, offset_min: -330 }.offset_text(), "UTC-05:30");
    }
    #[test] fn epoch() { assert_eq!(unix_seconds(1970, 1, 1, 0, 0, 0), Some(0)); }
    #[test] fn known_dates() {
        assert_eq!(unix_seconds(2000, 3, 1, 0, 0, 0), Some(951_868_800));
        assert_eq!(unix_seconds(2024, 2, 29, 12, 0, 0), Some(1_709_208_000));
        assert_eq!(unix_seconds(2026, 12, 6, 16, 30, 5), Some(1_796_574_605));
    }
    #[test] fn rejects_impossible() {
        assert_eq!(unix_seconds(2023, 2, 29, 0, 0, 0), None);
        assert_eq!(unix_seconds(2026, 13, 1, 0, 0, 0), None);
        assert_eq!(unix_seconds(1969, 12, 31, 0, 0, 0), None);
        assert_eq!(unix_seconds(2026, 4, 31, 0, 0, 0), None);
        assert_eq!(unix_seconds(2026, 1, 1, 24, 0, 0), None);
    }
}
