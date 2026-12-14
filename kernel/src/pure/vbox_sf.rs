// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! VirtualBox Shared Folders (`VBoxGuest` PCI `0x80EE:0xCAFE` / HGCM automount) registry (`no_std` + `alloc`, zero `unsafe`).

extern crate alloc;
use alloc::string::String;
use alloc::vec::Vec;

pub const VBOX_GUEST_VENDOR_ID: u16 = 0x80EE;
pub const VBOX_GUEST_DEVICE_ID: u16 = 0xCAFE;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SharedFolder {
    pub name: String,
    pub mount_point: String,
    pub drive_letter: char,
    pub readonly: bool,
    pub automount: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VBoxSfError {
    InvalidShareName,
    DuplicateShare,
    NoDriveLettersLeft,
    NotMounted,
}

/// Manages VirtualBox Shared Folders mounted under `/mnt/sf_<name>` and exposed as `S:`..`Z:` in My Computer.
#[derive(Debug, Default)]
pub struct VBoxSharedFolderRegistry {
    shares: Vec<SharedFolder>,
}

impl VBoxSharedFolderRegistry {
    pub const fn new() -> Self { Self { shares: Vec::new() } }

    pub fn list_mounts(&self) -> &[SharedFolder] { &self.shares }

    pub fn register_share(&mut self, name: &str, readonly: bool, automount: bool) -> Result<SharedFolder, VBoxSfError> {
        let clean = name.trim();
        if clean.is_empty() || clean.contains('/') || clean.contains('\\') || clean.contains("..") || clean.contains('\0') {
            return Err(VBoxSfError::InvalidShareName);
        }
        if self.shares.iter().any(|s| s.name == clean) {
            return Err(VBoxSfError::DuplicateShare);
        }
        let next_letter = ('S'..='Z')
            .find(|&c| !self.shares.iter().any(|s| s.drive_letter == c))
            .ok_or(VBoxSfError::NoDriveLettersLeft)?;
        let mut mount_point = String::from("/mnt/sf_");
        mount_point.push_str(clean);
        let sf = SharedFolder {
            name: String::from(clean),
            mount_point,
            drive_letter: next_letter,
            readonly,
            automount,
        };
        self.shares.push(sf.clone());
        Ok(sf)
    }

    pub fn unmount_share(&mut self, name: &str) -> Result<SharedFolder, VBoxSfError> {
        let idx = self.shares.iter().position(|s| s.name == name).ok_or(VBoxSfError::NotMounted)?;
        Ok(self.shares.remove(idx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vbox_shared_folder_automounts_under_mnt_and_assigns_drive_letters() {
        let mut reg = VBoxSharedFolderRegistry::new();
        let sf1 = reg.register_share("Projects", false, true).unwrap();
        assert_eq!(sf1.mount_point, "/mnt/sf_Projects");
        assert_eq!(sf1.drive_letter, 'S');
        let sf2 = reg.register_share("ISO", true, true).unwrap();
        assert_eq!(sf2.mount_point, "/mnt/sf_ISO");
        assert_eq!(sf2.drive_letter, 'T');
        assert_eq!(reg.register_share("../bad", false, true), Err(VBoxSfError::InvalidShareName));
        assert_eq!(reg.register_share("Projects", false, true), Err(VBoxSfError::DuplicateShare));
        assert_eq!(reg.list_mounts().len(), 2);
        reg.unmount_share("Projects").unwrap();
        assert_eq!(reg.list_mounts().len(), 1);
    }
}
