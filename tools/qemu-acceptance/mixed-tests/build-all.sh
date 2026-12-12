#!/usr/bin/env bash
set -euo pipefail
D=$(cd "$(dirname "$0")" && pwd)
O=${1:-/tmp/hkos-all-fixtures}
mkdir -p "$O"
O=$(cd "$O" && pwd)
for tool in cc clang lld-link; do command -v "$tool" >/dev/null || { echo "Missing $tool" >&2; exit 1; }; done
for script in build.sh build-dynamic.sh build-registers.sh build-sync.sh build-robust.sh build-exchange.sh build-init.sh build-runtime-init.sh; do
  bash "$D/$script" "$O"
done
printf 'Fixtures built in %s\n' "$O"
