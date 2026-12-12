#!/usr/bin/env bash
# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
# Linux/macOS helper: stage an ESP from build outputs and boot it in QEMU.
# Usage: scripts/run-qemu.sh [--headless SECONDS] [extra qemu args]
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
PROFILE=${PROFILE:-debug}
ESP=$ROOT/build/esp
mkdir -p "$ESP/EFI/BOOT"
cp "$ROOT/target/x86_64-unknown-uefi/$PROFILE/hkos-boot.efi" "$ESP/EFI/BOOT/BOOTX64.EFI"
cp "$ROOT/kernel/target/x86_64-unknown-none/$PROFILE/hkos-kernel" "$ESP/HKOSKERNEL"
cp "$ROOT/build/initramfs.tar" "$ESP/INITRAMFS"
OVMF=${OVMF:-/usr/share/ovmf/OVMF.fd}
ARGS=(-machine q35 -m ${MEM:-512M} -smp ${SMP:-4} -bios "$OVMF" -drive format=raw,file=fat:rw:"$ESP" -no-reboot -net none)
if [[ "${1:-}" == "--headless" ]]; then
  T=$2; shift 2
  timeout "$T" qemu-system-x86_64 "${ARGS[@]}" -display none -serial file:"$ROOT/build/serial.log" "$@" || true
  cat "$ROOT/build/serial.log"
else
  qemu-system-x86_64 "${ARGS[@]}" -serial stdio "$@"
fi
