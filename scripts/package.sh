#!/usr/bin/env bash
# Builds giro and giro-index for release and packages them in dist/:
#   giro-<v>-linux-<arch>.tar.gz   install.sh inside installs for one user, without root (~/.local)
#   giro_<v>_<arch>.deb            for the whole system (root)
#   scripts/package.sh            # both
# giro looks for giro-index next to itself, so both go to the same directory (/usr/bin in the .deb).
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' app/src-tauri/Cargo.toml | head -1)
ARCH=$(dpkg --print-architecture 2>/dev/null || echo amd64)
DIST="$ROOT/dist"

echo "== indexer"
cmake -S indexer -B build/indexer -DCMAKE_BUILD_TYPE=Release >/dev/null
cmake --build build/indexer -j >/dev/null
echo "== app"
(cd app/src-tauri && cargo build --release --features custom-protocol)

STAGE="$(mktemp -d)"
trap 'rm -rf "$STAGE"' EXIT
PKG="$STAGE/giro_${VERSION}_${ARCH}"
install -Dm755 target/release/giro "$PKG/usr/bin/giro"
install -Dm755 build/indexer/giro-index "$PKG/usr/bin/giro-index"
strip "$PKG/usr/bin/giro" "$PKG/usr/bin/giro-index"
install -Dm644 packaging/giro.desktop "$PKG/usr/share/applications/giro.desktop"
install -Dm644 app/src-tauri/icons/icon.png "$PKG/usr/share/icons/hicolor/64x64/apps/giro.png"
install -Dm644 README.md "$PKG/usr/share/doc/giro/README.md"

# Shared libraries the programs need, as package dependencies.
mkdir -p "$STAGE/debian"
printf 'Source: giro\n\nPackage: giro\nArchitecture: any\n' > "$STAGE/debian/control"
DEPENDS=$(cd "$STAGE" && dpkg-shlibdeps -O "${PKG#$STAGE/}/usr/bin/giro" "${PKG#$STAGE/}/usr/bin/giro-index" | sed -n "s/^shlibs:Depends=//p")
[ -n "$DEPENDS" ] || { echo "dpkg-shlibdeps found no dependencies" >&2; exit 1; }
mkdir -p "$PKG/DEBIAN"
cat > "$PKG/DEBIAN/control" <<CONTROL
Package: giro
Version: $VERSION
Architecture: $ARCH
Maintainer: giro developers
Depends: $DEPENDS
Section: electronics
Priority: optional
Description: SystemVerilog RTL and waveform debugger
 Opens a SystemVerilog design and the VCD or FST waveform of its simulation:
 design hierarchy, source with values, driver and load tracing, and a
 waveform viewer linked to the source.
CONTROL

mkdir -p "$DIST"
dpkg-deb --build --root-owner-group "$PKG" "$DIST/giro_${VERSION}_${ARCH}.deb" >/dev/null
TAR="giro-${VERSION}-linux-$(uname -m)"
mkdir -p "$STAGE/$TAR"
cp "$PKG/usr/bin/giro" "$PKG/usr/bin/giro-index" README.md packaging/install.sh packaging/giro.desktop "$STAGE/$TAR/"
cp app/src-tauri/icons/icon.png "$STAGE/$TAR/giro.png"
tar -C "$STAGE" -czf "$DIST/$TAR.tar.gz" "$TAR"
ls -lh "$DIST"
echo "Depends: $DEPENDS"
