mod common;
use muzio_core::trace::{trace, Role, TraceHit};
use muzio_core::DesignDb;

fn db() -> DesignDb {
    DesignDb::open(common::golden_db("basic")).unwrap()
}

/// `(file name, line, kind)` of each hit, sorted.
fn sites(hits: &[TraceHit]) -> Vec<(String, u32, String)> {
    let mut v: Vec<_> = hits
        .iter()
        .map(|h| (h.loc.file.rsplit('/').next().unwrap().to_string(), h.loc.line, h.kind.clone()))
        .collect();
    v.sort();
    v.dedup();
    v
}

fn run(db: &DesignDb, path: &str, role: Role) -> Vec<TraceHit> {
    trace(db, db.signal_by_path(path).unwrap().id, role)
}

fn s(f: &str, l: u32, k: &str) -> (String, u32, String) {
    (f.into(), l, k.into())
}

#[test]
fn driver_crosses_output_port_up_to_assignment() {
    let db = db();
    let hits = run(&db, "tb_top.result", Role::Driver);
    assert_eq!(sites(&hits), [s("dut.sv", 25, "assign")]);
    // The port it went through is kept as a collapsible step.
    let via: Vec<_> = hits[0].via.iter().map(|v| (v.path.as_str(), v.loc.as_ref().unwrap().line)).collect();
    assert_eq!(via, [("tb_top.u_dut.result", 9)]);
}

#[test]
fn driver_of_array_element_goes_into_the_right_generate_instance() {
    let db = db();
    let hits = run(&db, "tb_top.u_dut.chain[2]", Role::Driver);
    assert_eq!(sites(&hits), [s("stage.sv", 8, "always_ff"), s("stage.sv", 9, "always_ff")]);
    assert!(hits.iter().all(|h| h.path == "tb_top.u_dut.g_stage[1].u_stage.dout"));
}

#[test]
fn driver_crosses_input_port_down_to_parent_assignment() {
    let db = db();
    let hits = run(&db, "tb_top.u_dut.g_stage[0].u_stage.din", Role::Driver);
    assert_eq!(sites(&hits), [s("dut.sv", 14, "assign")]);
    assert_eq!(hits[0].path, "tb_top.u_dut.chain[0]");
}

#[test]
fn load_of_array_element_reaches_only_its_consumer() {
    let db = db();
    let hits = run(&db, "tb_top.u_dut.chain[0]", Role::Load);
    assert_eq!(sites(&hits), [s("stage.sv", 9, "always_ff")]);
    assert!(hits.iter().all(|h| h.path == "tb_top.u_dut.g_stage[0].u_stage.din"));
}

#[test]
fn testbench_hierarchical_assignments_are_drivers() {
    let db = db();
    let hits = run(&db, "tb_top.u_bus.valid", Role::Driver);
    assert_eq!(sites(&hits), [s("tb_top.sv", 16, "initial"), s("tb_top.sv", 21, "initial")]);
}

#[test]
fn load_through_modport_is_found() {
    let db = db();
    let hits = run(&db, "tb_top.u_bus.valid", Role::Load);
    assert_eq!(sites(&hits), [s("dut.sv", 33, "always_ff")]);
}

#[test]
fn driver_lists_every_assignment_in_the_fsm() {
    let db = db();
    let hits = run(&db, "tb_top.state", Role::Driver);
    let lines: Vec<u32> = sites(&hits).into_iter().map(|x| x.1).collect();
    assert_eq!(lines, [29, 33, 34, 35, 36]);
}

#[test]
fn load_excludes_left_hand_sides() {
    let db = db();
    let hits = run(&db, "tb_top.u_dut.state", Role::Load);
    assert_eq!(sites(&hits), [s("dut.sv", 32, "always_ff")]);
}

#[test]
fn clock_loads_span_every_instance() {
    let db = db();
    let hits = run(&db, "tb_top.clk", Role::Load);
    let paths: std::collections::BTreeSet<_> = hits.iter().map(|h| h.path.as_str()).collect();
    for p in ["tb_top.clk", "tb_top.u_dut.clk", "tb_top.u_dut.g_stage[0].u_stage.clk", "tb_top.u_dut.g_stage[1].u_stage.clk"] {
        assert!(paths.contains(p), "missing load in {p}: {paths:?}");
    }
}
