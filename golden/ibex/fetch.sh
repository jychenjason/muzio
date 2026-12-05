#!/usr/bin/env bash
# Fetch the pinned ibex revision into build/corpus/ibex (not part of this repo).
set -euo pipefail
REV=743aa1ac58a274d569e91814fc1b53e54ff804dd
DST="$(cd "$(dirname "$0")/../.." && pwd)/build/corpus/ibex"
if [ ! -d "$DST/.git" ]; then
  git clone -q https://github.com/lowRISC/ibex.git "$DST"
fi
git -C "$DST" fetch -q --depth 1 origin "$REV" && git -C "$DST" checkout -q "$REV"
echo "ibex at $(git -C "$DST" rev-parse --short HEAD)"
