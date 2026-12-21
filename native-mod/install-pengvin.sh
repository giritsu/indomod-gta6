#!/usr/bin/env bash
# Build the PengVIn native mod and install it (mod package + data) into the
# PengVIn mods folder. Only touches the mods folder, never the game folder.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo="$(cd "$here/.." && pwd)"
data_home="${XDG_DATA_HOME:-$HOME/.local/share}"
mods="${PENGVIN_MODS:-$data_home/PengVIn/mods}"

(cd "$here" && cargo build --release --manifest-path "$here/Cargo.toml" -p indomod-pengvin)

mkdir -p "$mods/indomod" "$mods/.pengvin/data/indomod"
install -m 0644 "$here/pengvin/mod.toml" "$mods/indomod/mod.toml"
install -m 0755 "$here/target/release/libindomod.so" "$mods/indomod/indomod.so"
install -m 0644 "$repo/indonesia.tsv" "$mods/.pengvin/data/indomod/indonesia.tsv"

echo "Terpasang: $mods/indomod/{mod.toml,indomod.so}"
echo "Data kamus: $mods/.pengvin/data/indomod/indonesia.tsv"
echo "Aktifkan lewat PengVIn Launcher -> Mods (lalu atur di Pause -> Settings -> PengVIn -> Mods)."
