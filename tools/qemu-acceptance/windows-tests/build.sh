#!/usr/bin/env bash
# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
# Builds the Windows probes (PE32+ x86-64) with clang + lld-link; output in $1 (default /tmp/win).
set -euo pipefail; D=$(cd "$(dirname "$0")" && pwd); O=${1:-/tmp/win}; mkdir -p $O
nix shell nixpkgs#llvmPackages.clang-unwrapped nixpkgs#llvm nixpkgs#lld -c sh -c "
  for l in kernel32 user32 gdi32 msvcrt; do llvm-dlltool -m i386:x86-64 -d $D/\$l.def -l $O/\$l.lib || exit 1; done &&
  for p in hkwin hkmsg hkgui hkcrt; do clang --target=x86_64-pc-windows-msvc -O2 -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe -c $D/\$p.c -o $O/\$p.obj || exit 1; done &&
  lld-link /nologo /subsystem:console /entry:mainCRTStartup /nodefaultlib /dynamicbase /out:$O/hkwin.exe $O/hkwin.obj $O/kernel32.lib &&
  lld-link /nologo /subsystem:console /entry:mainCRTStartup /nodefaultlib /dynamicbase /out:$O/hkmsg.exe $O/hkmsg.obj $O/kernel32.lib $O/user32.lib &&
  lld-link /nologo /subsystem:windows /entry:WinMainCRTStartup /nodefaultlib /dynamicbase /out:$O/hkgui.exe $O/hkgui.obj $O/kernel32.lib $O/user32.lib $O/gdi32.lib &&
  lld-link /nologo /subsystem:console /entry:mainCRTStartup /nodefaultlib /dynamicbase /out:$O/hkcrt.exe $O/hkcrt.obj $O/kernel32.lib $O/msvcrt.lib"
