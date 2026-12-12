// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
use std::{env, path::PathBuf};
fn main() {
    let dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    if env::var("TARGET").map(|t| t.contains("-none")).unwrap_or(false) {
        println!("cargo:rustc-link-arg-bins=-T{}", dir.join("linker.ld").display());
    }
    println!("cargo:rerun-if-changed=linker.ld");
    println!("cargo:rerun-if-changed=src/boot.s");
}
