// Included twice: each branch is compiled once; the last never.
`ifndef SECOND
  logic first;
  assign first = clk;
`else
  logic second;
  assign second = clk;
`endif
`ifdef NEVER
  assign third = clk;
`endif
