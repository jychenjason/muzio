package vl_pkg;
  typedef enum logic [1:0] {IDLE, LOAD, RUN, DONE} state_e;
  typedef struct packed {
    logic [3:0] tag;
    logic [7:0] data;
  } pkt_t;
endpackage
