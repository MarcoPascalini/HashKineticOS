// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! COM1 16550 UART: diagnostic output and optional input.
use crate::arch::cpu::{inb, outb};
use crate::sync::SpinLock;
use core::fmt::{self, Write};

const PORT: u16 = 0x3f8;
pub struct Serial;
pub static SERIAL: SpinLock<Serial> = SpinLock::new(Serial);

pub fn init() {
    unsafe {
        outb(PORT + 1, 0x00); outb(PORT + 3, 0x80); outb(PORT, 0x01); outb(PORT + 1, 0x00);
        outb(PORT + 3, 0x03); outb(PORT + 2, 0xC7); outb(PORT + 4, 0x0B);
    }
}
/// Enable "received data" interrupts once the IOAPIC routes IRQ4.
pub fn enable_rx_interrupt() { unsafe { outb(PORT + 1, 0x01); } }

pub fn raw_byte(b: u8) {
    unsafe {
        let mut spins = 0u32;
        while inb(PORT + 5) & 0x20 == 0 { spins += 1; if spins > 1_000_000 { return; } core::hint::spin_loop(); }
        outb(PORT, b);
    }
}
pub fn try_read() -> Option<u8> { unsafe { if inb(PORT + 5) & 1 != 0 { Some(inb(PORT)) } else { None } } }

impl Write for Serial {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for b in s.bytes() { if b == b'\n' { raw_byte(b'\r'); } raw_byte(b); }
        Ok(())
    }
}

pub fn _print(args: fmt::Arguments) {
    // Wait (bounded) for another CPU's line to finish so concurrent lines never interleave; only a
    // re-entrant print on the CPU already holding the lock (e.g. from an interrupt) falls back unlocked.
    let mut spins = 0u32;
    loop {
        if let Some(mut s) = SERIAL.try_lock() { let _ = s.write_fmt(args); break; }
        spins += 1; if spins > 4_000_000 { let _ = Serial.write_fmt(args); break; }
        core::hint::spin_loop();
    }
    // Kernel diagnostics belong to UART and the system log, never the interactive terminal.
    crate::ui::boot::capture(args);
}
/// Serial only (used in fault paths where the console may be unusable).
pub fn _print_raw(args: fmt::Arguments) { let _ = Serial.write_fmt(args); }

#[macro_export]
macro_rules! kprint { ($($t:tt)*) => { $crate::serial::_print(format_args!($($t)*)) }; }
#[macro_export]
macro_rules! kprintln { () => { $crate::kprint!("\n") }; ($($t:tt)*) => { $crate::serial::_print(format_args!("{}\n", format_args!($($t)*))) }; }
#[macro_export]
macro_rules! rawprintln { ($($t:tt)*) => { $crate::serial::_print_raw(format_args!("{}\n", format_args!($($t)*))) }; }
