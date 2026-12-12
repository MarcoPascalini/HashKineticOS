# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
# Boots the linux-setup.sh image, opens Start and checks that installed Debian apps (.desktop files)
# appear with their icons, can be found by search and start from the menu. Screenshots in /tmp/q.
import socket, json, time, subprocess, os, shutil, threading, glob, sys
ROOT='/dev-server'; W='/tmp/ql'; esp=W+'/esp'; os.makedirs(esp+'/EFI/BOOT', exist_ok=True); os.makedirs('/tmp/q', exist_ok=True)
shutil.copy(ROOT+'/target/x86_64-unknown-uefi/debug/hkos-boot.efi', esp+'/EFI/BOOT/BOOTX64.EFI')
shutil.copy(ROOT+'/kernel/target/x86_64-unknown-none/debug/hkos-kernel', esp+'/HKOSKERNEL')
shutil.copy(ROOT+'/build/initramfs.tar', esp+'/INITRAMFS')
ovmf=sorted(glob.glob('/nix/store/*OVMF*/FV/OVMF.fd'))[0]
qemu=shutil.which('qemu-system-x86_64') or sorted(glob.glob('/nix/store/*qemu-1*/bin/qemu-system-x86_64'))[-1]
for s in ['qmp.sock','ser.sock']:
    try: os.unlink(W+'/'+s)
    except OSError: pass
LOG=W+'/serial-start.log'
q=subprocess.Popen([qemu,'-machine','q35','-cpu','max','-m','1024M','-smp','2','-bios',ovmf,'-drive','format=raw,file=fat:rw:'+esp,'-no-reboot','-net','none','-display','none',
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
def key(*k): cmd('send-key',keys=[{'type':'qcode','data':x} for x in k]); time.sleep(0.4)
def shot(n): cmd('screendump',filename='/tmp/q/start-%s.ppm'%n); time.sleep(0.5)
ok=True
def check(name, cond):
    global ok; ok &= bool(cond); print(('PASS ' if cond else 'FAIL ')+name, flush=True)
check('desktop ready', wait_for('HKOS_DESKTOP_READY', 120)); time.sleep(3)
key('ret'); check('signed in', wait_for('HKOS_USER_INIT_STARTED', 60)); time.sleep(3)
key('meta_l'); time.sleep(1.5)
check('Start lists installed apps (htop + hello, hidden helper skipped)', wait_for('HKOS_START_LINUX_APPS count=2', 20))
check('both icons decoded (palette PNG + RGBA PNG)', 'HKOS_START_LINUX_APPS count=2 icons=2' in log())
for _ in range(3): key('down')
shot('home')
for c in 'hello': key(c)
time.sleep(1); shot('search')
key('ret')
check('search + Enter starts Debian hello from the menu', wait_for('Started from Start menu', 30))
check('started as Linux program', 'HKOS_LINUX_EXEC' in log() and '/usr/bin/hello' in log())
key('meta_l'); time.sleep(1)
for c in 'process': key(c)
time.sleep(1); shot('search-keyword')
key('esc')
check('no kernel panic', 'PANIC' not in log() and 'panic' not in log().lower().replace('no panic',''))
q.terminate(); print('ALL PASS' if ok else 'SOME FAILED'); sys.exit(0 if ok else 1)
