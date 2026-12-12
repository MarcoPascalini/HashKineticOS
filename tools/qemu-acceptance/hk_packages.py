# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
# Boots the HKOS test image built by linux-setup.sh, signs in to the live session and runs real
# Debian 12 programs through the Linux personality. Prints each check and exits non-zero on failure.
import socket, json, time, subprocess, os, sys, shutil, threading, glob
ROOT='/dev-server'; W='/tmp/qk'; esp=W+'/esp'; os.makedirs(esp+'/EFI/BOOT', exist_ok=True)
shutil.copy(ROOT+'/target/x86_64-unknown-uefi/debug/hkos-boot.efi', esp+'/EFI/BOOT/BOOTX64.EFI')
shutil.copy(ROOT+'/kernel/target/x86_64-unknown-none/debug/hkos-kernel', esp+'/HKOSKERNEL')
shutil.copy(ROOT+'/build/initramfs.tar', esp+'/INITRAMFS')
ovmf=sorted(glob.glob('/nix/store/*OVMF*/FV/OVMF.fd'))[0]
qemu=shutil.which('qemu-system-x86_64') or sorted(glob.glob('/nix/store/*qemu-*/bin/qemu-system-x86_64'))[-1]
for s in ['qmp.sock','ser.sock']:
    try: os.unlink(W+'/'+s)
    except OSError: pass
LOG=W+'/serial.log'
q=subprocess.Popen([qemu,'-machine','q35','-cpu','max','-m','1024M','-smp','2','-bios',ovmf,'-drive','format=raw,file=fat:rw:'+esp,'-no-reboot','-netdev','user,id=n0','-device','e1000,netdev=n0','-display','none',
    '-chardev','socket,id=s0,path='+W+'/ser.sock,server=on,wait=off,logfile='+LOG,'-serial','chardev:s0','-qmp','unix:'+W+'/qmp.sock,server,nowait'])
time.sleep(2)
s=socket.socket(socket.AF_UNIX); s.connect(W+'/qmp.sock'); f=s.makefile('rw')
def cmd(c,**a):
    f.write(json.dumps({'execute':c,'arguments':a})+'\n'); f.flush()
    while True:
        r=json.loads(f.readline())
        if 'return' in r or 'error' in r: return r
f.readline(); cmd('qmp_capabilities')
ss=socket.socket(socket.AF_UNIX); ss.connect(W+'/ser.sock')
threading.Thread(target=lambda: [ss.recv(65536) for _ in iter(int,1)], daemon=True).start()
def log(): return open(LOG,errors='ignore').read()
def wait_for(t,limit=90):
    for _ in range(limit*2):
        if t in log(): return True
        time.sleep(0.5)
    return False
ok=True
def check(name, cond):
    global ok; ok &= bool(cond); print(('PASS ' if cond else 'FAIL ')+name)
check('desktop ready', wait_for('HKOS_DESKTOP_READY', 120)); time.sleep(3)
cmd('send-key',keys=[{'type':'qcode','data':'ret'}])
check('signed in', wait_for('HKOS_USER_INIT_STARTED', 60)); time.sleep(4)
def run(line, marker, limit=60):
    n=log().count(marker); ss.sendall((line+'\n').encode())
    for _ in range(limit*2):
        if log().count(marker)>n: return True
        time.sleep(0.5)
    return False
# Real Debian 12 archive over HTTPS: signed list, install with dependencies, run, protect, remove.
check('hk update verifies and saves the package list', run('hk update', 'packages available.', 900))
check('hk search finds hello', run('hk search gnu hello', 'hello 2.10', 300))
check('hk get installs hello with dependencies', run('hk get hello -y', 'package(s) installed.', 1200))
check('installed program runs', run('/usr/bin/hello', 'Hello, world!', 60))
check('hk list shows it', run('hk list', 'hello 2.10', 120))
check('removing a needed library is refused', run('hk remove libc6 -y', 'still needed by', 120))
check('hk remove hello', run('hk remove hello -y', 'Removed hello', 120))
check('removed program is gone', run('/usr/bin/hello; echo AFTER_REMOVE', 'AFTER_REMOVE', 60) and 'Hello, world!' not in log().split('hk remove hello')[-1])
check('hk list no longer shows hello', run('hk list; echo LIST_END', 'LIST_END', 120) and 'hello 2.10' not in log().split('hk remove hello')[-1])
L=log(); print('\n'.join(l for l in L.splitlines() if l.startswith('hk:') or 'Will install' in l or 'Signature' in l or 'Note:' in l)[-3000:])
check('no kernel panic', 'HKOS_PANIC' not in L and 'HKOS_KERNEL_FAULT' not in L)
q.kill(); sys.exit(0 if ok else 1)
