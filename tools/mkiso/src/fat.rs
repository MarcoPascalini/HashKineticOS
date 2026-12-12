use anyhow::{bail, Result};
use fatfs::{format_volume, FileSystem, FormatVolumeOptions, FsOptions, FatType};
use std::{fs::{self, File, OpenOptions}, io, path::Path};

pub fn create_efi_image(esp: &Path, output: &Path) -> Result<()> {
    let names = ["EFI/BOOT/BOOTX64.EFI", "HKOSKERNEL", "INITRAMFS"];
    let mut bytes = 0u64;
    for name in names { bytes = bytes.checked_add(fs::metadata(esp.join(name))?.len()).ok_or_else(|| anyhow::anyhow!("Size overflow"))?; }
    // FAT16 with 512-byte sectors; keep the image below El Torito's
    // 16-bit sector-count limit for maximum firmware compatibility.
    let small = bytes <= 29 * 1024 * 1024;
    let minimum = if small { 8 * 1024 * 1024 } else { 64 * 1024 * 1024 };
    let size = bytes.checked_add((bytes / 32).max(2 * 1024 * 1024)).ok_or_else(|| anyhow::anyhow!("Size overflow"))?.max(minimum).div_ceil(2048) * 2048;
    if size > u32::MAX as u64 { bail!("EFI image exceeds ISO single extent limit"); }
    let small = small && size <= 65535 * 512;
    let mut disk = OpenOptions::new().read(true).write(true).create(true).truncate(true).open(output)?;
    disk.set_len(size)?;
    format_volume(&mut disk, FormatVolumeOptions::new().fat_type(if small { FatType::Fat16 } else { FatType::Fat32 }).bytes_per_sector(512).bytes_per_cluster(if small { 1024 } else { 512 }))?;
    use std::io::{Seek, SeekFrom};
    disk.seek(SeekFrom::Start(0))?;
    let volume = FileSystem::new(disk, FsOptions::new())?;
    {
        let root = volume.root_dir();
        root.create_dir("EFI")?.create_dir("BOOT")?;
        for name in names {
            let mut dest = root.create_file(name)?;
            io::copy(&mut File::open(esp.join(name))?, &mut dest)?;
        }
    }
    volume.unmount()?;
    Ok(())
}
