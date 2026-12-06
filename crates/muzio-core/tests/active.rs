//! Active Driver on golden/basic: the drivers whose right-hand side gives the value a Signal
//! changed to.
mod common;
use muzio_core::active::Verdict;
use muzio_core::value::{format, Radix};
use muzio_core::Session;

fn session() -> Session {
    Session::open(common::golden_db("basic"), Some(&common::golden_wave("basic", "fst")), vec![]).unwrap()
}

/// Times at which `path` changes after 0.
fn changes(s: &mut Session, path: &str) -> Vec<u64> {
    let id = s.db.signal_by_path(path).unwrap().id;
    let mut v = vec![];
    let mut t = 0;
    while let Some(n) = s.next_change(id, t, true) {
        v.push(n);
        t = n;
    }
    v
}

/// The source lines of the matching drivers, and of all drivers.
fn lines(s: &mut Session, path: &str, t: u64) -> (Vec<u32>, Vec<u32>, String) {
    let id = s.db.signal_by_path(path).unwrap().id;
    let a = s.active_driver(id, t);
    let g = s.db.signal(id).unwrap();
    let value = format(a.bits.as_deref().unwrap_or(""), Radix::Hex, &s.db, g.type_id);
    let m = a.candidates.iter().filter(|c| c.verdict == Verdict::Matches).map(|c| c.hit.loc.line).collect();
    let mut all: Vec<u32> = a.candidates.iter().map(|c| c.hit.loc.line).collect();
    all.sort();
    (m, all, value)
}

#[test]
fn a_state_machine_s_next_state_is_told_by_its_value() {
    let mut s = session();
    let ts = changes(&mut s, "tb_top.u_dut.state");
    let mut seen = vec![];
    for &t in &ts[..4] {
        let (m, all, v) = lines(&mut s, "tb_top.u_dut.state", t);
        assert_eq!(all, [29, 33, 34, 35, 36], "every assignment of state is a driver");
        seen.push((v, m));
    }
    assert_eq!(
        seen,
        [
            ("LOAD".to_string(), vec![33]),
            ("RUN".to_string(), vec![34]),
            ("DONE".to_string(), vec![35]),
            // Back to IDLE: the reset branch would give IDLE too.
            ("IDLE".to_string(), vec![29, 36]),
        ]
    );
}

#[test]
fn the_time_is_the_last_change_at_or_before() {
    let mut s = session();
    let id = s.db.signal_by_path("tb_top.u_dut.state").unwrap().id;
    let t1 = changes(&mut s, "tb_top.u_dut.state")[0];
    assert_eq!(s.active_driver(id, t1).time, Some(t1), "at the change");
    assert_eq!(s.active_driver(id, t1 + 1).time, Some(t1), "after it");
    assert!(s.active_driver(id, t1 - 1).time < Some(t1), "before it: the change before");
    // Traced from the outside, through the output port: the same drivers.
    let outer = s.db.signal_by_path("tb_top.state").unwrap().id;
    let a = s.active_driver(outer, t1);
    let m: Vec<u32> = a.candidates.iter().filter(|c| c.verdict == Verdict::Matches).map(|c| c.hit.loc.line).collect();
    assert_eq!(m, [33]);
    assert_eq!(a.candidates[0].hit.via.len(), 1, "one port crossed");
}

#[test]
fn a_clock_procedural_reads_before_the_change() {
    let mut s = session();
    let id = s.db.signal_by_path("tb_top.clk").unwrap().id;
    // tb_top.sv: `logic clk = 0;` (line 3) and `always #5 clk = ~clk;` (line 11).
    let rise = changes(&mut s, "tb_top.clk")[0];
    let a = s.active_driver(id, rise);
    assert_eq!(a.bits.as_deref(), Some("1"));
    let by_line = |a: &muzio_core::active::ActiveDriver, l: u32| a.candidates.iter().find(|c| c.hit.loc.line == l).unwrap().clone();
    let tog = by_line(&a, 11);
    assert_eq!((tog.rhs.as_deref(), tog.verdict, tog.at), (Some("~clk"), Verdict::Matches, Some(rise - 1)));
    assert_eq!(by_line(&a, 3).verdict, Verdict::Differs, "the initial value 0");
    assert_eq!(a.candidates[0].hit.loc.line, 11, "matches first");
    // At 0: the initial value.
    let a0 = s.active_driver(id, 0);
    assert_eq!(by_line(&a0, 3).verdict, Verdict::Matches);
}

#[test]
fn a_pipeline_stage_adds_one_to_its_input() {
    let mut s = session();
    let p = "tb_top.u_dut.g_stage[0].u_stage.dout";
    let id = s.db.signal_by_path(p).unwrap().id;
    // stage.sv: `if (!rst_n) dout <= '0;` (8) `else dout <= din + 1'b1;` (9)
    let mut checked = 0;
    for t in changes(&mut s, p) {
        let a = s.active_driver(id, t);
        let plus = a.candidates.iter().find(|c| c.hit.loc.line == 9).unwrap();
        assert_eq!(plus.rhs.as_deref(), Some("din + 1'b1"));
        if a.bits.as_deref().is_some_and(|b| b.contains('1')) {
            assert_eq!(plus.verdict, Verdict::Matches, "at {t}");
            assert_eq!(a.candidates.iter().find(|c| c.hit.loc.line == 8).unwrap().verdict, Verdict::Differs);
            checked += 1;
        }
    }
    assert!(checked >= 3, "{checked} changes checked");
}

#[test]
fn an_index_that_is_a_parameter() {
    let mut s = session();
    // dut.sv: `assign result = chain[N];` (25), N = 2.
    let id = s.db.signal_by_path("tb_top.u_dut.result").unwrap().id;
    let t = *changes(&mut s, "tb_top.u_dut.result").last().unwrap();
    let a = s.active_driver(id, t);
    assert_eq!(a.candidates.len(), 1);
    let c = &a.candidates[0];
    assert_eq!((c.hit.loc.line, c.rhs.as_deref(), c.at), (25, Some("chain[N]"), Some(t)), "an assign reads at the change");
    assert_eq!(c.verdict, Verdict::Matches);
}

#[test]
fn what_cannot_be_evaluated_is_unknown() {
    let mut s = session();
    // tb_top.sv: `u_bus.valid = (i % 3 == 0);` and `u_bus.valid = 0;`
    let id = s.db.signal_by_path("tb_top.u_bus.valid").unwrap().id;
    let t = changes(&mut s, "tb_top.u_bus.valid")[0];
    let a = s.active_driver(id, t);
    assert!(a.candidates.iter().any(|c| c.verdict == Verdict::Unknown && c.rhs.as_deref() == Some("(i % 3 == 0)")), "{:?}", a.candidates);
}
