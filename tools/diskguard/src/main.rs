// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
use hkos_diskguard::{copy_image, hex, parse_hash, verify};
use std::{io, path::Path};
fn run() -> io::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [cmd, source, destination, payload, new_path, debugfs, fsck, offline] if cmd == "ext4-create" && offline == "--offline" => {
            let tools = hkos_diskguard::foreign_write::Ext4Tools { debugfs: debugfs.into(), e2fsck: fsck.into() };
            let (old,new) = hkos_diskguard::foreign_write::create_file(hkos_diskguard::foreign_write::Format::Ext4,
                Path::new(source),Path::new(destination),Path::new(payload),new_path,&tools)?;
            println!("New ext4 image verified. Original preserved: {}\nEdited image: {}",hex(&old),hex(&new));
        }
        [cmd, source, destination, offline] if cmd == "backup" && offline == "--offline" => {
            let hash = copy_image(Path::new(source), Path::new(destination), None)?;
            println!("Backup verified. Store this SHA-256 separately: {}", hex(&hash));
        }
        [cmd, source, expected] if cmd == "verify" => {
            verify(Path::new(source), parse_hash(expected)?)?; println!("Image checksum verified.");
        }
        [cmd, backup, destination, expected, offline] if cmd == "recover" && offline == "--offline" => {
            copy_image(Path::new(backup), Path::new(destination), Some(parse_hash(expected)?))?;
            println!("Recovered into a new verified image; original images are unchanged.");
        }
        _ => return Err(io::Error::new(io::ErrorKind::InvalidInput,
            "usage: hkos-diskguard backup SOURCE NEW_BACKUP --offline | verify IMAGE SHA256 | recover BACKUP NEW_IMAGE SHA256 --offline | ext4-create SOURCE NEW_IMAGE PAYLOAD /NEW_NAME ABS_DEBUGFS ABS_E2FSCK --offline")),
    }
    Ok(())
}
fn main() { if let Err(e) = run() { eprintln!("Refused: {e}"); std::process::exit(1); } }