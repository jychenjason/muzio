# Use slang as the SystemVerilog frontend

Tracing needs full elaboration (parameters, generate, interfaces, modports, packages) of real testbenches, not just a syntax tree. We use slang because it has the most complete open-source SV-2017 elaboration. Verilator's XML/JSON output covers mostly the synthesizable subset and handles testbench code poorly. tree-sitter only gives syntax, so it cannot resolve connections across the hierarchy.
