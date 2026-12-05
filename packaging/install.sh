#!/usr/bin/env bash
# Installs vl for the current user, without root:
#   ./install.sh                 # into ~/.local (bin, share/applications, share/icons)
#   ./install.sh --prefix DIR    # elsewhere
#   ./install.sh --uninstall     # removes what it installed (same --prefix)
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
PREFIX="$HOME/.local"
UNINSTALL=0
while [ $# -gt 0 ]; do
  case "$1" in
    --prefix) PREFIX="$2"; shift 2 ;;
    --uninstall) UNINSTALL=1; shift ;;
    -h|--help) sed -n '2,5p' "$0"; exit 0 ;;
    *) echo "unknown option: $1" >&2; exit 1 ;;
  esac
done
PREFIX="$(mkdir -p "$PREFIX" && cd "$PREFIX" && pwd)"
BIN="$PREFIX/bin"
APPS="$PREFIX/share/applications"
ICON="$PREFIX/share/icons/hicolor/64x64/apps/vl.png"
DOC="$PREFIX/share/doc/vl"
FILES=("$BIN/vl" "$BIN/vl-index" "$APPS/vl.desktop" "$ICON" "$DOC/README.md")

refresh() {
  command -v update-desktop-database >/dev/null && update-desktop-database -q "$APPS" 2>/dev/null || true
  command -v gtk-update-icon-cache >/dev/null && gtk-update-icon-cache -q -t "$PREFIX/share/icons/hicolor" 2>/dev/null || true
}

if [ $UNINSTALL = 1 ]; then
  rm -f "${FILES[@]}"
  rmdir "$DOC" 2>/dev/null || true
  refresh
  echo "vl removed from $PREFIX (the Design Database cache ~/.cache/vl is kept)"
  exit 0
fi

install -Dm755 "$HERE/vl" "$BIN/vl"
install -Dm755 "$HERE/vl-index" "$BIN/vl-index"
install -Dm644 "$HERE/README.md" "$DOC/README.md"
install -Dm644 "$HERE/vl.png" "$ICON"
# The desktop entry names the program by its full path: ~/.local/bin is not always in the
# launcher's PATH.
mkdir -p "$APPS"
sed "s|^Exec=vl|Exec=$BIN/vl|" "$HERE/vl.desktop" > "$APPS/vl.desktop"
refresh
echo "vl installed in $BIN"

# Libraries the system must provide (WebKitGTK, SQLite...): installing them needs root.
MISSING=$( { ldd "$BIN/vl"; ldd "$BIN/vl-index"; } 2>/dev/null | sed -n 's/^\s*\(\S*\) => not found/\1/p' | sort -u)
if [ -n "$MISSING" ]; then
  echo
  echo "Missing system libraries (ask an administrator to install them):"
  echo "$MISSING" | sed 's/^/  /'
  echo "On Debian/Ubuntu: libwebkit2gtk-4.1-0 libsqlite3-0"
fi
case ":$PATH:" in
  *":$BIN:"*) ;;
  *) echo; echo "$BIN is not in PATH: add  export PATH=\"$BIN:\$PATH\"  to ~/.bashrc" ;;
esac
