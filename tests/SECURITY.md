<!-- Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. -->
# Security status

Development preview; not a secure operating system.
Implemented:
- Memory and execution isolation: kernel W^X, NX on data, supervisor-only kernel mappings, SMEP/UMIP when available, user/kernel separation (ring 3), user W^X for mmap, validated user pointers, capability rights on handles, read-only system files, zeroed frames for every allocation.
- Cryptography and RNG (`kernel/src/pure/crypto.rs`, `kernel/src/random.rs`): vetted RustCrypto/dalek primitives (SHA-256, HMAC-SHA-256, ChaCha20 DRBG with fast key erasure, AES-XTS-128/256, Argon2id, strict Ed25519 verification) with startup known-answer self-tests; hardware-seeded CSPRNG (health-checked RDSEED/RDRAND or VirtIO-RNG plus TSC jitter) that fails closed for key material (`random::key_material`) and login creation when degraded.
- Local accounts, authorization and audit (`kernel/src/pure/login.rs`, `kernel/src/pure/authorization.rs`, `kernel/src/audit.rs`): Argon2id multi-account login records in `/home/.hkos/login` with fail-closed parsing, constant-time verification and exponential failure backoff; POSIX-style file access checks, root-only system snapshots/power, same-user-or-root process control; bounded 512-entry in-memory timestamped security audit ring.
- Network parser and TCP hardening (`kernel/src/pure/net.rs`, `kernel/src/tcp.rs`): full TCP option extent and non-zero MSS validation, RFC 5961 RST validation, zero-window persist probing, unpredictable ISNs and collision-safe ephemeral port allocation.

Not implemented / external-hardware blocked:
- UEFI Secure Boot chain, TPM 2.0 attestation/recovery, production TUF/signed-update rollback prevention, ASLR, SMAP, persistent on-disk audit log, sandboxing policy, and full-disk encryption (AES-XTS primitives exist in `crypto.rs`, but full-disk encryption with key recovery and integrity verification is not yet offered).
- Multi-user directory ownership persistence and full per-user desktop isolation remain partial (tracked in `STATUS.md`).
The syscall fuzzer is a smoke test, not a security review. Use disposable virtual machines only.

## Storage safety and recovery additions
Automatic formatting requires a successful full-volume zero scan within the bounded
autoformat budget; read failure, unknown data, malformed partition ranges, oversized GPT
entries or an invalid legacy snapshot must fail closed. Existing foreign volumes remain
read-only while native mutation/recovery logic is outstanding. A backup GPT is written on
fresh blank-disk initialization; automatic GPT repair is not implemented.

DiskGuard operates on offline regular files only, uses file locks and SHA-256 readback,
never overwrites an existing destination, and preserves damaged originals. Unix locks
are advisory, so a private directory and stopping all writers are prerequisites. SHA-256
is integrity against a separately trusted record, not authentication or encryption;
Windows backup directory ACLs and host testing remain outstanding. Do not use this
development tool to promise physical-disk recovery or safety against hardware failure.
