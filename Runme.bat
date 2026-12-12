@echo off
cd /d "%~dp0"

"C:\Program Files\qemu\qemu-system-x86_64.exe" ^
  -name "HashKineticOS 0.1.0" ^
  -machine pc ^
  -accel tcg ^
  -cpu qemu64 ^
  -m 4096 ^
  -smp 4 ^
  -drive "file=%~dp0HashKineticOS-0.1.0-live.img,format=raw" ^
  -vga std ^
  -display sdl ^
  -serial stdio ^
  -boot c

pause