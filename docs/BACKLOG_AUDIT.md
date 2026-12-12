# HKOS Backlog Implementation Audit

- Total active tickets: **291**
- Verified (virtual/host): **4**
- Partial / existing implementation in repo: **88** (of which **63** in Lanes 03–15 were newly moved from `not_reconciled` to `partial` based on verified repo source/test references)
- Open / not yet implemented (`not_reconciled`): **203**

## Tickets with existing implementation in repo (Lanes 03–15)

| ID | Lane | Title | Matched repo files |
|---|---|---|---|
| 028 | 03 | CORE-01 Scheduler and IPC | `ipc.rs`, `process.rs`, `sched.rs`, `sync.rs` |
| 029 | 03 | CORE-02 Memory and GC | Release2 audit (`I`/`P`/`E`) |
| 030 | 03 | CORE-03 Interrupts and ACPI | `acpi.rs`, `aml.rs` |
| 034 | 03 | G02-D | `kernel/src/process.rs`, `kernel/src/syscall.rs` |
| 041 | 03 | G03-F | `kernel/src/mm/vmm.rs` |
| 047 | 04 | FS-01 HKFS2 (1.0 P0) | `fs/persist.rs`, `pure/hkfs2.rs` |
| 050 | 04 | FS-10 Disk management (1.0 P0) | Release2 audit (`I`/`P`/`E`) |
| 051 | 04 | FS-11 Persistence (1.0 P0) | `persist.rs` |
| 055 | 04 | VB-04 Disk | `disk_safety.rs`, `fs/persist.rs` |
| 056 | 05 | G06-D | `kernel/src/pure/net.rs`, `kernel/src/tcp.rs` |
| 057 | 05 | G06-E | `kernel/src/tcp.rs` |
| 058 | 05 | G07-D | `kernel/src/random.rs`, `kernel/src/syscall.rs` |
| 059 | 05 | CORE-04 Security | `SECURITY.md`, `audit.rs`, `process.rs`, `pure/authorization.rs` |
| 060 | 05 | CORE-05 Account isolation | `STATUS.md`, `pure/login.rs`, `ui/login.rs` |
| 064 | 06 | DRV-02 Virtual graphics | `display.rs`, `virtio_gpu.rs` |
| 065 | 06 | DRV-03 Storage controllers | `ahci.rs`, `block.rs`, `nvme.rs`, `xhci.rs` |
| 066 | 06 | DRV-04 Audio | Release2 audit (`I`/`P`/`E`) |
| 067 | 06 | DRV-06 Device Manager | Release2 audit (`I`/`P`/`E`) |
| 073 | 06 | G05-F | `kernel/src/pure/gpu.rs` |
| 079 | 06 | UI-05 Display and accessibility | `drivers/display.rs`, `pure/typography.rs`, `ui/fb.rs` |
| 080 | 06 | VB-01 Graphics | `drivers/display.rs` |
| 081 | 06 | VB-03 Audio | `ui/sound.rs` |
| 082 | 06 | VB-05 USB | `drivers/xhci.rs` |
| 083 | 07 | CORE-07 Updates | `pure/update.rs`, `updater.rs` |
| 084 | 07 | CORE-08 Installer | `fs/persist.rs` |
| 090 | 08 | NEW-EXP-01 Multi-selection and batch copy | `kernel/src/ui/desktop.rs` |
| 118 | 08 | UI-01 Desktop shell | `appearance.rs`, `pure/workspaces.rs`, `theme.rs`, `ui/desktop.rs` |
| 119 | 08 | UI-02 File Explorer | Release2 audit (`I`/`P`/`E`) |
| 120 | 08 | UI-03 Process Manager | `pure/taskmgr.rs`, `ui/desktop.rs` |
| 121 | 08 | UI-04 Terminal and input | `console.rs`, `drivers/ps2.rs`, `linux_tty.rs`, `pure/keymap.rs` |
| 122 | 08 | VB-06 Desktop/login | `ui/desktop.rs`, `ui/login.rs` |
| 123 | 09 | CORE-06 Services and recovery | `panic.rs`, `process.rs`, `updater.rs` |
| 134 | 09 | NET-01 Wired networking | `linux_net.rs`, `net.rs`, `tcp.rs` |
| 135 | 09 | NET-02 Settings and tray | `pure/netcfg.rs`, `ui/desktop.rs` |
| 136 | 09 | PKG-01 Debian packages | `pure/debpkg.rs`, `ui/programs.rs`, `user/src/bin/hk.rs` |
| 137 | 09 | PKG-02 Native packages | `pure/hkpkg.rs` |
| 138 | 09 | VB-02 Network | `drivers/pcnet.rs`, `nic.rs` |
| 140 | 10 | COMP-01 HKCompat (1.0 P1) | `tools/compatibility/QUALIFICATION.md` |
| 157 | 10 | LIN-01 ELF64 (1.0 P0) | `linux.rs`, `pure/linux_abi.rs` |
| 164 | 10 | UI-06 Browser | Release2 audit (`I`/`P`/`E`) |
| 165 | 10 | UI-07 Daily applications | Release2 audit (`I`/`P`/`E`) |
| 166 | 10 | WIN-01 PE32+ (1.0 P0) | `pure/pe.rs`, `windows.rs` |
| 167 | 10 | WIN-02 PE32 (1.0 P0) | `windows32.rs` |
| 168 | 10 | WIN-03 NT ABI (1.0 P0) | Release2 audit (`I`/`P`/`E`) |
| 169 | 10 | WIN-04 Core exports (1.0 P0) | `windows_exports.rs` |
| 170 | 10 | WIN-05 GUI/CRT (1.0 P0) | `pure/win32_gui.rs`, `win_crt.rs`, `win_user.rs` |
| 171 | 11 | CORE-09 Performance | `BENCHMARKS.md`, `pure/damage.rs`, `sched.rs`, `ui/fb.rs` |
| 172 | 11 | CORE-10 Legal release | `LICENSES.md` |
| 182 | 11 | G26-D | `scripts/package.ps1` |
| 201 | 12 | FS-02 FAT12/16 (2.0 P1) | `fat32w.rs` |
| 202 | 12 | FS-03 FAT32 (1.0 P1) | `fat32w.rs` |
| 203 | 12 | FS-04 exFAT (2.0 P1) | `foreignfs.rs` |
| 204 | 12 | FS-05 NTFS (2.0 P0) | Release2 audit (`I`/`P`/`E`) |
| 205 | 12 | FS-06 ext4 (2.0 P0) | Release2 audit (`I`/`P`/`E`) |
| 206 | 12 | FS-07 Btrfs (3.0 P1) | Release2 audit (`I`/`P`/`E`) |
| 207 | 12 | FS-08 XFS (3.0 P1) | Release2 audit (`I`/`P`/`E`) |
| 234 | 13 | GAME-02 Input/audio | Release2 audit (`I`/`P`/`E`) |
| 237 | 13 | LIN-02 ELF32 (2.0 P0) | `linux_abi.rs` |
| 238 | 13 | LIN-03 GUI (2.0 P0) | `ui/linux_apps.rs` |
| 248 | 13 | WIN-07 .NET (2.0 P0) | Release2 audit (`I`/`P`/`E`) |
| 249 | 14 | ACE-01 Compute orchestration (P1) | Release2 audit (`I`/`P`/`E`) |
| 250 | 14 | ACE-02 Adaptive performance (P1) | `sched.rs` |
| 252 | 14 | DEV-01 Native SDK (P1) | Release2 audit (`I`/`P`/`E`) |
