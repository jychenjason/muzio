#!/usr/bin/env bash
# Simulate ibex simple_system with Verilator (vibeic-eda image) and write sim.fst.
# Usage: sim.sh [cycles]   (default 2000)
set -euo pipefail
cd "$(dirname "$0")"
CYCLES=${1:-2000}
ROOT="$(cd ../.. && pwd)"
docker run --rm -u "$(id -u):$(id -g)" -v "$ROOT":/w -w /w/golden/ibex ghcr.io/vibeic/vibeic-eda:latest bash -lc "
  rm -rf obj_dir &&
  verilator --binary --timing --trace-fst --trace-structs -Wno-fatal -Wno-lint -Wno-style \
    -f run.f --top-module tb_ibex +define+CYCLES=$CYCLES -o vsim -j 0 >/dev/null &&
  ./obj_dir/vsim >/dev/null &&
  rm -rf obj_dir"
ls -lh sim.fst
