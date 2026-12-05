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
endmodule
