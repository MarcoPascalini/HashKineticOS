# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
# End-to-end QEMU compatibility test: boots HKOS2 and executes real Win64 PE32+,
# Win32 PE32 (WOW64), and Linux ELF64 binaries from a FAT32 test disk.
param([int]$TimeoutSeconds = 120, [int]$Cpus = 4, [string]$Profile = 'debug', [switch]$NoBuild, [string]$Gui32 = "", [string]$Wayland = "")
. (Join-Path $PSScriptRoot 'scripts\hkos.ps1')
if (!$NoBuild) { Build-Hkos $Profile }

$disk = Join-Path $script:Root 'build\compat-e2e-disk.img'
$py = @'
import struct, sys

def build_elf64():
    msg = b"HKOS_COMPAT_E2E_LIN64_OK\n"
    base = 0x400000
    entry_off = 0x78
    # Assemble code: sys_write(1, msg, len) + sys_exit_group(0)
    # Placeholders for lea rsi, [rip + disp32]
    code_prefix = bytes([
        0xb8, 0x01, 0x00, 0x00, 0x00,       # mov eax, 1
        0xbf, 0x01, 0x00, 0x00, 0x00,       # mov edi, 1
        0x48, 0x8d, 0x35                    # lea rsi, [rip + disp32]
    ])
    code_suffix = (
        bytes([0xba]) + struct.pack("<I", len(msg)) +
        bytes([
            0x0f, 0x05,                     # syscall
            0xb8, 0xe7, 0x00, 0x00, 0x00,   # mov eax, 231 (exit_group)
            0x31, 0xff,                     # xor edi, edi
            0x0f, 0x05                      # syscall
        ])
    )
    disp32 = len(code_suffix)
    code = code_prefix + struct.pack("<i", disp32) + code_suffix + msg
    total_len = entry_off + len(code)

    e_ident = b"\x7fELF" + bytes([2, 1, 1, 3]) + bytes(8)  # ELF64, LE, v1, ELFOSABI_LINUX=3
    ehdr = struct.pack("<16sHHIQQQIHHHHHH",
        e_ident, 2, 62, 1, base + entry_off, 64, 0, 0, 64, 56, 1, 64, 0, 0)
    phdr = struct.pack("<IIQQQQQQ",
        1, 5, 0, base, base, total_len, total_len, 0x1000)
    return ehdr + phdr + code

def build_pe64():
    msg = b"HKOS_COMPAT_E2E_WIN64_OK\n"
    base = 0x00400000
    # .rdata at RVA 0x2000 (raw 0x600, size 0x400)
    rdata = bytearray(0x400)
    # Import descriptor 0: ILT=0x2030, Name=0x2080, IAT=0x2050
    struct.pack_into("<IIIII", rdata, 0x00, 0x2030, 0, 0, 0x2080, 0x2050)
    # ILT at 0x30, IAT at 0x50
    hints = [0x2090, 0x20A0, 0x20B0, 0]
    for i, h in enumerate(hints):
        struct.pack_into("<Q", rdata, 0x30 + i * 8, h)
        struct.pack_into("<Q", rdata, 0x50 + i * 8, h)
    rdata[0x80:0x80+13] = b"KERNEL32.dll\x00"
    rdata[0x90:0x90+15] = b"\x00\x00GetStdHandle\x00"
    rdata[0xA0:0xA0+12] = b"\x00\x00WriteFile\x00"
    rdata[0xB0:0xB0+14] = b"\x00\x00ExitProcess\x00"
    rdata[0xC0:0xC0+len(msg)] = msg

    # .text at RVA 0x1000 (raw 0x400, size 0x200)
    text = bytearray(0x200)
    pos = 0
    def emit(b):
        nonlocal pos
        text[pos:pos+len(b)] = b
        pos += len(b)
    def rip_disp(target_rva, instr_len):
        next_rva = 0x1000 + pos + instr_len
        return struct.pack("<i", target_rva - next_rva)

    emit(b"\x48\x83\xec\x38")                                   # sub rsp, 0x38
    emit(b"\xb9\xf5\xff\xff\xff")                               # mov ecx, -11 (STD_OUTPUT_HANDLE)
    emit(b"\xff\x15" + rip_disp(0x2050, 6))                     # call [GetStdHandle]
    emit(b"\x48\x89\xc1")                                       # mov rcx, rax
    emit(b"\x48\x8d\x15" + rip_disp(0x20C0, 7))                 # lea rdx, [msg]
    emit(b"\x41\xb8" + struct.pack("<I", len(msg)))             # mov r8d, len(msg)
    emit(b"\x4c\x8d\x0d" + rip_disp(0x20E0, 7))                 # lea r9, [bytes_written]
    emit(b"\x48\xc7\x44\x24\x20\x00\x00\x00\x00")               # mov qword ptr [rsp+0x20], 0
    emit(b"\xff\x15" + rip_disp(0x2058, 6))                     # call [WriteFile]
    emit(b"\x31\xc9")                                           # xor ecx, ecx
    emit(b"\xff\x15" + rip_disp(0x2060, 6))                     # call [ExitProcess]

    hdr = bytearray(0x400)
    hdr[0:2] = b"MZ"
    struct.pack_into("<I", hdr, 0x3C, 0x40)
    hdr[0x40:0x44] = b"PE\x00\x00"
    struct.pack_into("<HHIIIHH", hdr, 0x44, 0x8664, 2, 0, 0, 0, 0xF0, 0x0022)
    o = 0x58
    struct.pack_into("<HBBIIIIIQIIHHHHHHIIIIHHQQQQII", hdr, o,
        0x020B, 1, 0, 0x200, 0x400, 0, 0x1000, 0x1000,
        base, 0x1000, 0x200, 6, 1, 0, 0, 6, 1, 0, 0x3000, 0x400, 0, 3, 0,
        0x100000, 0x1000, 0x100000, 0x1000, 0, 16)
    # DataDirectory[1] = Import
    struct.pack_into("<II", hdr, o + 112 + 8, 0x2000, 40)
    # Sections
    s0 = o + 0xF0
    hdr[s0:s0+8] = b".text\x00\x00\x00"
    struct.pack_into("<IIIIIIHHI", hdr, s0 + 8, 0x200, 0x1000, 0x200, 0x400, 0, 0, 0, 0, 0x60000020)
    s1 = s0 + 40
    hdr[s1:s1+8] = b".rdata\x00\x00"
    struct.pack_into("<IIIIIIHHI", hdr, s1 + 8, 0x400, 0x2000, 0x400, 0x600, 0, 0, 0, 0, 0xC0000040)
    return bytes(hdr + text + rdata)

def build_pe32():
    msg = b"HKOS_COMPAT_E2E_WIN32_OK\n"
    base = 0x00400000
    rdata = bytearray(0x400)
    struct.pack_into("<IIIII", rdata, 0x00, 0x2030, 0, 0, 0x2050, 0x2040)
    hints = [0x2060, 0x2070, 0x2080, 0]
    for i, h in enumerate(hints):
        struct.pack_into("<I", rdata, 0x30 + i * 4, h)
        struct.pack_into("<I", rdata, 0x40 + i * 4, h)
    rdata[0x50:0x50+13] = b"KERNEL32.dll\x00"
    rdata[0x60:0x60+15] = b"\x00\x00GetStdHandle\x00"
    rdata[0x70:0x70+12] = b"\x00\x00WriteFile\x00"
    rdata[0x80:0x80+14] = b"\x00\x00ExitProcess\x00"
    rdata[0x90:0x90+len(msg)] = msg

    text = bytearray(0x200)
    code = (
        b"\x6a\xf5" +                                           # push -11
        b"\xff\x15" + struct.pack("<I", base + 0x2040) +        # call [GetStdHandle]
        b"\x6a\x00" +                                           # push 0 (lpOverlapped)
        b"\x68" + struct.pack("<I", base + 0x20B0) +            # push lpNumberOfBytesWritten
        b"\x6a" + bytes([len(msg)]) +                           # push len(msg)
        b"\x68" + struct.pack("<I", base + 0x2090) +            # push lpBuffer
        b"\x50" +                                               # push eax (hFile)
        b"\xff\x15" + struct.pack("<I", base + 0x2044) +        # call [WriteFile]
        b"\x6a\x00" +                                           # push 0
        b"\xff\x15" + struct.pack("<I", base + 0x2048)          # call [ExitProcess]
    )
    text[0:len(code)] = code

    hdr = bytearray(0x400)
    hdr[0:2] = b"MZ"
    struct.pack_into("<I", hdr, 0x3C, 0x40)
    hdr[0x40:0x44] = b"PE\x00\x00"
    struct.pack_into("<HHIIIHH", hdr, 0x44, 0x014C, 2, 0, 0, 0, 0xE0, 0x0102)
    o = 0x58
    struct.pack_into("<HBBIIIIIIIIIHHHHHHIIIIHHIIIIII", hdr, o,
        0x010B, 1, 0, 0x200, 0x400, 0, 0x1000, 0x1000, 0x2000,
        base, 0x1000, 0x200, 6, 1, 0, 0, 6, 1, 0, 0x3000, 0x400, 0, 3, 0,
        0x100000, 0x1000, 0x100000, 0x1000, 0, 16)
    struct.pack_into("<II", hdr, o + 96 + 8, 0x2000, 40)
    s0 = o + 0xE0
    hdr[s0:s0+8] = b".text\x00\x00\x00"
    struct.pack_into("<IIIIIIHHI", hdr, s0 + 8, 0x200, 0x1000, 0x200, 0x400, 0, 0, 0, 0, 0x60000020)
    s1 = s0 + 40
    hdr[s1:s1+8] = b".rdata\x00\x00"
    struct.pack_into("<IIIIIIHHI", hdr, s1 + 8, 0x400, 0x2000, 0x400, 0x600, 0, 0, 0, 0, 0xC0000040)
    return bytes(hdr + text + rdata)

def make_fat32_disk(out_path, files):
    # 36 MiB disk image: MBR at LBA 0, FAT32 partition at LBA 2048 (sectors_per_cluster=1 -> >65525 clusters)
    part_start = 2048
    total_sectors = 36 * 1024 * 2  # 36 MiB
    part_sectors = total_sectors - part_start
    reserved = 32
    num_fats = 2
    fat_sectors = 560  # covers ~71680 clusters
    data_start = reserved + num_fats * fat_sectors

    img = bytearray(total_sectors * 512)
    # MBR partition entry 0
    struct.pack_into("<BBBBBBBBII", img, 446, 0x00, 0x20, 0x21, 0x00, 0x0C, 0xFE, 0xFF, 0xFF, part_start, part_sectors)
    img[510:512] = b"\x55\xAA"

    # FAT32 VBR at part_start
    vbr_off = part_start * 512
    img[vbr_off:vbr_off+11] = b"\xEB\x58\x90MSDOS5.0"
    struct.pack_into("<HBHBHHBHHHII", img, vbr_off + 11,
        512, 1, reserved, num_fats, 0, 0, 0xF8, 0, 63, 255, part_start, part_sectors)
    struct.pack_into("<IHHIHH", img, vbr_off + 36, fat_sectors, 0, 0, 2, 1, 6)
    img[vbr_off + 64] = 0x80
    img[vbr_off + 66] = 0x29
    struct.pack_into("<I11s8s", img, vbr_off + 67, 0x12345678, b"HKOSCOMPAT ", b"FAT32   ")
    img[vbr_off + 510:vbr_off + 512] = b"\x55\xAA"

    # FSInfo at LBA part_start + 1
    fsi = vbr_off + 512
    struct.pack_into("<I", img, fsi, 0x41615252)
    struct.pack_into("<III", img, fsi + 484, 0x61417272, 0xFFFFFFFF, 0xFFFFFFFF)
    img[fsi + 510:fsi + 512] = b"\x55\xAA"

    # FAT tables
    fat_base0 = (part_start + reserved) * 512
    fat_base1 = (part_start + reserved + fat_sectors) * 512
    def set_fat(cluster, val):
        for fb in (fat_base0, fat_base1):
            struct.pack_into("<I", img, fb + cluster * 4, val)

    set_fat(0, 0x0FFFFFF8)
    set_fat(1, 0x0FFFFFFF)
    set_fat(2, 0x0FFFFFFF)  # root dir cluster 2

    root_off = (part_start + data_start) * 512
    next_cluster = 3
    for idx, (dos_name, data) in enumerate(files):
        clusters_needed = max(1, (len(data) + 511) // 512)
        first_cluster = next_cluster
        for c in range(clusters_needed):
            cur = first_cluster + c
            set_fat(cur, 0x0FFFFFFF if c + 1 == clusters_needed else cur + 1)
            cl_off = (part_start + data_start + (cur - 2)) * 512
            chunk = data[c * 512 : (c + 1) * 512]
            img[cl_off:cl_off + len(chunk)] = chunk
        next_cluster += clusters_needed

        d_off = root_off + idx * 32
        img[d_off:d_off + 11] = dos_name
        img[d_off + 11] = 0x20  # archive
        struct.pack_into("<HH", img, d_off + 20, (first_cluster >> 16) & 0xFFFF, 0)
        struct.pack_into("<HH", img, d_off + 26, first_cluster & 0xFFFF, 0)
        struct.pack_into("<I", img, d_off + 28, len(data))

    with open(out_path, "wb") as f:
        f.write(img)

files = [
    (b"WIN64   EXE", build_pe64()),
    (b"WIN32   EXE", build_pe32()),
    (b"LIN64   ELF", build_elf64()),
]
if sys.argv[2] != "-":
    with open(sys.argv[2], 'rb') as exe:
        files.append((b'GUI32   EXE', exe.read()))
if sys.argv[3] != "-":
    with open(sys.argv[3], 'rb') as exe:
        files.append((b'WAYPROBEELF', exe.read()))
make_fat32_disk(sys.argv[1], files)
'@

$pyFile = Join-Path $script:Root 'build\compat-e2e-gen.py'
New-Item -ItemType Directory -Force -Path (Split-Path -Parent $pyFile) | Out-Null
[System.IO.File]::WriteAllText($pyFile, $py, [System.Text.UTF8Encoding]::new($false))
try {
    $pe = if ($Gui32) { (Get-Item -LiteralPath $Gui32).FullName } else { '-' }
    $elf = if ($Wayland) { (Get-Item -LiteralPath $Wayland).FullName } else { '-' }
    & $script:Python $pyFile $disk $pe $elf
    if ($LASTEXITCODE -ne 0) { throw 'Failed to generate compat-e2e FAT32 test disk' }
} finally {
    Remove-Item -LiteralPath $pyFile -Force -ErrorAction SilentlyContinue
}

$guiCommands = @()
$guiMarkers = @()
$escapeTarget = ''
if ($Gui32) {
    $guiCommands = @('cp /mnt/disk1p1/GUI32.EXE /tmp/gui32.exe','chmod 755 /tmp/gui32.exe','/tmp/gui32.exe')
    $guiMarkers = @('HKOS_WIN_PRESENT pid=\d+ hwnd=', 'HKOS_PROCESS_EXIT pid=\d+ name=gui32\.exe code=0')
    $escapeTarget = '/tmp/gui32.exe'
}
$wlCommands = @()
$wlMarkers = @()
$capture = ''
if ($Wayland) {
    $wlCommands = @('cp /mnt/disk1p1/WAYPROBE.ELF /tmp/wayprobe.elf','chmod 755 /tmp/wayprobe.elf','/tmp/wayprobe.elf')
    $wlMarkers = @('HKUX_WL_CONFIGURE_OK','HKUX_WL_FRAME_OK','HKUX_WL_RELEASE_OK','HKOS_PROCESS_EXIT pid=\d+ name=wayprobe\.elf code=0')
    $capture = '(?m)^HKUX_WL_FRAME_OK'
}
Test-HkosBoot -CaptureOnMarker $capture -Name 'compat-e2e' -EscapeOnWindow $escapeTarget -Profile $Profile -Disk $disk -Cpus $Cpus -TimeoutSeconds $TimeoutSeconds `
    -Commands @(
        'cp /mnt/disk1p1/WIN64.EXE /tmp/win64.exe',
        'chmod 755 /tmp/win64.exe',
        '/tmp/win64.exe',
        'cp /mnt/disk1p1/WIN32.EXE /tmp/win32.exe',
        'chmod 755 /tmp/win32.exe',
        '/tmp/win32.exe'
        $guiCommands
        'cp /mnt/disk1p1/LIN64.ELF /tmp/lin64.elf',
        'chmod 755 /tmp/lin64.elf',
        '/tmp/lin64.elf'
        $wlCommands
    ) `
    -Markers @(
        'HKOS_FOREIGN_MOUNTED disk=1 partition=1 fs=FAT32 path=/mnt/disk1p1',
        'HKOS_WIN_EXEC pid=\d+ path=/tmp/win64\.exe',
        'HKOS_COMPAT_E2E_WIN64_OK',
        'HKOS_COMPAT_E2E_WIN32_OK'
        $guiMarkers
        'HKOS_LINUX_EXEC pid=\d+ path=/tmp/lin64\.elf',
        'HKOS_COMPAT_E2E_LIN64_OK'
        $wlMarkers
    )
