from pathlib import Path
from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey
from cryptography.hazmat.primitives import serialization
import subprocess as sp
p=Path('build/driver-lab')
p.mkdir(exist_ok=True,parents=True)
src=p/'fixture.rs'
src.write_text('''#![no_std]
#[no_mangle] pub extern "system" fn DriverEntry(_:usize,_:usize)->i32 { -1 }
#[no_mangle] pub extern "C" fn init_module()->i32 { -1 }
#[used] #[link_section=".modinfo"] static INFO:[u8;12]=*b"license=GPL\\0";
''')
for target,output in [('x86_64-unknown-none','sample.ko'),('x86_64-pc-windows-msvc','probe.obj')]:
 sp.run(['rustc','--crate-type=lib','--emit=obj','-Cpanic=abort','--target',target,str(src),'-o',str(p/output)],check=True)
lld=Path(sp.check_output(['rustc','--print','sysroot'],text=True).strip())/'lib/rustlib/x86_64-pc-windows-msvc/bin/rust-lld.exe'
sp.run([str(lld),'-flavor','link','/nodefaultlib','/driver','/subsystem:native','/entry:DriverEntry','/out:'+str(p/'sample.sys'),str(p/'probe.obj')],check=True)
key=Ed25519PrivateKey.generate()
(p/'public.txt').write_text(key.public_key().public_bytes(serialization.Encoding.Raw,serialization.PublicFormat.Raw).hex())
for version,ext,file in [(1,'sys','a'),(2,'sys','b'),(1,'ko','c')]:
 data=f'HKDRV1 sample.{ext} {version}\n'.encode()+(p/('sample.'+ext)).read_bytes()
 blob=data+key.sign(data)
 (p/(file+'.hkd')).write_bytes(blob)
(p/'bad.hkd').write_bytes(blob[:-1]+bytes([blob[-1]^1]))
rev_data=b'HKDRV1 revoked.sys 1\n'+(p/'sample.sys').read_bytes()
rev_blob=rev_data+key.sign(rev_data)
(p/'revoked.hkd').write_bytes(rev_blob)
import hashlib, time
rows=[f"HKCAT2 x86_64 2 {int(time.time()) + 86400}", f"revoke {hashlib.sha256(rev_blob).hexdigest()}"]
for hw,name,image,file in [
 ('pci:8086:2930:0c05','smbtest.ko','sample.ko','smb.hkd'),
 ('pci:8086:2930:0c05','smbwin.sys','sample.sys','smbwin.hkd'),
 ('pci:8086:2668:0403','bound.sys','sample.sys','bound.hkd'),
 ('pci:8086:2922:0106','ahcilin.ko','sample.ko','ahcilin.hkd'),
 ('pci:10ec:8168:0200','r8169.ko','sample.ko','r8169.hkd'),
 ('pci:10de:1234:0300','nvwin.sys','sample.sys','nvwin.hkd'),
 ('usb:046d:c077:0301','usbhid.ko','sample.ko','usbhid.hkd'),
]:
 data=f'HKDRV1 {name} 1\n'.encode()+(p/image).read_bytes()
 blob=data+key.sign(data)
 (p/file).write_bytes(blob)
 rows.append(f'{hw} {name} {file} {hashlib.sha256(blob).hexdigest()} free')
body=('\n'.join(rows)+'\n').encode()
(p/'index.hki').write_bytes(body+key.sign(body))
