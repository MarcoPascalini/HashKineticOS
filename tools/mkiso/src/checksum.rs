use anyhow::{Context, Result};
use sha2::{Digest, Sha256};
use std::{fs::{self, File}, io::Read, path::Path};

pub fn generate(iso: &Path) -> Result<()> {
    let mut file = File::open(iso)?;
    let mut hash = Sha256::new();
    let mut buffer = [0u8; 65536];
    loop { let n = file.read(&mut buffer)?; if n == 0 { break; } hash.update(&buffer[..n]); }
    let digest = format!("{:x}", hash.finalize());
    let mut name = iso.as_os_str().to_os_string();
    name.push(".sha256");
    fs::write(name, format!("{}  {}\n", digest, iso.file_name().context("Missing ISO filename")?.to_string_lossy()))?;
    println!("SHA256: {digest}");
    Ok(())
}
