// Golden design for variables declared inside procedural code: Verilator dumps the static locals
// of functions and of begin-end blocks, naming unnamed blocks unnamedblk1, unnamedblk2, ...
module tb_top;
  logic clk = 0;
  int   total = 0;
  wire  pin;                        // driven through an inout port
  logic oe = 1, d = 0, q;
  pad u_pad (.io(pin), .oe(oe), .d(d), .q(q));
  always #5 clk = ~clk;

  function int add_one(input int x);
    int seen;                       // static local: dumped
    seen = x;
    return x + 1;
  endfunction

  function automatic int twice(input int x);
    int tmp;                        // automatic: not dumped
    tmp = 2 * x;
    return tmp;
  endfunction

  initial begin                     // no declarations: not counted
    total = 1;
  end

  initial begin                     // unnamedblk1
    int a;
    a = 3;
    #10 a = add_one(a);
    begin                           // nested, with a declaration
      int inner;
      inner = a;
    end
  end

  always @(posedge clk) begin : named_blk
    int count;
    count = count + 1;
  end

  initial begin                     // unnamedblk2
    logic [3:0] b;
    b = 4'h5;
    #20 b = 4'ha;
    total = twice(total);
  end

  initial begin
    $dumpfile("sim.fst");
    $dumpvars(0, tb_top);
    #15 d = 1;
    #10 oe = 0;
    #40 $finish;
  end
endmodule

// A module with ports of each direction, inout among them (Signals pane kinds).
module pad (inout wire io, input logic oe, input logic d, output logic q);
  localparam int DRIVE = 1;
  logic seen;                       // internal
  assign io = oe ? d : 1'bz;
  assign q = io;
  assign seen = q;
endmodule
