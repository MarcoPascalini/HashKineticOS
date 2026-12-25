// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Legacy 8254 PIT (calibration only) and 8259 PIC (remapped then masked).
use super::cpu::{inb, io_wait, outb};

pub fn wait_10ms() { wait_ticks(11932); }
/// Busy-wait using PIT channel 2 in one-shot mode (gate via port 0x61).
pub fn wait_ticks(count: u16) {
    unsafe {
        let v = inb(0x61);
        outb(0x61, v & 0xFC); // disable speaker & gate before loading
        outb(0x43, 0xB0);     // ch2, lobyte/hibyte, mode 0 (one-shot terminal count)
        outb(0x42, count as u8); io_wait();
        outb(0x42, (count >> 8) as u8);
        outb(0x61, (v & 0xFC) | 1); // enable gate to start counting
        let mut guard = 0u64;
        while inb(0x61) & 0x20 == 0 { guard += 1; if guard > 100_000_000 { break; } }
    }
}
/// Remap the 8259 pair away from exception vectors and mask every line.
pub fn disable_pic() {
    unsafe {
        outb(0x20, 0x11); io_wait(); outb(0xA0, 0x11); io_wait();
        outb(0x21, 0x20); io_wait(); outb(0xA1, 0x28); io_wait();
        outb(0x21, 4); io_wait(); outb(0xA1, 2); io_wait();
        outb(0x21, 1); io_wait(); outb(0xA1, 1); io_wait();
        outb(0x21, 0xFF); outb(0xA1, 0xFF);
    }
}
