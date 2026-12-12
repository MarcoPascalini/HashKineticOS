# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
# Boots the windows-setup.sh image, signs in, runs the Windows console probes from the serial console,
# then starts the Win32 GUI probe from Start and drives it with real keyboard and mouse input:
# window on the desktop, WM_PAINT/GDI pixels, timer, WM_CHAR, MessageBox, button WM_COMMAND, Alt+F4 close.
import socket, json, time, subprocess, os, sys, shutil, threading, glob, re
ROOT='/dev-server'; W='/tmp/qw'; esp=W+'/esp'; shutil.rmtree(esp, ignore_errors=True); os.makedirs(esp+'/EFI/BOOT'); os.makedirs('/tmp/q', exist_ok=True)
shutil.copy(ROOT+'/target/x86_64-unknown-uefi/debug/hkos-boot.efi', esp+'/EFI/BOOT/BOOTX64.EFI')
shutil.copy(ROOT+'/kernel/target/x86_64-unknown-none/debug/hkos-kernel', esp+'/HKOSKERNEL')
shutil.copy(ROOT+'/build/initramfs.tar', esp+'/INITRAMFS')
ovmf=sorted(glob.glob('/nix/store/*OVMF*/FV/OVMF.fd'))[0]
qemu=shutil.which('qemu-system-x86_64') or sorted(glob.glob('/nix/store/*qemu-1*/bin/qemu-system-x86_64'))[-1]
for s in ['qmp.sock','ser.sock']:
    try: os.unlink(W+'/'+s)
    except OSError: pass
LOG=W+'/serial.log'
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
ok=True
def check(name, cond):
    global ok; ok &= bool(cond); print(('PASS ' if cond else 'FAIL ')+name, flush=True)
def run(line, marker, limit=60):
    n=log().count(marker); ss.sendall((line+'\n').encode())
    for _ in range(limit*2):
        if log().count(marker) > n: return True
        time.sleep(0.5)
    return False
def key(*k): cmd('send-key',keys=[{'type':'qcode','data':x} for x in k]); time.sleep(0.4)
def shot(n): cmd('screendump',filename='/tmp/q/win-%s.ppm'%n); time.sleep(0.5)
def move(dx, dy):
    while dx or dy:
        sx=max(-60,min(60,dx)); sy=max(-60,min(60,dy)); dx-=sx; dy-=sy
        cmd('input-send-event', events=[{'type':'rel','data':{'axis':'x','value':sx}},{'type':'rel','data':{'axis':'y','value':sy}}]); time.sleep(0.12)
def clickat(x, y):
    move(-1400, -900); time.sleep(0.3); move(x, y); time.sleep(0.4)
    for down in (True, False): cmd('input-send-event', events=[{'type':'btn','data':{'down':down,'button':'left'}}]); time.sleep(0.25)
check('desktop ready', wait_for('HKOS_DESKTOP_READY', 120)); time.sleep(3)
m=re.search(r'HKOS_DESKTOP_READY (\d+)x(\d+)', log()); SW,SH=(int(m.group(1)),int(m.group(2))) if m else (1280,800)
key('ret'); check('signed in', wait_for('HKOS_USER_INIT_STARTED', 60)); time.sleep(3)
# Console programs (serial console shell)
check('kernel32 console probe still runs', run('/opt/win/hkwin.exe arg1 "two words"', 'WIN DONE', 60) and 'name=hkwin.exe code=7' in log())
check('msvcrt/kernel32 console probe ran', run('/opt/win/hkcrt.exe first "two words"', 'CRT DONE', 60))
time.sleep(2)
crt=[l.strip() for l in log().splitlines() if l.strip().startswith('CRT ') and (l.strip().endswith(' OK') or l.strip().endswith(' BAD'))]
for l in crt: check(l, l.endswith(' OK'))
check('all 22 CRT checks reported', len(crt) >= 22)
check('atexit handler ran before exit(9)', wait_for('CRT atexit handler ran', 10) and wait_for('name=hkcrt.exe code=9', 10))
check('FILE* stdout write', 'stdout via FILE' in log())
check('unimplemented import still stops clearly', run('/opt/win/hkmsg.exe', 'HKOS_WIN_UNIMPLEMENTED', 30) and 'user32.dll!TrackPopupMenu' in log())
# GUI program from Start
key('meta_l'); time.sleep(1.5)
for c in 'probe': key(c)
time.sleep(1); key('ret')
check('GUI program started from Start as a Windows GUI-subsystem PE', wait_for('subsystem=gui', 30))
check('WM_CREATE delivered to the window procedure', wait_for('GUI WM_CREATE', 20))
check('window shown on the desktop', wait_for('HKOS_WIN_WINDOW', 20) and 'title="HKOS Win32 probe"' in log())
check('WM_PAINT drew with GDI (pixels verified)', wait_for('GUI WM_PAINT drawn (pixels verified)', 20))
check('SetTimer delivered WM_TIMER 3 times', wait_for('GUI WM_TIMER x3', 20))
time.sleep(1); shot('gui')
key('h'); check('keyboard -> WM_KEYDOWN -> TranslateMessage -> WM_CHAR', wait_for('GUI WM_CHAR h', 10))
check('SetWindowText retitled the desktop window', wait_for('HKOS_WIN_DEBUG', 1))
key('ret'); check('MessageBox opened as a desktop window', wait_for('HKOS_WIN_MSGBOX pid', 10)); time.sleep(1.5); shot('msgbox')
key('ret'); check('MessageBox dismissed with Enter -> IDOK', wait_for('GUI MessageBox OK', 10))
# Button: client area origin = centred window + frame; button at (20,230)-(160,264) in client coords
cw,ch=480,300; ww,wh=cw+4,ch+36+8; wx=(SW-ww)//2; wy=(SH-72-wh)//2
clickat(wx+2+80, wy+36+246); check('mouse click on BUTTON child -> WM_COMMAND', wait_for('GUI WM_COMMAND button', 10))
shot('after')
key('alt','f4'); check('Alt+F4 -> WM_CLOSE -> DestroyWindow -> WM_DESTROY (userdata kept)', wait_for('GUI WM_DESTROY userdata ok', 10))
check('PostQuitMessage ended the loop with exit code 5', wait_for('name=hkgui.exe code=5', 10))
time.sleep(1); L=log()
print('--- unsupported / stops ---'); print('\n'.join(l for l in L.splitlines() if 'UNIMPLEMENTED' in l or 'STOPPED' in l or 'FAULT' in l or 'REFUSED' in l)[-2000:])
check('no kernel panic', 'HKOS_PANIC' not in L and 'HKOS_KERNEL_FAULT' not in L)
q.kill(); print('ALL PASS' if ok else 'SOME FAILED'); sys.exit(0 if ok else 1)
