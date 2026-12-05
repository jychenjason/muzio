// ibex simple_system with a plain SV testbench. Paths are relative to golden/ibex.
+incdir+../../build/corpus/ibex/vendor/lowrisc_ip/ip/prim/rtl
+incdir+../../build/corpus/ibex/vendor/lowrisc_ip/dv/sv/dv_utils
+define+RVFI
// The waveform comes from Verilator, which predefines VERILATOR; the indexer must see the same code.
+define+VERILATOR
../../build/corpus/ibex/vendor/lowrisc_ip/ip/prim/rtl/prim_util_pkg.sv
../../build/corpus/ibex/vendor/lowrisc_ip/ip/prim/rtl/prim_mubi_pkg.sv
../../build/corpus/ibex/vendor/lowrisc_ip/ip/prim/rtl/prim_secded_pkg.sv
../../build/corpus/ibex/vendor/lowrisc_ip/ip/prim/rtl/prim_count_pkg.sv
../../build/corpus/ibex/vendor/lowrisc_ip/ip/prim/rtl/prim_cipher_pkg.sv
../../build/corpus/ibex/vendor/lowrisc_ip/ip/prim_generic/rtl/prim_pkg.sv
../../build/corpus/ibex/vendor/lowrisc_ip/ip/prim_generic/rtl/prim_ram_1p_pkg.sv
../../build/corpus/ibex/vendor/lowrisc_ip/ip/prim_generic/rtl/prim_ram_2p_pkg.sv
../../build/corpus/ibex/rtl/ibex_pkg.sv
../../build/corpus/ibex/rtl/ibex_cheriot_pkg.sv
../../build/corpus/ibex/rtl/ibex_tracer_pkg.sv
-y ../../build/corpus/ibex/rtl
-y ../../build/corpus/ibex/shared/rtl
-y ../../build/corpus/ibex/shared/rtl/sim
-y ../../build/corpus/ibex/examples/simple_system/rtl
-y ../../build/corpus/ibex/vendor/lowrisc_ip/ip/prim/rtl
-y ../../build/corpus/ibex/vendor/lowrisc_ip/ip/prim_generic/rtl
-y ../../build/corpus/ibex/vendor/pulp_common_cells/rtl
+libext+.sv
tb_ibex.sv
