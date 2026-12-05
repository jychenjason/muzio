module dut
  import vl_pkg::*;
(
  input  logic       clk,
  input  logic       rst_n,
  bus_if.dst         in_bus,
  output logic [7:0] result,
  output state_e     state
);
  localparam int N = 2;
  logic [7:0] chain [0:N];
  pkt_t       last_pkt;

  assign chain[0] = in_bus.pkt.data;

  for (genvar g = 0; g < N; g++) begin : g_stage
    stage #(.W(8)) u_stage (
      .clk  (clk),
      .rst_n(rst_n),
      .din  (chain[g]),
      .dout (chain[g+1])
    );
  end

  assign result = chain[N];

  always_ff @(posedge clk or negedge rst_n)
    if (!rst_n) begin
      state    <= IDLE;
      last_pkt <= '0;
    end else begin
      case (state)
        IDLE: if (in_bus.valid) state <= LOAD;
        LOAD: begin last_pkt <= in_bus.pkt; state <= RUN; end
        RUN:  state <= DONE;
        DONE: state <= IDLE;
      endcase
    end
endmodule
