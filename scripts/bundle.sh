#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
APP_DIR="$ROOT/TinyWhisper.app"
CONTENTS="$APP_DIR/Contents"
MACOS="$CONTENTS/MacOS"

cd "$ROOT"
cargo build --release

rm -rf "$APP_DIR"
mkdir -p "$MACOS" "$CONTENTS/Resources"
cp "$ROOT/Info.plist" "$CONTENTS/Info.plist"
cp "$ROOT/assets/AppIcon.icns" "$CONTENTS/Resources/AppIcon.icns"
cp "$ROOT/target/release/tinywhisper" "$MACOS/tinywhisper"

codesign --force --deep --sign - "$APP_DIR"
touch "$APP_DIR"
echo "Built $APP_DIR"
