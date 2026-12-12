#!/usr/bin/env bash
# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
# Prepares /tmp/qu for updates.py: builds HKOS with the test-only update key, installs it to a blank
# disk image, and writes signed test updates (0.2.0 good, 0.1.5 downgrade, 0.3.0 panicking, tampered).
set -euo pipefail
R=$(cd "$(dirname "$0")/../.." && pwd); W=/tmp/qu
export PATH=$HOME/.rustup/toolchains/1.95.0-x86_64-unknown-linux-gnu/bin:$PATH
rm -rf $W && mkdir -p $W/srv
(cd $R/user && cargo build --release -q)
(cd $R/kernel && cargo build --target x86_64-unknown-none -q --features update-test-key,panic-test)
cp $R/kernel/target/x86_64-unknown-none/debug/hkos-kernel $W/panic-kernel
(cd $R/kernel && cargo build --target x86_64-unknown-none -q --features update-test-key)
(cd $R && cargo build --target x86_64-unknown-uefi -q)
K=$R/kernel/target/x86_64-unknown-none/debug/hkos-kernel; I=$R/build/initramfs.tar; E=$R/target/x86_64-unknown-uefi/debug/hkos-boot.efi
truncate -s 2G $W/disk.img
HI="cargo run -q --target-dir $R/target/host-tools --manifest-path $R/tools/hkinstall/Cargo.toml --"
P=$($HI plan $W/disk.img | sed -n 's/^To proceed type exactly: //p')
$HI install $W/disk.img $E $K $I --confirm "$P" >/dev/null
HU="cargo run -q --target-dir $R/target/host-tools --manifest-path $R/tools/hkupdate/Cargo.toml --"; S=$R/tools/hkupdate/test-key/TEST-ONLY.secret
$HU bundle $K $I 0.2.0 $S $W/srv/v020 >/dev/null
$HU bundle $K $I 0.1.5 $S $W/srv/v015 >/dev/null
$HU bundle $W/panic-kernel $I 0.3.0 $S $W/srv/v030 >/dev/null
cp -r $W/srv/v020 $W/srv/bad-sig
python3 - $W/srv/bad-sig/hkos-update.sig <<'P'
import sys; p=sys.argv[1]; s=open(p).read().strip(); c='0' if s[10]!='0' else '1'; open(p,'w').write(s[:10]+c+s[11:]+'\n')
P
echo SETUP_OK
