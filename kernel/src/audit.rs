// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Security audit log: bounded in-memory ring of timestamped events.
use crate::sync::SpinLock;
use alloc::{collections::VecDeque, format, string::String};
static LOG: SpinLock<VecDeque<String>> = SpinLock::new(VecDeque::new());
pub fn log(ev: &str) {
    let t = crate::time::uptime_ms();
    let mut l = LOG.lock(); if l.len() >= 512 { l.pop_front(); }
    l.push_back(format!("[{:>6}.{:03}] {}", t / 1000, t % 1000, ev));
}
pub fn dump() -> String { let l = LOG.lock(); let mut s = String::new(); for e in l.iter() { s.push_str(e); s.push('\n'); } s }
