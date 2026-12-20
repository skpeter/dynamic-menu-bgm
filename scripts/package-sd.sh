#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
NRO="$ROOT/target/aarch64-skyline-switch/release/libdynamic_menu_bgm.nro"
ZIP="$ROOT/dynamic-menu-bgm-sd.zip"
if [[ ! -f "$NRO" ]]; then
  echo "missing $NRO; cargo skyline build --release first" >&2
  exit 1
fi
STAGE="$ROOT/dist/sd"
rm -rf "$STAGE"
DEST="$STAGE/atmosphere/contents/01006A800016E000/romfs/skyline/plugins"
mkdir -p "$DEST" "$STAGE/ultimate/dynamic-menu-bgm"
cp "$NRO" "$DEST/libdynamic_menu_bgm.nro"
cp "$ROOT/examples/sd/ultimate/dynamic-menu-bgm/config.toml" "$STAGE/ultimate/dynamic-menu-bgm/"
rm -f "$ZIP"
(cd "$STAGE" && zip -r "$ZIP" atmosphere ultimate)
echo "wrote $ZIP"
