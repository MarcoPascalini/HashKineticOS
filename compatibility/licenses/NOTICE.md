<!-- Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. -->
# Third-Party Licenses & Clean-Room Attribution Notice

**Project:** HashKineticOS (HKOS2) — Apache License, Version 2.0 (`LICENSE`)  
**Trademarks:** See `TRADEMARKS.md` (Apache-2.0 Section 6 reserves all HashKinetic / HKOS marks and official services to Marco PASCALINI).  
**Baseline:** `master` commit `14125df` (`VERSION` = `0.1.16`)

## 1. Clean-Room Policy Notice

HashKineticOS does **not** include, link, or redistribute source code or binaries from:
- Wine or Proton
- ReactOS
- The Linux kernel (GPL-2.0-only)
- Proprietary Microsoft Windows DLLs, DirectX redistributables, or .NET Framework runtimes

## 2. Bundled Rust Crates (`kernel/Cargo.toml` & `user/Cargo.toml`)

| Crate | Purpose | License |
| :--- | :--- | :--- |
| `font8x8` | Bitmap boot/fallback font | MIT OR Apache-2.0 |
| `sha2`, `sha1`, `hmac`, `aes`, `chacha20`, `rsa` | Software cryptographic primitives | MIT OR Apache-2.0 |
| `ed25519-dalek` | Ed25519 signature verification | BSD-3-Clause |
| `argon2` | Password hashing | MIT OR Apache-2.0 |
| `stable-aml` (`aml`) | ACPI AML interpreter | MIT OR Apache-2.0 |
| `fontdue` | `no_std` TrueType/OpenType rasterizer | MIT OR Apache-2.0 OR Zlib |
| `miniz_oxide` | `no_std` deflate/zlib decoder | MIT OR Zlib OR Apache-2.0 |
| `ruzstd` | `no_std` Zstandard decoder | MIT |
| `lzma-rust2` | `no_std` XZ/LZMA decoder | Apache-2.0 |
| `rustls`, `rustls-rustcrypto` | User-space TLS 1.2/1.3 | Apache-2.0 OR ISC OR MIT |
| `webpki-roots` | Mozilla root CA store | CDLA-Permissive-2.0 |
| `getrandom` | OS entropy interface | MIT OR Apache-2.0 |

## 3. Open Standards & Specification References

- Microsoft Learn Win32 / NT / PE-COFF Specifications (clean-room ABI reference)
- ECMA-335 Common Language Infrastructure (CLI)
- System V AMD64 / i386 ABI & Linux UAPI documentation (clean-room ABI reference)
- Khronos Vulkan 1.3 & OpenGL Specifications (clean-room contract reference)
