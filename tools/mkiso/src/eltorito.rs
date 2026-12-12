
use anyhow::{bail, Result};

pub const ISO_SECTOR_SIZE: usize = 2048;
pub const BOOT_CATALOG_ENTRY_SIZE: usize = 32;

pub const PLATFORM_BIOS: u8 = 0x00;
pub const PLATFORM_UEFI: u8 = 0xEF;

pub const MEDIA_NO_EMULATION: u8 = 0x00;
pub const MEDIA_FLOPPY_1200: u8 = 0x01;
pub const MEDIA_FLOPPY_1440: u8 = 0x02;
pub const MEDIA_FLOPPY_2880: u8 = 0x03;
pub const MEDIA_HARD_DISK: u8 = 0x04;

pub const BOOTABLE: u8 = 0x88;
pub const NOT_BOOTABLE: u8 = 0x00;

pub const SECTION_HEADER: u8 = 0x90;
pub const FINAL_SECTION_HEADER: u8 = 0x91;

#[derive(Debug, Clone, Copy)]
pub struct BootEntry {
    pub platform: u8,
    pub media_type: u8,
    pub load_segment: u16,
    pub system_type: u8,
    pub sector_count: u16,
    pub image_lba: u32,
    pub bootable: bool,
}

impl BootEntry {
    /// UEFI no-emulation boot image.
    ///
    /// image_lba uses 2048-byte ISO sectors.
    /// image_size uses bytes.
    pub fn uefi(image_lba: u32, image_size: u64) -> Result<Self> {
        if image_size == 0 {
            bail!("EFI boot image is empty");
        }

        if image_lba == 0 {
            bail!("Invalid EFI boot image LBA");
        }

        let sectors = image_size.div_ceil(512);

        // UEFI interprets zero as extending to the end
        // of the boot image's containing medium.
        let sector_count = if sectors > u16::MAX as u64 {
            0
        } else {
            sectors as u16
        };

        Ok(Self {
            platform: PLATFORM_UEFI,
            media_type: MEDIA_NO_EMULATION,
            load_segment: 0,
            system_type: 0,
            sector_count,
            image_lba,
            bootable: true,
        })
    }

    /// BIOS no-emulation optical boot image.
    ///
    /// initial_load_sectors specifies how many 512-byte
    /// sectors the BIOS initially loads into memory.
    pub fn bios(
        image_lba: u32,
        initial_load_sectors: u16,
    ) -> Result<Self> {
        if image_lba == 0 {
            bail!("Invalid BIOS boot image LBA");
        }

        if initial_load_sectors == 0 {
            bail!("BIOS initial load sector count cannot be zero");
        }

        Ok(Self {
            platform: PLATFORM_BIOS,
            media_type: MEDIA_NO_EMULATION,
            load_segment: 0,
            system_type: 0,
            sector_count: initial_load_sectors,
            image_lba,
            bootable: true,
        })
    }

    pub fn encode(&self) -> [u8; 32] {
        let mut entry = [0u8; 32];

        entry[0] = if self.bootable {
            BOOTABLE
        } else {
            NOT_BOOTABLE
        };

        entry[1] = self.media_type;

        entry[2..4]
            .copy_from_slice(&self.load_segment.to_le_bytes());

        entry[4] = self.system_type;
        entry[5] = 0;

        entry[6..8]
            .copy_from_slice(&self.sector_count.to_le_bytes());

        entry[8..12]
            .copy_from_slice(&self.image_lba.to_le_bytes());

        entry
    }
}

/// Creates the mandatory El Torito validation entry.
pub fn create_validation_entry(
    platform: u8,
    identifier: &str,
) -> [u8; 32] {
    let mut entry = [0u8; 32];

    // Validation entry header.
    entry[0] = 0x01;

    // Platform identifier.
    entry[1] = platform;

    // Bytes 2 and 3 are reserved.

    let identifier = identifier.as_bytes();
    let length = identifier.len().min(24);

    entry[4..4 + length]
        .copy_from_slice(&identifier[..length]);

    // Mandatory validation signature.
    entry[30] = 0x55;
    entry[31] = 0xAA;

    // Calculate the 16-bit checksum so that the sum of
    // all sixteen little-endian words equals zero.
    let mut checksum = 0u16;

    for word in entry.chunks_exact(2) {
        checksum = checksum.wrapping_add(
            u16::from_le_bytes([word[0], word[1]])
        );
    }

    let correction = 0u16.wrapping_sub(checksum);

    entry[28..30]
        .copy_from_slice(&correction.to_le_bytes());

    entry
}

/// Creates a section header for additional boot entries.
pub fn create_section_header(
    platform: u8,
    entry_count: u16,
    final_section: bool,
    identifier: &str,
) -> [u8; 32] {
    let mut header = [0u8; 32];

    header[0] = if final_section {
        FINAL_SECTION_HEADER
    } else {
        SECTION_HEADER
    };

    header[1] = platform;

    header[2..4]
        .copy_from_slice(&entry_count.to_le_bytes());

    let identifier = identifier.as_bytes();
    let length = identifier.len().min(28);

    header[4..4 + length]
        .copy_from_slice(&identifier[..length]);

    header
}

/// Generates a complete 2048-byte El Torito boot catalog.
///
/// Supported configurations:
/// - UEFI only
/// - BIOS only
/// - BIOS and UEFI
pub fn create_boot_catalog(
    bios: Option<BootEntry>,
    uefi: Option<BootEntry>,
) -> Result<[u8; ISO_SECTOR_SIZE]> {
    let mut catalog = [0u8; ISO_SECTOR_SIZE];

    if let Some(entry) = bios {
        if entry.platform != PLATFORM_BIOS {
            bail!("Invalid BIOS platform identifier");
        }
    }

    if let Some(entry) = uefi {
        if entry.platform != PLATFORM_UEFI {
            bail!("Invalid UEFI platform identifier");
        }
    }

    match (bios, uefi) {
        (Some(bios_entry), Some(uefi_entry)) => {
            // BIOS is the default boot entry.
            let validation = create_validation_entry(
                PLATFORM_BIOS,
                "HashKineticOS",
            );

            catalog[0..32]
                .copy_from_slice(&validation);

            catalog[32..64]
                .copy_from_slice(&bios_entry.encode());

            // UEFI is exposed as an additional platform.
            let section = create_section_header(
                PLATFORM_UEFI,
                1,
                true,
                "HashKineticOS UEFI",
            );

            catalog[64..96]
                .copy_from_slice(&section);

            catalog[96..128]
                .copy_from_slice(&uefi_entry.encode());
        }

        (Some(bios_entry), None) => {
            let validation = create_validation_entry(
                PLATFORM_BIOS,
                "HashKineticOS BIOS",
            );

            catalog[0..32]
                .copy_from_slice(&validation);

            catalog[32..64]
                .copy_from_slice(&bios_entry.encode());
        }

        (None, Some(uefi_entry)) => {
            let validation = create_validation_entry(
                PLATFORM_UEFI,
                "HashKineticOS UEFI",
            );

            catalog[0..32]
                .copy_from_slice(&validation);

            catalog[32..64]
                .copy_from_slice(&uefi_entry.encode());
        }

        (None, None) => {
            bail!("No boot entries were provided");
        }
    }

    validate_boot_catalog(&catalog)?;

    Ok(catalog)
}

/// Creates the El Torito boot record volume descriptor.
///
/// Normally written after the ISO9660 primary volume
/// descriptor and before the volume descriptor terminator.
pub fn create_boot_record(
    catalog_lba: u32,
) -> [u8; ISO_SECTOR_SIZE] {
    let mut record = [0u8; ISO_SECTOR_SIZE];

    // Boot Record Volume Descriptor type.
    record[0] = 0x00;

    // ISO9660 standard identifier.
    record[1..6].copy_from_slice(b"CD001");

    // Descriptor version.
    record[6] = 0x01;

    // El Torito boot system identifier.
    let system_id = b"EL TORITO SPECIFICATION";

    record[7..7 + system_id.len()]
        .copy_from_slice(system_id);

    // Bytes 39..71: boot identifier, left zero-filled.

    // Boot catalog location in 2048-byte logical blocks.
    record[71..75]
        .copy_from_slice(&catalog_lba.to_le_bytes());

    record
}

/// Validates the mandatory catalog validation entry.
pub fn validate_validation_entry(
    entry: &[u8],
) -> Result<()> {
    if entry.len() < 32 {
        bail!("Validation entry is truncated");
    }

    if entry[0] != 0x01 {
        bail!("Invalid validation entry header");
    }

    if !matches!(entry[1], PLATFORM_BIOS | PLATFORM_UEFI) || entry[2] != 0 || entry[3] != 0 { bail!("Invalid validation platform or reserved bytes"); }
    if entry[30] != 0x55 || entry[31] != 0xAA {
        bail!("Invalid El Torito validation signature");
    }

    let mut checksum = 0u16;

    for word in entry[..32].chunks_exact(2) {
        checksum = checksum.wrapping_add(
            u16::from_le_bytes([word[0], word[1]])
        );
    }

    if checksum != 0 {
        bail!("Invalid El Torito validation checksum");
    }

    Ok(())
}

/// Validates an individual boot entry.
fn validate_boot_entry(entry: &[u8]) -> Result<()> {
    if entry.len() < 32 {
        bail!("Boot entry is truncated");
    }

    if entry[0] != BOOTABLE
        && entry[0] != NOT_BOOTABLE
    {
        bail!("Invalid boot indicator");
    }

    if entry[1] > MEDIA_HARD_DISK {
        bail!("Invalid boot media type");
    }

    let image_lba = u32::from_le_bytes([
        entry[8],
        entry[9],
        entry[10],
        entry[11],
    ]);

    if entry[0] == BOOTABLE && image_lba == 0 {
        bail!("Boot image has an invalid LBA");
    }

    Ok(())
}

/// Performs structural validation of the generated catalog.
pub fn validate_boot_catalog(
    catalog: &[u8],
) -> Result<()> {
    if catalog.len() < ISO_SECTOR_SIZE {
        bail!("Boot catalog is truncated");
    }

    validate_validation_entry(&catalog[0..32])?;
    validate_boot_entry(&catalog[32..64])?;

    let mut offset = 64usize;
    let mut needs_final = false;

    while offset + 32 <= catalog.len() {
        let header = &catalog[offset..offset + 32];

        if header.iter().all(|&byte| byte == 0) {
            break;
        }

        if header[0] != SECTION_HEADER
            && header[0] != FINAL_SECTION_HEADER
        {
            bail!("Invalid boot catalog section header");
        }

        let final_section =
            header[0] == FINAL_SECTION_HEADER;
        needs_final = !final_section;
        if !matches!(header[1], PLATFORM_BIOS | PLATFORM_UEFI) { bail!("Unsupported section platform"); }

        let count = u16::from_le_bytes([
            header[2],
            header[3],
        ]) as usize;

        if count == 0 {
            bail!("Empty boot catalog section");
        }

        offset += 32;

        for _ in 0..count {
            if offset + 32 > catalog.len() {
                bail!("Boot catalog section is truncated");
            }

            validate_boot_entry(
                &catalog[offset..offset + 32]
            )?;

            offset += 32;
        }

        if final_section {
            if catalog[offset..].iter().any(|&b| b != 0) { bail!("Unexpected data after final section"); }
            break;
        }
    }

    if needs_final { bail!("Missing final section"); }
    Ok(())
}

/// Validates the boot record volume descriptor and returns
/// the boot catalog LBA.
pub fn validate_boot_record(record: &[u8]) -> Result<u32> {
    if record.len() < ISO_SECTOR_SIZE {
        bail!("Boot record descriptor is truncated");
    }

    if record[0] != 0x00 {
        bail!("Invalid boot record descriptor type");
    }

    if &record[1..6] != b"CD001" {
        bail!("Invalid ISO9660 identifier");
    }

    if record[6] != 0x01 {
        bail!("Unsupported descriptor version");
    }

    if &record[7..30] != b"EL TORITO SPECIFICATION" {
        bail!("Invalid El Torito system identifier");
    }

    let catalog_lba = u32::from_le_bytes([
        record[71],
        record[72],
        record[73],
        record[74],
    ]);

    if catalog_lba == 0 {
        bail!("Invalid boot catalog LBA");
    }

    Ok(catalog_lba)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validation_checksum_is_correct() {
        let entry = create_validation_entry(
            PLATFORM_UEFI,
            "HashKineticOS",
        );

        assert!(validate_validation_entry(&entry).is_ok());
    }

    #[test]
    fn creates_uefi_catalog() {
        let uefi = BootEntry::uefi(
            32,
            16 * 1024 * 1024,
        ).unwrap();

        let catalog = create_boot_catalog(
            None,
            Some(uefi),
        ).unwrap();

        assert_eq!(catalog[1], PLATFORM_UEFI);
        assert_eq!(catalog[32], BOOTABLE);

        assert!(validate_boot_catalog(&catalog).is_ok());
    }

    #[test]
    fn creates_bios_catalog() {
        let bios = BootEntry::bios(32, 4).unwrap();

        let catalog = create_boot_catalog(
            Some(bios),
            None,
        ).unwrap();

        assert_eq!(catalog[1], PLATFORM_BIOS);

        assert!(validate_boot_catalog(&catalog).is_ok());
    }

    #[test]
    fn creates_hybrid_catalog() {
        let bios = BootEntry::bios(32, 4).unwrap();

        let uefi = BootEntry::uefi(
            64,
            16 * 1024 * 1024,
        ).unwrap();

        let catalog = create_boot_catalog(
            Some(bios),
            Some(uefi),
        ).unwrap();

        assert_eq!(catalog[1], PLATFORM_BIOS);
        assert_eq!(catalog[64], FINAL_SECTION_HEADER);
        assert_eq!(catalog[65], PLATFORM_UEFI);
        assert_eq!(catalog[96], BOOTABLE);

        assert!(validate_boot_catalog(&catalog).is_ok());
    }

    #[test]
    fn creates_valid_boot_record() {
        let record = create_boot_record(25);

        assert_eq!(
            validate_boot_record(&record).unwrap(),
            25
        );
    }

    #[test]
    fn rejects_corrupted_catalog() {
        let uefi = BootEntry::uefi(
            32,
            16 * 1024 * 1024,
        ).unwrap();

        let mut catalog = create_boot_catalog(
            None,
            Some(uefi),
        ).unwrap();

        catalog[30] = 0;

        assert!(validate_boot_catalog(&catalog).is_err());
    }

    #[test]
    fn rejects_empty_configuration() {
        assert!(create_boot_catalog(None, None).is_err());
    }

    #[test]
    fn supports_large_efi_images() {
        let entry = BootEntry::uefi(
            32,
            128 * 1024 * 1024,
        ).unwrap();

        assert_eq!(entry.sector_count, 0);
    }
}
