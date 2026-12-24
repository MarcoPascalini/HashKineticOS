from pathlib import Path
from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey
from cryptography.hazmat.primitives import serialization
import hashlib
import subprocess as sp
import time

p = Path("build/linux-win-lab")
p.mkdir(exist_ok=True, parents=True)

sysroot = sp.check_output(["rustc", "--print", "sysroot"], text=True).strip()
lld = Path(sysroot) / "lib/rustlib/x86_64-pc-windows-msvc/bin/rust-lld.exe"

# Generate ntoskrnl.lib import library for real PE32+ WDM .sys drivers
nt_def = p / "ntoskrnl.def"
nt_def.write_text("LIBRARY ntoskrnl.exe\nEXPORTS\n  DbgPrint\n  IoCreateDevice\n  IoDeleteDevice\n")
sp.run(
    [str(lld), "-flavor", "link", f"/def:{nt_def}", "/machine:x64", f"/out:{p / 'ntoskrnl.lib'}"],
    check=True,
)


def build_ko(name: str, log_msg: str, rc: int = 0) -> Path:
    stem = name.replace(".", "_")
    src = p / f"{stem}.rs"
    obj = p / name
    src.write_text(
        f"""#![no_std]
extern "C" {{
    fn printk(fmt: *const u8) -> i32;
    fn pci_register_driver(drv: u64) -> i32;
}}
#[used]
#[link_section = ".modinfo"]
static MODINFO: [u8; 24] = *b"license=GPL\\0ver=1.0.0\\0\\0\\0";
static MSG: &[u8] = b"{log_msg}\\0";
#[no_mangle]
pub extern "C" fn init_module() -> i32 {{
    unsafe {{
        printk(MSG.as_ptr());
        let _ = pci_register_driver(0);
    }}
    {rc}
}}
#[no_mangle]
pub extern "C" fn cleanup_module() {{}}
"""
    )
    sp.run(
        [
            "rustc",
            "--crate-type=lib",
            "--emit=obj",
            "-Cpanic=abort",
            "--target",
            "x86_64-unknown-none",
            str(src),
            "-o",
            str(obj),
        ],
        check=True,
    )
    return obj


def build_sys(name: str, log_msg: str, rc: int = 0) -> Path:
    stem = name.replace(".", "_")
    src = p / f"{stem}.rs"
    obj = p / f"{stem}.obj"
    out = p / name
    src.write_text(
        f"""#![no_std]
#[link(name = "ntoskrnl")]
extern "win64" {{
    fn DbgPrint(fmt: *const u8) -> i32;
    fn IoCreateDevice(drv: u64, ext: u32, name: u64, typ: u32, ch: u32, excl: u8, out: *mut u64) -> i32;
}}
static MSG: &[u8] = b"{log_msg}\\0";
#[no_mangle]
pub extern "win64" fn DriverEntry(drv_obj: u64, _reg: u64) -> i32 {{
    let mut dev_obj: u64 = 0;
    unsafe {{
        DbgPrint(MSG.as_ptr());
        let _ = IoCreateDevice(drv_obj, 0, 0, 0x22, 0, 0, &mut dev_obj);
    }}
    {rc}
}}
"""
    )
    sp.run(
        [
            "rustc",
            "--crate-type=lib",
            "--emit=obj",
            "-Cpanic=abort",
            "-Ctarget-feature=-sse,-sse2",
            "--target",
            "x86_64-pc-windows-msvc",
            str(src),
            "-o",
            str(obj),
        ],
        check=True,
    )
    sp.run(
        [
            str(lld),
            "-flavor",
            "link",
            "/nodefaultlib",
            "/driver",
            "/subsystem:native",
            "/entry:DriverEntry",
            f"/out:{out}",
            str(obj),
            str(p / "ntoskrnl.lib"),
        ],
        check=True,
    )
    return out


# Build real Linux .ko and Windows .sys drivers across all 6 hardware categories + fault test
artifacts = {
    "vmxnet3.ko": build_ko("vmxnet3.ko", "vmxnet3.ko: Network driver initialized", 0),
    "vmxnet3.sys": build_sys("vmxnet3.sys", "vmxnet3.sys: WDM Network fallback", 0),
    "es1370.sys": build_sys("es1370.sys", "es1370.sys: WDM Audio driver initialized", 0),
    "lsiscsi.ko": build_ko("lsiscsi.ko", "lsiscsi.ko: Storage SCSI driver initialized", 0),
    "usbtablet.ko": build_ko("usbtablet.ko", "usbtablet.ko: USB HID tablet initialized", 0),
    "usbaudio.sys": build_sys("usbaudio.sys", "usbaudio.sys: WDM USB Audio initialized", 0),
    "bochsvga.ko": build_ko("bochsvga.ko", "bochsvga.ko: Display/GPU shim initialized", 0),
    "smbdrv.ko": build_ko("smbdrv.ko", "smbdrv.ko: System SMBus driver initialized", 0),
    "faulty.ko": build_ko("faulty.ko", "faulty.ko: simulated probe failure", -1),
}

key = Ed25519PrivateKey.generate()
(p / "public.txt").write_text(
    key.public_key()
    .public_bytes(serialization.Encoding.Raw, serialization.PublicFormat.Raw)
    .hex()
)

# Sign standalone fault-test archive
fault_data = b"HKDRV1 faulty.ko 1\n" + artifacts["faulty.ko"].read_bytes()
(p / "faulty.hkd").write_bytes(fault_data + key.sign(fault_data))

# Build signed HKCAT2 catalog covering all 6 categories (including Linux-first pair for vmxnet3)
catalog_entries = [
    ("pci:15ad:07b0:0200", "vmxnet3.ko", "vmxnet3_ko.hkd"),
    ("pci:15ad:07b0:0200", "vmxnet3.sys", "vmxnet3_sys.hkd"),
    ("pci:1274:5000:0401", "es1370.sys", "es1370_sys.hkd"),
    ("pci:1000:0012:0100", "lsiscsi.ko", "lsiscsi_ko.hkd"),
    ("usb:0627:0001:0300", "usbtablet.ko", "usbtablet_ko.hkd"),
    ("usb:46f4:0002:0100", "usbaudio.sys", "usbaudio_sys.hkd"),
    ("pci:1234:1111:0300", "bochsvga.ko", "bochsvga_ko.hkd"),
    ("pci:8086:2930:0c05", "smbdrv.ko", "smbdrv_ko.hkd"),
]

rows = [f"HKCAT2 x86_64 1 {int(time.time()) + 86400}"]
for hw, name, file in catalog_entries:
    data = f"HKDRV1 {name} 1\n".encode() + artifacts[name].read_bytes()
    blob = data + key.sign(data)
    (p / file).write_bytes(blob)
    rows.append(f"{hw} {name} {file} {hashlib.sha256(blob).hexdigest()} free")

body = ("\n".join(rows) + "\n").encode()
(p / "index.hki").write_bytes(body + key.sign(body))
print("Built linux-win-lab fixtures:", len(catalog_entries), "catalog entries")
