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


## Automatic package matching

Run `hk driver missing` to see devices without active bindings in the HKOS PCI and USB registry. The first field is the hardware key. The remaining fields identify a device instance and its attachment generation. A missing registry binding alone does not establish that the hardware is unusable.

To enable unattended staging, provision the following build variables. Use the public key from the signing tool. Replace the example URL with a repository you administer, or supply an absolute HKOS directory on mounted media.

    $env:HKOS_DRIVER_PUBLIC_KEY = '<64 hex characters>'
    $env:HKOS_DRIVER_REPOSITORY = 'https://drivers.example.invalid/hkos/x86_64'
    . ./scripts/hkos.ps1
    Build-Hkos release

The ordinary unconfigured build makes no requests. With both variables present the startup process launches a background worker after login. Installation requires an administrator session. It checks inventory changes every two seconds, retries failed scans after a minute, and refreshes hourly. A slow download may delay a scan. Transfers occur outside the package lock.

Use `hk driver auto` to scan immediately. To choose another signed source for one scan use `hk driver auto /mnt/disk1p1` or `hk driver auto https://drivers.example.invalid/hkos/x86_64`. The same pinned key is always required.

### Publishing the catalog

1. Check redistribution permission and hardware compatibility for each package. The free flag is a publisher declaration. HKOS does not determine licensing from a binary.
2. Place the signed .hkd archives in an empty staging directory. Keep both the signing key and the policy file outside the published directory.
3. Put one mapping per line in a policy file. Use the exact lowercase IDs from the target system. These lines illustrate the format only.

       pci:1234:5678:0200 wired.hkd free
       usb:abcd:0011:e001 radio.hkd free

4. Run `python tools/make-driver-catalog.py PRIVATE.pem policy.txt staging`. Publish the resulting index.hki and archives together. Do not publish the fixture repository or the private key.

The signed catalog maps bus, vendor, product and class/subclass to one signed archive. It does not distinguish revisions, subsystem IDs or USB alternate settings. Only publish mappings valid across the entire key. The client matches locally, checks the archive SHA-256, verifies its signature and name, then rechecks the instance and generation before writing. It leaves an existing selection untouched, including a deliberate rollback. Use the explicit install command to upgrade. Catalog freshness, key rotation and revocations are not yet implemented.

This workflow installs packages into the persistent store. It does not execute external code or replace a working native driver. The guest test uses a signed non-operating fixture for an unbound QEMU SMBus function and a second mapping for an already active Intel HDA controller. No claim of working SMBus support follows from this test.

## USB hotplug and catalog matching

HKOS polls downstream xHCI hub ports in rotation at a nominal 40 ms per port across all hubs. Disconnect retires the matching route and descendants first. Unbound devices use the first default interface class and subclass when available. Bluetooth uses e001. Rebuild catalogs that relied on zero subclasses. Composite devices still have one selection per device. Package transactions retry a busy lock for up to 50 sleeps of 100 ms.

Run `scripts/test-driver-store.ps1` for an isolated release build with temporary test trust. Then run `scripts/test-hub-pnp.ps1 -NoBuild`, `scripts/test-hub-cycles.ps1` and `scripts/test-native-pnp.ps1 -Profile release -NoBuild`. Rebuild without fixture trust for distribution. See `docs/hkos-ui/reports/pnp-hub/summary.json` for guest results and limits.

## Production catalog v2, persistent config, and Device Center

- `HKCAT2 x86_64 <serial> <expires_unix>` adds monotonic catalog serials, online expiry checks, `revoke <sha256>` entries, and subsystem-qualified `pci:VVVV:DDDD:CCSS:SVVV:SDDD` mappings while keeping `HKCAT1` compatible.
- `hk driver inventory`, `hk driver list`, `hk driver verify`, `hk driver pin <name>`, `hk driver unpin <name>`, `hk driver quarantine <name>`, `hk driver unquarantine <name>`, `hk driver boot-check`, `hk driver confirm [name]`, and `hk driver config ...` manage multi-bus hardware inventory (`pci`, `usb`, `stor`, `acpi`), staged packages, administrator pins, boot-loop quarantine/offline rollback, and opt-in online/metered policy persisted in HKFS2 (`/var/lib/hk/driver-config.v1` and `/var/lib/hk/driver-state.v1`).
- HTTPS catalog and archive transfers (`repo_get`) support `Range: bytes=<offset>-` resumption across retries while keeping strict TLS certificate verification.
- The **Device Center** desktop window (`HK-18-07`, verified in QEMU via `scripts/test-device-center.ps1`) displays live PnP hardware state, deterministic match tiers, and staged packages, and delegates all driver actions to `/bin/hk` via `spawn_package_ui`. External `.sys`/`.ko` packages remain staged-as-data (`active=no`).
