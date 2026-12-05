// Clock and reset only: with empty memory the core keeps taking exceptions, which is enough
// activity for a scale test of the debugger.
`ifndef CYCLES
  `define CYCLES 2000
`endif
module tb_ibex;
  logic clk = 0;
  logic rst_n = 0;
  always #5 clk = ~clk;

  ibex_simple_system u_sys (.IO_CLK(clk), .IO_RST_N(rst_n));

  initial begin
    $dumpfile("sim.fst");
    $dumpvars(0, tb_ibex);
    #22 rst_n = 1;
    #(`CYCLES * 10) $finish;
  end
endmodule
