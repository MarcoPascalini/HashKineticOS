// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! M1-B4 native updates on the installed ESP: confirm a trial boot, install a signed bundle into a
//! new slot directory, cancel a pending update. Policy lives in pure/update.rs and hkos_boot::slots.
use alloc::{format, string::String, vec::Vec};
use hkos_kernel::update::{self as up, Slots, Version};
use hkos_kernel::fat32w::{FatError, Vol};
use crate::fs::persist::{installed_esp, EspDisk};

/// Release public keys (Ed25519, 32 bytes each) from kernel/update-keys/*.pub, embedded at build time.
/// Empty until a release key is generated with `hkupdate keygen`; then every update is refused.
pub fn trusted_keys() -> Vec<[u8; 32]> {
    let raw: &str = include_str!(concat!(env!("OUT_DIR"), "/update_keys.txt"));
    raw.lines().filter_map(|l| { let l = l.trim(); if l.len() != 64 { return None; } let mut k = [0u8; 32]; for i in 0..32 { k[i] = u8::from_str_radix(&l[i * 2..i * 2 + 2], 16).ok()?; } Some(k) }).collect()
}
pub const CHANNEL: &str = "stable";
pub fn installed_version() -> Version { Version::parse(env!("CARGO_PKG_VERSION")).unwrap_or(Version(0, 0, 0)) }
pub const DOWNLOADS: &str = "/home/user/Downloads";

fn esp() -> Result<(EspDisk, Vol, &'static str), String> {
    let (disk, first, n, prefix) = installed_esp().ok_or("No installed HKOS boot partition was found (live sessions cannot be updated; install HKOS first).")?;
    let mut p = EspDisk { disk, first, n }; let v = Vol::open(&mut p).map_err(|_| String::from("The boot partition could not be read as FAT32."))?;
    Ok((p, v, prefix))
}
fn read_state(p: &mut EspDisk, v: &Vol, prefix: &str) -> Result<Option<Slots>, String> {
    match v.read_file(p, &format!("{}/SLOTS", prefix), 1024) {
        Ok(b) => Slots::parse(&b).map(Some).ok_or_else(|| String::from("The update state file is damaged; updates are paused so the current system keeps booting.")),
        Err(FatError::NotFound) => Ok(None),
        Err(e) => Err(format!("Could not read the update state ({:?}); updates are paused so the current system keeps booting.", e)),
    }
}
fn write_state(p: &mut EspDisk, v: &Vol, prefix: &str, s: &Slots) -> Result<(), String> {
    let b = s.format().ok_or("state too large")?;
    v.overwrite_in_place(p, &format!("{}/SLOTS", prefix), &b).map_err(|e| format!("Could not save the update state ({:?}).", e))
}
/// Called once the desktop is up: a trial system that got this far becomes the confirmed one.
pub fn confirm_boot() {
    let Ok((mut p, v, prefix)) = esp() else { return };
    let Ok(Some(mut s)) = read_state(&mut p, &v, prefix) else { return };
    if s.trial.is_some_and(|t| t.0 == s.booted) {
        if s.confirm() { let r = write_state(&mut p, &v, prefix, &s); crate::kprintln!("HKOS_UPDATE_CONFIRMED slot={} version={} saved={}", s.active, s.active_version, r.is_ok()); }
    } else if let Some(rb) = s.last_rollback { crate::kprintln!("HKOS_UPDATE_ROLLED_BACK version={} running_slot={}", rb, s.booted); }
}
pub fn status() -> String {
    let mut t = format!("Installed system: HKOS {}\nUpdate channel: {}\nTrusted release keys: {}\n\n", installed_version(), CHANNEL, trusted_keys().len());
    match esp() {
        Err(e) => t += &e,
        Ok((mut p, v, prefix)) => match read_state(&mut p, &v, prefix) {
            Err(e) => t += &e,
            Ok(None) => t += "No update has been installed yet. Running the system from the installer.\n",
            Ok(Some(s)) => {
                t += &format!("Running: slot {} (confirmed slot {}, HKOS {})\nHighest confirmed version: {}\n", s.booted, s.active, s.active_version, s.highest_confirmed);
                if let Some((sl, ver, n)) = s.trial { t += &format!("Pending: HKOS {} in slot {} - restart to try it ({} trial boots left; if it does not reach the desktop, HKOS returns to the current system).\n", ver, sl, n); }
                if let Some(rb) = s.last_rollback { t += &format!("HKOS {} did not start correctly and was rolled back.\n", rb); }
            }
        },
    }
    if trusted_keys().is_empty() { t += "\nNo release signing key is built in yet, so every update is refused.\n"; }
    t += &format!("\nTo install: put hkos-update.txt, hkos-update.sig and hkos-update.tar in {}\nI: install   C: cancel pending update   R: restart now\n", DOWNLOADS);
    t
}
/// Verifies and installs the bundle from Downloads into a new slot; returns a user-facing result.
pub fn install_from_downloads(progress: &mut dyn FnMut(&str)) -> Result<String, String> {
    let rd = |n: &str| crate::fs::read_all(&format!("{}/{}", DOWNLOADS, n)).map_err(|_| format!("{} is missing from {}.", n, DOWNLOADS));
    progress("Reading update files");
    let (text, sig_hex, bundle) = (rd("hkos-update.txt")?, rd("hkos-update.sig")?, rd("hkos-update.tar")?);
    let sig_s = core::str::from_utf8(&sig_hex).map_err(|_| String::from("The signature file is damaged."))?.trim();
    if sig_s.len() != 128 { return Err("The signature file is damaged.".into()); }
    let mut sig = [0u8; 64]; for i in 0..64 { sig[i] = u8::from_str_radix(&sig_s[i * 2..i * 2 + 2], 16).map_err(|_| String::from("The signature file is damaged."))?; }
    progress("Checking the signature");
    let m = up::verify_manifest(&text, &sig, &trusted_keys()).map_err(|e| String::from(e.explain()))?;
    let (mut p, v, prefix) = esp()?;
    let (mut s, state_missing) = match read_state(&mut p, &v, prefix)? {
        Some(s) => (s, false),
        None => (Slots::new(installed_version()), true),
    };
    if s.trial.is_some() { return Err("An update is already waiting for a restart. Restart or cancel it first.".into()); }
    progress("Checking version and image");
    up::check_image(&m, CHANNEL, s.active_version, s.highest_confirmed, &bundle).map_err(|e| String::from(e.explain()))?;
    let kernel = hkos_boot::initramfs::find(&bundle, b"KERNEL.ELF").ok_or("The update has no KERNEL.ELF.")?;
    let initrd = hkos_boot::initramfs::find(&bundle, b"INITRD.TAR").ok_or("The update has no INITRD.TAR.")?;
    if hkos_boot::elf::load_range(kernel).is_none() { return Err("The update's kernel is not a valid HKOS kernel.".into()); }
    let slot = s.next_slot().ok_or("No free update slot is left.")?;
    let name = String::from(core::str::from_utf8(&up::dir_name(slot)).unwrap_or("SLOT9999"));
    // A fresh own-ESP install has no \HKOS yet: create it with the state file first.
    if state_missing {
        if prefix != "HKOS" { return Err("This shared boot partition has no update state file; reinstall HKOS to enable updates.".into()); }
        let fresh = s.format().ok_or("state")?;
        hkos_kernel::fat32w::add_dir(&mut p, &v, "", "HKOS", &[("SLOTS", &fresh)]).map_err(|e| format!("Could not prepare the boot partition ({:?}); nothing was changed.", e))?;
    }
    progress("Writing the new system");
    hkos_kernel::fat32w::add_dir(&mut p, &v, prefix, &name, &[("KERNEL.ELF", kernel), ("INITRD.TAR", initrd)]).map_err(|e| format!("Could not write the new system ({:?}); the current system is unchanged.", e))?;
    progress("Verifying what was written");
    let ok = v.read_file(&mut p, &format!("{}/{}/KERNEL.ELF", prefix, name), kernel.len()).is_ok_and(|b| b == kernel)
        && v.read_file(&mut p, &format!("{}/{}/INITRD.TAR", prefix, name), initrd.len()).is_ok_and(|b| b == initrd);
    if !ok { return Err("The written system did not read back correctly; it will not be used.".into()); }
    s.stage(slot, m.version);
    write_state(&mut p, &v, prefix, &s)?;
    crate::kprintln!("HKOS_UPDATE_STAGED slot={} version={}", slot, m.version);
    Ok(format!("HKOS {} is ready. Restart to start it; if it does not reach the desktop within {} tries, HKOS returns to {} automatically.", m.version, up::TRIAL_BOOTS, s.active_version))
}
pub fn cancel() -> Result<String, String> {
    let (mut p, v, prefix) = esp()?;
    let Some(mut s) = read_state(&mut p, &v, prefix)? else { return Ok("No update is pending.".into()) };
    if !s.cancel() { return Ok("No update is pending.".into()); }
    write_state(&mut p, &v, prefix, &s)?; crate::kprintln!("HKOS_UPDATE_CANCELLED"); Ok("The pending update was cancelled.".into())
}
