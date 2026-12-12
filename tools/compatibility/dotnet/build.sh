#!/usr/bin/env bash
set -euo pipefail
D=$(cd "$(dirname "$0")" && pwd)
command -v dotnet >/dev/null || { echo 'Install .NET 8 SDK first' >&2; exit 1; }
O=${1:-/tmp/hkos-dotnet-probes}
mkdir -p "$O"; O=$(cd "$O" && pwd)
for rid in linux-x64 win-x64; do
  dotnet publish "$D/Probe.csproj" -c Release -r "$rid" --self-contained true -o "$O/$rid"
done
