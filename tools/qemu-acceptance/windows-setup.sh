#!/usr/bin/env bash
# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
# Builds the Windows probes and an HKOS image whose initramfs carries them in /opt/win, plus a Start
# menu entry for the GUI probe (test-only, HKOS_LINUX_TEST_ROOT). Used by windows_apps.py.
set -euo pipefail
R=$(cd "$(dirname "$0")/../.." && pwd); W=/tmp/qw
export PATH=$HOME/.cargo/bin:$PATH CARGO_INCREMENTAL=0
rm -rf $W && mkdir -p $W/root/opt/win $W/root/usr/share/applications $W/root/tmp
bash $R/tools/qemu-acceptance/windows-tests/build.sh $W/win
cp $W/win/*.exe $W/root/opt/win/
printf '[Desktop Entry]\nType=Application\nName=HKOS Win32 probe\nComment=Native Windows GUI program (no Wine)\nExec=/opt/win/hkgui.exe\nCategories=Utility;\n' > $W/root/usr/share/applications/hkgui.desktop
python3 $R/tools/gen-win-exports.py --check
(cd $R/user && cargo build --release -q)
(cd $R/kernel && cargo build --target x86_64-unknown-none -q)
(cd $R && HKOS_LINUX_TEST_ROOT=$W/root cargo build --target x86_64-unknown-uefi -q)
echo SETUP_OK
