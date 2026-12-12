#!/usr/bin/env bash
# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
# Prepares a Linux test tree from real Debian 12 packages (hash-pinned) and builds HKOS with it
# in the initramfs (test-only, HKOS_LINUX_TEST_ROOT). Used by linux_hello.py.
set -euo pipefail
R=$(cd "$(dirname "$0")/../.." && pwd); W=/tmp/ql
export PATH=$HOME/.cargo/bin:$PATH
rm -rf $W && mkdir -p $W/deb $W/root/lib/x86_64-linux-gnu $W/root/lib64 $W/root/usr/bin $W/root/bin
M=https://deb.debian.org/debian/pool/main
get() { curl -sfL -o $W/deb/$2 "$M/$1/$2"; echo "$3  $W/deb/$2" | sha256sum -c --quiet; }
get g/glibc libc6_2.36-9+deb12u14_amd64.deb ba4f88f73dbc3ae9055f3c20f4523bfdbaf1ad13ff95e258924f77d20b4fbedf
get c/coreutils coreutils_9.1-1_amd64.deb 61038f857e346e8500adf53a2a0a20859f4d3a3b51570cc876b153a2d51a3091
get libs/libselinux libselinux1_3.4-1+b6_amd64.deb 2b07f5287b9105f40158b56e4d70cc1652dac56a408f3507b4ab3d061eed425f
get p/pcre2 libpcre2-8-0_10.42-1_amd64.deb 030db54f4d76cdfe2bf0e8eb5f9efea0233ab3c7aa942d672c7b63b52dbaf935
get d/dash dash_0.5.12-2_amd64.deb 33ea40061da2f1a861ec46212b2b6a34f0776a049b1a3f0abce2fb8cb994258f
get h/htop htop_3.2.2-2_amd64.deb 03f3b6ed16e96621add9577c92349d7000d13b2ae341faa28a3dfe7f7a0ff7d2
cp $R/tools/hk-tests/src/fixtures/hello-debian.deb $W/deb/
for d in $W/deb/*.deb; do x=$W/x/$(basename $d .deb); mkdir -p $x; (cd $x && ar x $d && tar xf data.tar.*); done
L=$W/x/libc6_2.36-9+deb12u14_amd64/lib/x86_64-linux-gnu
cp $L/ld-linux-x86-64.so.2 $L/libc.so.6 $L/libpthread.so.0 $W/root/lib/x86_64-linux-gnu/
cp $L/ld-linux-x86-64.so.2 $W/root/lib64/
cp $W/x/hello-debian/usr/bin/hello $W/root/usr/bin/hello
for b in cat ls uname pwd echo env wc head sort; do cp $W/x/coreutils_9.1-1_amd64/bin/$b $W/root/bin/$b 2>/dev/null || cp $W/x/coreutils_9.1-1_amd64/usr/bin/$b $W/root/usr/bin/$b; done
cp $W/x/libselinux1_3.4-1+b6_amd64/lib/x86_64-linux-gnu/libselinux.so.1 $W/root/lib/x86_64-linux-gnu/
cp $W/x/libpcre2-8-0_10.42-1_amd64/usr/lib/x86_64-linux-gnu/libpcre2-8.so.0 $W/root/lib/x86_64-linux-gnu/
cp $W/x/dash_0.5.12-2_amd64/bin/dash $W/root/bin/dash   # /bin/sh stays the HKOS shell; Linux programs get dash for it
# Start menu: htop's real .desktop file and palette PNG icon, plus an entry for Debian hello with an RGBA icon
H=$W/x/htop_3.2.2-2_amd64; mkdir -p $W/root/usr/share/applications $W/root/usr/share/pixmaps $W/root/usr/share/icons/hicolor/48x48/apps
cp $H/usr/share/applications/htop.desktop $W/root/usr/share/applications/; cp $H/usr/share/pixmaps/htop.png $W/root/usr/share/pixmaps/; cp $H/usr/bin/htop $W/root/usr/bin/
printf '[Desktop Entry]\nType=Application\nName=Hello (Debian)\nComment=Prints a friendly greeting\nExec=hello -g "Started from Start menu"\nIcon=hkos-hello\nCategories=Utility;\n' > $W/root/usr/share/applications/hello.desktop
printf '[Desktop Entry]\nType=Application\nName=Hidden helper\nExec=hello\nNoDisplay=true\n' > $W/root/usr/share/applications/helper.desktop
python3 -c "
import zlib,struct
def c(t,b): return struct.pack('>I',len(b))+t+b+struct.pack('>I',zlib.crc32(t+b))
raw=b''.join(b'\0'+bytes([40,180,250,255]*48) if y%8 else b'\0'+bytes([250,250,250,255]*48) for y in range(48))
open('$W/root/usr/share/icons/hicolor/48x48/apps/hkos-hello.png','wb').write(b'\x89PNG\r\n\x1a\n'+c(b'IHDR',struct.pack('>IIBBBBB',48,48,8,6,0,0,0))+c(b'IDAT',zlib.compress(raw))+c(b'IEND',b''))"
# D1 probe (threads, signals, fork/exec/wait, pipes) built here, linked against glibc <= 2.34 symbols
for t in d1check d1full d1net d1more; do gcc -O2 -fPIE -pie -pthread -Wl,--dynamic-linker=/lib64/ld-linux-x86-64.so.2 -o $W/root/usr/bin/$t $R/tools/qemu-acceptance/linux-tests/$t.c; done
printf '#!/bin/sh\necho script-ran "$1"\n' > $W/root/usr/bin/d1script; chmod +x $W/root/usr/bin/d1script
(cd $R/user && cargo build --release -q)
(cd $R/kernel && cargo build --target x86_64-unknown-none -q)
(cd $R && HKOS_LINUX_TEST_ROOT=$W/root cargo build --target x86_64-unknown-uefi -q)
echo SETUP_OK
