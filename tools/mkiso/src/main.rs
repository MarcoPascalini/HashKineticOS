use anyhow::{bail, Context, Result};
use clap::Parser;
use std::path::PathBuf;

mod fat;
mod iso9660;
mod eltorito;
mod verify;
mod checksum;

#[derive(Parser, Debug)]
#[command(
    name = "mkiso",
    version,
    author = "Marco Pascalini",
    about = "HashKineticOS Native Bootable ISO Generator"
)]
struct Args {
    /// Directory containing the EFI boot environment
    #[arg(long, value_name = "DIRECTORY")]
    esp: PathBuf,

    /// Output ISO file
    #[arg(long, value_name = "FILE")]
    output: PathBuf,

    /// ISO volume label
    #[arg(long, default_value = "HASHKINETICOS")]
    label: String,

    /// Enable x86-64 UEFI optical boot
    #[arg(long)]
    uefi: bool,

    /// Legacy BIOS optical bootloader image
    #[arg(long, value_name = "FILE")]
    bios: Option<PathBuf>,

    /// Verify generated ISO structure
    #[arg(long)]
    verify: bool,
}

fn main() -> Result<()> {
    let args = Args::parse();

    println!("========================================");
    println!(" HashKineticOS Native ISO Generator");
    println!("========================================");

    if !args.uefi && args.bios.is_none() {
        bail!("Specify --uefi or --bios <FILE>");
    }

    if !args.esp.is_dir() {
        bail!("ESP directory not found: {}", args.esp.display());
    }

    if args.label.is_empty()
        || args.label.len() > 32
        || !args.label.bytes().all(|c|
            c.is_ascii_uppercase()
            || c.is_ascii_digit()
            || c == b'_'
        )
    {
        bail!("Invalid ISO volume label");
    }

    let required = [
        "EFI/BOOT/BOOTX64.EFI",
        "HKOSKERNEL",
        "INITRAMFS",
    ];

    for name in required {
        let path = args.esp.join(name);

        if !path.is_file() {
            bail!("Required boot file missing: {}", path.display());
        }

        println!("[OK] {}", path.display());
    }

    if let Some(ref bios) = args.bios {
        if !bios.is_file() {
            bail!("BIOS boot image not found: {}", bios.display());
        }
    }

    if let Some(parent) = args.output.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }

    let temp = tempfile::tempdir()?;
    let efi_image = temp.path().join("efiboot.img");

    if args.uefi {
        println!("[1/4] Creating FAT EFI boot image...");

        fat::create_efi_image(
            &args.esp,
            &efi_image,
        ).context("EFI image generation failed")?;
    }

    let parent = args.output.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or_else(|| std::path::Path::new("."));
    let output_absolute = parent.canonicalize()?.join(args.output.file_name().context("Missing output filename")?);
    if !args.output.extension().is_some_and(|e| e.eq_ignore_ascii_case("iso")) { bail!("Output must have .iso extension"); }
    for name in required { if args.output.exists() && args.output.canonicalize()? == args.esp.join(name).canonicalize()? { bail!("Output aliases input"); } }
    if let Some(bios) = &args.bios { if args.output.exists() && args.output.canonicalize()? == bios.canonicalize()? { bail!("Output aliases BIOS input"); } }
    let staged = tempfile::NamedTempFile::new_in(parent)?.into_temp_path();
    println!("[2/4] Generating bootable ISO...");

    iso9660::create_iso(
        &args.esp,
        &staged,
        &args.label,
        if args.uefi {
            Some(efi_image.as_path())
        } else {
            None
        },
        args.bios.as_deref(),
    ).context("ISO generation failed")?;

    {
        println!("[3/4] Verifying ISO structure...");

        verify::verify_iso(
            &staged,
            args.uefi,
            args.bios.is_some(),
        ).context("ISO verification failed")?;
    }

    println!("[4/4] Generating SHA-256 checksum...");

    staged.persist(&output_absolute)?;
    checksum::generate(&args.output)?;

    let size = std::fs::metadata(&args.output)?.len();

    println!();
    println!("ISO generated successfully.");
    println!("Output: {}", args.output.display());
    println!("Size: {:.2} MiB", size as f64 / 1048576.0);

    Ok(())
}