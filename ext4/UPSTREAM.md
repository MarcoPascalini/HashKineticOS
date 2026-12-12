# Native ext4 provenance

MIT driver adapted from https://github.com/antimatter-studios/rust-fs-ext4 (main tarball retrieved 2026-12-06, package 0.8.0).
Tarball SHA-256: 046f7c7edfe3d8b9a8557c4833f8967ee3bb5ba25ccbad064f3e53d726f90515

Included core mutation, allocation, checksum, subset audit and JBD2 code; excluded FFI, CLI, host file devices, formatting, salvage, layers and host bridges. Host std replaced by alloc/core adapters and spin locks, ordered maps and software-only CRC32C. Runtime values must be supplied by HKOS. Audit caps now return errors, never clean incomplete reports. Original upstream unit tests retained as provenance but not supported by this reduced port (lib unit tests disabled); HKOS integration tests are the evidence. Upstream comments describing early Phase-4 operations as unjournalled are stale; observed transaction/fault tests, not those comments, define current evidence.

Unicode folding source: caseless 0.2.2 (MIT), adapted to alloc; registry source SHA-256: 8b6fd507454086c8edfd769ca6ada439193cdb209c7681712ef6275cccbfe5d8
Unicode-normalization remains a no_std MIT/Apache-2.0 dependency. No Linux kernel, Wine or C code included. This port is experimental, not an audited driver or physical-device safety certification.
