# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
# Boots HKOS with an empty xHCI controller, plugs in a FAT USB stick, unplugs it, plugs it back in.
# Checks it gets a letter, is mounted once, disappears safely on unplug and gets the same letter again.
import socket, json, time, subprocess, os, shutil, threading, glob, re
ROOT='/dev-server'; W='/tmp/qh'; esp=W+'/esp'; os.makedirs(esp+'/EFI/BOOT', exist_ok=True)
shutil.copy(ROOT+'/target/x86_64-unknown-uefi/debug/hkos-boot.efi', esp+'/EFI/BOOT/BOOTX64.EFI')
shutil.copy(ROOT+'/kernel/target/x86_64-unknown-none/debug/hkos-kernel', esp+'/HKOSKERNEL')
shutil.copy(ROOT+'/build/initramfs.tar', esp+'/INITRAMFS')
stick=W+'/stick.img'
open(stick,'wb').truncate(64<<20)
nix=lambda pkg,*a: subprocess.run(['nix','shell','nixpkgs#'+pkg,'-c',*a],check=True,capture_output=True,input=None)
subprocess.run(['nix','shell','nixpkgs#util-linux','-c','sfdisk','-q',stick],input=b'label: dos\nlabel-id: 0x4b4f5355\nstart=2048, type=c\n',check=True,capture_output=True)
nix('dosfstools','mkfs.fat','-F','32','--offset','2048','-n','HKSTICK',stick,str((64<<20)//1024-1024))
open(W+'/hello.txt','w').write('hello from usb\n')
nix('mtools','mcopy','-i',stick+'@@1M',W+'/hello.txt','::HELLO.TXT')
ovmf=sorted(glob.glob('/nix/store/*OVMF*/FV/OVMF.fd'))[0]
qemu=sorted(glob.glob('/nix/store/*qemu-*/bin/qemu-system-x86_64'))[-1]
for s in ['qmp.sock','ser.sock']:
    try: os.unlink(W+'/'+s)
    except OSError: pass
LOG=W+'/serial.log'
q=subprocess.Popen([qemu,'-machine','q35','-cpu','max','-m','1024M','-smp','2','-bios',ovmf,'-drive','format=raw,file=fat:rw:'+esp,'-no-reboot','-net','none','-display','none',
    '-device','qemu-xhci,id=xhci','-drive','if=none,id=stick,format=raw,file='+stick,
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
def wait_count(t,n,limit=40):
    for _ in range(limit*2):
        if log().count(t)>=n: return True
        time.sleep(0.5)
    return False
ok=True
def check(name,cond):
    global ok; ok&=bool(cond); print(('PASS ' if cond else 'FAIL ')+name, flush=True)
def letter():
    m=re.findall(r'HKOS_DRIVE letter=(\S) fs=FAT path=(\S+) id=mbr:4b4f5355', log()); return m[-1] if m else None
check('desktop ready', wait_count('HKOS_DESKTOP_READY',1,120)); time.sleep(2)
cmd('device_add',driver='usb-storage',drive='stick',id='u1',bus='xhci.0')
check('stick detected while running', wait_count('HKOS_USB_HOTPLUG added',1))
check('FAT partition mounted', wait_count('HKOS_FOREIGN_MOUNTED',2))
time.sleep(2); l1=letter(); print('letter', l1)
check('stick got a drive letter', l1 and l1[0]!='-')
check('partition listed once', log().count('HKOS_FOREIGN_MOUNTED')==2)
cmd('device_del',id='u1')
check('unplug noticed', wait_count('HKOS_USB_HOTPLUG removed',1))
check('drive removed from list', wait_count('HKOS_DRIVE_GONE',1))
check('stale disk tombstoned', 'HKOS_DISK_REMOVED' in log())
time.sleep(2)
cmd('human-monitor-command',**{'command-line':'drive_add 0 if=none,id=stick2,format=raw,file='+stick})  # QEMU drops the drive with the device
cmd('device_add',driver='usb-storage',drive='stick2',id='u2',bus='xhci.0')
check('replug detected', wait_count('HKOS_USB_HOTPLUG added',2))
check('remounted', wait_count('HKOS_FOREIGN_MOUNTED',3)); time.sleep(2)
l2=letter(); print('letter', l2)
check('same letter after replug', l1 and l2 and l1[0]==l2[0])
check('no kernel panic', 'PANIC' not in log().upper())
print('ALL PASS' if ok else 'SOME FAILED'); q.terminate()
