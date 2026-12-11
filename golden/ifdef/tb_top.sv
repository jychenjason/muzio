// Golden design for `include and `ifdef: regions compiled out, nested, and included files.
`include "defs.svh"
module tb_top;
  logic clk = 0;
  logic [3:0] a, b;
`ifdef FEATURE
  assign a = 4'h1;
  `ifdef DEEP
  assign b = a;       // DEEP is not defined
  /* a comment
     over lines */
  `else
  assign b = ~a;
  `endif
`else
  // not compiled
  assign a = 4'h2;
  `ifdef DEEP
  assign b = 4'h3;
  `endif
`endif
`ifndef FEATURE
  initial $display(a);
`elsif WIDTH_FROM_HEADER
  initial $display(b);
`else
  initial $display(clk);
`endif
  logic s; assign s = `ifdef DEEP a[0] `else b[0] `endif ;
`include "body.svh"
`define SECOND
`include "body.svh"
`include "defs.svh"
endmodule
