#!/bin/sh
# Run from repository root with the staged portable directory as the first argument.
set -eu
umask 022
src=${1:?missing staged binaries}
out=${2:?missing output path}
root=$(mktemp -d)
trap 'rm -rf "$root"' EXIT
mkdir -p "$root/DEBIAN"
version=$(python3 apps/studio/packaging/version.py deb)
cat >"$root/DEBIAN/control" <<CONTROL
Package: km0-studio
Version: $version
Architecture: amd64
Maintainer: KM0 Studio contributors <noreply@users.noreply.github.com>
Section: devel
Priority: optional
Depends: git, libc6 (>= 2.39), libwebkit2gtk-4.1-0, libgtk-3-0t64
Description: KM0 Studio local coding agent orchestrator
CONTROL
for bin in km0 km0-studio; do
  install -Dm755 "$src/$bin" "$root/usr/bin/$bin"
done
python3 apps/studio/packaging/bundle.py "$root/usr/bin/km0-studio" deb
for file in STUDIO.md LICENSE; do
  install -Dm644 "$src/$file" "$root/usr/share/doc/km0-studio/$file"
done
if test -f "$src/optional/runner/studio.py"; then
  for file in studio.py README.md LICENSE; do
    install -Dm644 "$src/optional/runner/$file" "$root/usr/share/km0-studio/runner/$file"
  done
fi
install -Dm644 apps/studio/src-tauri/icons/icon.png "$root/usr/share/icons/hicolor/128x128/apps/km0-studio.png"
mkdir -p "$root/usr/share/applications"
cat >"$root/usr/share/applications/dev.km0.studio.desktop" <<'ENTRY'
[Desktop Entry]
Type=Application
Name=KM0 Studio
Exec=/usr/bin/km0-studio --choose
Icon=km0-studio
Terminal=false
Categories=Development;
ENTRY
chmod 755 "$root"
dpkg-deb --root-owner-group -Zxz -z3 --build "$root" "$out"
