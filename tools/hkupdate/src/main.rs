// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! hkupdate - host tool for HKOS native updates (M1-B4).
//!   hkupdate keygen <secret-out> <public-out>      new Ed25519 release key (keep the secret offline)
//!   hkupdate bundle <KERNEL.ELF> <INITRD.TAR> <version> <secret> <out-dir> [channel=stable]
//!       writes hkos-update.tar, hkos-update.txt (manifest) and hkos-update.sig
//! Copy the public key file into kernel/update-keys/ so HKOS trusts it.
use ed25519_dalek::{Signer, SigningKey};
use sha2::{Digest, Sha256};
use std::{fs, path::Path, process::exit};
fn hex(b: &[u8]) -> String { b.iter().map(|x| format!("{:02x}", x)).collect() }
fn unhex(s: &str) -> Vec<u8> { (0..s.len() / 2).map(|i| u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).expect("hex")).collect() }
fn main() {
    let a: Vec<String> = std::env::args().collect();
    match a.get(1).map(|s| s.as_str()) {
        Some("keygen") if a.len() == 4 => {
            let mut seed = [0u8; 32]; getrandom::getrandom(&mut seed).expect("random");
            let k = SigningKey::from_bytes(&seed);
            fs::write(&a[2], hex(&seed) + "\n").unwrap(); fs::write(&a[3], hex(&k.verifying_key().to_bytes()) + "\n").unwrap();
            println!("public key {}", hex(&k.verifying_key().to_bytes()));
        }
        Some("bundle") if a.len() == 7 || a.len() == 8 => {
            let (kernel, initrd) = (fs::read(&a[2]).expect("kernel"), fs::read(&a[3]).expect("initrd"));
            let ver = &a[4]; let channel = a.get(7).map(|s| s.as_str()).unwrap_or("stable");
            let seed: [u8; 32] = unhex(fs::read_to_string(&a[5]).expect("secret").trim()).try_into().expect("32-byte secret");
            let mut tb = tar::Builder::new(Vec::new());
            for (n, d) in [("KERNEL.ELF", &kernel), ("INITRD.TAR", &initrd)] {
                let mut h = tar::Header::new_ustar(); h.set_path(n).unwrap(); h.set_size(d.len() as u64); h.set_mode(0o644); h.set_mtime(0); h.set_cksum();
                tb.append(&h, &d[..]).unwrap();
            }
            let bundle = tb.into_inner().unwrap();
            let manifest = format!("hkos-update v1\nversion {}\nchannel {}\nimage-sha256 {}\nimage-size {}\nrestart yes\n", ver, channel, hex(&Sha256::digest(&bundle)), bundle.len());
            let sig = SigningKey::from_bytes(&seed).sign(manifest.as_bytes());
            let o = Path::new(&a[6]); fs::create_dir_all(o).unwrap();
            fs::write(o.join("hkos-update.tar"), &bundle).unwrap(); fs::write(o.join("hkos-update.txt"), &manifest).unwrap(); fs::write(o.join("hkos-update.sig"), hex(&sig.to_bytes()) + "\n").unwrap();
            println!("bundle {} bytes, version {}", bundle.len(), ver);
        }
        _ => { eprintln!("usage: hkupdate keygen <secret> <public> | hkupdate bundle <KERNEL.ELF> <INITRD.TAR> <version> <secret> <out-dir> [channel]"); exit(2); }
    }
}
