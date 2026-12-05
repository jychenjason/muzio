// Golden design for Virtual Interface accesses: class-based testbench code reaches interface
// signals through `virtual` handles, bound to an Instance only at run time.
interface vif_bus (input logic clk);
  logic       valid;
  logic [7:0] data;
  logic       ready;
  clocking cb @(posedge clk);
    output valid, data;
    input ready;
  endclocking
endinterface

module dut (vif_bus bus);
  assign bus.ready = bus.valid;
endmodule

package drv_pkg;
  class driver;
    virtual vif_bus vif;
    function new(virtual vif_bus v);
      vif = v;
    endfunction
    task run();
      vif.valid <= 1'b1;
      vif.cb.data <= 8'h5a;
      @(posedge vif.clk);
      if (vif.ready) vif.valid <= 1'b0;
    endtask
  endclass

  class monitor #(type T = int);
    virtual vif_bus vif;
    task run();
      T x;
      x = vif.data;
    endtask
  endclass
endpackage

module tb_top;
  import drv_pkg::*;
  logic clk = 0;
  vif_bus u_bus0 (clk);
  vif_bus u_bus1 (clk);
  dut u_dut (.bus(u_bus0));
  driver d;
  monitor #(byte) m;
  initial begin
    d = new(u_bus0);
    m = new;
    m.vif = u_bus1;
    d.run();
    m.run();
  end
  lanes u_lanes (clk);
endmodule

// Arrays of handles to an array of Instances, and clocking variables bound to other signals.
interface lane_if (input logic clk);
  logic       req;
  logic [3:0] tag_q;
  logic       gnt_q;
  clocking cb @(posedge clk);
    output tag = tag_q;
    input gnt = gnt_q;
  endclocking
endinterface

package lane_pkg;
  class lane_agent;
    virtual lane_if lanes[2];
    task run(int i);
      lanes[i].req <= 1'b1;
      lanes[1].cb.tag <= 4'h3;
      if (lanes[0].cb.gnt) lanes[i].req <= 1'b0;
    endtask
  endclass
endpackage

module lanes (input logic clk);
  import lane_pkg::*;
  lane_if u_lane[2] (clk);
  lane_agent a;
endmodule
