module tb_top;
  import vl_pkg::*;
  logic       clk = 0;
  logic       rst_n = 0;
  logic [7:0] result;
  state_e     state;

  bus_if u_bus (.clk(clk));
  dut    u_dut (.clk(clk), .rst_n(rst_n), .in_bus(u_bus.dst), .result(result), .state(state));

  always #5 clk = ~clk;

  initial begin
    $dumpfile("sim.fst");
    $dumpvars(0, tb_top);
    u_bus.valid = 0;
    u_bus.pkt   = '0;
    #12 rst_n = 1;
    for (int i = 0; i < 8; i++) begin
      @(negedge clk);
      u_bus.valid = (i % 3 == 0);
      u_bus.pkt   = '{tag: 4'(i), data: 8'(i * 16 + 3)};
    end
    #40 $finish;
  end
endmodule
