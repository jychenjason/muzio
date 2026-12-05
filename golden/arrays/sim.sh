#!/usr/bin/env bash
# Produce sim.fst and sim.vcd for golden/arrays with Verilator from the vibeic-eda image.
set -euo pipefail
cd "$(dirname "$0")"
docker run --rm -u "$(id -u):$(id -g)" -v "$PWD":/w -w /w ghcr.io/vibeic/vibeic-eda:latest bash -lc '
  rm -rf obj_dir &&
  verilator --binary --timing --trace-fst --trace-max-array 8192 --trace-max-width 65536 -Wno-fatal tb_top.sv --top-module tb_top -o vsim >/dev/null &&
  ./obj_dir/vsim >/dev/null &&
  mkdir -p obj_dir/vcd && sed "s/sim.fst/sim.vcd/" tb_top.sv > obj_dir/vcd/tb_top.sv &&
  verilator --binary --timing --trace --trace-max-array 8192 --trace-max-width 65536 -Wno-fatal obj_dir/vcd/tb_top.sv --top-module tb_top --Mdir obj_dir/vcd -o vsim >/dev/null &&
  ./obj_dir/vcd/vsim >/dev/null &&
  rm -rf obj_dir'
ls -l sim.fst sim.vcd
