#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/.."

SKIP_BUILD=0
if [[ "${1:-}" == "--skip-build" ]]; then
  SKIP_BUILD=1
fi

VERSION="$(python3 -c 'import json, subprocess; m = json.loads(subprocess.check_output(["cargo", "metadata", "--no-deps", "--format-version", "1", "--locked"])); print(next(p["version"] for p in m["packages"] if p["name"] == "dev-hub"))')"
DEB_VERSION="${VERSION//-/\~}"

if [[ "$SKIP_BUILD" -eq 0 ]]; then
  cargo build --release --locked
fi

APP_BIN="target/release/dev-hub"
DIST="target/dist"
rm -rf "$DIST" target/deb target/AppDir
mkdir -p "$DIST" target/tools

DESKTOP_CONTENT="[Desktop Entry]
Type=Application
Name=DevHub
Comment=Game engine and project manager
Exec=dev-hub %U
Icon=dev-hub
Terminal=false
Categories=Development;
StartupWMClass=dev-hub
"

# --- .deb package ---
DEB_DIR="target/deb/dev-hub_${VERSION}_amd64"
mkdir -p "$DEB_DIR/DEBIAN" \
  "$DEB_DIR/usr/bin" \
  "$DEB_DIR/usr/share/applications" \
  "$DEB_DIR/usr/share/icons/hicolor/256x256/apps" \
  "$DEB_DIR/usr/share/doc/dev-hub"

install -m 0755 "$APP_BIN" "$DEB_DIR/usr/bin/dev-hub"
printf '%s' "$DESKTOP_CONTENT" > "$DEB_DIR/usr/share/applications/dev-hub.desktop"
install -m 0644 assets/icon.png "$DEB_DIR/usr/share/icons/hicolor/256x256/apps/dev-hub.png"
install -m 0644 LICENSE "$DEB_DIR/usr/share/doc/dev-hub/copyright"

cat > "$DEB_DIR/DEBIAN/control" <<EOF
Package: dev-hub
Version: ${DEB_VERSION}
Section: devel
Priority: optional
Architecture: amd64
Maintainer: Sami Uysal <contact@samiuysal.me>
Depends: libc6, libfontconfig1, libgl1, libx11-6, libxcb-render0, libxcb-shape0, libxcb-xfixes0, libxkbcommon0, libxkbcommon-x11-0
Description: Game engine and project manager for Unreal, Unity, and Godot
EOF

DEB_FILE="$DIST/dev-hub_${VERSION}_amd64.deb"
dpkg-deb --build --root-owner-group "$DEB_DIR" "$DEB_FILE"

# --- .AppImage ---
APPDIR="target/AppDir"
mkdir -p "$APPDIR/usr/bin" "$APPDIR/usr/lib" "$APPDIR/usr/share/applications"
install -m 0755 "$APP_BIN" "$APPDIR/usr/bin/dev-hub"
for pattern in 'libxkbcommon.so*' 'libxkbcommon-x11.so*' 'libxcb-xkb.so*'; do
  for lib in /usr/lib/x86_64-linux-gnu/$pattern; do
    if [[ -e "$lib" || -L "$lib" ]]; then
      cp -a "$lib" "$APPDIR/usr/lib/"
    fi
  done
done
printf '%s' "$DESKTOP_CONTENT" > "$APPDIR/dev-hub.desktop"
printf '%s' "$DESKTOP_CONTENT" > "$APPDIR/usr/share/applications/dev-hub.desktop"
install -m 0644 assets/icon.png "$APPDIR/dev-hub.png"
install -m 0644 assets/icon.png "$APPDIR/.DirIcon"

cat > "$APPDIR/AppRun" <<'EOF'
#!/usr/bin/env bash
HERE="$(dirname "$(readlink -f "$0")")"
export LD_LIBRARY_PATH="$HERE/usr/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
exec "$HERE/usr/bin/dev-hub" "$@"
EOF
chmod 0755 "$APPDIR/AppRun"

APPIMAGETOOL="target/tools/appimagetool"
if [[ ! -x "$APPIMAGETOOL" ]]; then
  curl -fsSL "https://github.com/AppImage/appimagetool/releases/download/1.9.0/appimagetool-x86_64.AppImage" -o "$APPIMAGETOOL"
  chmod +x "$APPIMAGETOOL"
fi

APPIMAGE_NAME="DevHub-${VERSION}.AppImage"
APPIMAGE_FILE="$DIST/$APPIMAGE_NAME"
APPIMAGE_EXTRACT_AND_RUN=1 ARCH=x86_64 "$APPIMAGETOOL" "$APPDIR" "$APPIMAGE_FILE"
chmod +x "$APPIMAGE_FILE"

# --- latest-linux.yml ---
python3 - "$VERSION" "$APPIMAGE_NAME" "$APPIMAGE_FILE" "$DIST/latest-linux.yml" <<'PY'
import base64, datetime, hashlib, os, sys

version, name, path, out = sys.argv[1:5]
data = open(path, "rb").read()
sha512 = base64.b64encode(hashlib.sha512(data).digest()).decode("ascii")
size = len(data)
date = datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%S.%f")[:-3] + "Z"

with open(out, "w", encoding="utf-8", newline="\n") as f:
    f.write(
        f"version: {version}\n"
        f"files:\n"
        f"  - url: {name}\n"
        f"    sha512: {sha512}\n"
        f"    size: {size}\n"
        f"path: {name}\n"
        f"sha512: {sha512}\n"
        f"releaseDate: '{date}'\n"
    )
PY

ls -lh "$DIST"
