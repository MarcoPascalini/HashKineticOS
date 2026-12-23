// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! i8042 PS/2 controller: keyboard (IRQ1) and mouse (IRQ12).
use crate::arch::cpu::{inb, outb};
use crate::sync::SpinLock;
use hkos_kernel::keymap::{Decoder, Key};
use core::sync::atomic::{AtomicBool, Ordering};

static DECODER: SpinLock<Decoder> = SpinLock::new(Decoder::new());
struct Mouse { buf: [u8; 4], n: usize, packet: usize, explorer: bool }
static MOUSE: SpinLock<Mouse> = SpinLock::new(Mouse { buf: [0; 4], n: 0, packet: 3, explorer:false });
pub static HAS_MOUSE: AtomicBool = AtomicBool::new(false);
pub static HAS_KEYBOARD: AtomicBool = AtomicBool::new(false);

fn wait_write() -> bool { for _ in 0..100_000 { if unsafe { inb(0x64) } & 2 == 0 { return true; } } false }
fn wait_read() -> bool { for _ in 0..100_000 { if unsafe { inb(0x64) } & 1 != 0 { return true; } } false }
fn cmd(c: u8) { wait_write(); unsafe { outb(0x64, c); } }
fn data(d: u8) { wait_write(); unsafe { outb(0x60, d); } }
fn read() -> Option<u8> { if wait_read() { Some(unsafe { inb(0x60) }) } else { None } }
fn mouse_write(b: u8) -> bool { cmd(0xD4); data(b); read() == Some(0xFA) }

pub fn init(bsp_apic: u32) {
    cmd(0xAD); cmd(0xA7);
    for _ in 0..16 { if unsafe { inb(0x64) } & 1 != 0 { unsafe { inb(0x60); } } else { break; } }
    cmd(0x20); let mut cfg = read().unwrap_or(0);
    cfg &= !0x43; // disable IRQs and translation while configuring
    cmd(0x60); data(cfg);
    cmd(0xAA); let selftest = read();
    cmd(0x60); data(cfg);
    if selftest != Some(0x55) { crate::kprintln!("HKOS_PS2_SELFTEST_FAILED {:?}", selftest); }
    cmd(0xAE);
    let kbd = { data(0xFF); let a = read(); let b = read(); a == Some(0xFA) || b == Some(0xAA) };
    // Use scancode set 2 translated to set 1 by the controller.
    cfg = (cfg | 0x41) & !0x10;
    cmd(0xA8);
    let defaults = mouse_write(0xF6);
    if defaults {
        // IntelliMouse negotiation; standard mice remain in three-byte mode.
        let negotiated = [200u8, 100, 80].iter().all(|&rate| mouse_write(0xF3) && mouse_write(rate));
        if negotiated && mouse_write(0xF2) {
            let id=read();
            if matches!(id,Some(3|4)){
                let explorer=id==Some(4) || ([200u8,200,80].iter().all(|&rate|mouse_write(0xF3)&&mouse_write(rate))
                    && mouse_write(0xF2) && read()==Some(4));
                let mut m=MOUSE.lock();
                m.packet=4;
                m.explorer=explorer;
            }
        }
    }
    let mouse = defaults && mouse_write(0xF4);
    if mouse { cfg &= !0x20; }
    // Keep device IRQ generation disabled until callbacks and routes are installed.
    cfg &= !3;
    let keyboard_active = super::activate_isa(1, bsp_apic, keyboard_irq);
    let mouse_active = if mouse { super::activate_isa(12, bsp_apic, mouse_irq) } else { None };
    if let Some(g) = keyboard_active { cfg |= 1; crate::rawprintln!("HKOS_IRQ_ACTIVE keyboard gsi={}", g); }
    else { crate::rawprintln!("HKOS_IRQ_UNAVAILABLE keyboard"); }
    if let Some(g) = mouse_active { cfg |= 2; crate::rawprintln!("HKOS_IRQ_ACTIVE mouse gsi={}", g); }
    else if mouse { crate::rawprintln!("HKOS_IRQ_UNAVAILABLE mouse"); }
    cmd(0x60); data(cfg);
    HAS_KEYBOARD.store(kbd && keyboard_active.is_some(), Ordering::SeqCst);
    HAS_MOUSE.store(mouse && mouse_active.is_some(), Ordering::SeqCst);
    crate::kprintln!("HKOS_PS2 keyboard={} mouse={}", kbd && keyboard_active.is_some(), mouse && mouse_active.is_some());
    if kbd && keyboard_active.is_some() {
        super::pnp::register_acpi("PNP0303", "0", "ps2-keyboard", "PS/2 Keyboard");
    }
    if mouse && mouse_active.is_some() {
        super::pnp::register_acpi("PNP0F13", "0", "ps2-mouse", "PS/2 Mouse");
    }
}

fn keyboard_irq() {
    while unsafe { inb(0x64) } & 1 != 0 {
        let st = unsafe { inb(0x64) };
        let sc = unsafe { inb(0x60) };
        if st & 0x20 != 0 { mouse_byte(sc); continue; }
        scancode(sc);
    }
}
/// Deliver one set-1 scancode (PS/2 or translated USB HID) to the desktop/console.
pub fn scancode(sc: u8) {
    {
        let ev = DECODER.lock().feed(sc);
        if let Some(ev) = ev {
            if crate::ui::boot::on_key(ev) {}
            else if crate::ui::desktop::active() { crate::ui::desktop::on_key(ev); }
            else if ev.pressed {
                match ev.key {
                    Key::Char(c) if ev.ctrl && c.is_ascii_alphabetic() => crate::console::input(c.to_ascii_lowercase() - b'a' + 1),
                    Key::Char(c) => crate::console::input(c), Key::Enter => crate::console::input(b'\n'), Key::Backspace => crate::console::input(0x08),
                    _ => {}
                }
            }
        }
    }
}
fn mouse_irq() { while unsafe { inb(0x64) } & 0x21 == 0x21 { let b = unsafe { inb(0x60) }; mouse_byte(b); } }
fn mouse_byte(b: u8) {
    let mut m = MOUSE.lock();
    if m.n == 0 && b & 0x08 == 0 { return; } // resynchronise on the always-one bit
    let i = m.n; m.buf[i] = b; m.n += 1;
    if m.n == m.packet {
        m.n = 0;
        let f = m.buf[0];
        if f & 0xC0 != 0 { return; } // overflow
        let dx = m.buf[1] as i32 - if f & 0x10 != 0 { 256 } else { 0 };
        let dy = m.buf[2] as i32 - if f & 0x20 != 0 { 256 } else { 0 };
        let wheel = if m.explorer { -(((m.buf[3]<<4) as i8 >> 4) as i32) } else if m.packet == 4 { -(m.buf[3] as i8 as i32) } else { 0 };
        drop(m);
        crate::ui::desktop::on_mouse_wheel(dx, -dy, f & 7, wheel);
    }
}
