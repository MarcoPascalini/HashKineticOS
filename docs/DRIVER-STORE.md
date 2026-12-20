# Native and external driver lifecycle

Built-in drivers bind through the PCI and USB paths. VirtIO 2D and Intel HDA publish the results of device initialization. Supported Wi-Fi IDs appear as candidates. USB Bluetooth class E0/01/01 registration is scoped to the controller and slot, with removal on root-port disconnect. Radio discovery alone cannot connect a network or pair a headset.

## Signed driver store

This version stages external binaries as data only. It never maps them into kernel memory or marks them active. Windows WDM/KMDF dispatch and Linux module ABI execution remain open. The package signature belongs to the HKOS distributor. It is separate from Windows Authenticode and Linux kernel module signatures.

Use a protected Ed25519 PEM signing key outside the source tree. Run the signing tool on a trusted packaging machine with Python and cryptography installed.

    python tools/sign-driver.py PRIVATE.pem sample.sys 1 sample.hkd

Only lower-case ASCII letters, digits, underscore and hyphen are accepted in the stem, up to 48 characters. Supply an increasing positive serial. A package is at most 16 MiB including the signed header and signature. The signed message contains ASCII HKDRV1, a space, the basename, a space, decimal version, LF and the original binary. The last 64 bytes are the Ed25519 signature. Supported input formats are native-subsystem PE32+ for x86-64 and uncompressed ELF64 x86-64 relocatable modules with .modinfo. Header checks are admission filters, not an execution safety proof.

Set HKOS_DRIVER_PUBLIC_KEY in the build environment to the 64 hexadecimal characters printed by the signer, then rebuild using Build-Hkos. The build needs only the public key. An unprovisioned build refuses external packages. Do not distribute the test build. Its public key belongs to a disposable fixture generator.

From an administrator session in HKOS run one of these commands with an actual file or HTTPS URL.

    hk driver install /mnt/disk1p1/sample.hkd
    hk driver install https://example.invalid/drivers/sample.hkd
    hk driver status sample.sys
    hk driver rollback sample.sys

The HTTPS URL is an example. There is no configured online repository or automatic vendor download. The existing TLS client downloads a bounded response. The same signature verification applies to both paths.

The HKFS2 record at /var/lib/hk/driver-sample.sys.hds contains two complete signed packages and a selection flag. A rollback selects the prior version while retaining the highest accepted serial to reject replay. The next upgrade retains the selected version as fallback. The record requires an administrator and a persistent HKFS2 volume for reboot durability. This does not protect against privileged deletion, replacement of the whole volume, or loss of the signing key. Changing trust anchors requires a migration plan.

## Test procedure

Run scripts/test-driver-store.ps1 in a disposable checkout with QEMU, Rust targets x86_64-unknown-none and x86_64-pc-windows-msvc, rust-lld and Python cryptography. It builds a test image with a one-time public key and creates a new 128 MiB NVMe image in build/driver-lab. The generated images are compiled format fixtures with deliberately failing entry points. They do not operate hardware. The test verifies signed staging, upgrade, tamper rejection, rollback, replay refusal and reboot. Use scripts/test-native-pnp.ps1 -Profile release for the native hotplug checks. Run cargo test --locked --manifest-path tools/hk-tests/Cargo.toml driver_pkg for archive checks.

