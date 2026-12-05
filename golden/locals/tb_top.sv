// Golden design for variables declared inside procedural code: Verilator dumps the static locals
// of functions and of begin-end blocks, naming unnamed blocks unnamedblk1, unnamedblk2, ...
module tb_top;
  logic clk = 0;
  int   total = 0;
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
    #40 $finish;
  end
endmodule
