#!/usr/bin/env python3
"""Generate the 14-slide HashKineticOS YouTube Presentation (.pptx) using pure Python stdlib."""
import os
import zipfile
from xml.sax.saxutils import escape

OUT_PATH = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "docs", "HashKineticOS-YouTube-Presentation.pptx")

# 16:9 Widescreen in EMUs (13.333 in x 7.5 in)
SW, SH = 12192000, 6858000

SLIDES = [
    ("HashKineticOS (HKOS2)", "The Independent Rust Operating System", [
        "Built from scratch in Rust — no Linux kernel, no Windows NT, no BSD",
        "Native Windows & Linux apps side-by-side without Wine or VMs",
        "Kinetic Glass UI with adaptive speed for old and new PCs",
        "100% free core OS, zero ads, zero telemetry — https://hashkinetic.com",
    ], "Slide 1/14 — Intro: Welcome to HashKineticOS (HKOS2)."),
    ("Creator Story: Marco PASCALINI", "Solo Developer Engineering Through Daily Dialysis", [
        "Independent solo-built operating system crafted line-by-line in Rust",
        "Developed every day alongside daily dialysis treatments with relentless focus",
        "Mission: give everyone a fast, private, ad-free OS that respects hardware",
        "Website: https://hashkinetic.com  |  Support: PayPal marco@pascalini.com",
    ], "Slide 2/14 — Human story behind HashKineticOS."),
    ("Simple Overview: Why HashKineticOS?", "Fast, Free, No Ads — Works on Old & New PCs", [
        "Boots in seconds on both modern NVMe workstations and older 64-bit PCs",
        "Zero forced accounts, zero ads, zero background telemetry or bloatware",
        "Familiar desktop workflow with taskbar, Start menu, and Recycle Bin",
        "Safe dual-boot installer preserves existing Windows/Linux partitions",
    ], "Slide 3/14 — Everyday benefits for regular users."),
    ("Native Windows & Linux Apps Side-by-Side", "No Wine, No Virtual Machine, No Dual-Boot Hassle", [
        "Run Windows .exe/.dll (PE32/PE32+) and Linux ELF32/64 binaries natively",
        "Direct in-kernel ABI translation eliminates VM memory and CPU overhead",
        "Unified clipboard, file picker, and window manager across all apps",
        "Install once and launch seamlessly from the desktop or Smart Hub",
    ], "Slide 4/14 — Native cross-ecosystem app execution."),
    ("Universal Storage", "HKFS2 + Every Major Filesystem Out of the Box", [
        "Native HKFS2 journaled filesystem with crash-safe metadata and quotas",
        "Read and access FAT12/16/32, exFAT, NTFS, ext2/3/4, Btrfs, XFS",
        "Apple HFS+ / APFS and optical ISO 9660 / UDF support built in",
        "Drive letters (C:, D:, X:) keyed by partition identity, never disk order",
    ], "Slide 5/14 — Universal storage without data-loss surprises."),
    ("Kinetic Glass UI & Smart Hub", "7 Themes, Super+Space Smart Hub & Adaptive Speed", [
        "Integer-based Kinetic Glass blur with 7 curated dark & light themes",
        "Press Super+Space for instant Smart Hub: apps, files, and commands",
        "Adaptive Speed automatically scales effects for low-end or high-Hz GPUs",
        "Respects Reduced Motion and high-contrast accessibility preferences",
    ], "Slide 6/14 — Fluid desktop experience tailored to your hardware."),
    ("Everyday Offline-Ready Apps & Music", "Productive Immediately Without Internet", [
        "Pre-bundled OSI-licensed offline suite: Office, VLC, PDF, image & archive tools",
        "Built-in minimizable YouTube Music Player right in the desktop chrome",
        "Offline-first design: core productivity never locks behind cloud logins",
        "One-click Add/Remove Programs backed by hash-verified hk packages",
    ], "Slide 7/14 — Ready for work and media from minute one."),
    ("Built for Developers", "Full Toolchain & Multi-Shell Environment", [
        "First-class support for VS Code, Android Studio, Git, and Clang/GCC",
        "Native toolchains for Rust/Cargo, Python 3, Node.js, Go, .NET, OpenJDK",
        "Unified terminal supporting Linux bash, PowerShell, and DOS shell syntax",
        "Fast local builds with NUMA-aware frame allocation and low-latency I/O",
    ], "Slide 8/14 — Developer workstation out of the box."),
    ("Tech Deep-Dive: Independent Rust Kernel", "no_std SMP/NUMA Kernel & Strict Isolation", [
        "Pure no_std + alloc Rust kernel with soft-float isolation and eager FPU switch",
        "NUMA-aware BuddyCore frame allocator over ACPI SRAT memory ranges",
        "Per-process inherited priority floors, owner-charged quotas, and RBAC",
        "Unified BootInfo v2 handoff from both UEFI and Legacy BIOS loaders",
    ], "Slide 9/14 — Core kernel architecture."),
    ("Tech Deep-Dive: Compatibility & Graphics", "642 Win32 Exports, Wayland/X11, DirectX/Vulkan/CUDA", [
        "PE32/PE32+ loader with 642 Win32 API exports + ELF32/64 dynamic linker",
        "Native Wayland compositor and X11 compatibility bridge in one display stack",
        "DirectX, Vulkan, and CUDA translation layers for gaming & compute workloads",
        "Software-verified RustCrypto primitives with KAT self-tests at boot",
    ], "Slide 10/14 — Binary compatibility and graphics stack."),
    ("Tech Deep-Dive: Security, Drivers & Updates", "Auto-Drivers & Signed A/B Atomic Updates", [
        "Automatic hardware detection: nouveau, iwlwifi, r8169, xHCI USB 3/UAS",
        "Argon2id login authentication with strict entropy checks before sign-in",
        "Cryptographically signed A/B system updates with instant rollback",
        "Clean ACPI shutdown refuses power-off unless page cache & HKFS2 flush",
    ], "Slide 11/14 — Security, hardware support, and reliability."),
    ("Ecosystem: Software Home & Editions", "90/10 Developer Split, HKOS Pro & Business Builds", [
        "Software Home marketplace: 90% revenue to developers, only 10% platform fee",
        "Core HashKineticOS is forever free; optional HKOS Pro & AI Pass",
        "Dedicated Business & Kiosk builds with locked-down profiles and MDM",
        "Transparent package review with hash-bound dependency verification",
    ], "Slide 12/14 — Sustainable, developer-friendly ecosystem."),
    ("Verified Quality & Try in 30 Seconds", "654+ Unit Tests & 41/41 Release Gate Passed", [
        "654+ automated kernel & pure-logic unit tests plus host runtime regressions",
        "41/41 release-gate checks covering storage safety, syscalls, and QEMU boot",
        "Boot a Live USB or QEMU image in 30 seconds without touching your disk",
        "Open status tracking and reproducible builds from source",
    ], "Slide 13/14 — Proven engineering quality."),
    ("Join & Support HashKineticOS", "Download, Follow & Support Independent OS Engineering", [
        "Website & Downloads:  https://hashkinetic.com",
        "YouTube / Social:     @quantum-alchemy",
        "PayPal Support:       marco@pascalini.com",
        "Bitcoin (BTC):        bc1qervn7xvnqsjrspy4m06jlad4626vckd4n3wcl5",
    ], "Slide 14/14 — Thank you for watching! Subscribe & try HKOS2 today."),
]

CONTENT_TYPES = """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/>
  <Override PartName="/ppt/slideMasters/slideMaster1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml"/>
  <Override PartName="/ppt/slideLayouts/slideLayout1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml"/>
  <Override PartName="/ppt/theme/theme1.xml" ContentType="application/vnd.openxmlformats-officedocument.theme+xml"/>
  {slides}
</Types>"""

ROOT_RELS = """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/>
</Relationships>"""

THEME_XML = """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="KineticGlass">
  <a:themeElements>
    <a:clrScheme name="KineticGlass">
      <a:dk1><a:srgbClr val="0B1220"/></a:dk1><a:lt1><a:srgbClr val="F1F5F9"/></a:lt1>
      <a:dk2><a:srgbClr val="1E293B"/></a:dk2><a:lt2><a:srgbClr val="94A3B8"/></a:lt2>
      <a:accent1><a:srgbClr val="38BDF8"/></a:accent1><a:accent2><a:srgbClr val="0EA5E9"/></a:accent2>
      <a:accent3><a:srgbClr val="818CF8"/></a:accent3><a:accent4><a:srgbClr val="34D399"/></a:accent4>
      <a:accent5><a:srgbClr val="F472B6"/></a:accent5><a:accent6><a:srgbClr val="FBBF24"/></a:accent6>
      <a:hlink><a:srgbClr val="38BDF8"/></a:hlink><a:folHlink><a:srgbClr val="818CF8"/></a:folHlink>
    </a:clrScheme>
    <a:fontScheme name="KineticGlass">
      <a:majorFont><a:latin typeface="Segoe UI"/><a:ea typeface=""/><a:cs typeface=""/></a:majorFont>
      <a:minorFont><a:latin typeface="Segoe UI"/><a:ea typeface=""/><a:cs typeface=""/></a:minorFont>
    </a:fontScheme>
    <a:fmtScheme name="KineticGlass">
      <a:fillStyleLst><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:fillStyleLst>
      <a:lnStyleLst><a:ln w="9525"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln><a:ln w="9525"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln><a:ln w="9525"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln></a:lnStyleLst>
      <a:effectStyleLst><a:effectStyle><a:effectLst/></a:effectStyle><a:effectStyle><a:effectLst/></a:effectStyle><a:effectStyle><a:effectLst/></a:effectStyle></a:effectStyleLst>
      <a:bgFillStyleLst><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:bgFillStyleLst>
    </a:fmtScheme>
  </a:themeElements>
</a:theme>"""

SLIDE_MASTER = """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldMaster xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld><p:bg><p:bgPr><a:solidFill><a:srgbClr val="0B1220"/></a:solidFill><a:effectLst/></p:bgPr></p:bg>
    <p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/></p:spTree>
  </p:cSld>
  <p:clrMap bg1="dk1" tx1="lt1" bg2="dk2" tx2="lt2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/>
  <p:sldLayoutIdLst><p:sldLayoutId id="2147483649" r:id="rId1"/></p:sldLayoutIdLst>
</p:sldMaster>"""

SLIDE_MASTER_RELS = """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" Target="../slideLayouts/slideLayout1.xml"/>
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme" Target="../theme/theme1.xml"/>
</Relationships>"""

SLIDE_LAYOUT = """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldLayout xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" type="blank">
  <p:cSld name="Blank"><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/></p:spTree></p:cSld>
</p:sldLayout>"""

SLIDE_LAYOUT_RELS = """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="../slideMasters/slideMaster1.xml"/>
</Relationships>"""

SLIDE_RELS = """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" Target="../slideLayouts/slideLayout1.xml"/>
</Relationships>"""


def rect_xml(sp_id, name, x, y, cx, cy, fill_hex):
    return (
        f'<p:sp><p:nvSpPr><p:cNvPr id="{sp_id}" name="{name}"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>'
        f'<p:spPr><a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm>'
        f'<a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="{fill_hex}"/></a:solidFill>'
        f'<a:ln><a:noFill/></a:ln></p:spPr></p:sp>'
    )


def text_xml(sp_id, name, x, y, cx, cy, paragraphs):
    p_xml = []
    for text, size_pt, color_hex, bold, spc_after in paragraphs:
        b = ' b="1"' if bold else ""
        p_xml.append(
            f'<a:p><a:pPr><a:spcAft><a:spcPts val="{spc_after}"/></a:spcAft></a:pPr>'
            f'<a:r><a:rPr lang="en-US" sz="{size_pt * 100}"{b} dirty="0">'
            f'<a:solidFill><a:srgbClr val="{color_hex}"/></a:solidFill>'
            f'<a:latin typeface="Segoe UI"/></a:rPr><a:t>{escape(text)}</a:t></a:r></a:p>'
        )
    return (
        f'<p:sp><p:nvSpPr><p:cNvPr id="{sp_id}" name="{name}"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr>'
        f'<p:spPr><a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm>'
        f'<a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:noFill/></p:spPr>'
        f'<p:txBody><a:bodyPr wrap="square"/><a:lstStyle/>{"".join(p_xml)}</p:txBody></p:sp>'
    )


def build_slide(idx, title, subtitle, bullets, footer):
    shapes = [
        rect_xml(2, "TopAccent", 0, 0, SW, 75000, "38BDF8"),
        rect_xml(3, "GlassCard", 640000, 1850000, SW - 1280000, 4150000, "111C33"),
        text_xml(4, "Header", 685800, 320000, SW - 1371600, 1400000, [
            (title, 34, "38BDF8", True, 600),
            (subtitle, 19, "94A3B8", False, 0),
        ]),
        text_xml(5, "Body", 900000, 2100000, SW - 1800000, 3700000, [
            (f"▸  {b}", 21, "F1F5F9", False, 1600) for b in bullets
        ]),
        text_xml(6, "Footer", 685800, 6250000, SW - 1371600, 420000, [
            (f"{footer}   |   HashKineticOS (HKOS2) — https://hashkinetic.com", 12, "94A3B8", False, 0),
        ]),
    ]
    return (
        '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
        '<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" '
        'xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" '
        'xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">'
        '<p:cSld><p:bg><p:bgPr><a:solidFill><a:srgbClr val="0B1220"/></a:solidFill><a:effectLst/></p:bgPr></p:bg>'
        '<p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>'
        f'{"".join(shapes)}</p:spTree></p:cSld></p:sld>'
    )


def main():
    os.makedirs(os.path.dirname(OUT_PATH), exist_ok=True)
    n = len(SLIDES)
    ct_slides = "\n  ".join(
        f'<Override PartName="/ppt/slides/slide{i}.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>'
        for i in range(1, n + 1)
    )
    pres_rels = "\n  ".join(
        ['<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="slideMasters/slideMaster1.xml"/>']
        + [f'<Relationship Id="rId{i + 1}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide{i}.xml"/>' for i in range(1, n + 1)]
    )
    sld_ids = "".join(f'<p:sldId id="{255 + i}" r:id="rId{i + 1}"/>' for i in range(1, n + 1))
    pres_xml = (
        '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
        '<p:presentation xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" '
        'xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" '
        'xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">'
        '<p:sldMasterIdLst><p:sldMasterId id="2147483648" r:id="rId1"/></p:sldMasterIdLst>'
        f'<p:sldIdLst>{sld_ids}</p:sldIdLst>'
        f'<p:sldSz cx="{SW}" cy="{SH}" type="screen16x9"/><p:notesSz cx="6858000" cy="9144000"/></p:presentation>'
    )
    with zipfile.ZipFile(OUT_PATH, "w", zipfile.ZIP_DEFLATED) as zf:
        zf.writestr("[Content_Types].xml", CONTENT_TYPES.format(slides=ct_slides))
        zf.writestr("_rels/.rels", ROOT_RELS)
        zf.writestr("ppt/presentation.xml", pres_xml)
        zf.writestr("ppt/_rels/presentation.xml.rels", f'<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{pres_rels}</Relationships>')
        zf.writestr("ppt/theme/theme1.xml", THEME_XML)
        zf.writestr("ppt/slideMasters/slideMaster1.xml", SLIDE_MASTER)
        zf.writestr("ppt/slideMasters/_rels/slideMaster1.xml.rels", SLIDE_MASTER_RELS)
        zf.writestr("ppt/slideLayouts/slideLayout1.xml", SLIDE_LAYOUT)
        zf.writestr("ppt/slideLayouts/_rels/slideLayout1.xml.rels", SLIDE_LAYOUT_RELS)
        for i, (title, sub, bullets, footer) in enumerate(SLIDES, 1):
            zf.writestr(f"ppt/slides/slide{i}.xml", build_slide(i, title, sub, bullets, footer))
            zf.writestr(f"ppt/slides/_rels/slide{i}.xml.rels", SLIDE_RELS)
    print(f"Generated {OUT_PATH} ({os.path.getsize(OUT_PATH)} bytes, {n} slides)")


if __name__ == "__main__":
    main()
