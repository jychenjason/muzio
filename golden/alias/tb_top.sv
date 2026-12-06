// FSM states kept in parameters, not enums: what aliases are for.
package ctrl_pkg;
  localparam logic [1:0] M_OFF = 2'd0, M_LOW = 2'd1, M_HIGH = 2'd2;
endpackage

module ctrl (
  input  logic       clk, rst_n, go,
  output logic [1:0] st_o,
  output logic       busy
);
  localparam logic [1:0] S_IDLE = 2'd0, S_WAIT = 2'd1, S_SEND = 2'd2, S_DONE = 2'd3;
  localparam int unsigned LIMIT = 3;
  logic [1:0] st, st_next;
  logic [3:0] cnt;

  always_ff @(posedge clk or negedge rst_n)
    if (!rst_n) st <= S_IDLE;
    else        st <= st_next;

  always_comb begin
    st_next = st;
    case (st)
      S_IDLE: if (go) st_next = S_WAIT;
      S_WAIT: begin
        if (cnt == LIMIT) st_next = S_SEND;
      end
      S_SEND: st_next = S_DONE;
      default: st_next = S_IDLE;
    endcase
  end

  always_ff @(posedge clk or negedge rst_n)
    if (!rst_n)            cnt <= '0;
    else if (st == S_WAIT) cnt <= cnt + 1'b1;
    else                   cnt <= '0;

  assign st_o = st;
  assign busy = st != S_IDLE;
endmodule

module tb_top;
  import ctrl_pkg::*;
  logic       clk = 0, rst_n = 0, go = 0, busy;
  logic [1:0] state;
  logic [1:0] mode;
  logic [2:0] code;   // plain numbers: named only by an alias file

  ctrl u_ctrl (.clk, .rst_n, .go, .st_o(state), .busy);

  always #5 clk = ~clk;

  initial begin
    $dumpfile("sim.fst");
    $dumpvars(0, tb_top);
    mode = M_OFF;
    code = 0;
    #12 rst_n = 1;
    repeat (2) begin
      @(negedge clk) go = 1;
      mode = (mode == M_LOW) ? ctrl_pkg::M_HIGH : M_LOW;
      code = code + 3'd3;
      @(negedge clk) go = 0;
      repeat (8) @(negedge clk);
    end
    $finish;
  end
endmodule
