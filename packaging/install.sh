#!/usr/bin/env bash
# Installs muzio for the current user, without root.
#   ./install.sh [DIR]               # asks for the directory (default ~/.local) and confirms
#   ./install.sh --prefix DIR        # the same, DIR given
#   ./install.sh --uninstall [DIR]   # removes what it installed there
#   -y, --yes                        # no questions: DIR as given, else ~/.local
# Files go to DIR/bin, DIR/share/applications, DIR/share/icons and DIR/share/doc/muzio.
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
DEFAULT="$HOME/.local"
PREFIX=""
UNINSTALL=0
YES=0
while [ $# -gt 0 ]; do
  case "$1" in
    --prefix) [ $# -ge 2 ] || { echo "--prefix needs a directory" >&2; exit 1; }; PREFIX="$2"; shift 2 ;;
    --prefix=*) PREFIX="${1#*=}"; shift ;;
    --uninstall) UNINSTALL=1; shift ;;
    -y|--yes) YES=1; shift ;;
    -h|--help) sed -n '2,8p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    -*) echo "unknown option: $1 (see --help)" >&2; exit 1 ;;
    *) [ -z "$PREFIX" ] || { echo "more than one directory given" >&2; exit 1; }; PREFIX="$1"; shift ;;
  esac
done

expand() { case "$1" in "~") echo "$HOME" ;; "~/"*) echo "$HOME/${1#\~/}" ;; *) echo "$1" ;; esac; }
ask() { # ask PROMPT DEFAULT -> the answer (DEFAULT when empty)
  local a
  read -r -p "$1" a </dev/tty || { echo; exit 1; }
  echo "${a:-$2}"
}
interactive() { [ $YES = 0 ] && [ -r /dev/tty ] && { : </dev/tty; } 2>/dev/null; }

if [ -z "$PREFIX" ]; then
  if interactive; then
    if [ $UNINSTALL = 1 ]; then
      PREFIX=$(ask "Directory muzio was installed in [$DEFAULT]: " "$DEFAULT")
    else
      PREFIX=$(ask "Install directory [$DEFAULT]: " "$DEFAULT")
    fi
  elif [ $YES = 1 ]; then
    PREFIX="$DEFAULT"
  else
    echo "No terminal to ask on: give the directory (./install.sh DIR) or -y for $DEFAULT" >&2
    exit 1
  fi
fi
PREFIX="$(expand "$PREFIX")"
case "$PREFIX" in /*) ;; *) PREFIX="$PWD/$PREFIX" ;; esac
PREFIX="${PREFIX%/}"

if [ $UNINSTALL = 1 ]; then
  [ -e "$PREFIX/bin/muzio" ] || { echo "muzio is not installed in $PREFIX ($PREFIX/bin/muzio not found)" >&2; exit 1; }
  WHAT="Remove muzio from $PREFIX"
else
  WHAT="Install muzio into $PREFIX"
fi
echo "$WHAT:"
echo "  $PREFIX/bin/muzio, muzio-index"
echo "  $PREFIX/share/applications/muzio.desktop, share/icons/.../muzio.png, share/doc/muzio/"
if interactive; then
  case "$(ask "Continue? [y/N] " n)" in
    [yY]|[yY][eE][sS]) ;;
    *) echo "Cancelled."; exit 1 ;;
  esac
fi
if [ $UNINSTALL = 0 ]; then
  mkdir -p "$PREFIX" 2>/dev/null && [ -w "$PREFIX" ] || { echo "Cannot write to $PREFIX" >&2; exit 1; }
fi
BIN="$PREFIX/bin"
APPS="$PREFIX/share/applications"
ICON="$PREFIX/share/icons/hicolor/512x512/apps/muzio.png"
DOC="$PREFIX/share/doc/muzio"
FILES=("$BIN/muzio" "$BIN/muzio-index" "$APPS/muzio.desktop" "$ICON" "$DOC/README.md")

refresh() {
  command -v update-desktop-database >/dev/null && update-desktop-database -q "$APPS" 2>/dev/null || true
  command -v gtk-update-icon-cache >/dev/null && gtk-update-icon-cache -q -t "$PREFIX/share/icons/hicolor" 2>/dev/null || true
}

if [ $UNINSTALL = 1 ]; then
  rm -f "${FILES[@]}"
  rmdir "$DOC" 2>/dev/null || true
  refresh
  echo "muzio removed from $PREFIX (the Design Database cache ~/.cache/muzio is kept)"
  exit 0
fi

install -Dm755 "$HERE/muzio" "$BIN/muzio"
install -Dm755 "$HERE/muzio-index" "$BIN/muzio-index"
install -Dm644 "$HERE/README.md" "$DOC/README.md"
install -Dm644 "$HERE/muzio.png" "$ICON"
# The desktop entry names the program by its full path: ~/.local/bin is not always in the
# launcher's PATH.
mkdir -p "$APPS"
sed "s|^Exec=muzio|Exec=$BIN/muzio|" "$HERE/muzio.desktop" > "$APPS/muzio.desktop"
refresh
echo "muzio installed in $BIN"

# Libraries the system must provide (WebKitGTK, SQLite...): installing them needs root.
MISSING=$( { ldd "$BIN/muzio"; ldd "$BIN/muzio-index"; } 2>/dev/null | sed -n 's/^\s*\(\S*\) => not found/\1/p' | sort -u)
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
# Desktop menus read ~/.local/share/applications and the system's: elsewhere the entry is not shown.
case ":${XDG_DATA_DIRS:-/usr/local/share:/usr/share}:$HOME/.local/share:" in
  *":$PREFIX/share:"*) ;;
  *) echo; echo "For muzio in the desktop menu: ln -s \"$APPS/muzio.desktop\" ~/.local/share/applications/" ;;
esac
