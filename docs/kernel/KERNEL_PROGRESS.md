# HKOS Stage 1 Kernel Progress

- **Stage**: `STAGE_1_COMPLETE_INDEPENDENT_HYBRID_KERNEL` (Wave 6 active)
- **Version**: `0.1.59` (verified ISO/packaging baseline `b23360e`)
- **Upstream Trees**: Pinned in `K:\MadOS\upstream\` (`wine-10.0`, `reactos releases/0.4.14`, `mono-6.12.0.206`, `dxvk master`, `windows-rs master`)
- **Completed**:
  - `docs/kernel/` baseline, upstream manifest, source provenance, license inventory, NT/Linux syscall inventories, and test matrix.
  - Host kernel baseline tests (`905` `kernel --lib`, `20` `kernel-regressions`, `114+1` `hk-tests`) and `v0.1.59` ISO/DVD packaging & boot verification (`package.ps1`, `test-package.ps1`, `test-dvd.ps1`).
  - Waves 1â€“5 clean-room-adapted Rust ports across ReactOS (`NtLockVirtualMemory`, `NtUnlockVirtualMemory`, `NtQueryVolumeInformationFile`, `Rtl*`), Wine (`OpenMutexA/W`, `OpenSemaphoreA/W`, `CancelSynchronousIo`, `shlwapi`/`shell32`/`ole32`/`ws2_32`), Mono (`GenericParam`, `GenericParamConstraint`, `ExportedType`, `NestedClass`, `PInvokeFlags`, `ModuleRef`/`ImplMap`), and DXVK (`D3D11CoreCreateDevice`, `D3D12CreateDevice`, `DXGI*`, `d3d9`).

## Firmware and interrupt regression pass

Debug build f12446265ea542555755c008e37d333c on QEMU.

test result: ok. 919 passed; 0 failed; 2 ignored; 0 measured; 0 filtered out; finished in 56.21s

BIOS test result: ok. 8 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s

- PASS: boot-1536-2
- PASS: boot-nohpet
- PASS: boot-bios-w8
- Verified stage1-low with 1 CPU(s)
- Verified stage1-smp with 4 CPU(s)
- Verified stage1-legacy with 2 CPU(s)
- Verified malformed MADT rejected before controller setup
- VirtualBox kernel boot passed
- WHPX kernel boot passed
- QEMU boot matrix 12/12 across UEFI, BIOS q35 and BIOS pc

The shared device page table test performed 512 expected rollbacks across 16 workers in a four-vCPU guest. The USB keyboard and mouse enumerated. The NVMe image retained the test file after reboot. Security, userspace, local network, Windows section and Linux BusyBox probes passed. The intentional userspace fault exited with -11 and the shell continued. No release ISO, installation or physical device verification in this pass.

## USB-only input verification

fd76b014fde4d6f53b3972f0fe9545ca — QEMU live USB, i8042 disabled. USB keyboard opened Kinetic Terminal and ps listed init and sh. USB mouse enumerated. Three keyboard detach and reattach cycles each released six DMA frames after Disable Slot and executed a distinct echo command. Two bulk-only USB disks on port 4 reported 16384 and 32768 sectors, with distinct disk indices. Each removal released 23 DMA pages. The shell returned 816 afterward. Earlier matrix results apply to the previous build.

## USB storage boundary verification

45e651ec676515d8a0996188b844528d — QEMU live USB, i8042 disabled. USB keyboard opened Kinetic Terminal and ps listed init and sh. USB mouse enumerated. Three keyboard detach and reattach cycles each released six DMA frames after Disable Slot and executed a distinct echo command. Two bulk-only USB disks on port 4 reported 16384 and 32768 sectors, with distinct disk indices. Each removal released 23 DMA pages. The shell returned 816 afterward. The retired disk index rejected read, empty write and flush. Separate usb-storage-test build e3a00da77551531c284d1e705fb6ca09 verified 129 sectors at end of disk on BOT and UAS, flush, reboot, full host image comparison and invalid range rejection. This is block persistence, not a filesystem test. Earlier matrix results apply to the previous build.

## USB file handle retirement

d752fe2e43f3b55e64925392d23d8339 — QEMU live USB, i8042 disabled. USB keyboard opened Kinetic Terminal and ps listed init and sh. USB mouse enumerated. Three keyboard detach and reattach cycles each released six DMA frames after Disable Slot and executed a distinct echo command. Two bulk-only USB disks on port 4 reported 16384 and 32768 sectors, with distinct disk indices. Each removal released 23 DMA pages. The shell returned 816 afterward. The retired disk index rejected read, empty write and flush. Separate usb-storage-test build 6546368fad05e68e966c1556ba451f9c verified 129 sectors at end of disk on BOT and UAS, flush, reboot, full host image comparison and invalid range rejection. The same feature build held a FAT16 file open through removal. The stale handle returned Io before and after refresh. A new handle read distinct replacement content. FAT16 mounts remained read-only. On the normal debug kernel a static Linux x86-64 ELF read the file, signalled readiness for unplug, received EIO twice with a two-second delay, closed the descriptor and exited zero. Shell returned FD_DONE. First run timed out on interleaved shell logs. Updated prompt parser verified separately via transcript replay and test-usb-prompt.ps1. Earlier matrix results apply to the previous build.

## Windows USB read errors

d874c10caa5e8d8a5700525309187c28 - QEMU debug. PE32+ STALE.EXE opened e: and E: paths on a FAT16 USB disk. Synchronous and overlapped reads returned ten bytes before unplug. After unmount, both returned false with ERROR_IO_DEVICE (1117), zero transferred bytes and overlapped status 0xC0000185. Both handles closed. Linux ELF64 received EIO twice. Both guests exited 0 and the shell printed FD_DONE. Windows section, BusyBox, USB enumeration and live USB replacement passed. Host tests 919 passed, 2 ignored. Earlier feature-build tests were not repeated.
## WOW64 removable storage

99918589fe936de423d3591a314097c9 QEMU FAT16 removal passed on PE32, PE32+ and Linux ELF64. Both Windows probes checked synchronous and positional reads, error 1117, zero byte counts, status 0xc0000185 and handle close. This does not cover pending asynchronous requests, PE32 file writes or mapped files.
## WOW64 write and readback

0cefad5c85b45df1e605396669d8f39e PE32 and PE32+ wrote ABCDE, overwrote offset 2 with xy, appended F and reopened ABxyEF in the guest home directory. QEMU FAT16 removal passed on PE32, PE32+ and Linux ELF64. Both Windows probes checked synchronous and positional reads, error 1117, zero byte counts, status 0xc0000185 and handle close. This does not cover pending asynchronous requests, writes during unplug or mapped files.

## Source audit and dispatch cleanup

0d581fd55dee3bfa24c5e1f6055099a3 - PE32, PE32+ and Linux ELF64 USB removal passed in QEMU. Unsupported NT setters and page locks require dedicated tests. See STAGE1_SOURCE_AUDIT.md.

## Mapping residency

7b89af06ad9bc77b2348a69a1d1de309 QEMU debug. PE32+ lock spanning two pages, partial unlock, repeated unlock and released address checks passed. Linux ELF64 mlock, munlock, munlockall and invalid range checks passed. PE32 file regression passed. Host tests 919 passed, 2 ignored. No forced eviction test. mlockall returns ENOSYS. NT system-wide locks unsupported. Earlier source audit is a prior snapshot.

## Anonymous Windows section views

4ed6b2b2c9e633c7d771fe5424b5b865 QEMU debug. PE32+ overlapping offsets shared writes both ways. Remap recovered contents after both views closed. Read-only view survived handle close. Double unmap rejected. NT named reopen, PE32 and Linux ELF64 file regressions passed. File-backed write sharing, cross-process views, copy-on-write and concurrent teardown remain open.

## Process-local named mappings

be08936cf6efb47d08fb7817d94e56a8 QEMU debug. PE32+ duplicate CreateFileMappingW, reopening with OpenFileMappingA after closing original handles, shared contents, write denial, VirtualProtect denial and final name removal passed. NT section reopen, WOW64 and Linux file regressions passed. Cross-process sharing, ACLs, writable shared file views and concurrent teardown remain open.

## 0.1.62 optical shutdown and page protection

Release ISO, QEMU UEFI and BIOS, Ctrl+Alt+Shift+End invokes Start shutdown. Both logged successful page cache, volume and disk flush checks and exited 0. Read-only optical ports and removed disks no longer block shutdown. Physical ACPI not tested. Debug PE32+ decommit and Linux PROT_NONE copy-in passed after a failed first Linux probe. PE32 file regression passed.

## Windows reservation and query regression

78ed184cbc89f854214d125d5ed5e9dc QEMU debug. PE32+ checked reserve, unaligned partial commit, rejection of mixed-range protection, committed PAGE_NOACCESS via current-process VirtualQueryEx, coalesced decommit and release. WOW64 and Linux ELF64 ran file regressions only for this feature. Remote process queries, full NT status and length semantics, accounting for inaccessible committed pages and concurrent release remain open. Local audit via python scripts/reactos-inventory.py --review-only yields candidates, not verified failures.

## Windows CRT dispatch, local VM and view teardown

98963431e0779c7398371b29124ced7c QEMU debug. PE32+ verified OLE32 GUID equality, dynamic CRT integer conversion, wide append, bounded copy, truncation, range errors, descriptor duplication and close, current-process Ex APIs, 64-bit NT query lengths, view protection reporting and interior NT unmap. WOW64 and Linux ELF64 file regressions passed. Removed 75 shadowing CRT names and duplicate OpenGL RTL arms. Local review indexes only recognized export patterns. Remaining constant returns require manual review. Full CRT, quota stress, remote VM, concurrency and CoreCLR remain unverified.

## Completion port lifetime

75c5d3b189f58e840468c55403c3ac93 QEMU debug. PE32+ checked queue retention after DuplicateHandle and CloseHandle, FIFO manual and overlapped read packets, 64-bit key, timeout, invalid handle and rejected reassociation. WOW64 and Linux ELF64 file regressions passed. File-handle aliases, concurrent close races, cancellation, waiter scheduling and full asynchronous delivery remain open.

## Named pipe cancellation and bound file duplication

292bdcc9de8f31c1f994933d8dfc4521 QEMU debug. PE32+ duplicated an associated file, closed original and received completion via alias. Rejected fabricated request, cancelled pending pipe connects with CancelIoEx and CancelIo and verified aborted completion. WOW64 and Linux ELF64 file regressions passed. Pre-association aliases, concurrent teardown, full cancellation and batch stress remain open.

## Open file identity and descriptor lifetime

1cb0fd075f05127d3c881b4c19b23fc2 QEMU debug. PE32+ verified association before and after duplication, independent keys for separate opens of one path, exclusive sharing through final close and CRT duplicate/close. WOW64 and Linux ELF64 file regressions passed. Concurrent I/O teardown, cross-process aliases and cancellation stress remain open.

## Scheduler-backed address waits and signaling

9a020149e3e9fe19783a3ef001cb0bf0 QEMU debug. PE32+ verified event, semaphore and mutex SignalObjectAndWait, full-width comparison, timeout and worker wake. WOW64 and Linux ELF64 file regressions passed. Wake-all, race stress, APC behavior and Linux futex conformance remain open.

## x64 virtual unwind

74a81569f4a4ed8def34301975583ab3 QEMU debug. PE32+ checked near and far XMM restores, RBX, saved register pointers, stack and instruction pointers, handler lookup and partial prologue. WOW64 and Linux ELF64 file regressions passed. Full exception dispatch, chained metadata stress, epilogues and CoreCLR remain open.

## x64 v1 epilogue unwinding

1c24222a5408d8fb966a4893092a65ec QEMU debug. PE32+ checked add rsp, R12 and RBX pops, partial epilogue, invalid suffix fallback and prior unwind tests. WOW64 and Linux ELF64 file regressions passed. LEA, tail transfers and immediate cleanup need further testing. Full exception dispatch and CoreCLR remain open.

## Targeted x64 control transfer

376073aa4dee9db8a4dd26f7fe352aa9 QEMU debug. PE32+ MASM nested frame verified RtlUnwind and RtlUnwindEx target transfer, RAX, RBX, stack pointer and extended context. WOW64 and Linux ELF64 file regressions passed. Language cleanup handlers and exit unwinds remain unsupported. Full exception dispatch and CoreCLR remain open.

## DLL identity and ordinal binding

ad00d32441c0df7a9a4759f22f887899 QEMU debug. PE32+ verified OLE Automation ordinal BSTR allocation, length and release, common controls ordinal equivalence, unknown ordinal rejection, separate Direct3D module identities and unsupported device creation. WOW64 and Linux ELF64 file regressions passed. Forwarder stress, D3D9 and D3D12 device implementations and CoreCLR remain open.

## Registry replacement and reload

5296241ceeca6222928d9c7f4c0bbd01 QEMU debug. Two PE32+ launches verified write, invalid and oversized input rejection, flush, case-insensitive DWORD reload, nonempty key deletion denial and leaf deletion. WOW64 and Linux ELF64 file regressions passed. Physical reboot durability, disk failure injection, concurrent contention and user isolation remain open.

## Registry cold boot and typed reads

d2179341cad65d938176a0469130f3c9 QEMU debug. PE32+ wrote and flushed a DWORD and multi-string on a disposable HKFS2 disk. Separate boot restored the values, checked ANSI data, UTF16 size, type rejection, short buffers and zero-on-failure. Windows, WOW64 and Linux ELF64 file regressions passed. Physical power loss, code pages, concurrent access and isolation remain open.

## CRT position and runtime activation

8245aa3f1b9a0adbeba79ba5f59e3b50 QEMU debug. PE32+ saved and restored a buffered file position after EOF and rejected a negative position without moving the cursor. WOW64 and Linux file regressions passed. Dynamic TLS callbacks no longer consume a BOOL return. Microsoft .NET 8.0.34 host discovery succeeded. Activation advanced from empty runtimeconfig to exit 1114 and then CRT terminate (return address 0x14000bd92, exit 3). Managed output missing. Review scan flagged 106 placeholder candidates, 271 constant returns and 320 success cases. These require individual verification.

## Exception message ownership

edccfe304316338a51c991c6196e808e QEMU debug. PE32+ verified owned and borrowed message copy, destruction and distinct exception record/context slots on one thread. Cross-thread isolation needs a separate probe. WOW64 and Linux file regressions passed. Microsoft .NET 8.0.34 discovery passed. Activation failed with C++ exception 0xe06d7363 at return address 0x1000003399f7 then terminate and exit 3. Investigate throw origin and implement x64 frame handler search before unhandled filtering.

## x64 exception frame search

263d55a3dc5533fb0ac2b473edcdec7a QEMU debug. PE32+ verified nested frame handler search and continuation after RaiseException. WOW64 and Linux file regressions passed. Microsoft .NET 8.0.34 activation raised 0xe06d7363 at return RVA 0x1659f7 consistent with coreclr.dll. Ten frame callbacks ran before terminate (exit 3). The CRT C and C++ frame handlers still always continue search. No managed output. Search is bounded to 128 frames and does not implement collided unwind or context edits.

## x64 C exception scopes

954d1a67b8a29119d29d31b420dd93a1 QEMU debug. PE32+ verified same-frame constant and compiled positive filters for RaiseException. WOW64 and Linux file regressions passed. Microsoft .NET 8.0.34 activation failed with EEMessageException pointer and exit 3. Outer catches, multiple matching filters, finally cleanup and C++ EH remain open.

## x64 filter continuation

aff3af7b9ff046a13bdfe307735e7ca4 QEMU debug. PE32+ verified two rejecting filters followed by an accepting filter and a separate continue-execution filter. WOW64 and Linux file regressions passed. Microsoft .NET 8.0.34 activation still fails with EEMessageException pointer and exit 3. Outer frame cleanup and C++ EH remain open. Local audit found no repeated keys among 1594 scanned entries. 699 candidate lines require review.

## Shared view and environment regression

686bf5993703ba8542a5b5d25c5dddcd QEMU debug. PE32+ verified 65 MiB SEC_COMMIT shared view lifetime and sorted Unicode environment. WOW64 and Linux file regressions passed. Anonymous views use the existing 16 GiB VM ceiling. Eager file copies retain the 64 MiB limit. DOTNET_EnableWriteXorExecute=1 is a Windows environment default. Microsoft .NET 8.0.34 still requested VirtualProtect(224, PAGE_EXECUTE_READWRITE), denied under W^X, followed by EEMessageException and exit 3.

## NT mapping output validation

3a4dcc5a8253c49da5da858efcc4df3f QEMU debug. PE32+ verified read-only size rejection and successful retry at the same address. Late write rollback not race-tested. Shared sorted environment builder. WOW64 and Linux file regressions passed. Microsoft .NET 8.0.34 found DOTNET_EnableWriteXorExecute but still requested VirtualProtect(224, PAGE_EXECUTE_READWRITE), denied under W^X, followed by EEMessageException and exit 3.

## Reserved sections and JIT views

cd1edb8310ddc5866fcb22d8ee6547df QEMU debug. PE32+ verified offset commit visibility and persistence, independent RX and RW mappings and execution after writer unmap. Permissions apply per virtual mapping. Aliases can modify executable backing. 0x26 reserved JIT views are restricted to RX. WOW64 and Linux file regressions passed. Event flags and duplication passed for default descriptors. Child process inheritance not verified. Microsoft .NET 8.0.34 passed the original mapping and event throw sites, but raised HRException at return RVA 0x1de478 and exited 3 without managed output.

## Suspended worker startup

276cabe2988f5556fa6bdd6a809037e7 QEMU debug. PE32+ verified nested suspension before first dispatch, final resume, wait and stale handle rejection. Suspending already running workers is unsupported. WOW64 and Linux file regressions passed. .NET 8.0.34 activation advanced to EEMessageException at return RVA 0x420f1 then terminate. Timeout without managed output or final shell marker.

## Thread aliases, sparse reservations and executable file views

8dbcabab3f55b323efebaa00f34ab204 QEMU debug. PE32+ verified primary and worker thread duplicates, 256 GiB sparse reservation with both end pages committed, read/execute file view contents and write denial. The 16 GiB single commit ceiling and 64 MiB eager file view limit remain. WOW64 and Linux file regressions passed. Microsoft .NET 8.0.34 discovery passed. Activation timed out at 100s. At 230s the host returned to the shell after a failed 4 KiB commit, Exception pointer and terminate with exit 3. Managed marker absent. Causality unverified.
