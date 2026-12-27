#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

echo "Building web assets with Trunk..."
trunk build --release

echo "Building native desktop executable with wry..."
cargo build --release -p cetz_geometry_desktop

case "$(uname -s)" in
    Darwin) BINARY="target/release/cetz_geometry_desktop" ;;
    MINGW*|MSYS*|CYGWIN*) BINARY="target/release/cetz_geometry_desktop.exe" ;;
    *) BINARY="target/release/cetz_geometry_desktop" ;;
esac

echo "Desktop app built: $ROOT_DIR/$BINARY"
