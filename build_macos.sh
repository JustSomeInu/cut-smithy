#!/usr/bin/env bash
# Build a local macOS .app/.dmg into src-tauri/target/release/bundle/.
#   ./build_macos.sh            # uses ffmpeg from PATH / auto-download at runtime
#   ./build_macos.sh --bundle   # also embeds static ffmpeg + ffprobe sidecars
set -euo pipefail
cd "$(dirname "$0")"

command -v npm >/dev/null || { echo "npm not found (brew install node)"; exit 1; }
command -v cargo >/dev/null || { echo "cargo not found (https://rustup.rs)"; exit 1; }

npm ci
extra=()
if [[ "${1:-}" == "--bundle" ]]; then
  node scripts/fetch-ffmpeg.mjs
  extra=(--config src-tauri/tauri.bundle-ffmpeg.json)
fi
npx tauri build --bundles app,dmg ${extra[@]+"${extra[@]}"}
echo
echo "Built:"
ls -1 src-tauri/target/release/bundle/dmg/*.dmg 2>/dev/null || true
