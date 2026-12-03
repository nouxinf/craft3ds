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

# The atlas is indexed by the order of the tile names in craft_core. Adding or
# moving a tile shifts every later UV, so a checked-in atlas baked from an
# older block table paints those tiles from the wrong slots (tall grass became
# a gray cross across the terrain). Bake it before every device build.
prep_assets() {
  cargo run --offline -p assetgen --target "$HOST_TARGET" -- "$@"
}

case "$cmd" in
  build)
    prep_assets
    cargo 3ds build "$@"
    ;;
  release)
    prep_assets
    cargo 3ds build --release "$@"
    ;;
  run)
    # Sends the .3dsx to a console over Wi-Fi with 3dslink.
    cargo 3ds run --release "$@"
    ;;
  emu)
    # Boots the newest built .3dsx in Azahar (JIT emulator: timings are
    # optimistic). Picking release unconditionally made a stale release
    # shadow every debug build, so a fresh fix looked absent in the emulator.
    debug="target/armv6k-nintendo-3ds/debug/craft3ds.3dsx"
    release="target/armv6k-nintendo-3ds/release/craft3ds.3dsx"
    exe="$debug"
    if [ ! -f "$exe" ] || { [ -f "$release" ] && [ "$release" -nt "$exe" ]; }; then
      exe="$release"
    fi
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
    prep_assets "$@"
    ;;
  check)
    cargo check -p craft_core --target "$HOST_TARGET" "$@"
    ;;
  *)
    echo "usage: x.sh [build|release|run|emu|test|assets|check]" >&2
    exit 2
    ;;
esac
