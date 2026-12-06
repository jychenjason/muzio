mod common;
use muzio_core::value::{format, struct_fields, Radix};
use muzio_core::{DesignDb, Waveform};

#[test]
fn enum_signal_shows_state_names_over_time() {
    let db = DesignDb::open(common::golden_db("basic")).unwrap();
    let mut wave = Waveform::open(common::golden_wave("basic", "fst")).unwrap();
    let state = db.signal_by_path("tb_top.u_dut.state").unwrap();
    let names: Vec<String> = wave
        .changes("tb_top.u_dut.state", 0, wave.end_time())
        .unwrap()
        .iter()
        .map(|c| format(&c.bits, Radix::Hex, &db, state.type_id))
        .collect();
    assert_eq!(&names[..5], ["IDLE", "LOAD", "RUN", "DONE", "IDLE"]);
}

#[test]
fn struct_signal_splits_into_fields() {
    let db = DesignDb::open(common::golden_db("basic")).unwrap();
    let mut wave = Waveform::open(common::golden_wave("basic", "fst")).unwrap();
    let pkt = db.signal_by_path("tb_top.u_bus.pkt").unwrap();
    // The testbench's last packet is {tag: 7, data: 7*16+3}.
    let bits = wave.value_at("tb_top.u_bus.pkt", wave.end_time()).unwrap();
    let fields: Vec<(&str, String)> = struct_fields(&bits, &db, pkt.type_id.unwrap())
        .into_iter()
        .map(|(n, b, _)| (n, muzio_core::value::format_radix(&b, Radix::Dec)))
        .collect();
    assert_eq!(fields, [("tag", "'d7".to_string()), ("data", "'d115".to_string())]);
}
