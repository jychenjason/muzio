#!/usr/bin/env bash
# Builds muzio and muzio-index for release and packages them in dist/:
#   muzio-<v>-linux-<arch>.tar.gz   install.sh inside installs for one user, without root (~/.local)
#   muzio_<v>_<arch>.deb            for the whole system (root)
#   scripts/package.sh            # both
# muzio looks for muzio-index next to itself, so both go to the same directory (/usr/bin in the .deb).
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
PKG="$STAGE/muzio_${VERSION}_${ARCH}"
install -Dm755 target/release/muzio "$PKG/usr/bin/muzio"
install -Dm755 build/indexer/muzio-index "$PKG/usr/bin/muzio-index"
strip "$PKG/usr/bin/muzio" "$PKG/usr/bin/muzio-index"
install -Dm644 packaging/muzio.desktop "$PKG/usr/share/applications/muzio.desktop"
install -Dm644 app/src-tauri/icons/icon.png "$PKG/usr/share/icons/hicolor/512x512/apps/muzio.png"
install -Dm644 README.md "$PKG/usr/share/doc/muzio/README.md"

# Shared libraries the programs need, as package dependencies.
mkdir -p "$STAGE/debian"
printf 'Source: muzio\n\nPackage: muzio\nArchitecture: any\n' > "$STAGE/debian/control"
DEPENDS=$(cd "$STAGE" && dpkg-shlibdeps -O "${PKG#$STAGE/}/usr/bin/muzio" "${PKG#$STAGE/}/usr/bin/muzio-index" | sed -n "s/^shlibs:Depends=//p")
[ -n "$DEPENDS" ] || { echo "dpkg-shlibdeps found no dependencies" >&2; exit 1; }
mkdir -p "$PKG/DEBIAN"
cat > "$PKG/DEBIAN/control" <<CONTROL
Package: muzio
Version: $VERSION
Architecture: $ARCH
Maintainer: muzio developers
Depends: $DEPENDS
Section: electronics
Priority: optional
Description: SystemVerilog RTL and waveform debugger
 Opens a SystemVerilog design and the VCD or FST waveform of its simulation:
 design hierarchy, source with values, driver and load tracing, and a
 waveform viewer linked to the source.
CONTROL

mkdir -p "$DIST"
dpkg-deb --build --root-owner-group "$PKG" "$DIST/muzio_${VERSION}_${ARCH}.deb" >/dev/null
TAR="muzio-${VERSION}-linux-$(uname -m)"
mkdir -p "$STAGE/$TAR"
cp "$PKG/usr/bin/muzio" "$PKG/usr/bin/muzio-index" README.md packaging/install.sh packaging/muzio.desktop "$STAGE/$TAR/"
cp app/src-tauri/icons/icon.png "$STAGE/$TAR/muzio.png"
tar -C "$STAGE" -czf "$DIST/$TAR.tar.gz" "$TAR"
ls -lh "$DIST"
echo "Depends: $DEPENDS"
