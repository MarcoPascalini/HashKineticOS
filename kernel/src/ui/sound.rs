// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! HKOS sound engine: system events are queued and played by their own low-priority task, so
//! playback never delays drawing, input or boot. Output today is the PC speaker (PIT channel 2);
//! the motif data (hkos_kernel::sound) is shared with future HDA/USB audio output.
use crate::sync::SpinLock;
use alloc::collections::VecDeque;
use core::sync::atomic::{AtomicBool, Ordering};
use hkos_kernel::sound::{self, Event};

static QUEUE: SpinLock<VecDeque<Event>> = SpinLock::new(VecDeque::new());
static STARTED: AtomicBool = AtomicBool::new(false);

/// Queue an event sound (dropped when sounds are off or 8 are already waiting). Never blocks.
pub fn play(e: Event) {
    if !super::desktop::appearance().sounds { return; }
    crate::kprintln!("HKOS_SOUND {}", sound::name(e));
    if let Some(mut q) = QUEUE.try_lock() { if q.len() < 8 { q.push_back(e); } }
    if !STARTED.swap(true, Ordering::SeqCst) {
        if crate::sched::spawn_kernel("sound", player, 0, crate::sched::PRIO_IDLE_WORK).is_none() {
            STARTED.store(false, Ordering::SeqCst);
        }
    }
}
fn tone(hz: u16) {
    use crate::arch::cpu::{inb, outb};
    unsafe {
        if hz == 0 { let v = inb(0x61); outb(0x61, v & 0xFC); return; }
        let div = (1_193_182u32 / hz as u32).clamp(1, 0xFFFF) as u16;
        outb(0x43, 0xB6); outb(0x42, div as u8); outb(0x42, (div >> 8) as u8);
        let v = inb(0x61); outb(0x61, v | 3);
    }
}
extern "C" fn player(_: u64) {
    loop {
        let next = QUEUE.lock().pop_front();
        match next {
            Some(e) => {
                for &(hz, ms) in sound::notes(e) {
                    if !super::desktop::appearance().sounds { break; }
                    tone(hz);
                    let mut remaining = ms as u64;
                    while remaining != 0 && super::desktop::appearance().sounds {
                        let step = remaining.min(10);
                        crate::sched::sleep_ms(step);
                        remaining -= step;
                    }
                    tone(0);
                }
                tone(0);
                crate::sched::sleep_ms(30);
            }
            None => crate::sched::sleep_ms(50),
        }
    }
}

/// Clear pending effects when the desktop disables system sounds.
pub fn clear_pending() { QUEUE.lock().clear(); }

/// Report detected controllers, HDA probe state, and PCM playback readiness.
pub fn device_report() -> alloc::string::String {
    use core::fmt::Write;
    let pcm_ok = crate::drivers::hda::pcm_ready();
    let mut report = if pcm_ok {
        alloc::string::String::from("Output: Intel HDA (48 kHz 16-bit stereo PCM) + PC speaker (system effects)\nInput: unavailable\nPCM playback: available (Intel HDA 48 kHz 16-bit stereo); recording: unavailable\nSystem effects: controlled in Settings > System sounds\n\nIntel HDA probe:\n")
    } else {
        alloc::string::String::from("Output: PC speaker (system effects only)\nInput: unavailable\nPCM playback and recording: unavailable (amber taskbar indicator)\nSystem effects: controlled in Settings > System sounds\n\nIntel HDA probe:\n")
    };
    let hda = crate::drivers::hda::status();
    if !hda.initialized {
        report.push_str("Not initialized\n");
    } else if hda.controllers.is_empty() {
        report.push_str("No Intel HDA controllers detected\n");
    } else {
        for c in &hda.controllers {
            let state = if c.reset_ok { "reset ok" } else { "reset failed" };
            let pcm_state = if c.pcm_ready {
                "PCM playback ready (48 kHz 16-bit stereo)"
            } else {
                "PCM playback unavailable"
            };
            let _ = writeln!(
                report,
                "HDA {:04x}:{:04x} at {:02x}:{:02x}.{} ({}, v{}.{}, streams out={} in={} bi={}, 64bit={}, STATESTS={:#06x}, codecs={}, {})",
                c.vendor,
                c.device,
                c.bus,
                c.dev,
                c.func,
                state,
                c.vmaj,
                c.vmin,
                c.output_streams(),
                c.input_streams(),
                c.bidir_streams(),
                c.supports_64bit(),
                c.statests,
                c.codec_count(),
                pcm_state
            );
        }
    }

    report.push_str("\nDetected PCI audio controllers:\n");
    let devices = crate::drivers::pci::DEVICES.lock();
    let mut count = 0;
    for d in devices.iter().filter(|d| d.class == 4 && (d.subclass == 1 || d.subclass == 3)) {
        count += 1;
        let kind = if d.subclass == 3 { "HD Audio" } else { "Multimedia audio" };
        let detail = if d.subclass == 3 {
            if pcm_ok { "probed, PCM playback ready" } else { "probed, PCM playback unavailable" }
        } else {
            "driver unavailable"
        };
        let _ = writeln!(report, "{} {:04x}:{:04x} at {:02x}:{:02x}.{} ({})", kind, d.vendor, d.device, d.bus, d.dev, d.func, detail);
    }
    if count == 0 { report.push_str("None detected\n"); }
    report
}
