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

