# IndoMod GTA VI

Indonesian language translation mod for GTA VI (`game_scarlett_master.exe`, build 1.0.2.1). Supports both **PengVIn (Linux)** and **Windows Launcher** from a shared Rust core.

> Status: **v0.0.3**

## Features

- Full Indonesian translation dictionary (`indonesia.tsv`: 575,001 hash entries + 73 exact-text entries).
- Compatible with PengVIn ABI 1.4+ hosts; uses ABI 1.6 chained detours when available and falls back to legacy hooks on ABI 1.4–1.5 hosts.
- Versioned release archives for PengVIn (Linux) and Windows Launcher, with SHA-256 checksums.
- Live enable/disable toggle without removing hooks (pure passthrough when disabled).
- Hot reload support for `indonesia.tsv` while the game is running.
- Optional dump mode (`dump_en.tsv`) to log untranslated English strings.
- In-memory pre-boot patching only — never modifies original game files, saves, or RPF archives on disk.

## Installation

Download the latest build from [Releases](https://github.com/giritsu/indomod-gta6/releases).

### PengVIn (Linux)

1. Download `indomod-pengvin-v*-linux-x86_64.tar.gz` (or `.zip`).
2. Extract the `indomod/` folder into `~/.local/share/PengVIn/mods/`.
3. Enable **IndoMod** in **PengVIn Launcher → Mods**.
4. Adjust settings live in-game under **Pause → Settings → PengVIn → Mods**.

### Windows Launcher

1. Download `indomod-windows-v*-x86_64.zip`.
2. Extract `IndoMod.dll`, `indomod.ini`, and `indonesia.tsv` into your Windows launcher/game folder (all three files must be in the same directory).

#### Windows Configuration (`indomod.ini`)

```ini
enabled=1
dump_mode=0
hot_reload=1
test_prefix=0
```

- `enabled` — `1` to enable translation, `0` for passthrough.
- `dump_mode` — `1` to log unknown English strings to `dump_en.tsv`.
- `hot_reload` — `1` to automatically reload `indonesia.tsv` on file changes.
- `test_prefix` — `1` to prepend `[ID]` to translated text for quick testing.

## Building from Source

Requires the Rust toolchain (`1.98.1`, configured via `native-mod/rust-toolchain.toml`).

### PengVIn (Linux)

```bash
./native-mod/install-pengvin.sh
```

### Windows

On Windows (MSVC):

```powershell
cd native-mod
cargo build --release -p indomod-windows
```

Rename `native-mod/target/release/indomod_win.dll` to `IndoMod.dll` and place it alongside `indomod.ini` and `indonesia.tsv`.

Cross-compiling from Linux (requires `x86_64-pc-windows-gnu` target and `mingw-w64`):

```bash
./native-mod/build-windows.sh
```

### Running Tests

```bash
cd native-mod
cargo test -p indomod-core -p indomod-pengvin
```

## License

GPL-3.0-or-later
