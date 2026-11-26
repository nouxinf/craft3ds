#!/usr/bin/env bash
# Build wrapper for craft3ds.
#
# cargo-3ds reads DEVKITPRO/DEVKITARM and shells out to arm-none-eabi-gcc,
# 3dsxtool, smdhtool and 3dslink, so the whole environment must be exported
# before it runs.  Cargo's [env] table is useless here because cargo-3ds is a
# separate process that runs *before* cargo.
set -euo pipefail

export DEVKITPRO="C:/devkitPro"
export DEVKITARM="C:/devkitPro/devkitARM"
export PATH="/c/devkitPro/devkitARM/bin:/c/devkitPro/tools/bin:$PATH"

HOST_TARGET="x86_64-pc-windows-msvc"
cd "$(dirname "$0")"

cmd="${1:-build}"
shift || true

case "$cmd" in
  build)
    cargo 3ds build "$@"
    ;;
  release)
    cargo 3ds build --release "$@"
    ;;
  run)
    # Sends the .3dsx to a console over Wi-Fi with 3dslink.
    cargo 3ds run --release "$@"
    ;;
  emu)
    # Boots the built .3dsx in Azahar (JIT emulator: timings are optimistic).
    exe="target/armv6k-nintendo-3ds/release/craft3ds.3dsx"
    [ -f "$exe" ] || exe="target/armv6k-nintendo-3ds/debug/craft3ds.3dsx"
    [ -f "$exe" ] || { echo "no .3dsx yet: run ./x.sh build" >&2; exit 1; }
    # Launched with a hidden window on purpose: the emulator never appears on
    # the user's desktop. The game writes its own screenshots and diagnostics
    # to the SD card, so a hidden run is still fully inspectable.
    win_exe=$(cygpath -w "$exe")
    powershell -NoProfile -Command "Start-Process -FilePath 'C:\Program Files\azahar\azahar.exe' -ArgumentList '$win_exe' -WindowStyle Hidden"
    ;;
  test)
    # Core logic is platform-agnostic and runs on the host.
    cargo test --offline -p craft_core --target "$HOST_TARGET" "$@"
    ;;
  assets)
    cargo run --offline -p assetgen --target "$HOST_TARGET" -- "$@"
    ;;
  check)
    cargo check -p craft_core --target "$HOST_TARGET" "$@"
    ;;
  *)
    echo "usage: x.sh [build|release|run|emu|test|assets|check]" >&2
    exit 2
    ;;
esac
