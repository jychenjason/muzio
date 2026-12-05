interface bus_if (input logic clk);
  import vl_pkg::*;
  pkt_t pkt;
  logic valid;
  modport src (output pkt, output valid);
  modport dst (input pkt, input valid);
endinterface
