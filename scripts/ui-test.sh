#!/usr/bin/env bash
# Runs the UI tests (app/ui-tests/*.test.js) in the real app, each on the design its header names:
#   // dir: golden/basic
#   // args: -f run.f -top tb_top -wave sim.fst
#   // copy: yes          (optional: runs in a copy of the directory, for a test that writes there)
# Needs a display: $DISPLAY, or xvfb-run when installed. Exits non-zero if a test fails.
#   scripts/ui-test.sh [test.js...]
set -uo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
(cd app/src-tauri && cargo build --release -q) || exit 1
MUZIO="$ROOT/target/release/muzio"
RUN=()
if [ -z "${DISPLAY:-}${WAYLAND_DISPLAY:-}" ]; then
  command -v xvfb-run >/dev/null || { echo "no display and no xvfb-run" >&2; exit 1; }
  RUN=(xvfb-run -a)
fi
TESTS=("$@"); [ ${#TESTS[@]} -gt 0 ] || TESTS=(app/ui-tests/*.test.js)
status=0
for t in "${TESTS[@]}"; do
  t="$(realpath "$t")"
  dir=$(sed -n 's|^// dir: *||p' "$t" | head -1)
  read -r -a args <<< "$(sed -n 's|^// args: *||p' "$t" | head -1)"
  echo "== $(basename "$t")  ($dir)"
  # Each file starts from the default settings: a muzio.rc left by a run by hand would change them.
  rm -f "$ROOT/$dir/muzio.rc"
  run="$ROOT/$dir"
  if grep -q '^// copy: *yes' "$t"; then run="$(mktemp -d)"; cp -r "$ROOT/$dir/." "$run"; fi
  (cd "$run" && MUZIO_UI_TEST="$t" "${RUN[@]}" "$MUZIO" "${args[@]}" 2>/dev/null) || status=1
  [ "$run" = "$ROOT/$dir" ] || rm -rf "$run"
done
exit $status
