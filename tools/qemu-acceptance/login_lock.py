# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
import socket, json, time, subprocess, os, sys
ROOT='/dev-server'; esp='/tmp/q/esp'; os.makedirs(esp+'/EFI/BOOT', exist_ok=True)
import shutil
shutil.copy(ROOT+'/target/x86_64-unknown-uefi/debug/hkos-boot.efi', esp+'/EFI/BOOT/BOOTX64.EFI')
shutil.copy(ROOT+'/kernel/target/x86_64-unknown-none/debug/hkos-kernel', esp+'/HKOSKERNEL')
shutil.copy(ROOT+'/build/initramfs.tar', esp+'/INITRAMFS')
sock='/tmp/q/qmp.sock'
try: os.unlink(sock)
except: pass
ovmf=[p for p in ['/nix/store/wghi5ga0k8662wp61mwvxcggdiz5xd0f-OVMF-202602-fd/FV/OVMF.fd'] if os.path.exists(p)]
ovmf = ovmf[0] if ovmf else subprocess.check_output("ls /nix/store/*OVMF*/FV/OVMF.fd 2>/dev/null | head -1",shell=True).decode().strip()
import sys
PH=sys.argv[1]
q=subprocess.Popen(['/nix/store/af6ihyppi3yd3y3h2v54ksnbs8qxvmww-qemu-10.2.4/bin/qemu-system-x86_64','-machine','q35','-cpu','max','-m','1024M','-smp','2','-bios',ovmf,'-drive','format=raw,file=fat:rw:'+esp,'-no-reboot','-net','none','-drive','format=raw,file=/tmp/q/pd.img,if=none,id=d0','-device','ahci,id=ah','-device','ide-hd,drive=d0,bus=ah.0','-display','none','-chardev','socket,id=s0,path=/tmp/q/ser.sock,server=on,wait=off,logfile=/tmp/q/serial'+PH+'.log','-serial','chardev:s0','-qmp','unix:'+sock+',server,nowait'])
time.sleep(2)
s=socket.socket(socket.AF_UNIX); s.connect(sock); f=s.makefile('rw')
def cmd(c,**a):
    f.write(json.dumps({'execute':c,'arguments':a})+'\n'); f.flush()
    while True:
        r=json.loads(f.readline())
        if 'return' in r or 'error' in r: return r
f.readline(); cmd('qmp_capabilities')
def key(*k): cmd('send-key',keys=[{'type':'qcode','data':x} for x in k]); time.sleep(0.4)
def shot(n): cmd('screendump',filename='/tmp/q/%s.ppm'%n); time.sleep(0.5)
def wait_for(t,limit=90):
    for _ in range(limit*2):
        if t in open('/tmp/q/serial'+PH+'.log',errors='ignore').read(): return True
        time.sleep(0.5)
    return False

def typ(t):
    m={' ':'spc','/':'slash','.':'dot','-':'minus'}
    for ch in t: key(m.get(ch,ch))
def mv(dx,dy):
    while abs(dx)>60 or abs(dy)>60:
        sx=max(-60,min(60,dx)); sy=max(-60,min(60,dy)); mv1(sx,sy); dx-=sx; dy-=sy
    mv1(dx,dy)
def mv1(dx,dy):
    cmd('input-send-event',events=[{'type':'rel','data':{'axis':'x','value':dx}},{'type':'rel','data':{'axis':'y','value':dy}}]); time.sleep(0.3)
ss=socket.socket(socket.AF_UNIX); ss.connect('/tmp/q/ser.sock')
import threading
def drain():
    while True:
        try:
            if not ss.recv(65536): break
        except Exception: break
threading.Thread(target=drain,daemon=True).start()
def ser(t): ss.sendall(t.encode()); time.sleep(1)
print('login shown', wait_for('HKOS_DESKTOP_READY'))
time.sleep(5); ser('echo PWNED_BEFORE_LOGIN\n'); time.sleep(4)
log=open('/tmp/q/serial'+PH+'.log',errors='ignore').read()
print('init before login:', 'HKOS_USER_INIT_STARTED' in log, ' shell ran serial input:', log.count('PWNED_BEFORE_LOGIN')>1 or 'PWNED_BEFORE_LOGIN\r\n' in log.split('echo')[-1] if 'echo' in log else False)
typ('kinetic1'); key('ret'); time.sleep(2); typ('kinetic1'); key('ret')
print('signed in', wait_for('HKOS_LOGIN_OK')); print('init after', wait_for('HKOS_USER_INIT_STARTED',30)); time.sleep(4)
ser('echo AFTER_LOGIN_OK\n'); time.sleep(4)
log=open('/tmp/q/serial'+PH+'.log',errors='ignore').read()
print('shell answers after login:', log.count('AFTER_LOGIN_OK')); print('before-login text in log:', log.count('PWNED_BEFORE_LOGIN'))
q.kill()
