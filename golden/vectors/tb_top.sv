// Golden design for ranges shown in the waveform: widths from parameters, macros and typedefs,
// several dimensions. sim.vcd is written by hand (no run of a simulator).
`define BUS 12
module tb_top;
  parameter W = 8;
  localparam D = W / 4;
  typedef logic [W-1:0] word_t;
  typedef enum logic [1:0] {IDLE, RUN} state_t;
  logic              bit1;
  logic [W-1:0]      par;        // 8
  logic [`BUS-1:0]   mac;        // 12
  word_t             td;         // through a typedef
  state_t            state;
  logic [0:3]        up;         // numbered from the left
  logic [D-1:0][3:0] two;        // two packed dimensions
  word_t             mem [D];    // unpacked
  int                n;
endmodule
