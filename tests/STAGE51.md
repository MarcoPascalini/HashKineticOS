# Stage 51 — dynamic loader regression gate

Full cumulative replacements. Windows: preserve all section protection bits when patching startup IAT; bounds-check DLL IAT writes. Linux: require executable segment containing main and interpreter entry; checked entry, PHDR and interpreter span arithmetic.

New fixtures under tools/qemu-acceptance/mixed-tests/fixtures: hkosdep.dll (no entry point), mixwindynamic.exe (static import from sibling DLL), mixlinuxdynamic (dynamic glibc PIE, dlopen/dlsym). Build with bash build-dynamic.sh. Linux fixture ran successfully on build host; Windows fixture compiled only. Kernel not compiled or booted (Rust unavailable).

Copy all three into /home/user, retaining exact names. Linux guest must have compatible x86-64 glibc and /lib64/ld-linux-x86-64.so.2 with dependencies, from matching distribution; host fixture may require newer glibc than guest. Rebuild on target distro if necessary. Run mixrun /home/user/mixwindynamic.exe /home/user/mixlinuxdynamic and repeat with reverse, on one and four CPUs. Require five WIN_DLL PASS and five LINUX_DSO PASS lines and MIXRUN PASS, zero exits and overlap. Negative test: rename hkosdep.dll and confirm clean Windows spawn failure; restore afterwards. Also repeat prior thread fixtures. No DllMain or TLS callback support added. No guest results claimed.
