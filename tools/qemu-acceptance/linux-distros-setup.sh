#!/usr/bin/env bash
# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
# Test image with programs from two more distributions (hash-pinned): Fedora 40 (glibc 2.39, bash,
# coreutils, merged /usr with /lib64 -> usr/lib64 links) and Alpine 3.20 (musl 1.2.5, BusyBox), plus
# the D1 probes. Builds HKOS with it as HKOS_LINUX_TEST_ROOT (test-only). Used by linux_distros.py.
set -euo pipefail
R=$(cd "$(dirname "$0")/../.." && pwd); W=/tmp/qd
export PATH=$HOME/.cargo/bin:$PATH
mkdir -p $W/pkg; rm -rf $W/x $W/root; mkdir -p $W/x $W/root/usr/lib64 $W/root/usr/bin $W/root/usr/lib $W/root/usr/sbin $W/root/opt/alpine/bin $W/root/etc
F=https://archives.fedoraproject.org/pub/archive/fedora/linux/releases/40/Everything/x86_64/os/Packages
A=https://dl-cdn.alpinelinux.org/alpine/v3.20/main/x86_64
get() { [ -f $W/pkg/$2 ] || curl -sfL --max-time 300 -o $W/pkg/$2 "$1/$2"; echo "$3  $W/pkg/$2" | sha256sum -c --quiet; }
get $F/g glibc-2.39-6.fc40.x86_64.rpm 8cf203df214b24c9e4c866cad80ca18a7545c01a03038fc34b6f4b8c4b42c597
get $F/c coreutils-9.4-6.fc40.x86_64.rpm 49f9bf2af3af4c08a1a0b24be7628870a07e2e26d7da9a799a673b692cac8ce5
get $F/b bash-5.2.26-3.fc40.x86_64.rpm 156e073308cb28a5a699d6ffafc71cbd28487628fd05471e1978e4b9a5c7a802
get $F/l libselinux-3.6-4.fc40.x86_64.rpm b67135643467acef3417d6f961ef3dc987ca726681a25026fce29cbd15fa76f9
get $F/p pcre2-10.42-2.fc40.2.x86_64.rpm 8d36bcee4d3e39d5b8162ab8de347bb0f7d7b260a6b6c76bc4b577c5bff6ba5e
get $F/l libacl-2.3.2-1.fc40.x86_64.rpm b753174804f57c3c6bae7afeb6145005498f18ae5d1aa0d340f9df5b8d71312f
get $F/l libattr-2.5.2-3.fc40.x86_64.rpm 504cff39c51a04c1d302096899c47dc34ac0eba47524c2fc94c27904149e72cf
get $F/l libcap-2.69-3.fc40.x86_64.rpm ef836441d998bde4a116bdb9d169b35e345e955898cde86cda7d720cd74f4090
get $F/g gmp-6.2.1-8.fc40.x86_64.rpm b054d6a9ee3477e935686b327aa47379bd1909eac4ce06c4c45dff1a201ecb49
get $F/o openssl-libs-3.2.1-2.fc40.x86_64.rpm eba1bd09317cc1f1f80e722e9a545dd404e1fad444045438f254e99cab4f1ed6
get $F/n ncurses-libs-6.4-12.20240127.fc40.x86_64.rpm a18edf32e89aefd453998d5d0ec3aa1ea193dac43f80b99db195abd7e8cf1a04
get $A busybox-1.36.1-r31.apk a7c2c34d0e1c60684d3f0a27e1c939c9e25a60514fe2294dfbe7a6534fe531c4
get $A busybox-static-1.36.1-r31.apk 1ca8a2894b073edea2a04231f335ad48795f92617c5eacae59458c51202068ed
get $A musl-1.2.5-r4.apk b255cdcf4f64eb301f4dbd40d1fbdc0fcb021613b3f0d124a41eeff62e2bc7d8
BSDTAR="nix shell nixpkgs#libarchive -c bsdtar"; command -v bsdtar >/dev/null && BSDTAR=bsdtar
for f in $W/pkg/*; do d=$W/x/$(basename $f); mkdir -p $d; $BSDTAR -xf $f -C $d 2>/dev/null; done
X=$W/x; RT=$W/root
# Fedora: libraries from /lib64 and /usr/lib64 of each package (keeping their own version links), merged /usr links
for p in glibc libselinux pcre2 libacl libattr libcap gmp openssl-libs ncurses-libs; do for d in $X/$p-*/lib64 $X/$p-*/usr/lib64; do [ -d $d ] && find $d -maxdepth 1 \( -type f -o -type l \) -name '*.so*' -exec cp -a {} $RT/usr/lib64/ \; ; done; done
rm -f $RT/usr/lib64/libmemusage.so $RT/usr/lib64/libpcprofile.so $RT/usr/lib64/libc_malloc_debug.so.0 $RT/usr/lib64/libmvec.so.1 $RT/usr/lib64/libBrokenLocale.so.1
ln -s usr/lib64 $RT/lib64; ln -s usr/lib $RT/lib; ln -s usr/sbin $RT/sbin; ln -s usr/bin $RT/bin   # /bin stays HKOS's (see linux_view)
for b in ls cat uname sort head wc echo readlink ln mkdir stat env id sleep pwd rm true false; do cp -a $X/coreutils-*/usr/bin/$b $RT/usr/bin/; done
cp -a $X/bash-*/usr/bin/bash $RT/usr/bin/; ln -s bash $RT/usr/bin/sh
# Alpine: musl's loader lives in /lib, reached here through the /lib -> usr/lib link
cp -a $X/musl-*/lib/ld-musl-x86_64.so.1 $X/musl-*/lib/libc.musl-x86_64.so.1 $RT/usr/lib/
cp $X/busybox-1.*/bin/busybox $RT/opt/alpine/bin/busybox; cp $X/busybox-static-*/bin/busybox.static $RT/opt/alpine/bin/busybox.static
printf 'NAME="HKOS multi-distro test tree"\nID=hkos-test\n' > $RT/etc/os-release
# D1 probes (built here, linked against glibc <= 2.34 symbols so every tested distribution can run them)
# Windows personality probes (real PE32+ built by clang + lld-link, no Wine)
mkdir -p $RT/opt/win && cp $R/kernel/tests-fixtures/windows/hkwin.exe $R/kernel/tests-fixtures/windows/hkmsg.exe $RT/opt/win/
for t in d1check d1full d1net d1more; do gcc -O2 -fPIE -pie -pthread -Wl,--dynamic-linker=/lib64/ld-linux-x86-64.so.2 -o $RT/usr/bin/$t $R/tools/qemu-acceptance/linux-tests/$t.c; done
printf '#!/bin/sh\necho script-ran "$1"\n' > $RT/usr/bin/d1script; chmod +x $RT/usr/bin/d1script
(cd $R/user && cargo build --release -q)
(cd $R/kernel && cargo build --target x86_64-unknown-none -q)
(cd $R && HKOS_LINUX_TEST_ROOT=$RT cargo build --target x86_64-unknown-uefi -q)
du -sh $RT; echo SETUP_OK
