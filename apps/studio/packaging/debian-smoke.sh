#!/bin/sh
# Exercise real dpkg transitions inside a fresh, unprivileged and isolated root.
set -eu
umask 022
pkg=${1:?missing staged package}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
root="$work/root"
mkdir -p "$root/var/lib/dpkg/updates" "$root/var/lib/dpkg/info" "$work/base/DEBIAN" "$work/base/usr/bin"
touch "$root/var/lib/dpkg/status"
cat >"$work/base/DEBIAN/control" <<'CONTROL'
Package: km0-studio
Version: 2.0.0~preview1
Architecture: amd64
Maintainer: KM0 Studio contributors <noreply@users.noreply.github.com>
Description: disposable packaging fixture
CONTROL
echo fixture >"$work/base/usr/bin/km0-studio"
dpkg-deb --build "$work/base" "$work/old.deb"
# No dependency packages in this test root. Neither package has maintainer scripts.
isolated_dpkg() {
  dpkg --log="$work/dpkg.log" --root="$root" --force-not-root --force-depends "$@"
}
isolated_dpkg -i "$work/old.deb"
test "$(cat "$root/usr/bin/km0-studio")" = fixture
mkdir -p "$root/home/test/.local/share/dev.km0.studio"
data="$root/home/test/.local/share/dev.km0.studio/history.sqlite3"
echo keep >"$data"
version=$(python3 apps/studio/packaging/version.py deb)
test "$(dpkg-deb -f "$pkg" Version)" = "$version"
dpkg --compare-versions "$version" gt '2.0.0~preview1'
# Repack with the test user's ownership for rootless dpkg. Verify payload bytes too.
dpkg-deb -R "$pkg" "$work/repacked"
dpkg-deb -Zxz -z2 -b "$work/repacked" "$work/new.deb"
isolated_dpkg -i "$work/new.deb"
cmp "$work/repacked/usr/bin/km0-studio" "$root/usr/bin/km0-studio"
test "$(dpkg-query --admindir="$root/var/lib/dpkg" -W -f='${Version}' km0-studio)" = "$version"
test -x "$root/usr/bin/km0-studio"
cmp apps/studio/optional/runner/studio.py "$root/usr/share/km0-studio/runner/studio.py"
test -s "$root/usr/share/applications/dev.km0.studio.desktop"
"$root/usr/bin/km0" status >/dev/null
test "$(cat "$data")" = keep
if test "${KM0_PACKAGE_ROUNDS:-0}" != 0; then
  xvfb-run -a dbus-run-session -- /usr/bin/python3 apps/studio/packaging/native-smoke.py "$root/usr/bin/km0-studio" "$KM0_PACKAGE_ROUNDS"
fi
isolated_dpkg --purge km0-studio
test ! -e "$root/usr/bin/km0-studio"
test ! -e "$root/usr/share/km0-studio/runner/studio.py"
test ! -e "$root/usr/bin/km0"
test "$(cat "$data")" = keep
