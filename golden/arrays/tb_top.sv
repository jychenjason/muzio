// Golden design for array and 1-bit vector naming in Waveform Files: Verilator writes the
// 1-bit elements of an unpacked array to a VCD as `flag[0]`, which reads like a bit index.
module tb_top;
  logic       clk = 0;
  logic       flag [3];
  logic [0:0] one;
  logic [3:0] nib [2];
  always #5 clk = ~clk;
  initial begin
    $dumpfile("sim.fst");
    $dumpvars(0, tb_top);
    flag[0] = 0; flag[1] = 1; flag[2] = 0;
    one = 0;
    nib[0] = 4'h3; nib[1] = 4'hc;
    #12 flag[2] = 1; one = 1; nib[1] = 4'h5;
    #10 flag[0] = 1; nib[0] = 4'ha;
    #10 $finish;
  end
endmodule
