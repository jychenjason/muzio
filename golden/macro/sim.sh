#!/usr/bin/env bash
# Produce sim.fst for golden/macro with Verilator from the vibeic-eda image.
set -euo pipefail
cd "$(dirname "$0")"
docker run --rm -u "$(id -u):$(id -g)" -v "$PWD":/w -w /w ghcr.io/vibeic/vibeic-eda:latest bash -lc '
  rm -rf obj_dir &&
  verilator --binary --timing --trace-fst -Wno-fatal -f run.f --top-module tb_top -o vsim >/dev/null &&
  ./obj_dir/vsim >/dev/null &&
  rm -rf obj_dir'
ls -l sim.fst
