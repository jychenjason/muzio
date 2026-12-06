mod common;
use muzio_core::session::View;
use muzio_core::value::Radix;
use muzio_core::Session;

fn all(s: &Session) -> View {
    View { t0: 0, t1: s.end_time(), px: s.end_time() }
}

fn session() -> Session {
    Session::open(common::golden_db("basic"), Some(&common::golden_wave("basic", "fst")), vec![]).unwrap()
}

#[test]
fn hierarchy_starts_at_virtual_top() {
    let s = session();
    let top = s.children(s.db.virtual_top().id).unwrap();
    let roots: Vec<_> = top.scopes.iter().map(|n| (n.path.as_str(), n.kind.as_str())).collect();
    assert_eq!(roots, [("tb_top", "module"), ("tb_pkg", "package")]);
    let tb = s.children(top.scopes[0].id).unwrap();
    let names: Vec<_> = tb.scopes.iter().map(|n| (n.name.as_str(), n.kind.as_str())).collect();
    assert_eq!(names, [("u_bus", "interface"), ("u_dut", "module")]);
}

#[test]
fn generate_scope_source_is_inside_its_module() {
    let s = session();
    let g = s.db.scope_by_path("tb_top.u_dut.g_stage[1]").unwrap().id;
    let src = s.scope_source(g).unwrap();
    assert_eq!(src.module.as_deref(), Some("dut"));
    assert!(src.file.unwrap().ends_with("rtl/dut.sv"));
    assert_eq!(src.line, Some(16));
}

#[test]
fn an_instance_shown_where_it_is_instantiated() {
    let s = session();
    let path = |p| s.db.scope_by_path(p).unwrap().id;
    // u_dut: in tb_top's Module, at its line there, with tb_top's values.
    let src = s.instantiation_source(path("tb_top.u_dut")).unwrap();
    assert!(src.at_instantiation);
    assert_eq!(src.scope_path, "tb_top.u_dut");
    assert_eq!(src.module.as_deref(), Some("tb_top"));
    assert_eq!(src.instance, path("tb_top"));
    assert!(src.file.as_deref().unwrap().ends_with("tb/tb_top.sv"));
    assert_eq!(src.line, Some(9));
    // An Instance made in a generate loop: in dut's Module, its values those of u_dut.
    let src = s.instantiation_source(path("tb_top.u_dut.g_stage[1].u_stage")).unwrap();
    assert_eq!((src.module.as_deref(), src.instance, src.line), (Some("dut"), path("tb_top.u_dut"), Some(17)));
    // The Top and a generate block: as before.
    let src = s.instantiation_source(path("tb_top")).unwrap();
    assert!(!src.at_instantiation && src.module.as_deref() == Some("tb_top"));
    let src = s.instantiation_source(path("tb_top.u_dut.g_stage[1]")).unwrap();
    assert!(!src.at_instantiation && src.line == Some(16));
}

#[test]
fn a_parameters_value_follows_the_radix() {
    let mut s = session();
    let dut = s.db.scope_by_path("tb_top.u_dut").unwrap().id;
    // `localparam int N = 2;` in dut.
    let n = |s: &mut Session, r: Radix| s.annotations(dut, 0, r).into_iter().find(|a| a.name == "N").map(|a| a.text).unwrap();
    let all: Vec<String> = [Radix::Hex, Radix::Dec, Radix::Bin, Radix::Signed].into_iter().map(|r| n(&mut s, r)).collect();
    eq_radixes(&all);
}

fn eq_radixes(all: &[String]) {
    assert_eq!(all[0], "'h2", "hex");
    assert_eq!(all[1], "'d2", "dec");
    assert_eq!(all[2], format!("'b{:032b}", 2), "bin");
    assert_eq!(all[3], "'sd2", "signed");
}

#[test]
fn annotations_show_values_at_cursor() {
    let mut s = session();
    let dut = s.db.scope_by_path("tb_top.u_dut").unwrap().id;
    // Reset releases at 12; the first packet (data 3) loads at the next edges.
    let at = |s: &mut Session, t: u64, name: &str| {
        s.annotations(dut, t, Radix::Hex).into_iter().find(|a| a.name == name).map(|a| a.text)
    };
    assert_eq!(at(&mut s, 0, "state").as_deref(), Some("IDLE"));
    assert_eq!(at(&mut s, 0, "rst_n").as_deref(), Some("0"));
    assert_eq!(at(&mut s, 20, "rst_n").as_deref(), Some("1"));
    assert!(at(&mut s, 0, "chain[0]").is_some());
    // A parameter in the radix asked for, as any value.
    assert_eq!(at(&mut s, 0, "N").as_deref(), Some("'h2"));
}

#[test]
fn unbound_signal_has_empty_track() {
    let mut s = session();
    let g = s.db.signal_by_path("tb_top.u_dut.g_stage[0].g").unwrap().id;
    let v = all(&s);
    let t = s.track(g, Radix::Hex, v).unwrap();
    assert!(t.wave_path.is_none() && t.changes.is_empty());
}

#[test]
fn wave_path_through_interface_port_jumps_to_interface_declaration() {
    let s = session();
    let t = s.target_of_wave_path("tb_top.u_dut.in_bus.pkt").unwrap();
    assert_eq!(t.path, "tb_top.u_bus.pkt");
    let loc = t.loc.unwrap();
    assert!(loc.file.ends_with("rtl/bus_if.sv"));
    assert_eq!(loc.line, 3);
}

#[test]
fn struct_track_splits_fields() {
    let mut s = session();
    let pkt = s.db.signal_by_path("tb_top.u_bus.pkt").unwrap().id;
    let v = all(&s);
    let fields = s.struct_tracks(pkt, Radix::Dec, v).unwrap();
    assert_eq!(fields.iter().map(|f| f.0.as_str()).collect::<Vec<_>>(), ["tag", "data"]);
    assert_eq!(fields[0].1.last().unwrap().text, "'d7");
}

#[test]
fn generate_array_entries_are_named_by_index() {
    let s = session();
    let dut = s.db.scope_by_path("tb_top.u_dut").unwrap().id;
    let names: Vec<_> = s.children(dut).unwrap().scopes.into_iter().map(|n| n.name).collect();
    assert_eq!(names, ["in_bus", "g_stage[0]", "g_stage[1]"]);
}

#[test]
fn struct_fields_are_child_signals() {
    let s = session();
    let pkt = s.db.signal_by_path("tb_top.u_bus.pkt").unwrap();
    let fields: Vec<_> = pkt.elements.iter().map(|id| s.db.signal(*id).unwrap().path.as_str()).collect();
    assert_eq!(fields, ["tb_top.u_bus.pkt.tag", "tb_top.u_bus.pkt.data"]);
    assert_eq!(s.db.signal_by_path("tb_top.u_bus.pkt.data").unwrap().width, 8);
}

#[test]
fn packages_are_scopes_under_the_virtual_top() {
    let s = session();
    let pkg = s.db.scope_by_path("tb_pkg").unwrap();
    assert_eq!(pkg.kind, "package");
    assert_eq!(pkg.parent, Some(s.db.virtual_top().id));
    // The design Tops come first.
    assert_eq!(s.db.scope(s.db.virtual_top().children[0]).unwrap().path, "tb_top");
}

#[test]
fn values_at_formats_with_types() {
    let mut s = session();
    let ids: Vec<_> = ["tb_top.u_dut.state", "tb_top.u_dut.g_stage[0].g"].iter().map(|p| s.db.signal_by_path(p).unwrap().id).collect();
    let v = s.values_at(&ids, 0, Radix::Hex);
    assert_eq!(v, [Some("IDLE".to_string()), None]);
}

#[test]
fn edge_and_value_search() {
    let mut s = session();
    let state = s.db.signal_by_path("tb_top.u_dut.state").unwrap().id;
    let load = s.find_value(state, 0, "load", Radix::Hex).unwrap();
    assert_eq!(s.next_change(state, load, false).unwrap() < load, true);
    let next = s.next_change(state, load, true).unwrap();
    assert_eq!(s.values_at(&[state], next, Radix::Hex)[0].as_deref(), Some("RUN"));
    // Wraps around to the first match.
    let end = s.end_time();
    assert_eq!(s.find_value(state, end, "load", Radix::Hex), Some(load));
}

#[test]
fn an_instance_made_by_a_macro_is_at_the_macros_use_with_its_expansion() {
    let s = Session::open(common::golden_db("macro"), Some(&common::golden_wave("macro", "fst")), vec![]).unwrap();
    let tb = s.db.scope_by_path("tb_top").unwrap().id;
    let kids = s.children(tb).unwrap();
    let node = |name: &str| kids.scopes.iter().find(|n| n.name == name).unwrap();
    // `MK_LEAF(a, clk, 1'b1, 4) on line 26: there, not inside the macro's definition.
    let a = node("u_leaf_a").macro_use.as_ref().expect("made by a macro");
    assert_eq!((a.line, a.expansion.macro_name.as_str()), (26, "MK_LEAF"));
    assert_eq!(
        a.expansion.text,
        "leaf #(\n  .W(4)\n) u_leaf_a (\n  .clk(clk),\n  .en(1'b1),\n  .d(a_d),\n  .q(a_q)\n);",
        "arguments put in, P``_d pasted, the shared indent and line-end spaces gone"
    );
    assert_eq!(node("u_leaf_b").macro_use.as_ref().unwrap().line, 27);
    assert!(node("u_plain").macro_use.is_none(), "an Instance written out has none");
    // Where it is instantiated: the macro's line.
    let src = s.instantiation_source(s.db.scope_by_path("tb_top.u_leaf_b").unwrap().id).unwrap();
    assert_eq!(src.line, Some(27));
    // Its signals are bound as any other Instance's.
    let q = s.db.signal_by_path("tb_top.u_leaf_a.q").unwrap().id;
    assert!(s.binding.wave_path(q).is_some());
}

#[test]
fn a_value_is_found_however_it_is_written() {
    let mut s = session();
    let result = s.db.signal_by_path("tb_top.result").unwrap().id;
    // result reads 'h15 from some time on: the same time whether typed bare, with 'h or 8'h.
    let at = |s: &mut Session, text: &str, r: Radix| s.find_value(result, 0, text, r);
    let want = at(&mut s, "15", Radix::Hex);
    assert!(want.is_some(), "found");
    assert_eq!(at(&mut s, "'h15", Radix::Hex), want);
    assert_eq!(at(&mut s, "8'h15", Radix::Hex), want);
    assert_eq!(at(&mut s, "8'H015", Radix::Hex), want, "case and leading zeros");
    assert_eq!(at(&mut s, "'d21", Radix::Dec), want, "in decimal");
    assert_eq!(at(&mut s, "21", Radix::Dec), want);
    assert!(at(&mut s, "'h16", Radix::Hex).is_none(), "a value that never occurs");
}
