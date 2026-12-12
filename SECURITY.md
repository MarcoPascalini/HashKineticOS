<!-- Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. -->
# Security status

Development preview; not a secure operating system. Implemented: kernel W^X, NX on data, supervisor-only
kernel mappings, SMEP/UMIP when available, user/kernel separation (ring 3), user W^X for mmap, validated
user pointers, capability rights on handles, read-only system files, zeroed frames for every allocation.
Not implemented: secure boot chain, signed updates, TPM, CSPRNG, ASLR, SMAP, user accounts/permissions,
disk encryption, audit, sandboxing policy. The syscall fuzzer is a smoke test, not a security review.
Use disposable virtual machines only.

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
