#!/usr/bin/env bash
# Produce sim.fst (and sim.vcd) for the golden design with Verilator from the vibeic-eda image.
set -euo pipefail
cd "$(dirname "$0")"
docker run --rm -u "$(id -u):$(id -g)" -v "$PWD":/w -w /w ghcr.io/vibeic/vibeic-eda:latest bash -lc '
  rm -rf obj_dir &&
  verilator --binary --timing --trace-fst -Wno-fatal -f run.f --top-module tb_top -o vsim >/dev/null &&
  ./obj_dir/vsim >/dev/null &&
  sed "s/sim.fst/sim.vcd/" tb/tb_top.sv > obj_dir/tb_vcd.sv &&
  verilator --binary --timing --trace -Wno-fatal rtl/pkg.sv rtl/bus_if.sv rtl/stage.sv rtl/dut.sv obj_dir/tb_vcd.sv --top-module tb_top --Mdir obj_dir/vcd -o vsim >/dev/null &&
  ./obj_dir/vcd/vsim >/dev/null &&
  rm -rf obj_dir'
ls -l sim.fst sim.vcd
