// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! RFC 5545 (.ics) Calendar & Google/CalDAV sync model.
//! Pure `no_std` + `alloc`, zero `unsafe`, no floats.

#[cfg(test)]
extern crate alloc;

use alloc::{format, string::String, vec::Vec};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarEvent {
    pub uid: String,
    pub summary: String,
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub start_hm: String,
    pub end_hm: String,
    pub source: String,
}

fn unfold_ics(raw: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for line in raw.replace("\r\n", "\n").lines() {
        if let Some(rest) = line.strip_prefix(' ').or_else(|| line.strip_prefix('\t')) {
            if let Some(last) = lines.last_mut() {
                last.push_str(rest);
                continue;
            }
        }
        lines.push(String::from(line));
    }
    lines
}

fn parse_dt(val: &str) -> Option<(u16, u8, u8, String)> {
    let v = val.trim();
    if v.len() < 8 {
        return None;
    }
    let y: u16 = v[0..4].parse().ok()?;
    let m: u8 = v[4..6].parse().ok()?;
    let d: u8 = v[6..8].parse().ok()?;
    if m == 0 || m > 12 || d == 0 || d > 31 {
        return None;
    }
    let hm = if v.len() >= 13 && v.as_bytes()[8] == b'T' {
        format!("{}:{}", &v[9..11], &v[11..13])
    } else {
        String::from("00:00")
    };
    Some((y, m, d, hm))
}

pub fn parse_ics(ics: &str, source: &str) -> Vec<CalendarEvent> {
    let mut out = Vec::new();
    let mut in_event = false;
    let mut uid = String::new();
    let mut summary = String::new();
    let mut dtstart: Option<(u16, u8, u8, String)> = None;
    let mut end_hm = String::new();

    for line in unfold_ics(ics) {
        let t = line.trim();
        if t.eq_ignore_ascii_case("BEGIN:VEVENT") {
            in_event = true;
            uid.clear();
            summary.clear();
            dtstart = None;
            end_hm.clear();
            continue;
        }
        if t.eq_ignore_ascii_case("END:VEVENT") {
            if in_event {
                if let Some((year, month, day, start_hm)) = dtstart.take() {
                    if uid.is_empty() {
                        uid = format!("{:04}{:02}{:02}-{}", year, month, day, out.len());
                    }
                    if summary.is_empty() {
                        summary = String::from("(Untitled)");
                    }
                    if end_hm.is_empty() {
                        end_hm = start_hm.clone();
                    }
                    out.push(CalendarEvent {
                        uid: core::mem::take(&mut uid),
                        summary: core::mem::take(&mut summary),
                        year,
                        month,
                        day,
                        start_hm,
                        end_hm: core::mem::take(&mut end_hm),
                        source: String::from(source),
                    });
                }
            }
            in_event = false;
            continue;
        }
        if !in_event {
            continue;
        }
        if let Some((k, v)) = t.split_once(':') {
            let key = k.split(';').next().unwrap_or(k);
            if key.eq_ignore_ascii_case("UID") {
                uid = String::from(v.trim());
            } else if key.eq_ignore_ascii_case("SUMMARY") {
                summary = v.trim().replace("\\n", " ").replace("\\,", ",");
            } else if key.eq_ignore_ascii_case("DTSTART") {
                dtstart = parse_dt(v);
            } else if key.eq_ignore_ascii_case("DTEND") {
                if let Some((_, _, _, hm)) = parse_dt(v) {
                    end_hm = hm;
                }
            }
        }
    }
    out
}

pub fn export_ics(events: &[CalendarEvent]) -> String {
    let mut s = String::from("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//HashKineticOS//Calendar//EN\r\n");
    for e in events {
        let sh = e.start_hm.replace(':', "");
        let eh = e.end_hm.replace(':', "");
        s.push_str("BEGIN:VEVENT\r\n");
        s.push_str(&format!("UID:{}\r\n", e.uid));
        s.push_str(&format!("DTSTART:{:04}{:02}{:02}T{}00Z\r\n", e.year, e.month, e.day, if sh.len() == 4 { &sh } else { "0900" }));
        s.push_str(&format!("DTEND:{:04}{:02}{:02}T{}00Z\r\n", e.year, e.month, e.day, if eh.len() == 4 { &eh } else { "1000" }));
        s.push_str(&format!("SUMMARY:{}\r\n", e.summary));
        s.push_str("END:VEVENT\r\n");
    }
    s.push_str("END:VCALENDAR\r\n");
    s
}

#[derive(Debug, Default, Clone)]
pub struct CalendarStore {
    pub events: Vec<CalendarEvent>,
    pub feeds: Vec<String>,
}

impl CalendarStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_event(&mut self, ev: CalendarEvent) {
        if let Some(existing) = self.events.iter_mut().find(|e| e.uid == ev.uid) {
            *existing = ev;
        } else {
            self.events.push(ev);
        }
    }

    pub fn remove_event(&mut self, uid: &str) -> bool {
        let before = self.events.len();
        self.events.retain(|e| e.uid != uid);
        self.events.len() != before
    }

    pub fn merge_ics(&mut self, ics: &str, source: &str) -> usize {
        let parsed = parse_ics(ics, source);
        let n = parsed.len();
        for ev in parsed {
            self.add_event(ev);
        }
        n
    }

    pub fn events_on(&self, year: u16, month: u8, day: u8) -> Vec<&CalendarEvent> {
        self.events.iter().filter(|e| e.year == year && e.month == month && e.day == day).collect()
    }

    pub fn events_in_month(&self, year: u16, month: u8) -> Vec<&CalendarEvent> {
        self.events.iter().filter(|e| e.year == year && e.month == month).collect()
    }

    pub fn add_feed(&mut self, url: &str) {
        let u = url.trim();
        if !u.is_empty() && !self.feeds.iter().any(|f| f == u) {
            self.feeds.push(String::from(u));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn google_ics_parse_unfold_and_roundtrip() {
        let sample = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:gcal-1@google.com\r\nDTSTART;TZID=UTC:20261225T143000\r\nDTEND;TZID=UTC:20261225T153000\r\nSUMMARY:Team \r\n Sync\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let mut store = CalendarStore::new();
        assert_eq!(store.merge_ics(sample, "Google Calendar"), 1);
        assert_eq!(store.merge_ics(sample, "Google Calendar"), 1);
        assert_eq!(store.events.len(), 1);
        let day = store.events_on(2026, 12, 25);
        assert_eq!(day.len(), 1);
        assert_eq!(day[0].summary, "Team Sync");
        assert_eq!(day[0].start_hm, "14:30");
        assert_eq!(day[0].end_hm, "15:30");

        let exported = export_ics(&store.events);
        let reimported = parse_ics(&exported, "local");
        assert_eq!(reimported.len(), 1);
        assert_eq!(reimported[0].uid, "gcal-1@google.com");
    }
}
