# HashKineticOS — 60-Second Viral Demo Script

**Target Channels:**
- YouTube Shorts / Main: `@quantum-alchemy` (`https://www.youtube.com/@quantum-alchemy`)
- Hacker News (`Show HN: HashKineticOS – A Rust OS with Kinetic Glass UI & Power-Safe FS`)
- Reddit (`r/rust`, `r/osdev`, `r/pcmasterrace`)

**Goal:** Show real, unedited boot-to-desktop speed, visual polish, data safety, and the human story in 60 seconds flat — ending with a zero-friction call to action (`https://hashkinetic.com`).

---

## Shot-by-Shot Breakdown (0:00 – 0:60)

| Time | Visual (Screen / Camera) | Voiceover / On-Screen Captions | Audio / Pacing |
| :--- | :--- | :--- | :--- |
| **0:00 – 0:05** | **Cold open:** Black screen → instant UEFI/BIOS boot animation → smooth handoff straight into the **Kinetic Glass** desktop. Timer overlay ticks in the corner. | *"What if an operating system booted in seconds, had zero telemetry, and was written from scratch in Rust?"* | Crisp kinetic boot chime (from HKOS sound motif) + subtle synth pulse. |
| **0:05 – 0:15** | **Desktop Tour:** Cursor glides across frosted Kinetic Glass windows, opens terminal + file manager + system monitor showing low RAM & CPU usage. | *"Meet HashKineticOS. No Linux kernel. No Windows bloat. A custom Rust kernel, custom journaled filesystem, and a silky Kinetic Glass UI."* | Fast, clean cuts every 2–3 seconds. |
| **0:15 – 0:26** | **Data Safety Proof:** Split-screen showing HKFS2 write + hard power-off / reboot recovery, and the Safe Dual-Boot Installer scanning a blank partition before touching disk. | *"Most hobby OSes corrupt your disk on a crash. HKOS uses power-safe HKFS2 journaling and full zero-byte disk verification so it never wipes your existing OS."* | Punchy sound effect on recovery checkmarks. |
| **0:26 – 0:37** | **Software Home & SDK:** Open Software Home, search and install a package via `hk`, flash quick overlay of `.hk`, `.deb`, `.exe`, `.msi` + **"90/10 Developer Split"**. | *"Install apps from Software Home with cryptographic verification — and if you're a developer, you keep 90% of every sale."* | Upbeat tempo lift. |
| **0:37 – 0:48** | **The Human Story:** Brief, authentic B-roll or portrait card of Marco PASCALINI coding, subtle text overlay: *Solo Dev • Built During Daily Dialysis*. | *"I'm Marco Pascalini. I built this entire OS solo while going through daily dialysis — because computing should be fast, safe, and yours again."* | Music drops to warm, minimal piano/pad so the voice stands out. |
| **0:48 – 0:60** | **3-Button CTA:** Screen recording of `https://hashkinetic.com` showing the 3 download buttons: **Try in a Window (.zip)**, **Live USB / ISO**, **Safe Dual-Boot**. | *"HKOS Core is free forever. Try it in a Windows window in 10 seconds at hashkinetic.com — link in the description."* | Clean resolve + end card with URL & `@quantum-alchemy`. |

---

## Platform-Specific Post Hooks

### YouTube (`@quantum-alchemy`)
- **Title:** `I Built a Rust Operating System Solo (While on Daily Dialysis) — 60s Demo`
- **Pinned Comment:** `Try HashKineticOS in a Windows window (no install needed) or flash a Live USB: https://hashkinetic.com — Free forever.`

### Hacker News (`Show HN`)
- **Title:** `Show HN: HashKineticOS – A from-scratch Rust OS with Kinetic Glass UI and HKFS2`
- **First Comment:** Share the technical stack (Rust kernel, UEFI + Legacy BIOS BootInfo v2, HKFS2 journaled storage, Argon2id login, `hk` backtracking package resolver) and link `https://hashkinetic.com` + `sdk.html`.

### Reddit (`r/rust`, `r/osdev`, `r/pcmasterrace`)
- **`r/rust`:** Focus on `no_std` Rust kernel, software RustCrypto KATs, NUMA-aware buddy allocator, and host-tested pure modules.
- **`r/osdev`:** Highlight unified UEFI + Legacy BIOS boot path, xHCI USB + UAS, and safe GPT dual-boot installer.
- **`r/pcmasterrace`:** Lead with the 60s video, zero-telemetry desktop, and the "Try in a Window (Windows .zip)" zero-risk download.
