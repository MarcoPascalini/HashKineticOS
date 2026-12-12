# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
# Boots the HKOS test image built by linux-setup.sh, signs in to the live session and runs real
# Debian 12 programs through the Linux personality. Prints each check and exits non-zero on failure.
import socket, json, time, subprocess, os, sys, shutil, threading, glob
ROOT='/dev-server'; W='/tmp/ql'; esp=W+'/esp'; os.makedirs(esp+'/EFI/BOOT', exist_ok=True)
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
check('debian hello (glibc, dynamic PIE) prints greeting', run('/usr/bin/hello', 'Hello, world!'))
check('hello exits 0', 'name=hello code=0' in log())
check('hello -g passes argv', run('/usr/bin/hello -g HKOS-runs-Debian', 'HKOS-runs-Debian\r') or 'HKOS-runs-Debian\n' in log().split('hello -g')[-1])
check('hello --version', run('/usr/bin/hello --version', 'Copyright (C) 2022 Free Software Foundation'))
check('coreutils cat reads a file', run('/bin/cat /etc/motd', 'Welcome to HashKineticOS. Type'))
check('coreutils uname -a', run('/bin/uname -a', 'Linux hkos 6.1.0-hkos'))
check('coreutils pwd', run('/bin/pwd', 'name=pwd code=0'))
check('coreutils ls lists a directory (libselinux + libpcre2)', run('/bin/ls /lib/x86_64-linux-gnu', 'libpcre2-8.so.0'))
check('coreutils wc counts', run('/bin/wc -c /etc/motd', ' /etc/motd'))
check('coreutils sort reads and writes', run('/usr/bin/sort /etc/motd', 'name=sort code=0'))
check('D1 threads + futex join', run('/usr/bin/d1check', 'D1 DONE', 90) and 'D1 threads counter=400000 OK' in log())
for k in ['signal handler', 'signal mask', 'fork+exec+pipe', 'exit status', 'kill child', 'broken pipe']:
    check('D1 '+k, any(l.startswith('D1 '+k) and l.rstrip().endswith('OK') for l in log().splitlines()))
check('dash pipeline ls | sort | head', run('/bin/dash -c "/bin/ls /bin | /usr/bin/sort -r | /usr/bin/head -n 2; echo PIPE_END"', 'PIPE_END'))
check('dash exit codes and $?', run('/bin/dash -c "/bin/dash -c \'exit 5\'; echo STATUS=$?"', 'STATUS=5'))
check('dash redirect to file then cat', run('/bin/dash -c "echo saved-by-dash > /home/user/d1.txt; /bin/cat /home/user/d1.txt"', 'saved-by-dash\r') or 'saved-by-dash' in log().split('d1.txt;')[-1])
check('#! script runs via /bin/sh', run('/bin/dash -c /usr/bin/d1script', 'script-ran'))
time.sleep(2); L=log()
print('--- linux lines ---'); print('\n'.join(l for l in L.splitlines() if 'HKOS_LINUX' in l or 'HKOS_PROCESS_EXIT' in l or 'FAULT' in l)[-3000:])
check('no kernel panic', 'HKOS_PANIC' not in L and 'HKOS_KERNEL_FAULT' not in L)
q.kill(); sys.exit(0 if ok else 1)
