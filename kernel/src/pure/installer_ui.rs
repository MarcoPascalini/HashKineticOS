// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! In-OS installer wizard (M1-A4): live-USB welcome -> disk selection ->
//! partition review -> typed final confirmation, plus offline error help.
//! Pure state machine; the desktop renders `render()` and feeds `input()`.
use alloc::{format, string::String, vec::Vec};
use crate::installer::{self as ins, DiskIdentity, Existing, Plan};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input { Up, Down, Left, Right, Enter, Back, Char(u8), Backspace, Help }
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step { Welcome, Disks, Review, Confirm, Ready, Help }
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action { None, Install { disk: usize, plan: Plan } }

pub struct DiskChoice { pub id: DiskIdentity, pub existing: Existing, pub live_medium: bool, pub boot_code_free: bool }
pub struct Wizard { pub step: Step, pub disks: Vec<DiskChoice>, pub sel: usize, pub plan: Option<Plan>, pub typed: String, pub note: String, back_to: Step, pub help_text: String, pub scanning: bool, help_fresh: bool, pub esp_sectors: Option<u64>, pub progress: String, pub running: bool, pub pct: u8, pub bios_sectors: Option<u64>, pub root_min: u64, pub root_max: u64, pub root_sectors: u64, pub wipe_requested: bool }

fn existing_label(e: &Existing) -> String { match e { Existing::Blank => "blank".into(), Existing::Gpt(p) => format!("GPT, {} partition(s)", p.len()), Existing::Unrecognised => "no GPT - press W to format".into(), Existing::WipeConfirmed(_) => "WIPE & FORMAT ENTIRE DISK (GPT)".into() } }

impl Wizard {
    pub fn new(disks: Vec<DiskChoice>) -> Self { Wizard { step: Step::Welcome, disks, sel: 0, plan: None, typed: String::new(), note: String::new(), back_to: Step::Welcome, help_text: String::new(), scanning: false, help_fresh: false, esp_sectors: None, progress: String::new(), running: false, pct: 0, bios_sectors: None, root_min: 0, root_max: 0, root_sectors: 0, wipe_requested: false } }
    /// Replace disk list after a rescan, clearing any pending wipe request or plan.
    pub fn finish_scan(&mut self, disks: Vec<DiskChoice>) {
        self.disks = disks;
        self.sel = 0;
        self.plan = None;
        self.wipe_requested = false;
        self.scanning = false;
    }
    fn effective_existing(&self, idx: usize) -> Option<Existing> {
        let d = self.disks.get(idx)?;
        if idx == self.sel && self.wipe_requested {
            Some(ins::wipe_confirmed(&d.id, &d.existing))
        } else {
            Some(d.existing.clone())
        }
    }
    fn init_review_slider(&mut self) {
        if let Some(p) = self.plan.as_ref().and_then(|pl| pl.parts.iter().find(|p| p.role == ins::Role::Root)) {
            self.root_max = p.sectors();
            self.root_min = ins::MIN_ROOT.saturating_mul(2).min(self.root_max);
            self.root_sectors = self.root_max;
        }
    }
    fn adjust_root(&mut self, target: u64) {
        if self.root_max <= self.root_min { return; }
        let clamped = target.clamp(self.root_min, self.root_max);
        let aligned = if clamped == self.root_max { clamped } else { ((clamped / 2048) * 2048).clamp(self.root_min, self.root_max) };
        let Some(mut plan) = self.plan.clone() else { return };
        let Some(idx) = plan.parts.iter().position(|p| p.role == ins::Role::Root) else { return };
        ins::resize(&mut plan, idx, aligned);
        if let (Some(d), Some(eff)) = (self.disks.get(self.sel), self.effective_existing(self.sel)) {
            if ins::validate(&d.id, &eff, &plan).is_ok() {
                self.root_sectors = aligned;
                self.plan = Some(plan);
            }
        }
    }

    pub fn input(&mut self, i: Input) -> Action {
        if i == Input::Help && self.step != Step::Help { self.back_to = self.step.clone(); self.step = Step::Help; self.help_text = self.note.clone(); self.help_fresh = true; return Action::None; }
        match self.step {
            Step::Welcome => if i == Input::Enter { self.step = Step::Disks; self.note.clear(); },
            Step::Disks => match i {
                Input::Up => { self.sel = self.sel.saturating_sub(1); self.wipe_requested = false; self.plan = None; }
                Input::Down => { if self.sel + 1 < self.disks.len() { self.sel += 1; } self.wipe_requested = false; self.plan = None; }
                Input::Back => { self.wipe_requested = false; self.plan = None; self.step = Step::Welcome; }
                Input::Enter => {
                    if self.scanning { return Action::None; }
                    self.wipe_requested = false;
                    let Some(d) = self.disks.get(self.sel) else { self.note = "No disk found".into(); return Action::None };
                    if d.live_medium { self.note = "That disk is the live USB HKOS is running from".into(); return Action::None; }
                    let Some(esp) = self.esp_sectors else { self.note = "LiveEspMissing: start the installer from the HKOS live USB".into(); return Action::None };
                    let bios = if d.boot_code_free { self.bios_sectors } else { None };
                    match ins::suggest_full(&d.id, &d.existing, esp, bios).and_then(|p| ins::validate(&d.id, &d.existing, &p).map(|_| p)) {
                        Ok(p) => { self.plan = Some(p); self.init_review_slider(); self.step = Step::Review; self.note.clear(); }
                        Err(ins::PlanError::Unrecognised) => self.note = "Unrecognised: press W to wipe & format this entire disk as GPT".into(),
                        Err(e) => self.note = format!("{:?}", e),
                    }
                }
                Input::Char(b'w' | b'W') => {
                    if self.scanning { return Action::None; }
                    let Some(d) = self.disks.get(self.sel) else { self.note = "No disk found".into(); return Action::None };
                    if d.live_medium { self.note = "That disk is the live USB HKOS is running from".into(); return Action::None; }
                    let Some(esp) = self.esp_sectors else { self.note = "LiveEspMissing: start the installer from the HKOS live USB".into(); return Action::None };
                    let bios = if d.boot_code_free { self.bios_sectors } else { None };
                    let eff = ins::wipe_confirmed(&d.id, &d.existing);
                    match ins::suggest_full(&d.id, &eff, esp, bios).and_then(|p| ins::validate(&d.id, &eff, &p).map(|_| p)) {
                        Ok(p) => { self.wipe_requested = true; self.plan = Some(p); self.init_review_slider(); self.step = Step::Review; self.note.clear(); }
                        Err(ins::PlanError::Unrecognised) => { self.wipe_requested = false; self.note = "Unrecognised: press W to wipe & format this entire disk as GPT".into(); }
                        Err(e) => { self.wipe_requested = false; self.note = format!("{:?}", e); }
                    }
                }
                _ => {}
            },
            Step::Review => match i {
                Input::Back => { self.wipe_requested = false; self.plan = None; self.step = Step::Disks; }
                Input::Left | Input::Char(b'-') => {
                    let step = ((self.root_max.saturating_sub(self.root_min)) / 20).max(2048);
                    self.adjust_root(self.root_sectors.saturating_sub(step));
                }
                Input::Right | Input::Char(b'+') => {
                    let step = ((self.root_max.saturating_sub(self.root_min)) / 20).max(2048);
                    self.adjust_root(self.root_sectors.saturating_add(step));
                }
                Input::Enter => { self.typed.clear(); self.step = Step::Confirm; }
                _ => {}
            },
            Step::Confirm => match i {
                Input::Back => self.step = Step::Review,
                Input::Backspace => { self.typed.pop(); }
                Input::Char(c) if (0x20..0x7f).contains(&c) && self.typed.len() < 80 => self.typed.push(c as char),
                Input::Enter => {
                    let d = &self.disks[self.sel];
                    if ins::confirm(&d.id, &self.typed).is_err() { self.note = "ConfirmationMismatch".into(); return Action::None; }
                    self.step = Step::Ready; self.note.clear(); self.running = true; self.progress = "Starting".into();
                    return Action::Install { disk: self.sel, plan: self.plan.clone().unwrap() };
                }
                _ => {}
            },
            Step::Ready => if i == Input::Back && !self.running { self.wipe_requested = false; self.plan = None; self.step = Step::Disks },
            Step::Help => match i {
                Input::Back => self.step = self.back_to.clone(),
                Input::Backspace => { self.help_text.pop(); }
                Input::Char(c) if (0x20..0x7f).contains(&c) && self.help_text.len() < 200 => { if self.help_fresh { self.help_text.clear(); self.help_fresh = false; } self.help_text.push(c as char) }
                _ => {}
            },
        }
        Action::None
    }

    /// Timeline position: 0 Welcome, 1 Disk, 2 Review, 3 Confirm, 4 Install (5 = installed).
    pub fn step_index(&self) -> usize { match self.step { Step::Welcome => 0, Step::Disks => 1, Step::Review => 2, Step::Confirm => 3, Step::Ready if self.running || !self.note.is_empty() => 4, Step::Ready => 5, Step::Help => match self.back_to { Step::Welcome => 0, Step::Disks => 1, Step::Review => 2, Step::Confirm => 3, _ => 4 } } }
    /// Body text without the plain-text step header (the graphical shell draws its own timeline).
    pub fn body(&self) -> String { let r = self.render(); match r.find("\n\n") { Some(i) => r[i + 2..].into(), None => r } }
    pub fn render(&self) -> String {
        let mut s = String::new();
        let steps = ["Welcome", "Disk", "Review", "Confirm"];
        let at = match self.step { Step::Welcome => 0, Step::Disks => 1, Step::Review => 2, Step::Confirm | Step::Ready => 3, Step::Help => 9 };
        for (k, n) in steps.iter().enumerate() { s += &format!("{}{}{}  ", if k == at { "[" } else { " " }, n, if k == at { "]" } else { " " }); }
        s += "\n\n";
        match self.step {
            Step::Welcome => s += "Install HashKineticOS\n\nYou are running HKOS from the live USB. Nothing is changed on any\ndisk until you type the final confirmation.\n\nEnter: choose a disk    F1: help with an error",
            Step::Disks => {
                s += "Choose the disk to install on:\n\n";
                if self.scanning { s += "  Checking disks (proving empty disks are blank)...\n"; } else if self.disks.is_empty() { s += "  No disks found.\n"; }
                for (k, d) in self.disks.iter().enumerate() {
                    s += &format!("{} {}  [{}]{}\n", if k == self.sel { ">" } else { " " }, d.id.describe(), existing_label(&d.existing), if d.live_medium { "  (live USB)" } else { "" });
                }
                s += "\nUp/Down: select   Enter: review   W: wipe & format disk   Esc: back   F1: help";
            }
            Step::Review => {
                let d = &self.disks[self.sel];
                let eff = self.effective_existing(self.sel).unwrap_or_else(|| d.existing.clone());
                for l in ins::summary(&d.id, &eff, self.plan.as_ref().unwrap()) { s += &l; s += "\n"; }
                if self.root_max > self.root_min {
                    let span = self.root_max - self.root_min;
                    let fill = (((self.root_sectors - self.root_min) * 20) / span).min(20) as usize;
                    let bar: String = (0..20).map(|k| if k < fill { '#' } else { '-' }).collect();
                    let cur_mb = self.root_sectors / 2048;
                    let min_mb = self.root_min / 2048;
                    let max_mb = self.root_max / 2048;
                    s += &format!("\nHKOS size: {} MiB  [{}]  (min {} MiB - max {} MiB)\n", cur_mb, bar, min_mb, max_mb);
                }
                s += "\nPartitions marked keep are not touched.\nLeft/Right: adjust size   Enter: continue to confirmation   Esc: choose another disk";
            }
            Step::Confirm => {
                let d = &self.disks[self.sel];
                s += &format!("Final confirmation for {}\n\nType exactly:\n  {}\n\n> {}_\n\nEnter: install   Esc: back", d.id.describe(), ins::confirmation_phrase(&d.id), self.typed);
            }
            Step::Ready => { let d = &self.disks[self.sel]; s += &format!("Installing on {}\n\n  {}\n\n", d.id.describe(), self.progress);
                s += if self.running { "Do not remove the USB stick or power off.\nIf interrupted, run the installer again on the same disk to finish." } else if self.note.is_empty() { "HKOS is installed. Remove the USB stick and restart;\nchoose this disk in the firmware boot menu." } else { "Esc: back to disks   F1: help with this error" }; }
            Step::Help => { s += "Describe the installer error (or keep the message shown):\n\n> "; s += &self.help_text; s += "_\n\n"; s += &explain(&self.help_text); s += "\n\nEsc: back"; }
        }
        if !self.note.is_empty() && self.step != Step::Help { s += &format!("\n\nProblem: {}\n{}\nF1 for help.", self.note, short(&self.note)); }
        s
    }
}

struct Entry { keys: &'static [&'static str], cause: &'static str, steps: &'static str }
const KB: &[Entry] = &[
    Entry { keys: &["confirmation", "phrase", "mismatch"], cause: "The typed text did not exactly match the phrase for this disk.", steps: "Retype it including serial and sector count; nothing was written." },
    Entry { keys: &["nofreespace", "no free", "no space", "full"], cause: "The disk has no free area large enough; HKOS never shrinks existing partitions automatically.", steps: "Free space with the other OS's own tools (e.g. shrink a volume in Windows Disk Management), back up first, then retry." },
    Entry { keys: &["toosmall", "too small", "disktoosmall"], cause: "The disk is smaller than the minimum boot + system space.", steps: "Choose a larger disk." },
    Entry { keys: &["unrecognised", "unrecognized", "foreign", "mbr"], cause: "The disk has no GPT HKOS can read: it holds unknown data, an old MBR table, or it is larger than 16 GiB without a partition table and could not be proven blank, so HKOS refuses to touch it.", steps: "Pick another disk, or back up and clear it with a tool you trust; HKOS will not erase unknown data." },
    Entry { keys: &["sharedesp", "dirty", "noslot", "nodirslot", "efi system", "dual"], cause: "HKOS shares the existing EFI System Partition by adding only \\EFI\\HKOS. It refuses if that partition is not clean FAT32 (e.g. Windows Fast Startup or a crash left it marked dirty), is full, or already has an \\EFI\\HKOS folder it did not create.", steps: "Nothing was written. In Windows turn off Fast Startup and shut down fully (or run chkdsk on the EFI partition); free space if it is full; then retry." },
    Entry { keys: &["bootcodeinuse", "grub", "boot code"], cause: "Another boot loader (often GRUB) already uses this disk's legacy BIOS boot code.", steps: "Nothing was written. HKOS installs UEFI-only here; choose the disk again (BIOS boot is skipped automatically) or use a separate disk for BIOS boot." },
    Entry { keys: &["biospayload"], cause: "The live USB has no legacy BIOS loader to copy.", steps: "Rebuild the live USB with the current mkliveusb, which includes HKBIOS.BIN." },
    Entry { keys: &["liveespmissing", "live usb esp"], cause: "HKOS copies its boot files from the live USB, but no HKOS live USB boot partition was found.", steps: "Start HKOS from the live USB made by mkliveusb, then run the installer; nothing was written." },
    Entry { keys: &["devicechanged", "changed"], cause: "The disk no longer matches what you reviewed (it was changed, replaced or written since the scan).", steps: "Nothing was written. Go back, let HKOS rescan, and review the new layout." },
    Entry { keys: &["verify", "fsck", "readback"], cause: "The data read back from the disk did not match what was written.", steps: "Treat the disk as unreliable: check cable/port, then rerun the installer; if it fails again use another disk." },
    Entry { keys: &["live usb", "live medium"], cause: "You selected the USB stick HKOS is running from.", steps: "Choose the internal disk instead." },
    Entry { keys: &["io", "read error", "write error", "flush", "timeout"], cause: "The disk did not complete a read, write or flush.", steps: "Stop, check the cable/port, and do not retry repeatedly on a failing disk. If interrupted before the final table write, the old layout is still intact; rerun the installer." },
    Entry { keys: &["boot", "no bootable", "won't start", "does not start"], cause: "The firmware is not starting from the installed disk.", steps: "In firmware settings enable UEFI boot, put the disk first; disable Secure Boot for this unsigned preview." },
    Entry { keys: &["overlap", "misaligned", "outofrange", "esptoosmall", "roottoosmall"], cause: "An edited partition size or position is invalid.", steps: "Return to review and use the suggested layout, or keep the boot partition at least 100 MiB and the system at least 64 MiB." },
];
fn find(text: &str) -> Option<&'static Entry> { let t = text.to_ascii_lowercase(); KB.iter().find(|e| e.keys.iter().any(|k| t.contains(k))) }
fn short(note: &str) -> &'static str { find(note).map(|e| e.cause).unwrap_or("") }
/// Offline explanation of likely causes and safe recovery steps.
pub fn explain(text: &str) -> String {
    match find(text) {
        Some(e) => format!("Likely cause: {}\nSafe next steps: {}", e.cause, e.steps),
        None if text.trim().is_empty() => "Type the message you saw, e.g. \"no free space\".".into(),
        None => "No known match. Nothing is written before the final confirmation, so your disks are unchanged. Note the exact message and retry, or choose another disk.".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::Partition;
    fn disk(serial: &str, gib: u64, e: Existing, live: bool) -> DiskChoice { DiskChoice { id: DiskIdentity { model: "M".into(), serial: serial.into(), sectors: gib << 21 }, existing: e, live_medium: live, boot_code_free: true } }
    #[test] fn guided_flow_to_install() {
        let mut w = Wizard::new(alloc::vec![disk("USB", 1, Existing::Gpt(alloc::vec![]), true), disk("SSD1", 4, Existing::Blank, false)]); w.esp_sectors = Some(ins::DEFAULT_ESP);
        w.input(Input::Enter); assert_eq!(w.step, Step::Disks);
        w.input(Input::Enter); assert_eq!(w.step, Step::Disks); assert!(w.note.contains("live USB"));
        w.input(Input::Down); w.input(Input::Enter); assert_eq!(w.step, Step::Review);
        w.input(Input::Enter); assert_eq!(w.step, Step::Confirm);
        for c in b"yes" { w.input(Input::Char(*c)); }
        assert_eq!(w.input(Input::Enter), Action::None); assert_eq!(w.note, "ConfirmationMismatch");
        w.typed.clear(); for c in ins::confirmation_phrase(&w.disks[1].id).bytes() { w.input(Input::Char(c)); }
        assert!(matches!(w.input(Input::Enter), Action::Install { disk: 1, .. })); assert_eq!(w.step, Step::Ready);
        w.input(Input::Back); assert_eq!(w.step, Step::Ready, "cannot leave while writing");
    }
    #[test] fn installer_needs_live_esp() {
        let mut w = Wizard::new(alloc::vec![disk("SSD1", 4, Existing::Blank, false)]);
        w.input(Input::Enter); w.input(Input::Enter); assert!(w.note.starts_with("LiveEspMissing")); assert_eq!(w.step, Step::Disks);
    }
    #[test] fn review_slider_clamps_between_2x_min_and_max() {
        let mut w = Wizard::new(alloc::vec![disk("SSD1", 4, Existing::Blank, false)]);
        w.esp_sectors = Some(ins::DEFAULT_ESP);
        w.input(Input::Enter); w.input(Input::Enter);
        assert_eq!(w.step, Step::Review);
        assert_eq!(w.root_sectors, w.root_max);
        assert_eq!(w.root_min, ins::MIN_ROOT * 2);
        for _ in 0..30 { w.input(Input::Left); }
        assert!(w.root_sectors >= w.root_min && w.root_sectors <= w.root_max);
        assert_eq!(w.root_sectors, w.root_min);
        for _ in 0..30 { w.input(Input::Right); }
        assert_eq!(w.root_sectors, w.root_max);
    }
    #[test] fn refusals_explain_themselves() {
        let full = Existing::Gpt(alloc::vec![Partition { type_guid: [9; 16], first: 2048, last: (1 << 21) - 34, name: "x".into(), unique: [0; 16] }]);
        let mut w = Wizard::new(alloc::vec![disk("A", 1, full, false)]); w.esp_sectors = Some(ins::DEFAULT_ESP);
        w.input(Input::Enter); w.input(Input::Enter); assert_eq!(w.note, "NoFreeSpace");
        assert!(w.render().contains("shrinks"));
        w.input(Input::Help); assert_eq!(w.step, Step::Help); assert!(w.render().contains("Safe next steps"));
        w.input(Input::Back); assert_eq!(w.step, Step::Disks);
    }
    #[test] fn offline_help_matches_descriptions() {
        assert!(explain("it says write error on disk").contains("cable"));
        assert!(explain("PC won't start after install").contains("UEFI"));
        assert!(explain("LiveEspMissing: start the installer from the HKOS live USB").contains("mkliveusb"));
        assert!(explain("zzz").contains("No known match"));
    }
    #[test] fn backing_out_from_wipe_restores_scanned_gpt_layout() {
        let gpt_parts = alloc::vec![
            Partition { type_guid: ins::ESP_TYPE_GUID, first: 2048, last: 2048 + ins::MIN_ESP - 1, name: "ESP".into(), unique: [1; 16] },
            Partition { type_guid: ins::WINDOWS_BASIC_DATA_GUID, first: 300_000, last: 500_000, name: "Windows".into(), unique: [2; 16] },
        ];
        let mut w = Wizard::new(alloc::vec![
            disk("SSD1", 4, Existing::Gpt(gpt_parts.clone()), false),
            disk("SSD2", 4, Existing::Blank, false),
        ]);
        w.esp_sectors = Some(ins::DEFAULT_ESP);
        w.input(Input::Enter);
        assert_eq!(w.step, Step::Disks);
        // Press W to stage a wipe: DiskChoice.existing must remain immutable!
        w.input(Input::Char(b'w'));
        assert_eq!(w.step, Step::Review);
        assert!(w.wipe_requested);
        assert_eq!(w.disks[0].existing, Existing::Gpt(gpt_parts.clone()));
        assert!(w.plan.as_ref().unwrap().erase_whole_disk);
        // Back out from Review -> Disks: wipe_requested is cleared, scanned GPT layout is restored.
        w.input(Input::Back);
        assert_eq!(w.step, Step::Disks);
        assert!(!w.wipe_requested);
        assert!(w.plan.is_none());
        // Enter on the same disk now plans a non-destructive dual-boot install.
        w.input(Input::Enter);
        assert_eq!(w.step, Step::Review);
        let p = w.plan.as_ref().unwrap();
        assert!(!p.erase_whole_disk);
        assert!(p.parts.iter().any(|x| x.role == ins::Role::Keep && x.first == 300_000));
        // Changing disk selection or finish_scan also clears wipe_requested.
        w.input(Input::Back);
        w.input(Input::Char(b'w'));
        assert!(w.wipe_requested);
        w.input(Input::Back);
        assert!(!w.wipe_requested);
        w.wipe_requested = true;
        w.input(Input::Down);
        assert!(!w.wipe_requested);
        w.wipe_requested = true;
        w.finish_scan(alloc::vec![disk("SSD1", 4, Existing::Gpt(gpt_parts), false)]);
        assert!(!w.wipe_requested);
    }

    #[test]
    fn hkux_05_10_disk_manager_layout_target_confirm_and_safety_gates() {
        let mut mgr = DiskManagerModel::new(alloc::vec![
            ManagedDisk {
                disk_index: 0,
                serial: String::from("LIVE-USB-001"),
                capacity_bytes: 8u64 << 30,
                generation: 1,
                table: PartitionTableKind::Gpt,
                live_medium: true,
                disposable_confirmed: false,
                partitions: alloc::vec![DiskPartitionInfo {
                    index: 1,
                    name: String::from("HKOS EFI System"),
                    fs_label: String::from("FAT32"),
                    first_lba: 2048,
                    sectors: 131_072,
                    mount_path: Some(String::from("/mnt/esp")),
                    writable: false,
                }],
            },
            ManagedDisk {
                disk_index: 1,
                serial: String::from("FOREIGN-NTFS-02"),
                capacity_bytes: 512u64 << 30,
                generation: 1,
                table: PartitionTableKind::Gpt,
                live_medium: false,
                disposable_confirmed: false,
                partitions: alloc::vec![DiskPartitionInfo {
                    index: 1,
                    name: String::from("Windows"),
                    fs_label: String::from("NTFS"),
                    first_lba: 2048,
                    sectors: 100_000_000,
                    mount_path: Some(String::from("/mnt/disk1p1")),
                    writable: false,
                }],
            },
            ManagedDisk {
                disk_index: 2,
                serial: String::from("DISPOSABLE-03"),
                capacity_bytes: 64u64 << 20,
                generation: 7,
                table: PartitionTableKind::Blank,
                live_medium: false,
                disposable_confirmed: true,
                partitions: Vec::new(),
            },
        ]);

        // Live medium is always protected
        let live_tok = DiskConfirmToken { serial: String::from("LIVE-USB-001"), capacity_bytes: 8u64 << 30, generation: 1 };
        assert_eq!(
            mgr.request_mutation(0, DiskAction::FormatDisposableHkfs2, &live_tok),
            Err(DiskActionError::LiveMediumProtected)
        );

        // Non-blank foreign volume refused without explicit disposable-disk confirmation
        let foreign_tok = DiskConfirmToken { serial: String::from("FOREIGN-NTFS-02"), capacity_bytes: 512u64 << 30, generation: 1 };
        assert_eq!(
            mgr.request_mutation(1, DiskAction::FormatDisposableHkfs2, &foreign_tok),
            Err(DiskActionError::ForeignVolumeRequiresDisposableConfirm)
        );

        // Unsupported operations honestly disabled
        let disp_tok = DiskConfirmToken { serial: String::from("DISPOSABLE-03"), capacity_bytes: 64u64 << 20, generation: 7 };
        assert!(matches!(
            mgr.request_mutation(2, DiskAction::ResizeUnsupported, &disp_tok),
            Err(DiskActionError::UnsupportedOperation(_))
        ));
        assert!(matches!(
            mgr.request_mutation(2, DiskAction::ConvertForeignFsUnsupported, &disp_tok),
            Err(DiskActionError::UnsupportedOperation(_))
        ));

        // Mismatched serial/capacity/generation refused
        let bad_tok = DiskConfirmToken { serial: String::from("WRONG"), capacity_bytes: 64u64 << 20, generation: 7 };
        assert_eq!(
            mgr.request_mutation(2, DiskAction::FormatDisposableHkfs2, &bad_tok),
            Err(DiskActionError::ConfirmationMismatch)
        );

        // Exact confirmation on blank disposable disk succeeds and bumps generation (blocking replay)
        assert!(mgr.request_mutation(2, DiskAction::FormatDisposableHkfs2, &disp_tok).is_ok());
        assert_eq!(mgr.disks()[2].generation, 8);
        assert_eq!(
            mgr.request_mutation(2, DiskAction::FormatDisposableHkfs2, &disp_tok),
            Err(DiskActionError::ConfirmationMismatch)
        );
    }
}

// ============================================================================
// HKUX-05-10: Standalone Disk & Partition Manager Model (safe confirmation gates)
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PartitionTableKind {
    Gpt,
    Mbr,
    Blank,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiskPartitionInfo {
    pub index: u32,
    pub name: String,
    pub fs_label: String,
    pub first_lba: u64,
    pub sectors: u64,
    pub mount_path: Option<String>,
    pub writable: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManagedDisk {
    pub disk_index: usize,
    pub serial: String,
    pub capacity_bytes: u64,
    pub generation: u64,
    pub table: PartitionTableKind,
    pub live_medium: bool,
    pub disposable_confirmed: bool,
    pub partitions: Vec<DiskPartitionInfo>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiskConfirmToken {
    pub serial: String,
    pub capacity_bytes: u64,
    pub generation: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiskAction {
    InspectOnly,
    FormatDisposableHkfs2,
    CreateGptPartition,
    ResizeUnsupported,
    ConvertForeignFsUnsupported,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiskActionError {
    DiskNotFound,
    LiveMediumProtected,
    ForeignVolumeRequiresDisposableConfirm,
    ConfirmationMismatch,
    UnsupportedOperation(&'static str),
}

#[derive(Clone, Debug, Default)]
pub struct DiskManagerModel {
    disks: Vec<ManagedDisk>,
    pub selected: usize,
    pub last_message: String,
}

impl DiskManagerModel {
    pub fn new(disks: Vec<ManagedDisk>) -> Self {
        Self {
            disks,
            selected: 0,
            last_message: String::from("Read-only inspection active. Mutations require exact target confirmation."),
        }
    }

    pub fn disks(&self) -> &[ManagedDisk] {
        &self.disks
    }

    pub fn set_disks(&mut self, disks: Vec<ManagedDisk>) {
        self.disks = disks;
        if self.selected >= self.disks.len() {
            self.selected = 0;
        }
    }

    pub const fn is_action_supported(action: DiskAction) -> Result<(), &'static str> {
        match action {
            DiskAction::InspectOnly | DiskAction::FormatDisposableHkfs2 | DiskAction::CreateGptPartition => Ok(()),
            DiskAction::ResizeUnsupported => Err("Online partition resize is unsupported; use offline recovery tools."),
            DiskAction::ConvertForeignFsUnsupported => Err("In-place foreign filesystem conversion is unsupported."),
        }
    }

    /// Validate exact target identity `(serial, capacity_bytes, generation)` and disposable-disk
    /// safety gates before authorizing any disk/partition mutation (`HKUX-05-10`).
    pub fn request_mutation(
        &mut self,
        disk_idx: usize,
        action: DiskAction,
        token: &DiskConfirmToken,
    ) -> Result<String, DiskActionError> {
        if let Err(reason) = Self::is_action_supported(action) {
            return Err(DiskActionError::UnsupportedOperation(reason));
        }
        let d = self.disks.get_mut(disk_idx).ok_or(DiskActionError::DiskNotFound)?;
        if matches!(action, DiskAction::InspectOnly) {
            return Ok(format!("Inspected {} ({} partitions)", d.serial, d.partitions.len()));
        }
        if d.live_medium {
            return Err(DiskActionError::LiveMediumProtected);
        }
        if d.table != PartitionTableKind::Blank && !d.disposable_confirmed {
            return Err(DiskActionError::ForeignVolumeRequiresDisposableConfirm);
        }
        if token.serial != d.serial
            || token.capacity_bytes != d.capacity_bytes
            || token.generation != d.generation
        {
            return Err(DiskActionError::ConfirmationMismatch);
        }
        d.generation = d.generation.saturating_add(1);
        let msg = format!(
            "Authorized {:?} on {} (gen -> {})",
            action, d.serial, d.generation
        );
        self.last_message = msg.clone();
        Ok(msg)
    }
}
