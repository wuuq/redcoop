#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT_DIR"

DIST_DIR="$ROOT_DIR/dist"
STAGING_DIR="$DIST_DIR/staging"
APPDIR="$DIST_DIR/RedCoop-Installer.AppDir"

mkdir -p "$STAGING_DIR"

echo "=== [1/6] Building RedCoop.asi (Windows x86_64 PE64 DLL) ==="
cargo build --release --offline --target x86_64-pc-windows-gnu -p redcoop-asi
cp target/x86_64-pc-windows-gnu/release/redcoop_asi.dll "$STAGING_DIR/RedCoop.asi"

echo "=== [2/6] Building redcoop-server (Linux x86_64 ELF) ==="
cargo build --release --offline -p redcoop-server
cp target/release/redcoop-server "$STAGING_DIR/redcoop-server"

echo "=== [3/6] Building redcoop-server.exe (Windows x86_64 PE64) ==="
cargo build --release --offline --target x86_64-pc-windows-gnu -p redcoop-server
cp target/x86_64-pc-windows-gnu/release/redcoop-server.exe "$STAGING_DIR/redcoop-server.exe"

echo "=== [4/6] Building Linux Installer (embedding RedCoop.asi + Linux server) ==="
cargo build --release --offline -p redcoop-installer

echo "=== [5/6] Building Windows Installer EXE (embedding RedCoop.asi + Windows server) ==="
cargo build --release --offline --target x86_64-pc-windows-gnu -p redcoop-installer
cp target/x86_64-pc-windows-gnu/release/redcoop-installer.exe "$DIST_DIR/RedCoop-Installer-x86_64.exe"
cp "$STAGING_DIR/RedCoop.asi" "$DIST_DIR/RedCoop.asi"

echo "=== [6/6] Packaging Linux AppImage ==="
rm -rf "$APPDIR"
mkdir -p "$APPDIR/usr/bin"
cp target/release/redcoop-installer "$APPDIR/usr/bin/redcoop-installer"
cp packaging/appimage/AppRun "$APPDIR/AppRun"
chmod +x "$APPDIR/AppRun" "$APPDIR/usr/bin/redcoop-installer"
cp packaging/appimage/redcoop-installer.desktop "$APPDIR/redcoop-installer.desktop"
cp packaging/appimage/redcoop.svg "$APPDIR/redcoop.svg"
cp packaging/appimage/redcoop.svg "$APPDIR/.DirIcon"

ARCH=x86_64 APPIMAGE_EXTRACT_AND_RUN=1 appimagetool --no-appstream "$APPDIR" "$DIST_DIR/RedCoop-Installer-x86_64.AppImage.tmp"
chmod +x "$DIST_DIR/RedCoop-Installer-x86_64.AppImage.tmp"
mv -f "$DIST_DIR/RedCoop-Installer-x86_64.AppImage.tmp" "$DIST_DIR/RedCoop-Installer-x86_64.AppImage"

(cd "$DIST_DIR" && sha256sum RedCoop.asi RedCoop-Installer-x86_64.AppImage RedCoop-Installer-x86_64.exe > SHA256SUMS.txt)

echo ""
echo "=== Build Complete! Release artifacts in $DIST_DIR ==="
ls -lh "$DIST_DIR/RedCoop-Installer-x86_64.AppImage" "$DIST_DIR/RedCoop-Installer-x86_64.exe" "$DIST_DIR/RedCoop.asi" "$DIST_DIR/SHA256SUMS.txt"
