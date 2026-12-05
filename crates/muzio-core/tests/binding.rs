mod common;
use muzio_core::{Binding, DesignDb, ScopeBindingRule, Waveform};

fn db() -> DesignDb {
    DesignDb::open(common::golden_db("basic")).unwrap()
}

fn bound(b: &Binding, db: &DesignDb, design: &str) -> Option<String> {
    b.wave_path(db.signal_by_path(design).unwrap().id).map(str::to_string)
}

#[test]
fn binds_identical_paths() {
    let db = db();
    let b = Binding::build(&db, ["tb_top.clk", "tb_top.u_dut.state"], &[]);
    assert_eq!(bound(&b, &db, "tb_top.u_dut.state").as_deref(), Some("tb_top.u_dut.state"));
    assert!(b.auto_rules().is_empty());
}

#[test]
fn strips_simulator_root_prefix() {
    let db = db();
    let b = Binding::build(&db, ["TOP.tb_top.clk", "TOP.tb_top.u_dut.result"], &[]);
    assert_eq!(bound(&b, &db, "tb_top.u_dut.result").as_deref(), Some("TOP.tb_top.u_dut.result"));
    assert_eq!(b.auto_rules()[0].wave_scope, "TOP.tb_top");
}

#[test]
fn normalizes_generate_index_parentheses() {
    let db = db();
    let b = Binding::build(&db, ["tb_top.u_dut.g_stage(1).u_stage.dout"], &[]);
    assert_eq!(
        bound(&b, &db, "tb_top.u_dut.g_stage[1].u_stage.dout").as_deref(),
        Some("tb_top.u_dut.g_stage(1).u_stage.dout")
    );
}

#[test]
fn interface_port_path_resolves_to_interface_instance() {
    let db = db();
    // Only the port-side scope is dumped: the interface signal still binds through it.
    let b = Binding::build(&db, ["tb_top.u_dut.in_bus.pkt"], &[]);
    let pkt = db.signal_by_path("tb_top.u_bus.pkt").unwrap().id;
    assert_eq!(b.wave_path(pkt), Some("tb_top.u_dut.in_bus.pkt"));
    assert_eq!(b.design_signal("tb_top.u_dut.in_bus.pkt"), Some(pkt));
}

#[test]
fn direct_path_wins_over_interface_alias() {
    let db = db();
    let b = Binding::build(&db, ["tb_top.u_dut.in_bus.pkt", "tb_top.u_bus.pkt"], &[]);
    assert_eq!(bound(&b, &db, "tb_top.u_bus.pkt").as_deref(), Some("tb_top.u_bus.pkt"));
}

#[test]
fn scope_binding_rule_places_block_waveform_under_instance() {
    let db = db();
    // A block-level waveform of `stage`, attached to one Instance in the full design.
    let rule = ScopeBindingRule {
        wave_scope: "stage_tb.u_stage".into(),
        design_scope: "tb_top.u_dut.g_stage[0].u_stage".into(),
    };
    let b = Binding::build(&db, ["stage_tb.u_stage.dout"], &[rule]);
    assert_eq!(
        bound(&b, &db, "tb_top.u_dut.g_stage[0].u_stage.dout").as_deref(),
        Some("stage_tb.u_stage.dout")
    );
    assert_eq!(bound(&b, &db, "tb_top.u_dut.g_stage[1].u_stage.dout"), None);
}

#[test]
fn golden_fst_binds_every_dumped_signal() {
    let db = db();
    for ext in ["fst", "vcd"] {
        let wave = Waveform::open(common::golden_wave("basic", ext)).unwrap();
        let b = Binding::build(&db, wave.var_paths(), &[]);
        let unmatched: Vec<_> = wave.var_paths().filter(|p| b.design_signal(p).is_none()).collect();
        assert!(unmatched.is_empty(), "{ext}: wave vars without design signal: {unmatched:?}");
        for p in ["tb_top.u_dut.state", "tb_top.u_dut.chain[1]", "tb_top.u_bus.pkt", "tb_top.u_dut.g_stage[1].u_stage.din"] {
            assert!(bound(&b, &db, p).is_some(), "{ext}: {p} unbound");
        }
        // Whole unpacked array is not a dumped var itself, only its elements.
        assert_eq!(bound(&b, &db, "tb_top.u_dut.chain"), None);
    }
}

#[test]
fn struct_dumped_per_field_binds_each_field() {
    let db = db();
    // Simulators that split structs (Verilator --trace-structs, VCS, Xcelium) dump fields as vars.
    let b = Binding::build(&db, ["tb_top.u_bus.pkt.tag", "tb_top.u_bus.pkt.data"], &[]);
    assert_eq!(bound(&b, &db, "tb_top.u_bus.pkt.data").as_deref(), Some("tb_top.u_bus.pkt.data"));
    assert_eq!(bound(&b, &db, "tb_top.u_bus.pkt"), None);
}
