interface bus_if (input logic clk);
  import tb_pkg::*;
  pkt_t pkt;
  logic valid;
  modport src (output pkt, output valid);
  modport dst (input pkt, input valid);
endinterface
