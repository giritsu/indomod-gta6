#!/usr/bin/env bash
# Cross-build the Windows x64 DLL shell (shared core and mod hooks).
# Needs the Rust x86_64-pc-windows-gnu target and mingw-w64 gcc.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo="$(cd "$here/.." && pwd)"
dist="$here/dist/windows"
(cd "$here" && cargo build --release --manifest-path "$here/Cargo.toml" \
  --target x86_64-pc-windows-gnu -p indomod-windows)
rm -rf "$dist"
mkdir -p "$dist"
install -m 0644 "$here/target/x86_64-pc-windows-gnu/release/indomod_win.dll" "$dist/IndoMod.dll"
install -m 0644 "$repo/indomod.ini" "$repo/indonesia.tsv" "$dist/"
echo "DLL: $dist/IndoMod.dll"
echo "Paket Windows siap pakai: $dist (IndoMod.dll + indomod.ini + indonesia.tsv)"
