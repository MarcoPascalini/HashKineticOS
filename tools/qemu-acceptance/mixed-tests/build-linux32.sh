#!/usr/bin/env bash
set -euo pipefail
D=$(cd "$(dirname "$0")" && pwd)
O=${1:-/tmp/hkos-linux32}; mkdir -p "$O"
as --32 "$D/linux32.S" -o "$O/linux32.o"
ld -m elf_i386 -z noexecstack -o "$O/mixlinux32" "$O/linux32.o"
