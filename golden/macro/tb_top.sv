// Instances made by a macro: `MK_LEAF(P, ...) expands to one Instance, u_leaf_<P>, whose
// connections paste P onto signal names (P``_d). The design muzio shows them at the macro's use.
`define MK_LEAF(P, CLK, EN, WID) \
  leaf #( \
    .W(WID) \
  ) u_leaf_``P ( \
    .clk(CLK), \
    .en(EN), \
    .d(P``_d), \
    .q(P``_q) \
  );

module leaf #(parameter int W = 4) (
  input  logic         clk,
  input  logic         en,
  input  logic [W-1:0] d,
  output logic [W-1:0] q
);
  always_ff @(posedge clk) if (en) q <= d;
endmodule

module tb_top;
  logic       clk = 0;
  logic [3:0] a_d, a_q, b_d, b_q;

  `MK_LEAF(a, clk, 1'b1, 4)
  `MK_LEAF(b, clk, 1'b0, 4)
  leaf u_plain (.clk(clk), .en(1'b1), .d(a_d), .q());

  always #5 clk = ~clk;
  initial begin
    $dumpfile("sim.fst");
    $dumpvars(0, tb_top);
    a_d = 4'd1; b_d = 4'd2;
    #30 a_d = 4'd3;
    #30 $finish;
  end
endmodule
