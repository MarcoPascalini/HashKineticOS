# Stage 54 — ABI register isolation and module validation

Cumulative source-only replacement archive based on Stage 53.

- Linux arch_prctl supports ARCH_SET_GS and ARCH_GET_GS, using the saved user GS register (MSR_KERNEL_GS_BASE after SWAPGS), not the active kernel GS register. Existing FS operations remain intact. Scheduler task state is updated alongside the MSR.
- Windows GetProcAddress rejects unknown module handles and null function identifiers. GetModuleFileName rejects null output pointers.
- No new exports or binary fixtures. No Rust compilation or guest execution performed.

Acceptance: compile the kernel, run the existing mixed basic/thread/dynamic fixtures in both launch orders on 1 and 4 CPUs. Add a Linux test that saves GS, sets GS to a mapped user address, yields repeatedly while a Windows worker accesses its TEB, verifies ARCH_GET_GS and restores GS. Test invalid kernel-space GS addresses and invalid output pointers. Confirm Windows TEB and Linux FS/GS remain independent. This new register-specific test is a required follow-up, not a supplied executable.

Limitations: no DLL initialization, dynamic TLS qualification, robust futexes or actual concurrent guest proof. The GS setter relies on the existing syscall SWAPGS convention and needs SMP testing.
